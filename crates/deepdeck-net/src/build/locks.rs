//! Port of `petri_build_locks.py`: what a permanent forbids or asks for while it is on the battlefield (CR 604.2, 611.3a): no
//! second spell in a turn, no activated ability of an artifact, no spell from a graveyard, sorcery timing, a cost made larger.
//!
//! Such a static reads the board: `inPlay:side:card` (or `ready:side:card`, untapped) stands in a guard or in a cost for the
//! copies of the card on the battlefield, and becomes their places once every kind is known (`sources_in_play`). So it holds
//! for each player it names as long as one copy is there, in whatever zone of combat, a second copy forbids nothing more, and
//! it ends as the last one leaves or loses its abilities (`blank` kinds).

use crate::build::combat_moves::{one, tok};
use crate::build::core::{Builder, card_of, str_or};
use crate::build::statics::{IN_PLAY, READY};
use crate::build::tools::{none_in, parts, some_in, text_of, waits_for, who};
use crate::cards::cast_profile::{cast_profile, land_color_of};
use crate::cards::graph::other;
use crate::cards::readers::{free_lock, is_type, mana_value, number, own_entry};
use crate::expr::{Node, Term, tokens, unless};
use crate::kinds::in_play_places;
use crate::net::{BIG_GUARD, Family, Op, paid_first};
use crate::zones::{IN_PLAY_ZONES, STEPS, phase_place, sorcery_window};
use crate::{
    Arcs, Expr, Guard, Ir, Map, PetriNet, Set, Sym, Transition, constant, ir, least, lin, sym,
};

/// Told on a move whose effect says that what it puts onto the battlefield is tapped.
pub const PUT_TAPPED: &str = "putTapped";
const FIVE: [&str; 5] = ["W", "U", "B", "R", "G"];
const ZONES: [(&str, &str); 4] = [
    ("hand", "hand"),
    ("graveyard", "gy"),
    ("library", "lib"),
    ("exile", "exile"),
];
fn zone_named(name: &str) -> Option<&'static str> {
    ZONES
        .iter()
        .find(|(zone, _)| *zone == name)
        .map(|(_, short)| *short)
}

/// `Guard(there, "<=", const(0), FAMILY)`.
fn absent(there: Sym) -> Guard {
    none_in(there).family(Family::Prohibition)
}
/// `BIG - BIG * there`: no bound while none is there, 0 with one.
fn unless_there(there: Sym) -> Expr {
    lin(BIG_GUARD, [(-BIG_GUARD, there, false)], 0.0)
}
/// `float((modifier.get(key) or {}).get("value") or 0)`.
fn value_of(modifier: &Ir, key: &str) -> f64 {
    number(modifier.get(key).get("value"))
}

impl Builder {
    /// Put each prohibition (`bans`) on the casts, activations and arrivals it names. Run once every move is built.
    pub fn locks(&mut self) {
        for (kind, there, side, modifier) in self.bans.clone() {
            let sides = self.whose(side, &modifier);
            let everyone = kind.starts_with("prohibitEnter") || kind.starts_with("prohibitUncast");
            for id in self.net.transitions.ids() {
                if everyone || self.at(id).side.is_some_and(|q| sides.contains(&q)) {
                    self.lock(id, &kind, there, side, &modifier);
                }
            }
        }
    }

    /// "If no mana was spent to cast it, counter that spell" (`free_lock`): a cast that spends none is not made while such a
    /// permanent is there. It would only be lost: the casts made for what they trigger are left out, as under Chalice
    /// (`counter_locks`). Run once each cast has its cost, taxes included.
    pub fn free_locks(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for rule in definition.get("rules").items() {
                    let Some(asked) = free_lock(rule) else {
                        continue;
                    };
                    self.family(sym!("counter:{asked}ManaSpent"));
                    let event = rule.get("event");
                    let casters = if event.get("opponentOfSourceController").truthy() {
                        vec![other(side)]
                    } else if event.get("anyPlayer").truthy() {
                        self.net.players.clone()
                    } else {
                        Self::event_sides(event, side)
                    };
                    for t in self.net.transitions.all() {
                        if t.side.is_some_and(|q| casters.contains(&q)) {
                            self.counter_free(&t, sym!("{IN_PLAY}:{side}:{name}"), asked);
                        }
                    }
                }
            }
        }
    }

    fn counter_free(&mut self, t: &Transition, there: Sym, asked: &str) {
        let side = who(t.side);
        if !t.is("cast") {
            if t.outputs.iter().any(|(p, _)| *p == sym!("storm:{side}")) {
                self.said("counter:manaSpent:castByAnEffect"); // a spell cast by what another one does
            }
            return;
        }
        let is_spell = t
            .card
            .and_then(|card| self.defined(side, card))
            .is_some_and(|spell| !is_type(spell, "Land".into()));
        let saved = t.card.and_then(|card| self.uncountered_by(side, card));
        let Some(saved) = saved.filter(|_| is_spell) else {
            return;
        };
        if !saved.is_empty() {
            self.said("counter:manaSpent:cantBeCountered"); // (the guard below does not say so)
        }
        let colored = asked == "colored";
        let paid: Vec<Sym> = if colored {
            FIVE.map(|c| sym!("mana:{side}:{c}")).to_vec()
        } else {
            vec![sym!("mana:{side}")]
        };
        let pips: Vec<Expr> = t
            .inputs
            .iter()
            .filter(|(p, _)| paid.contains(p))
            .map(|(_, w)| *w)
            .collect();
        let cost = t.generic.map_or_else(|| constant(0.0), |(_, w)| w);
        let spends = |w: Expr| w.constant().is_some_and(|n| n > 0.0);
        if pips.iter().any(|w| spends(*w)) || !colored && spends(cost) {
            return;
        }
        let Some(sum) = cost.as_lin().filter(|_| {
            pips.iter().all(|w| w.constant().is_some()) && !(colored && cost.constant().is_none())
        }) else {
            self.said("counter:manaSpent:amount");
            return;
        };
        if !colored {
            // a cost that depends on the board counts as it is
            let guard = if cost.constant().is_some() {
                absent(there)
            } else {
                let terms = sum
                    .terms
                    .iter()
                    .map(|term| (term.coef * BIG_GUARD, term.place, false));
                Guard::le(
                    there,
                    lin(sum.constant * BIG_GUARD, terms, sum.floor * BIG_GUARD),
                )
                .family(Family::Prohibition)
            };
            self.at(t.id).guards.push(guard);
            return;
        }
        if spends(cost) {
            for color in FIVE {
                // a generic cost, paid with a colour
                if let Some(mut way) = paid_first(t, color) {
                    way.id = sym!("{}@with{color}", t.id);
                    way.guards.push(some_in(there));
                    self.net.add(way);
                }
            }
        }
        self.at(t.id).guards.push(absent(there));
    }

    /// The players a static of `side`'s names, every one when it names none.
    pub fn whose(&self, side: Sym, modifier: &Ir) -> Vec<Sym> {
        match modifier.get("players").or(modifier.get("player")).kind() {
            "opponentsOf" | "opponent" => vec![other(side)],
            "controllerOf" | "you" => vec![side],
            _ => self.net.players.clone(),
        }
    }

    /// What an untap step leaves tapped (CR 502.3): the permanents a static names ("Islands don't untap during their
    /// controllers' untap steps"), and all but N of those it limits ("players can't untap more than one land"), the ones that
    /// untap chosen by their controller (`untapOwed:side:card`) before the step ends.
    pub fn untap_locks(&mut self) {
        let mut limited: Set<(Sym, Sym)> = Set::default();
        let holds = self.holds.clone();
        for q in self.net.players.clone() {
            let untap = phase_place(&q, "untap");
            let steps: Vec<Sym> = self
                .net
                .transitions
                .values()
                .filter(|t| t.is("pass") && t.outputs.iter().any(|(p, _)| *p == untap))
                .map(|t| t.id)
                .collect();
            let mut held: Map<Sym, Vec<Sym>> = Map::default();
            for (_, there, _, _, _, modifier) in
                holds.iter().filter(|hold| hold.0 == "doesNotUntap")
            {
                for k in self.tappable(q, modifier.get("objects").get("where")) {
                    held.entry(k).or_default().push(*there);
                }
            }
            let mut owed: Vec<Sym> = Vec::new();
            let mut free = held.clone();
            for (kind, there, side, name, _, modifier) in &holds {
                if *kind != "untapLimitPerUntapStep" || !self.whose(*side, modifier).contains(&q) {
                    continue;
                }
                let kinds: Vec<Sym> = self
                    .tappable(q, modifier.get("objects").get("where"))
                    .into_iter()
                    .filter(|k| {
                        let tapped = sym!("tapped:{q}:{k}");
                        steps.iter().any(|id| {
                            self.net
                                .transitions
                                .listed(*id)
                                .is_some_and(|t| t.transfers.iter().any(|(a, _)| *a == tapped))
                        })
                    })
                    .collect();
                if kinds.iter().any(|k| limited.contains(&(q, *k))) {
                    self.said("prohibition:untapLimitPerUntapStep:another");
                    continue;
                }
                if kinds.is_empty() {
                    continue;
                }
                limited.extend(kinds.iter().map(|k| (q, *k)));
                let place = self
                    .net
                    .place(sym!("untapOwed:{q}:{name}"), "rule", Some(q));
                owed.push(place);
                let there_now = least(
                    constant(value_of(modifier, "maximum")),
                    tokens(*there, BIG_GUARD),
                );
                let tapped = lin(
                    0.0,
                    kinds.iter().map(|k| (1.0, sym!("tapped:{q}:{k}"), false)),
                    0.0,
                );
                for id in &steps {
                    self.at(*id).outputs.push((place, least(there_now, tapped)));
                }
                let told = ir!({"card": *name, "path": "staticAbility", "owes": place});
                for k in &kinds {
                    free.entry(*k).or_default().push(*there);
                    let ready = self.net.place(sym!("bf:{q}:{k}"), "card", Some(q));
                    self.net.add(Transition {
                        inputs: vec![(place, one()), (sym!("tapped:{q}:{k}"), one())],
                        outputs: vec![(ready, one())],
                        guards: held
                            .get(k)
                            .into_iter()
                            .flatten()
                            .map(|ban| absent(*ban))
                            .collect(),
                        provenance: told.clone(),
                        ..Transition::new(
                            sym!("untapOwed:{q}:{name}:{k}"),
                            "trigger",
                            Some(q),
                            Some(*name),
                            sym!("{q} untaps {k}"),
                        )
                    });
                }
                let choices: Vec<Sym> = kinds
                    .iter()
                    .filter(|k| !held.contains_key(*k))
                    .map(|k| sym!("tapped:{q}:{k}"))
                    .collect();
                let nothing = choices.first().map(|first| {
                    Guard::le(
                        *first,
                        lin(
                            0.0,
                            choices[1..].iter().map(|p| (-1.0, *p, false)),
                            -BIG_GUARD,
                        ),
                    )
                });
                self.net.add(Transition {
                    inputs: vec![(place, one())],
                    guards: nothing.into_iter().collect(),
                    provenance: told,
                    ..Transition::new(
                        sym!("untapOwed:{q}:{name}:none"),
                        "trigger",
                        Some(q),
                        Some(*name),
                        sym!("{q} untaps nothing more"),
                    )
                });
            }
            for id in &steps {
                let t = self.at(*id);
                for (k, places) in &free {
                    let step = (sym!("tapped:{q}:{k}"), sym!("bf:{q}:{k}"));
                    let Some(at) = t.transfers.iter().position(|x| *x == step) else {
                        continue;
                    };
                    t.transfers.remove(at);
                    let loose = places
                        .iter()
                        .fold(tok(step.0), |loose, ban| least(loose, unless_there(*ban)));
                    t.inputs.push((step.0, loose));
                    t.outputs.push((step.1, loose));
                }
            }
            let waits: Vec<Guard> = owed.into_iter().map(waits_for).collect();
            self.nobody_before(&waits);
        }
    }

    /// Cards not drawn: more than N in a turn ("each opponent can't draw more than one card each turn", CR 121.2a), and draws
    /// replaced by something else (CR 614.11). Each request to draw (`drawReq`) asks for what is left, and a replaced one does
    /// the effects of the static instead, once per card. Run once every request is made.
    pub fn draw_locks(&mut self) {
        for (kind, there, side, name, index, modifier) in self.holds.clone() {
            if kind == "doesNotUntap" || kind == "untapLimitPerUntapStep" {
                continue;
            }
            let effects: Vec<&Ir> = modifier
                .get("effects")
                .items()
                .iter()
                .filter(|e| e.is_map())
                .collect();
            if kind == "replaceDraw" && effects.len() == 1 && effects[0].kind() == "winGame" {
                self.wins_with_no_library(there, side, name);
                continue;
            }
            let mut instead = Arcs::new();
            if !effects.is_empty() {
                let (taken, made, picks) = self.effect_arcs_effects(side, name, index);
                instead = made;
                if !taken.is_empty()
                    || !picks.is_empty()
                    || instead.is_empty()
                    || instead
                        .iter()
                        .any(|(p, w)| !p.starts_with("trig:") && w.constant() != Some(1.0))
                {
                    self.said(sym!("prohibition:{kind}"));
                    continue;
                }
            }
            let limit = kind == "drawLimitPerTurn";
            let most = if limit {
                value_of(&modifier, "maximum")
            } else {
                0.0
            };
            let (gone, here) = (unless_there(there), tokens(there, BIG_GUARD));
            for q in self.whose(side, &modifier) {
                let request = sym!("drawReq:{q}");
                for t in self.net.transitions.all() {
                    if t.inputs.iter().any(|(p, _)| *p == request)
                        || !t.outputs.iter().any(|(p, _)| *p == request)
                        || modifier.get("exceptFirstInDrawStep").truthy() && t.is("pass")
                    {
                        continue;
                    }
                    let mut outputs = Arcs::new();
                    for (place, asked) in t.outputs.iter().copied() {
                        if place != request {
                            outputs.push((place, asked));
                            continue;
                        }
                        outputs.push((request, least(asked, gone)));
                        let present = least(asked, here);
                        if limit {
                            let left = lin(
                                most,
                                [
                                    (-1.0, sym!("drawnThisTurn:{q}"), false),
                                    (-1.0, request, false),
                                ],
                                0.0,
                            );
                            outputs.push((request, least(present, left)));
                        }
                        outputs.extend(instead.iter().map(|(made, each)| {
                            (
                                *made,
                                least(
                                    present,
                                    if each.constant() == Some(1.0) {
                                        here
                                    } else {
                                        *each
                                    },
                                ),
                            )
                        }));
                    }
                    self.at(t.id).outputs = outputs;
                }
            }
        }
    }

    /// "If you would draw a card while your library has no cards in it, you win the game instead".
    pub fn wins_with_no_library(&mut self, there: Sym, side: Sym, name: Sym) {
        let Some(loses) = self
            .net
            .transitions
            .listed(sym!("lose:{side}:library"))
            .cloned()
        else {
            return;
        };
        let wins = self.net.place(sym!("wins:{side}"), "victory", Some(side));
        self.net.add(Transition {
            inputs: loses.inputs.clone(),
            outputs: vec![(wins, one())],
            urgent: true,
            provenance: ir!({"card": name}),
            guards: loses
                .guards
                .iter()
                .filter(|g| !g.place.starts_with("Lost:"))
                .copied()
                .chain([some_in(there)])
                .collect(),
            ..Transition::new(
                sym!("win:{side}:{name}:library"),
                "win",
                Some(side),
                Some(name),
                sym!("{side} wins ({name}, an empty library)"),
            )
        });
        self.at(loses.id).guards.push(absent(there));
    }

    /// One prohibition on one listed move.
    pub fn lock(&mut self, id: Sym, kind: &str, there: Sym, side: Sym, modifier: &Ir) {
        let t = self.net.transitions.need(id);
        let own = t.side == Some(side);
        if kind == "prohibitActivation" {
            let abilities = modifier.get("abilities");
            let whose = abilities.get("sourceController").kind();
            if !matches!(t.kind.as_str(), "activate" | "mana")
                || t.card.is_none()
                || t.told("convoke").truthy()
                || t.told("waterbend").truthy()
                || matches!(whose, "opponentsOf" | "opponent") && own
                || whose == "controllerOf" && !own
                || t.is("mana") && abilities.get("where").repr().contains("isManaAbility")
            {
                return;
            }
            let where_ = abilities
                .get("sourceWhere")
                .or(abilities.get("sources").get("where"));
            let Some(source) = self.source_of(&t) else {
                return;
            };
            if self.matches(&source, where_) {
                self.at(id).guards.push(absent(there));
                return;
            }
            for giver in self.made_type(who(t.side), &source, where_) {
                // closed while both are there ("all permanents are artifacts")
                let guard = Guard::le(there, unless_there(giver));
                self.at(id).guards.push(guard.family(Family::Prohibition));
            }
            return;
        }
        if matches!(
            kind,
            "prohibitEnterBattlefieldFromZones" | "prohibitUncastBattlefieldEntry"
        ) {
            let zones: Vec<&str> = if modifier.get("zones").truthy() {
                modifier
                    .get("zones")
                    .items()
                    .iter()
                    .filter_map(|z| zone_named(z.text()))
                    .collect()
            } else {
                ZONES.map(|(_, short)| short).to_vec()
            };
            if self
                .put_there(&t, &zones)
                .iter()
                .any(|d| self.card_matches(d, modifier.get("where")))
            {
                self.stays(id, there);
            }
            return;
        }
        let special = t.told("special").truthy(); // suspend: only when its card could be cast (CR 702.62a)
        let Some(card) = t.card.filter(|_| t.is("cast") || special) else {
            return;
        };
        let player = who(t.side);
        let Some(spell) = self
            .defined(player, card)
            .filter(|spell| !is_type(spell, "Land".into()))
            .cloned()
        else {
            return;
        };
        let (where_, more) = board_test(modifier.get("where"));
        if !where_.is_null() && !self.card_matches(&spell, &where_) {
            return;
        }
        let guard = match kind {
            "prohibitCast" if more => {
                // "with mana value greater than the number of lands that player controls"
                let value = mana_value(&spell)
                    + str_or(spell.get("manaCost")).matches("{X}").count() as f64
                        * number(t.told("x"));
                Guard::ge(
                    sym!("lands:{player}"),
                    least(constant(value), tokens(there, BIG_GUARD)),
                )
            }
            "prohibitCast" => {
                let mut lifted: Vec<(f64, Sym, bool)> = Vec::new();
                if modifier.get("duringTurnOf").kind() == "controllerOf" {
                    for q in self.net.players.clone().into_iter().filter(|q| *q != side) {
                        lifted.extend(STEPS.map(|step| {
                            (
                                BIG_GUARD,
                                self.net.place(phase_place(&q, step), "phase", Some(q)),
                                false,
                            )
                        }));
                    }
                }
                Guard::le(there, lin(0.0, lifted, 0.0))
            }
            "castLimitPerTurn" => {
                let most = value_of(modifier, "maximum");
                let cast = self.count_casts(player, "turn".into(), modifier.get("where"));
                let listed = self.at(id);
                if !special && !listed.outputs.iter().any(|(p, _)| *p == cast) {
                    listed.outputs.push((cast, one())); // (a cast built after the others)
                }
                Guard::le(
                    cast,
                    lin(
                        most - 1.0 + BIG_GUARD,
                        [(-BIG_GUARD, there, false)],
                        most - 1.0,
                    ),
                )
            }
            "prohibitCastFromZones" => {
                let zones = modifier.get("zones");
                let but = zones.is_map(); // from anywhere but these
                let named: Vec<Option<&str>> = if but { zones.get("zones") } else { zones }
                    .items()
                    .iter()
                    .map(|z| zone_named(&text_of(z)))
                    .collect();
                let came = t
                    .inputs
                    .iter()
                    .map(|(p, _)| p.as_str().split(':').next().unwrap_or_default())
                    .find(|zone| ZONES.iter().any(|(_, short)| short == zone));
                if came.is_none() || named.contains(&came) == but {
                    return;
                }
                none_in(there)
            }
            "castOnlyAtSorceryTiming" => {
                Guard::le(there, tokens(sorcery_window(&player), BIG_GUARD))
            }
            "minimumCastingMana" if !special => {
                return self.at_least(id, there, value_of(modifier, "amount"));
            }
            _ => return,
        };
        self.at(id).guards.push(guard.family(Family::Prohibition));
    }

    /// What counts each static in play that makes a permanent of `controller` one a filter accepts, by the card type it gives
    /// (CR 613.1d): "all permanents are artifacts in addition to their other types".
    fn made_type(&self, controller: Sym, definition: &Ir, where_: &Ir) -> Vec<Sym> {
        let given = self.given_types.iter().filter(|(there, side, modifier)| {
            let objects = modifier.get("objects");
            let reached = match objects.get("controller").kind() {
                "opponentsOf" | "opponent" => controller != *side,
                "controllerOf" | "you" => controller == *side,
                _ => true,
            };
            let itself = objects.get("excludeSource").truthy()
                && parts(*there).2 == definition.get("name").text();
            let accepted = objects.get("where");
            let line = sym!(
                "{} {}",
                modifier.get("cardType").text(),
                definition.get("typeLine").text()
            );
            reached
                && !itself
                && (!accepted.truthy() || self.matches(definition, accepted))
                && self.matches(&definition.with("typeLine", line), where_)
        });
        given.map(|(there, _, _)| *there).collect()
    }

    /// "Each spell that would cost less than three mana to cast costs three": a cast of its own while it holds.
    pub fn at_least(&mut self, id: Sym, there: Sym, asked: f64) {
        let t = self.net.transitions.need(id);
        let side = who(t.side);
        let pool = sym!("mana:{side}");
        let pips = t
            .inputs
            .iter()
            .filter(|(p, _)| *p == pool)
            .fold(0.0, |sum, (_, w)| sum + w.constant().unwrap_or(0.0));
        let cost = t.generic.map_or_else(|| constant(0.0), |(_, w)| w);
        let Some(sum) = cost.as_lin() else {
            return self.said("cost:minimumCastingMana");
        };
        if cost.constant().is_some_and(|cost| pips + cost >= asked) {
            return;
        }
        let floor = if asked - pips > sum.floor {
            asked - pips
        } else {
            sum.floor
        };
        let mut dear = Transition {
            id: sym!("{id}@atLeast"),
            generic: Some((side, lin(sum.constant, sum.terms.iter().copied(), floor))),
            ..(*t).clone()
        };
        dear.guards.push(some_in(there));
        self.net.add(dear);
        self.at(id).guards.push(absent(there));
    }

    /// The permanent whose ability a move activates; None for one that is not on the battlefield (cycling).
    pub fn source_of(&self, t: &Transition) -> Option<Ir> {
        let (side, own) = (who(t.side), who(t.card));
        let granted = t.told("grantedTo");
        let held = granted.or(t.told("sourceKind"));
        let held = if held.truthy() { text_of(held) } else { own };
        let card = self
            .net
            .kinds
            .get(&(side, held))
            .map_or(held, |info| card_of(info, held));
        let used = |zones: &[&str]| {
            zones
                .iter()
                .map(|zone| sym!("{zone}:{side}:{own}"))
                .any(|place| t.inputs.iter().chain(&t.reads).any(|(p, _)| *p == place))
        };
        if used(&["hand", "gy"]) && !granted.truthy() && !used(&["bf", "tapped", "new"]) {
            return None;
        }
        self.defined(side, card).cloned()
    }

    /// The cards a move puts onto the battlefield from one of these zones, but the spell it casts.
    pub fn put_there(&self, t: &Transition, zones: &[&str]) -> Vec<Ir> {
        t.inputs
            .iter()
            .filter_map(|(place, _)| {
                let (zone, owner, card) = parts(*place);
                if !zones.contains(&zone)
                    || card.is_empty()
                    || t.is("cast") && t.card.is_some_and(|own| own == *card)
                {
                    return None;
                }
                let definition = self.defined(owner.into(), card.into())?;
                let arrives = t.outputs.iter().any(|(p, _)| {
                    let (zone, q, kind) = parts(*p);
                    let (q, kind) = (Sym::from(q), Sym::from(kind));
                    matches!(zone, "bf" | "new" | "tapped" | "atk")
                        && self.net.players.contains(&q)
                        && p.matches(':').count() >= 2
                        && self
                            .net
                            .kinds
                            .get(&(q, kind))
                            .map_or(kind, |info| card_of(info, kind))
                            == *card
                });
                arrives.then(|| definition.clone())
            })
            .collect()
    }

    /// A move that would put such a card there is not made; one that waits to be answered does nothing instead.
    pub fn stays(&mut self, id: Sym, there: Sym) {
        let t = self.net.transitions.need(id);
        let waiting: Arcs = t
            .inputs
            .iter()
            .filter(|(p, _)| {
                ["trig:", "stack:", "pick:", "owed"]
                    .iter()
                    .any(|front| p.starts_with(front))
            })
            .copied()
            .collect();
        if !waiting.is_empty() {
            self.net.add(Transition {
                inputs: waiting,
                guards: vec![some_in(there)],
                provenance: t.provenance.with("declined", true),
                ..Transition::new(
                    sym!("{id}@stays"),
                    t.kind.as_str(),
                    t.side,
                    t.card,
                    sym!("{} (nothing enters)", t.label),
                )
            });
        }
        self.at(id).guards.push(absent(there));
    }

    /// "Nonbasic lands are Mountains" (CR 305.7): while such a static is there, the lands its filter takes lose the abilities
    /// of their text and of their types, and tap for the mana of that type; an ability another permanent gives them stays,
    /// unless it is one of those lands, and so does the ability a chapter gave to its Saga. What a land does from another zone
    /// (channel) is no ability of a permanent. Run once every move is built.
    pub fn lands_set(&mut self) {
        for (there, owner, source, index, modifier) in self.land_set.clone() {
            self.now_reading(owner, source, index);
            let where_ = modifier.get("objects").get("where").clone();
            let Some(color) = land_color_of(modifier.get("subtype").text()) else {
                continue;
            };
            let set =
                |b: &Self, land: &Ir| is_type(land, "Land".into()) && b.matches(land, &where_);
            for t in self.net.transitions.all() {
                if !matches!(t.kind.as_str(), "activate" | "mana")
                    || t.told("grantedTo").truthy()
                    || t.id.contains(":set:")
                {
                    continue;
                }
                let given = t.told("manaGiven").truthy();
                let lost = if given || t.id.contains(":given:") {
                    // the ability or the type another permanent gives: lost with that permanent's own ability
                    let giver = if given {
                        let mut grants = self.mana_grants.iter();
                        let grant = grants.find(|g| t.id.contains(g.piece.as_str()));
                        grant.map(|g| g.name)
                    } else {
                        t.provenance.get("card").sym()
                    };
                    let players = &self.net.players;
                    giver.is_some_and(|giver| {
                        let mut held = players.iter().filter_map(|q| self.defined(*q, giver));
                        held.any(|card| set(self, card))
                    })
                } else {
                    self.source_of(&t).is_some_and(|land| {
                        let rule = match t.told("ability") {
                            Ir::Int(index) => usize::try_from(*index).ok(),
                            _ => None,
                        };
                        let rule = rule.and_then(|index| land.get("rules").items().get(index));
                        // (from another zone, or given by a chapter that resolved)
                        let kept = |rule: &Ir| {
                            rule.get("activationZone").truthy() || rule.get("fromChapter").truthy()
                        };
                        set(self, &land) && !rule.is_some_and(kept)
                    })
                };
                if lost {
                    self.at(t.id).guards.push(absent(there));
                }
            }
            let mut others = false;
            for side in self.net.players.clone() {
                for (land, definition) in self.sorted_definitions(side) {
                    if !set(self, &definition) || !self.net.has(sym!("bf:{side}:{land}")) {
                        continue;
                    }
                    others |= definition.get("rules").items().iter().any(|rule| {
                        // (the types it gives to lands are read above)
                        let mut modifiers = rule.get("modifiers").items().iter();
                        rule.kind() == "staticAbility"
                            && modifiers
                                .any(|m| !matches!(m.kind(), "addSubtype" | "addAllBasicLandTypes"))
                    });
                    self.triggers_silent(side, land, &definition, there);
                    let (inputs, outputs) = Self::tapped_for(side, land, color);
                    self.net.add(Transition {
                        inputs,
                        outputs,
                        guards: vec![some_in(there)],
                        provenance: ir!({"card": source, "ability": index, "path": sym!("rules[{index}].modifiers")}),
                        ..Transition::new(
                            sym!("mana:{side}:{land}:set:{color}:{owner}:{source}"),
                            "mana",
                            Some(side),
                            Some(land),
                            sym!("{land} adds {color}"),
                        )
                    });
                }
            }
            if others {
                // a static of such a land: still there for the net
                self.said("landType:set:statics");
            }
            self.reading = None;
        }
    }

    /// `lands_set`, as such a land enters: it is read as it would be on the battlefield (CR 614.12), so nothing of its own
    /// text makes it enter tapped or with counters, and no life is asked for. A Saga without a chapter gets no lore counter and
    /// is not sacrificed (CR 714.3, 714.4); the counters are not given back once the static is gone. Run once the entries of
    /// the lands are made, before what makes the others' lands enter tapped.
    pub fn lands_set_enter(&mut self) {
        for (there, _, _, _, modifier) in self.land_set.clone() {
            if land_color_of(modifier.get("subtype").text()).is_none() {
                continue;
            }
            let where_ = modifier.get("objects").get("where").clone();
            let silent = unless_there(there);
            let held = tokens(there, BIG_GUARD);
            for side in self.net.players.clone() {
                for (land, definition) in self.sorted_definitions(side) {
                    if !is_type(&definition, "Land".into()) || !self.matches(&definition, &where_) {
                        continue;
                    }
                    let zones = IN_PLAY_ZONES.map(|zone| sym!("{zone}:{side}:{land}"));
                    let (perms, tapped) = (sym!("perms:{side}"), sym!("tapped:{side}:{land}"));
                    let front = sym!("pctr:{side}:{land}:");
                    let chapters: Vec<Sym> = self
                        .saga_chapters
                        .get(&(side, land))
                        .map(|all| all.iter().map(|(_, place)| *place).collect())
                        .unwrap_or_default();
                    let lore = |p: Sym| {
                        p.strip_prefix(format!("lore:{side}:{land}:").as_str())
                            .and_then(|n| n.parse::<usize>().ok())
                    };
                    let own_tapped = cast_profile(&definition).get("mana").get("tapped").truthy();
                    for t in self.net.transitions.all() {
                        let enters = t.outputs.iter().any(|(p, _)| *p == perms)
                            && t.outputs.iter().any(|(p, _)| zones.contains(p))
                            && (!t.inputs.iter().any(|(p, _)| zones.contains(p))
                                || t.told("picks").truthy());
                        if !enters {
                            continue;
                        }
                        // (an effect that puts it there tapped still does)
                        let ready = own_tapped && !t.told(PUT_TAPPED).truthy();
                        let mut outputs = Arcs::new();
                        for (p, w) in &t.outputs {
                            if *p == tapped && ready {
                                outputs.push((*p, least(*w, silent)));
                                outputs.push((sym!("bf:{side}:{land}"), least(*w, held)));
                            } else if p.starts_with(front.as_str())
                                || lore(*p).is_some()
                                || chapters.contains(p)
                            {
                                outputs.push((*p, least(*w, silent)));
                            } else {
                                outputs.push((*p, *w));
                            }
                        }
                        let pays = t.provenance.get("untapped").sym() == Some(land)
                            && own_entry(&definition).is_some_and(|(how, _)| how == "life");
                        let mine = self.at(t.id);
                        mine.outputs = outputs;
                        if pays {
                            mine.guards.push(absent(there));
                        }
                    }
                    if !chapters.is_empty() {
                        self.chapters_silent(side, land, &chapters, there);
                    }
                }
            }
        }
    }

    /// The land Sagas of that name while `there` is held: no lore counter comes and none is sacrificed. One that entered then
    /// has no counter, and gets its first at the next main phase of its controller where it has chapters again.
    fn chapters_silent(&mut self, side: Sym, name: Sym, chapters: &[Sym], there: Sym) {
        let front = format!("lore:{side}:{name}:");
        let lore: Vec<Sym> = self.net.places_from(&front);
        let first = sym!("{front}1");
        let silent = unless_there(there);
        let bare = lin(
            0.0,
            IN_PLAY_ZONES
                .map(|zone| (1.0, sym!("{zone}:{side}:{name}"), false))
                .into_iter()
                .filter(|(_, p, _)| self.net.has(*p))
                .chain(lore.iter().map(|p| (-1.0, *p, false))),
            0.0,
        );
        let begins: Vec<Sym> = self
            .saga_chapters
            .get(&(side, name))
            .into_iter()
            .flatten()
            .filter(|(chapter, _)| *chapter == 1)
            .map(|(_, place)| *place)
            .collect();
        for t in self.net.transitions.all() {
            if t.is("sacrifice") && t.id.starts_with(&format!("saga:{side}:{name}:sacrificed")) {
                self.at(t.id).guards.push(absent(there));
                continue;
            }
            let late = t.id == sym!("pass:{side}:draw");
            let moved = t.transfers.iter().any(|(p, _)| lore.contains(p));
            if !t.is("pass") || !late && !moved {
                continue;
            }
            let mine = self.at(t.id);
            // (added once, whatever the number of such statics)
            if late && !mine.outputs.iter().any(|(p, _)| *p == first) {
                mine.outputs.push((first, bare));
                mine.outputs.extend(begins.iter().map(|p| (*p, bare)));
            }
            for (from, to) in std::mem::take(&mut mine.transfers) {
                if lore.contains(&from) {
                    mine.inputs.push((from, tok(from)));
                    mine.outputs.push((to, tok(from)));
                } else {
                    mine.transfers.push((from, to));
                }
            }
            for (p, w) in &mut mine.inputs {
                if lore.contains(p) {
                    *w = least(*w, silent);
                }
            }
            for (p, w) in &mut mine.outputs {
                if lore.contains(p) || chapters.contains(p) {
                    *w = least(*w, silent);
                }
            }
        }
    }

    /// The triggers a permanent named `name` has on the battlefield do not trigger while `there` is held; those of the card in
    /// another zone still do, and those of a Saga's chapters are read with its counters (`chapters_silent`).
    fn triggers_silent(&mut self, side: Sym, name: Sym, definition: &Ir, there: Sym) {
        for (index, rule) in definition.get("rules").items().iter().enumerate() {
            let event = rule.get("event").kind();
            if rule.kind() != "triggeredAbility"
                || rule.get("triggerZone").truthy()
                || event == "sagaChapterReached"
            {
                continue;
            }
            let its = sym!("trig:{side}:{name}:{index}");
            let state = sym!("state:{side}:{name}:{index}");
            if self.net.transitions.contains(state) {
                self.at(state).guards.push(absent(there)); // (it waits for its condition, CR 603.8)
                continue;
            }
            let place = |p: Sym| {
                p.strip_prefix(its.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '@']))
            };
            let silent = unless_there(there);
            for t in self.net.transitions.all() {
                if !t.outputs.iter().any(|(p, _)| place(*p)) {
                    continue;
                }
                for (_, weight) in self.at(t.id).outputs.iter_mut().filter(|(p, _)| place(*p)) {
                    *weight = least(*weight, silent);
                }
            }
        }
    }

    /// "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount" (CR 106.6a): while
    /// such a static is there, a land tapped for mana makes the mana it says. An amount that depends on the board is compared
    /// with the least it asks for as the land is tapped. Run once every mana ability is built.
    pub fn land_mana_replaced(&mut self) {
        for (there, modifier) in self.land_mana.clone() {
            let symbol = text_of(modifier.get("mana").get("symbol"));
            let least = Some(number(modifier.get("minimumAmount")))
                .filter(|n| *n != 0.0)
                .unwrap_or(1.0);
            for t in self.net.transitions.all() {
                let pool = sym!("mana:{}", who(t.side));
                let made: Vec<Expr> = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| *p == pool)
                    .map(|(_, w)| *w)
                    .collect();
                let land = t
                    .side
                    .zip(t.card)
                    .and_then(|(side, card)| self.defined(side, card))
                    .is_some_and(|land| {
                        is_type(land, "Land".into())
                            && self.matches(land, modifier.get("objects").get("where"))
                    });
                if !t.is("mana") || made.is_empty() || !land || !self.taps_for_mana(&t) {
                    continue;
                }
                let sums: Option<Vec<_>> = made
                    .iter()
                    .map(|w| {
                        w.as_lin()
                            .filter(|sum| sum.terms.iter().all(|term| term.coef > 0.0))
                    })
                    .collect();
                let Some(sums) = sums else {
                    self.said("mana:landReplaced:amount");
                    continue;
                };
                let terms: Vec<Term> = sums
                    .iter()
                    .flat_map(|sum| sum.terms.iter().copied())
                    .collect();
                let total = sums.iter().fold(0.0, |total, sum| total + sum.constant);
                if terms.is_empty() && total < least {
                    continue;
                }
                let makes = if modifier.get("quantity").text() == "one" {
                    one()
                } else {
                    lin(total, terms.iter().copied(), 0.0)
                };
                let holds = some_in(there);
                let again = |suffix: String, guards: &[Guard]| {
                    let mut way = Transition {
                        id: sym!("{}{suffix}", t.id),
                        ..(*t).clone()
                    };
                    way.guards.extend(guards);
                    way
                };
                let mut asked = vec![holds];
                let mut few = None;
                if total < least
                    && let Some((first, rest)) = terms.split_first()
                {
                    // (the total, against `least`, said of its first place)
                    let k = first.coef;
                    let against = |n: f64| {
                        lin(
                            (n - total) / k,
                            rest.iter().map(|term| (-term.coef / k, term.place, false)),
                            -BIG_GUARD,
                        )
                    };
                    asked.push(Guard::ge(first.place, against(least)));
                    few = Some(again(
                        ":few".into(),
                        &[holds, Guard::le(first.place, against(least - 1.0))],
                    ));
                }
                let mut changed = again(format!(":as{symbol}"), &asked);
                changed.outputs.retain(|(p, _)| !p.starts_with("mana:"));
                changed
                    .outputs
                    .extend([(sym!("{pool}:{symbol}"), makes), (pool, makes)]);
                self.at(t.id).guards.push(absent(there));
                for way in few.into_iter().chain([changed]) {
                    self.net.add(way);
                }
            }
        }
    }

    /// Is {T} in the cost of this mana ability? (a basic land type's has no rule of its own)
    pub fn taps_for_mana(&self, t: &Transition) -> bool {
        self.activated_mana(t)
            .is_none_or(|(_, _, rule)| rule.get("costs").items().iter().any(|c| c.kind() == "tap"))
    }

    /// "Each spell costs {1} more for each other spell that player has cast this turn": a cost reads one place, so the copies
    /// in play times the spells cast is kept in one (`net.per_cast`) by each move that changes either.
    fn taxes_per_spell(&mut self) {
        let sum = |arcs: &[(Sym, Expr)], held: &dyn Fn(Sym) -> bool| {
            arcs.iter()
                .filter(|(p, _)| held(*p))
                .fold(0.0, |sum, (_, w)| sum + w.constant().unwrap_or(0.0))
        };
        for (product, (count, there)) in self.net.per_cast.clone() {
            let inside = |p: Sym| there.contains(&p);
            for t in self.net.transitions.all() {
                let goes: Vec<Expr> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| inside(*p))
                    .map(|(_, w)| *w)
                    .collect();
                // the turn is over, or all of them leave
                if t.resets.iter().any(|p| *p == count || inside(*p))
                    || goes.iter().any(|w| w.constant().is_none())
                    || t.transfers.iter().any(|(a, b)| inside(*a) && !inside(*b))
                {
                    self.at(t.id).resets.push(product);
                    continue;
                }
                let cast = sum(&t.outputs, &|p| p == count);
                let comes = sum(&t.outputs, &inside)
                    + t.transfers
                        .iter()
                        .filter(|(a, b)| inside(*b) && !inside(*a))
                        .count() as f64;
                let change = comes - sum(&t.inputs, &inside);
                if cast != 0.0 || change > 0.0 {
                    let terms = there
                        .iter()
                        .filter(|_| cast != 0.0)
                        .map(|p| (cast, *p, false))
                        .chain((change > 0.0).then_some((change, count, false)));
                    let grows = lin(cast * change, terms, 0.0);
                    self.at(t.id).outputs.push((product, grows));
                }
                if change < 0.0 {
                    self.at(t.id).inputs.push((
                        product,
                        least(lin(0.0, [(-change, count, false)], 0.0), tok(product)),
                    ));
                }
            }
        }
    }

    /// Replace `inPlay:side:card` and `ready:side:card` by the places its copies on the battlefield are in.
    pub fn sources_in_play(&mut self) {
        let mut sources = Sources::default();
        let mut taxed: Vec<_> = self
            .taxed_per_cast
            .iter()
            .map(|(product, asked)| (*product, *asked))
            .collect();
        taxed.sort();
        for (product, (count, marker)) in taxed {
            let there = sources.places(&mut self.net, marker);
            self.net.per_cast.insert(product, (count, there));
        }
        self.taxes_per_spell();
        for id in self.net.transitions.ids() {
            let mut t = (*self.net.transitions.need(id)).clone();
            for (_, w) in t.inputs.iter_mut().chain(&mut t.outputs) {
                *w = sources.read(&mut self.net, *w);
            }
            if let Some((_, w)) = &mut t.generic {
                *w = sources.read(&mut self.net, *w);
            }
            let mut more: Vec<Guard> = vec![];
            for guard in &mut t.guards {
                let rhs = sources.read(&mut self.net, guard.rhs);
                if !asks_a_source(guard.place) {
                    guard.rhs = rhs;
                    continue;
                }
                let places = sources.places(&mut self.net, guard.place);
                let sum = rhs.as_lin().expect("a prohibition's guard reads a sum");
                if places.len() > 1
                    && guard.op == Op::Le
                    && !sum.terms.is_empty()
                    && sum.floor >= 0.0
                {
                    // "none, or else": asked of each place, for the amount never goes under its floor
                    let each = |p: &Sym| guard.renamed(*p, rhs);
                    more.extend(places[1..].iter().map(each));
                    *guard = guard.renamed(places[0], rhs);
                    continue;
                }
                let rest = places[1..].iter().map(|p| Term {
                    coef: -1.0,
                    place: *p,
                    harmful: false,
                });
                *guard = guard.renamed(
                    places[0],
                    lin(
                        sum.constant,
                        sum.terms.iter().copied().chain(rest),
                        -BIG_GUARD,
                    ),
                );
            }
            t.guards.extend(more);
            *self.at(id) = t;
        }
    }
}

/// Is a place the marker of a static's source?
fn asks_a_source(place: Sym) -> bool {
    matches!(parts(place).0, IN_PLAY | READY) && place.contains(':')
}

/// The places each marker stands for.
#[derive(Default)]
struct Sources(Map<Sym, Vec<Sym>>);

impl Sources {
    fn places(&mut self, net: &mut PetriNet, marker: Sym) -> Vec<Sym> {
        if let Some(found) = self.0.get(&marker) {
            return found.clone();
        }
        let (word, side, name) = parts(marker);
        let (side, name) = (Sym::from(side), Sym::from(name));
        let mut kinds: Vec<Sym> = net
            .kinds
            .iter()
            .filter(|((q, kind), info)| *q == side && !info.blank && card_of(info, *kind) == name)
            .map(|((_, kind), _)| *kind)
            .collect();
        if kinds.is_empty() {
            kinds.push(name);
        }
        let mut zones: Set<Sym> = kinds
            .iter()
            .flat_map(|kind| in_play_places(net, side, *kind))
            .collect();
        zones.extend(
            [sym!("tapped:{side}:{name}"), sym!("new:{side}:{name}")]
                .into_iter()
                .filter(|p| net.has(*p)),
        );
        zones.retain(|p| word == IN_PLAY || matches!(parts(*p).0, "bf" | "new" | "blocking"));
        let found: Vec<Sym> = zones
            .into_iter()
            .map(|p| net.place(p, "card", Some(side)))
            .collect();
        self.0.insert(marker, found.clone());
        found
    }
    fn read(&mut self, net: &mut PetriNet, weight: Expr) -> Expr {
        match weight.node() {
            Node::Lin(sum) => {
                if !sum.terms.iter().any(|t| asks_a_source(t.place)) {
                    return weight;
                }
                let mut terms: Vec<Term> = Vec::new();
                for t in &sum.terms {
                    if asks_a_source(t.place) {
                        terms.extend(
                            self.places(net, t.place)
                                .into_iter()
                                .map(|place| Term { place, ..*t }),
                        );
                    } else {
                        terms.push(*t);
                    }
                }
                lin(sum.constant, terms, sum.floor)
            }
            Node::Least(a, b) => least(self.read(net, *a), self.read(net, *b)),
            Node::Unless(place, inner) => unless(*place, self.read(net, *inner)),
        }
    }
}

/// A spell filter without its comparison with the caster's lands (asked as the spell is cast), and whether it had one.
pub fn board_test(where_: &Ir) -> (Ir, bool) {
    let parts = if where_.kind() == "and" {
        where_.get("operands").items()
    } else {
        std::slice::from_ref(where_)
    };
    let land = ir!({"kind": "cardTypeContains", "value": "Land"});
    let live: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let right = p.get("right");
            p.kind() == "compare"
                && p.get("operator").text() == ">"
                && p.get("left").kind() == "manaValueOf"
                && right.kind() == "countPermanents"
                && *right.get("where") == land
        })
        .map(|(at, _)| at)
        .collect();
    let [live] = live[..] else {
        return (where_.clone(), false);
    };
    let rest = Ir::list(
        parts
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != live)
            .map(|(_, p)| p.clone()),
    );
    (ir!({"kind": "and", "operands": rest}), true)
}
