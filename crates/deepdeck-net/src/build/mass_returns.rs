//! "Each player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all
//! cards they exiled this way onto the battlefield" (CR 608.2c, 101.4): the cards of every graveyard are set aside, the
//! creatures leave, the cards set aside come back.

use super::combat_moves::{dies, to_graveyard};
use super::core::Builder;
use super::flags::counted_entry;
use super::tools::{one, some_in, tag, terms_of, tok};
use crate::cards::readers::is_type;
use crate::kinds::UNKNOWN_KINDS;
use crate::zones::IN_PLAY_ZONES;
use crate::{Expr, Ir, Sym, Transition, ir, least, lin, sym};

/// These moves come before all that happens by itself: the ability is still resolving (CR 608.2, 704.4).
const RESOLVING: i32 = 9;

/// A whole ability that exiles cards of every graveyard and puts them onto the battlefield.
#[derive(Clone, Debug)]
pub struct MassReturn {
    /// What names the cards exiled.
    pub binding: Sym,
    /// The cards exiled.
    pub where_: Ir,
    /// Whether every player sacrifices their creatures in between.
    pub sacrifices: bool,
    pub tapped: bool,
}

/// The one effect of a loop over every player.
fn each_player(effect: &Ir) -> Option<&Ir> {
    let [done] = effect.get("effects").items() else {
        return None;
    };
    let performer = done.get("performer");
    (effect.kind() == "forEachPlayer"
        && effect.get("players").kind() == "eachPlayer"
        && performer.kind() == "boundValue"
        && performer.get("id") == effect.get("bind"))
    .then_some(done)
}

/// The effects of an ability, when they are such a return and nothing else.
pub fn mass_return(effects: &Ir) -> Option<MassReturn> {
    let (first, between, last) = match effects.items() {
        [first, last] => (first, None, last),
        [first, between, last] => (first, Some(between), last),
        _ => return None,
    };
    let binding = first.get("collect").get("bind").sym()?;
    let exiled = each_player(first)?;
    let (cards, back) = (exiled.get("cards"), last.get("cards"));
    let all = exiled.kind() == "moveCards"
        && exiled.get("to").kind() == "exile"
        && cards.kind() == "cardsInZone"
        && cards.get("zone").kind() == "graveyard"
        && last.kind() == "moveCards"
        && last.get("to").kind() == "battlefield"
        && last.get("to").get("player").kind() == "ownerOf"
        && back.kind() == "boundObjects"
        && back.get("binding").sym() == Some(binding);
    let creatures = |effect: &Ir| {
        let objects = effect.get("objects");
        let whose = objects.get("player").or(objects.get("controller")).kind();
        effect.kind() == "sacrificePermanents"
            && objects.kind() == "eachPermanent"
            && *objects.get("where") == ir!({"kind": "cardTypeContains", "value": "Creature"})
            && !objects.get("excludeSource").truthy()
            && matches!(whose, "" | "controllerOf" | "boundValue")
    };
    if !all || between.is_some_and(|step| !each_player(step).is_some_and(creatures)) {
        return None;
    }
    Some(MassReturn {
        binding,
        where_: cards.get("where").clone(),
        sacrifices: between.is_some(),
        tapped: last.get("to").get("tapped").truthy(),
    })
}

impl Builder {
    /// Whether a card has such a return: its enter triggers are then put on the stack once every card is there (CR 603.3b),
    /// what they count included. Before any trigger is read.
    pub fn mass_returns_there(&mut self) {
        self.enters_wait = self.definitions.values().any(|cards| {
            cards.values().any(|d| {
                let rules = d.get("rules").items();
                rules
                    .iter()
                    .any(|r| mass_return(r.get("effects")).is_some())
            })
        });
    }

    /// What the ability asks as it resolves (`mass_returns`).
    pub fn mass_return_asked(&mut self, side: Sym, name: Sym, index: i64) -> (Sym, Expr) {
        (
            self.rule_place(sym!("massReq:{side}:{name}:{index}"), side),
            one(),
        )
    }

    /// The moves of each return asked for: one that sets the cards aside (`aside:side:card`, counted in exile), one per
    /// creature sacrificed, one per card that comes back. A permanent that sees creatures die sees those that die with it
    /// (`dying:`, CR 603.10a); one that sees permanents enter sees those that enter with it (CR 603.6a).
    pub fn mass_returns(&mut self) {
        if !self.enters_wait {
            return;
        }
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let request = sym!("massReq:{side}:{name}:{index}");
                    if let Some(all) =
                        mass_return(rule.get("effects")).filter(|_| self.net.has(request))
                    {
                        self.now_reading(side, name, index as i64);
                        self.mass_return_moves(request, side, name, &all);
                        self.reading = None;
                    }
                }
            }
        }
    }

    fn mass_return_moves(&mut self, request: Sym, side: Sym, name: Sym, all: &MassReturn) {
        let players = self.net.players.clone();
        let told = ir!({"card": name, "request": request});
        let step = |id: String, q: Sym, card: Option<Sym>, label: String, last: bool| Transition {
            urgent: true,
            // (a step ends once nothing is left to do in it)
            priority: RESOLVING - i32::from(last),
            provenance: told.clone(),
            ..Transition::new(Sym::from(id), "trigger", Some(q), card, Sym::from(label))
        };
        let mut returned: Vec<(Sym, Sym)> = vec![];
        for q in &players {
            for card in self.whole_cards(*q) {
                let definition = self.card_def(*q, card);
                if !self.net.has(sym!("gy:{q}:{card}")) || !self.matches(&definition, &all.where_) {
                    continue;
                }
                if is_type(&definition, "Aura".into()) {
                    self.said("massReturn:aura"); // its controller chooses what it enchants (CR 303.4f)
                }
                if !counted_entry(&definition).is_empty() {
                    self.said("massReturn:countedEntry"); // it counts what was there before the others entered
                }
                self.rule_place(sym!("aside:{q}:{card}"), *q);
                returned.push((*q, card));
            }
        }
        if self
            .arrivals
            .iter()
            .any(|arrival| arrival.get("once").truthy())
        {
            self.said("massReturn:oneOrMore"); // here, each creature sacrificed is an event of its own
        }
        let returning = self.rule_place(sym!("massBack:{request}"), side);
        let leaving = all
            .sacrifices
            .then(|| self.rule_place(sym!("massGone:{request}"), side));

        let mut away = step(
            format!("{request}:exile"),
            side,
            Some(name),
            format!("{name}: the cards of the graveyards are exiled"),
            false,
        );
        away.inputs.push((request, one()));
        away.outputs.push((leaving.unwrap_or(returning), one()));
        for q in &players {
            let from: Vec<(Sym, Sym)> = returned
                .iter()
                .filter(|(owner, _)| owner == q)
                .map(|(q, card)| (sym!("gy:{q}:{card}"), sym!("aside:{q}:{card}")))
                .collect();
            if from.is_empty() {
                continue;
            }
            let gone = lin(0.0, from.iter().map(|(p, _)| (1.0, *p, false)), 0.0);
            let yard = sym!("gy:{q}");
            away.inputs.push((yard, least(gone, tok(yard))));
            away.outputs.push((sym!("exile:{q}"), gone));
            away.transfers.extend(from);
        }
        self.net.add(away);

        if let Some(leaving) = leaving {
            let mut over = step(
                format!("{request}:sacrificed"),
                side,
                Some(name),
                format!("{name}: every creature was sacrificed"),
                true,
            );
            over.inputs.push((leaving, one()));
            over.outputs.push((returning, one()));
            for ((q, kind), info) in self.sorted_kinds() {
                if UNKNOWN_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let dying = self.net.place_as(
                    sym!("dying:{q}:{kind}"),
                    "counter",
                    Some(q),
                    &format!("{kind} dying in this check"),
                    true,
                );
                over.inputs.push((dying, tok(dying)));
                let info = if kind.starts_with("token:") {
                    crate::Kind {
                        token: true,
                        ..info
                    }
                } else {
                    info
                };
                for zone in IN_PLAY_ZONES {
                    let here = sym!("{zone}:{q}:{kind}");
                    if !self.net.has(here) {
                        continue;
                    }
                    let mut t = step(
                        format!("{request}:sacrifice:{q}:{kind}{}", tag(zone)),
                        q,
                        info.card,
                        format!("{kind} is sacrificed"),
                        false,
                    );
                    t.guards.push(some_in(leaving));
                    t.inputs.push((here, one()));
                    t.inputs.extend(dies(q));
                    t.outputs = to_graveyard(q, kind, &info);
                    t.outputs.push((dying, one()));
                    self.net.add(t);
                }
            }
            self.net.add(over);
        }

        for (q, card) in returned {
            let (aside, exile) = (sym!("aside:{q}:{card}"), sym!("exile:{q}"));
            let mut t = step(
                format!("{request}:return:{q}:{card}"),
                q,
                Some(card),
                format!("{card} comes back"),
                false,
            );
            t.guards.push(some_in(returning));
            t.inputs = vec![(aside, one()), (exile, least(one(), tok(exile)))];
            let definition = self.card_def(q, card);
            t.outputs = self.enter_arcs(q, card, &definition, false);
            for (place, weight) in &mut t.outputs {
                *weight = self.seen_together(q, card, *place, *weight);
            }
            if all.tapped {
                let ready = [sym!("new:{q}:{card}"), sym!("bf:{q}:{card}")];
                t.outputs
                    .iter_mut()
                    .filter(|(p, _)| ready.contains(p))
                    .for_each(|arc| arc.0 = sym!("tapped:{q}:{card}"));
            }
            t.tell("picks", card);
            let id = t.id;
            self.net.add(t);
            self.picked_enter(id);
        }
        let mut over = step(
            format!("{request}:returned"),
            side,
            Some(name),
            format!("{name}: every card came back"),
            true,
        );
        over.inputs.push((returning, one()));
        self.net.add(over);
    }

    /// What a permanent entering feeds a trigger that watches it: the copies of the watcher still set aside count too, but
    /// for the one entering (CR 603.6a).
    fn seen_together(&self, side: Sym, entering: Sym, place: Sym, weight: Expr) -> Expr {
        let watcher = self
            .enter_listeners
            .get(&side)
            .into_iter()
            .flatten()
            .find(|(there, ..)| *there == place || place.starts_with(&format!("{there}@")));
        let Some((there, owner, card, _)) = watcher else {
            return weight;
        };
        let aside = sym!("aside:{owner}:{card}");
        let (Some(sum), true) = (weight.as_lin(), self.net.has(aside)) else {
            return weight;
        };
        if self.from_graveyard.contains(there) {
            return weight;
        }
        let itself = f64::from(u8::from((*owner, *card) == (side, entering)));
        let terms: Vec<_> = terms_of(weight).chain([(1.0, aside, false)]).collect();
        lin(sum.constant - itself, terms, 0.0)
    }
}
