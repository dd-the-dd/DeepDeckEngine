//! Port of `petri_build_lines.py` (173 live lines).
//!
//! What a line of play across several cards needs the net to say: a library searched this turn, a dig that goes on until a
//! card stops it, mana that is not lost, the different land names a player controls, and what targets a permanent that has a
//! trigger on it.

use super::core::Builder;
use super::tools::{none_in, one, part, parts, rest_after, some_in, terms_of, text_of, tok, who};
use crate::cards::graph::other;
use crate::cards::readers::is_type;
use crate::net::BIG_GUARD;
use crate::zones::{COLORS, IN_PLAY_ZONES};
use crate::{Arcs, Expr, Guard, Ir, Sym, Transition, least, lin, sym, unless};
use std::collections::HashSet;

/// The card, its controller, what is done with it and which ability: what one ability or spell is in every state of its source.
type Aimed = (Option<Sym>, Option<Sym>, Sym, Ir);
fn ability_of(t: &Transition) -> Aimed {
    (t.card, t.side, t.kind, t.told("ability").clone())
}

impl Builder {
    /// "Whenever this creature becomes the target of a spell or ability" (`becameTarget`): every move aimed at a kind of its
    /// card makes it trigger. A move whose only effect on its target is one the net does not read (a prevention) has a
    /// variant aimed there. "For the first time each turn": the first of them only.
    pub fn targeted_signals(&mut self) {
        for (place, side, name, item) in self.targeted.clone() {
            let mut kinds: Vec<Sym> = self
                .net
                .kinds
                .iter()
                .filter(|((q, kind), info)| *q == side && info.card.unwrap_or(*kind) == name)
                .map(|((_, kind), _)| *kind)
                .collect();
            kinds.sort_unstable();
            let by = item.get("targetingStackObject");
            let players = match by.get("controller").kind() {
                "controllerOf" | "you" => vec![side],
                "opponentsOf" => vec![other(side)],
                _ => vec![side, other(side)],
            };
            let written = by.get("where").repr();
            let asked: Vec<&str> = ["isSpell", "isActivatedAbility", "isTriggeredAbility"]
                .into_iter()
                .filter(|n| written.contains(&format!("'{n}'")))
                .collect();
            let first = item.get("turnOrdinal").truthy();
            for t in self.net.transitions.all() {
                if t.is("attach")
                    && targeting(&t) == "activated"
                    && t.told("attach").text() == "stays"
                    && t.of(&side)
                    && players.contains(&side)
                    && (asked.is_empty() || asked.contains(&"isActivatedAbility"))
                {
                    for kind in &kinds {
                        let carried = sym!("carry:{side}:{}:{kind}", who(t.card));
                        if self.net.has(carried) {
                            let mut v = Transition {
                                id: sym!("{}>{kind}", t.id),
                                ..(*t).clone()
                            };
                            v.reads.push((carried, one()));
                            v.tell("attach", *kind);
                            self.net.add(v);
                        }
                    }
                }
            }
            // the abilities and spells the net already aims at one of these kinds: what is added below is all `:targeted`
            let aimed_there: HashSet<Aimed> = self
                .net
                .transitions
                .values()
                .filter(|o| {
                    o.told("target").sym().is_some_and(|k| kinds.contains(&k))
                        && !o.id.contains(":targeted")
                })
                .map(|o| ability_of(o))
                .collect();
            for id in self.net.transitions.ids() {
                let t = self.net.transitions.need(id);
                if !t.side.is_some_and(|q| players.contains(&q))
                    || !matches!(t.kind.as_str(), "cast" | "activate" | "trigger" | "attach")
                {
                    continue;
                }
                let mut as_a = if targeting(&t) == "triggered" {
                    "isTriggeredAbility"
                } else if t.is("activate") || t.is("attach") {
                    "isActivatedAbility"
                } else {
                    "isSpell"
                };
                if t.is("cast") {
                    let definition = self.card_of_move(&t);
                    if !["Instant", "Sorcery", "Aura"]
                        .iter()
                        .any(|a| is_type(&definition, (*a).into()))
                    {
                        as_a = "isTriggeredAbility"; // the target of its enter trigger
                    }
                }
                if !asked.is_empty() && !asked.contains(&as_a) {
                    continue;
                }
                let aimed: Vec<Sym> = if t.told("targets").truthy() {
                    t.told("targets").items().iter().map(text_of).collect()
                } else {
                    vec![text_of(t.told("target").or(t.told("attach")))]
                };
                if let Some(hit) = kinds.iter().find(|k| aimed.contains(k)) {
                    if self.aims_at_kind(&t, side, *hit) {
                        let made = self.target_triggers(place, first);
                        self.at(id).outputs.extend(made);
                    }
                } else if (t.is("activate") || t.is("cast"))
                    && !t.provenance.has("target")
                    && !aimed_there.contains(&ability_of(&t))
                {
                    for kind in self.unread_aims(&t, side, &kinds) {
                        let there: Vec<(f64, Sym, bool)> = IN_PLAY_ZONES[1..]
                            .iter()
                            .map(|zone| sym!("{zone}:{side}:{kind}"))
                            .filter(|p| self.net.has(*p))
                            .map(|p| (-1.0, p, false))
                            .collect();
                        // (the move as it is now: an earlier variant may have given it a place to forget)
                        let mut v = (*self.net.transitions.need(id)).clone();
                        v.id = sym!(
                            "{id}@{kind}:targeted{}",
                            if t.of(&side) { ":mine" } else { "" }
                        );
                        v.label = sym!("{} -> {kind}", t.label);
                        v.tell("target", kind);
                        v.tell("targetSide", side);
                        v.guards.push(Guard::ge(
                            sym!("bf:{side}:{kind}"),
                            lin(1.0, there, -BIG_GUARD),
                        ));
                        v.outputs.extend(self.target_triggers(place, first));
                        self.net.add(v);
                    }
                }
            }
        }
    }

    /// What a move that targets adds (Python's `_targeted_by`): the trigger of `place` goes on the stack, only the first time
    /// each turn with `first` (forgotten at cleanup; a position read in the middle of a turn does not say it was targeted
    /// before).
    pub fn target_triggers(&mut self, place: Sym, first: bool) -> Arcs {
        if !first {
            return vec![(place, one())];
        }
        let once = self.net.place_as(
            sym!("targetedOnce:{}", rest_after(place)),
            "rule",
            Some(part(place, 1)),
            "",
            false,
        );
        for end in self.net.transitions.all() {
            if !end.resets.contains(&once) && end.resets.iter().any(|p| p.starts_with("storm:")) {
                self.at(end.id).resets.push(once);
            }
        }
        vec![(place, unless(once, one())), (once, unless(once, one()))]
    }

    /// The kind a move targets is `side`'s: each player may have one of the same name.
    pub fn aims_at_kind(&self, t: &Transition, side: Sym, kind: Sym) -> bool {
        if let Ir::Tuple(_) = t.told("targetKind") {
            return text_of(&t.told("targetKind").items()[0]) == side;
        }
        let places = t
            .inputs
            .iter()
            .chain(&t.reads)
            .chain(&t.outputs)
            .map(|(p, _)| *p)
            .chain(t.guards.iter().map(|g| g.place));
        let touched: Vec<&str> = places
            .filter(|p| p.matches(':').count() >= 2 && kind == *parts(*p).2)
            .map(|p| parts(p).1)
            .collect();
        if touched.is_empty() {
            t.of(&side)
        } else {
            touched.contains(&side.as_str())
        }
    }

    /// The kinds the ability or the spell `t` may target though the net reads nothing it does to them. Not asked for one the
    /// net already aims at such a kind.
    pub fn unread_aims(&self, t: &Transition, side: Sym, kinds: &[Sym]) -> Vec<Sym> {
        let definition = self.card_of_move(t);
        let rules = definition.get("rules").items();
        let index = t.told("ability");
        let numbered = match index {
            Ir::Int(n) => rules.get(*n as usize),
            _ => None,
        };
        let mine: Vec<&Ir> = if let Some(rule) = numbered {
            vec![rule]
        } else if t.is("cast") && t.id.contains(who(t.card).as_str()) {
            rules
                .iter()
                .filter(|r| r.kind() == "spellAbility")
                .collect()
        } else {
            vec![]
        };
        if mine.is_empty() {
            return vec![];
        }
        let mut found: Vec<Sym> = Vec::new();
        for decision in mine
            .iter()
            .flat_map(|rule| rule.get("declaration").get("decisions").items())
        {
            let candidates = decision.get("candidates");
            let whose = candidates.get("controller").kind();
            if decision.kind() != "chooseTargets"
                || candidates.kind() != "permanents"
                || (matches!(whose, "controllerOf" | "you") && !t.of(&side))
                || (whose == "opponentsOf" && t.of(&side))
            {
                continue;
            }
            for k in kinds {
                let info = &self.net.kinds[&(side, *k)];
                if !found.contains(k)
                    && self.kind_accepts(
                        Some(&self.definition_of(side, *k, info)),
                        info,
                        candidates.get("where"),
                    )
                {
                    found.push(*k);
                }
            }
        }
        found
    }

    /// A library searched "this turn": forgotten with the spells cast this turn.
    pub fn searches_forgotten(&mut self) {
        let places: Vec<Sym> = self
            .net
            .players
            .iter()
            .map(|q| sym!("searched:{q}"))
            .filter(|p| self.net.has(*p))
            .collect();
        for t in if places.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            if t.resets.iter().any(|p| p.starts_with("storm:")) {
                self.at(t.id)
                    .resets
                    .extend(places.iter().filter(|p| !t.resets.contains(p)));
            }
        }
    }

    /// "Reveal cards from the top of your library until you reveal a nonland card, then put all cards revealed this way into
    /// your hand" (`hunts`): one card taken as a draw is, by chance or known on top, and another one for as long as the card
    /// taken does not stop the dig. Those cards are not drawn (CR 121.6): no "whenever you draw" trigger, and an empty
    /// library ends the dig without a loss.
    pub fn hunts_go_on(&mut self) {
        for q in self.net.players.clone() {
            let places: Vec<(Sym, Ir)> = self
                .hunts
                .iter()
                .filter(|(_, (side, _))| *side == q)
                .map(|(p, (_, stop))| (*p, stop.clone()))
                .collect();
            if places.is_empty() {
                continue;
            }
            let (request, lost) = (sym!("drawReq:{q}"), sym!("lose:{q}:library"));
            for t in self.net.transitions.all() {
                if t.id == lost {
                    for (hunt, _) in &places {
                        self.net.add(Transition {
                            urgent: true,
                            inputs: vec![(request, one())],
                            guards: vec![t.guards[0], some_in(*hunt)],
                            resets: vec![*hunt],
                            ..Transition::new(
                                sym!("{hunt}:empty"),
                                "clear",
                                Some(q),
                                None,
                                "the dig ends with the library",
                            )
                        });
                        self.at(t.id).guards.push(none_in(*hunt));
                    }
                }
                if !t.is("draw")
                    || !t.of(&q)
                    || ["digs", "gives", "exiles", "again"]
                        .iter()
                        .any(|k| t.provenance.has(k))
                {
                    continue;
                }
                let definition = self.defined(q, who(t.card)).cloned();
                for (hunt, stop) in &places {
                    let stopped = definition.as_ref().is_none_or(|d| self.matches(d, stop));
                    let listed = self.at(t.id);
                    for (_, w) in listed
                        .outputs
                        .iter_mut()
                        .filter(|(p, _)| p.starts_with("trig:"))
                    {
                        *w = unless(*hunt, *w);
                    }
                    if stopped {
                        listed.resets.push(*hunt);
                    } else {
                        listed.outputs.push((request, least(one(), tok(*hunt))));
                    }
                }
            }
        }
    }

    /// Mana is lost as each step ends (CR 500.4), unless a permanent says it is not (Omnath, Locus of Mana; Upwelling): the
    /// passes then take the mana no `keep:side:symbol` holds, instead of all of it.
    pub fn mana_kept(&mut self) {
        for q in self.net.players.clone() {
            let (keeps, retains) = (sym!("keep:{q}:"), sym!("retained:{q}:"));
            let mine = format!("{q}:");
            let for_a_time = self.mana_keepers.keys().any(|key| key.starts_with(&mine));
            if !for_a_time
                && !self
                    .net
                    .places
                    .keys()
                    .any(|p| p.starts_with(keeps.as_str()) || p.starts_with(retains.as_str()))
            {
                continue;
            }
            let pool = sym!("mana:{q}");
            let colors: Vec<(char, Sym)> =
                COLORS.chars().map(|c| (c, sym!("{pool}:{c}"))).collect();
            for t in self.net.transitions.all() {
                if !t.is("pass") || !t.resets.contains(&pool) {
                    continue;
                }
                let last = t
                    .outputs
                    .iter()
                    .any(|(p, _)| p.starts_with("phase:") && p.ends_with(":untap")); // the turn ends
                let lost = |symbol: char, mut amount: Expr| {
                    let (keep, retained) =
                        (sym!("keep:{q}:{symbol}"), sym!("retained:{q}:{symbol}"));
                    if let (false, true, Some(sum)) =
                        (last, self.net.has(retained), amount.as_lin())
                    {
                        amount = lin(
                            sum.constant,
                            terms_of(amount).chain([(-1.0, retained, false)]),
                            0.0,
                        );
                    }
                    let mut left = amount;
                    if self.net.has(keep) {
                        left = unless(keep, left);
                    }
                    // what an effect keeps "until end of turn" is over before the cleanup step ends (CR 514.2)
                    let kept = self.mana_keepers.get(&sym!("{q}:{symbol}"));
                    for place in kept.into_iter().flatten().filter(|_| !last) {
                        left = unless(*place, left);
                    }
                    left
                };
                let mut resets: Vec<Sym> = t
                    .resets
                    .iter()
                    .copied()
                    .filter(|p| *p != pool && !colors.iter().any(|(_, c)| c == p))
                    .collect();
                let mut inputs = t.inputs.clone();
                // what has no colour first: it is read from the whole pool
                let bare = lin(
                    0.0,
                    [(1.0, pool, false)]
                        .into_iter()
                        .chain(colors.iter().map(|(_, p)| (-1.0, *p, false))),
                    0.0,
                );
                inputs.push((pool, lost('C', bare)));
                for (color, place) in &colors {
                    inputs.extend([
                        (*place, lost(*color, tok(*place))),
                        (pool, lost(*color, tok(*place))),
                    ]);
                    let retained = sym!("retained:{q}:{color}");
                    if self.net.has(retained) {
                        // kept until end of turn: what was spent of it is no longer there to keep
                        if last {
                            resets.push(retained);
                        } else {
                            inputs.push((
                                retained,
                                lin(0.0, [(1.0, retained, false), (-1.0, *place, false)], 0.0),
                            ));
                        }
                    }
                }
                let listed = self.at(t.id);
                listed.resets = resets;
                listed.inputs = inputs;
            }
        }
    }

    /// How many lands with different names a player controls, kept as lands come and go.
    pub fn land_names(&mut self) {
        for q in self.net.players.clone() {
            let count = sym!("landNames:{q}");
            if !self.net.has(count) {
                continue;
            }
            for (name, definition) in self.cards_of(q) {
                if !is_type(&definition, "Land".into()) {
                    continue;
                }
                let (ready, tapped) = (sym!("bf:{q}:{name}"), sym!("tapped:{q}:{name}"));
                for t in self.net.transitions.all() {
                    let taken = t.inputs.iter().any(|(p, _)| *p == ready || *p == tapped);
                    let given = t.outputs.iter().find(|(p, _)| *p == ready || *p == tapped);
                    if let (Some((_, given)), false) = (given, taken) {
                        let new = if given.constant().is_some() {
                            one()
                        } else {
                            least(one(), *given)
                        };
                        self.at(t.id)
                            .outputs
                            .push((count, unless(ready, unless(tapped, new))));
                    } else if taken && given.is_none() {
                        let last = lin(2.0, [(-1.0, ready, false), (-1.0, tapped, false)], 0.0);
                        self.at(t.id).inputs.push((count, least(one(), last)));
                    }
                }
            }
        }
    }
}

/// How a move targets: a "triggered" ability (an Equipment's own trigger included), or an "activated" one.
pub fn targeting(t: &Transition) -> &'static str {
    if t.is("trigger")
        || (t.is("attach")
            && t.inputs
                .iter()
                .any(|(p, _)| p.starts_with("equipReq:") && p.contains('>')))
    {
        "triggered"
    } else {
        "activated"
    }
}
