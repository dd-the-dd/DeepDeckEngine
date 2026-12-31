//! Port of `petri_build_graveyard_casts.py`: casts from the graveyard whose means come from elsewhere.
//!
//! Owns the flashback an effect gives until end of turn (one card chosen, or every card of the graveyard), and the
//! permanents offered one by one for a graveyard cast that sacrifices several.

use crate::build::combat_moves::{dies, one, to_graveyard, tok};
use crate::build::core::{Builder, card_of};
use crate::build::tools::{some_in, tag, waits_for, who};
use crate::cards::cast_profile::cast_profile;
use crate::cards::readers::{flashback_grants, is_type, own_graveyard_casts};
use crate::expr::{Node, Term};
use crate::kinds::{UNKNOWN_KINDS, owner_of};
use crate::net::Family;
use crate::zones::{IDLE_ZONES, PRIORITY_MOVES, instant_window, sorcery_window};
use crate::{
    Arcs, Expr, Guard, Ir, Kind, Map, Set, Sym, Transition, constant, ir, least, lin, sym,
};

impl Builder {
    /// The casts of the cards an effect lets be cast from the graveyard. Those it may give flashback to ("target instant or
    /// sorcery card in your graveyard gains flashback until end of turn. The flashback cost is equal to its mana cost"): from
    /// the graveyard, at the mana cost and the timing of the card, once per card marked (`flash:side:card`), exiled after (CR
    /// 702.34a). Those it only permits to cast ("you may cast that card this turn"): the same, `mayCast:side:card`, and they
    /// go where they would.
    pub fn granted_flashbacks(&mut self) {
        for side in self.net.players.clone() {
            let given: Vec<(Ir, Sym)> = self.definitions[&side]
                .values()
                .flat_map(|d| {
                    (0..d.get("rules").items().len())
                        .flat_map(move |i| flashback_grants(d, i as i64))
                })
                .map(|(_, where_, _, mark)| (where_, mark))
                .collect();
            for (way, suffix, after) in [
                ("flash", "@flashback:granted", "exile"),
                ("mayCast", "@permitted", "graveyard"),
            ] {
                let wheres: Vec<&Ir> = given
                    .iter()
                    .filter(|(_, mark)| *mark == way)
                    .map(|(where_, _)| where_)
                    .collect();
                if wheres.is_empty() {
                    continue;
                }
                for (card, definition) in self.sorted_definitions(side) {
                    let elsewhere = self.is_piece(side, card)
                        || self
                            .faces
                            .get(&side)
                            .is_some_and(|held| held.contains_key(&card))
                        || self
                            .borrowed
                            .get(&side)
                            .is_some_and(|held| held.contains(&card));
                    if elsewhere
                        || !definition.get("manaCost").truthy()
                        || is_type(&definition, "Land".into())
                        || way == "flash"
                            && !(is_type(&definition, "Instant".into())
                                || is_type(&definition, "Sorcery".into()))
                        || !wheres
                            .iter()
                            .any(|w| !w.truthy() || self.card_matches(&definition, w))
                    {
                        continue;
                    }
                    let mark = self
                        .net
                        .place(sym!("{way}:{side}:{card}"), "rule", Some(side));
                    let instant = cast_profile(&definition).get("timing").text() == "instant";
                    let window = if instant {
                        instant_window(&side)
                    } else {
                        sorcery_window(&side)
                    };
                    self.cast(
                        side,
                        card,
                        &definition,
                        suffix.into(),
                        &[(window, one())],
                        &[(mark, one())],
                        definition.get("manaCost"),
                        "gy".into(),
                        after.into(),
                        None,
                        &[],
                        None,
                    );
                }
            }
        }
    }

    /// "You may cast this card from your graveyard as long as you control a Zombie": the casts from there wait for the
    /// condition. One the net does not read is said, and gives no such cast. Run once every kind is registered.
    pub fn own_graveyard_gates(&mut self) {
        for t in self.net.transitions.all() {
            let Some(side) = t.side.filter(|_| {
                t.is("cast")
                    && t.id.contains("@fromGraveyard")
                    && !t.id.contains("@fromGraveyard@turn")
            }) else {
                continue;
            };
            let name = who(t.card);
            let definition = self.card_def(side, name);
            let mut ways: Vec<Vec<Guard>> = vec![];
            for (index, rule) in own_graveyard_casts(&definition) {
                let condition = rule.get("condition");
                if !condition.truthy() {
                    ways.push(vec![]);
                } else if let Some((holds, _)) =
                    self.condition_read(condition, side, name, index as i64)
                {
                    ways.push(holds);
                } else {
                    self.said(sym!("castFromGraveyard:{}", condition.kind()));
                }
            }
            match ways.first() {
                Some(holds) => self.at(t.id).guards.extend(holds),
                None => {
                    self.net.transitions.remove(t.id);
                }
            }
        }
    }

    /// While the cards that would go to a graveyard are exiled, those that were there as the effect came stay: `stays:side:card`
    /// counts them for an effect of the turn (`graveyard_replaced`), `keeps:side:card` for that of a permanent
    /// (`exile_instead`), one fewer for each that leaves. One more in the graveyard than that goes on to exile. Run once every
    /// move is built.
    pub fn graveyard_stays(&mut self) {
        self.graveyard_kept("gyExileEot", "stays", true);
        self.graveyard_kept("gyExile", "keeps", false);
    }

    /// The cards kept (`count`) while `mark` holds a token; `moves` adds the moves to exile, when no pass has.
    fn graveyard_kept(&mut self, mark: &str, count: &str, moves: bool) {
        for q in self.net.players.clone() {
            let mark = sym!("{mark}:{q}");
            if !self.net.has(mark) {
                continue;
            }
            let cards: Vec<(Sym, Sym, Sym)> = self
                .sorted_definitions(q)
                .into_iter()
                .map(|(c, _)| (c, sym!("gy:{q}:{c}"), sym!("{count}:{q}:{c}")))
                .filter(|(_, there, stays)| self.net.has(*there) && self.net.has(*stays))
                .collect();
            let staying: Map<Sym, Sym> = cards.iter().map(|(_, y, s)| (*y, *s)).collect();
            for t in self.net.transitions.all() {
                if t.id.starts_with("exileInstead:") {
                    continue; // (the card that goes on to exile is no kept one)
                }
                let begins = t.outputs.iter().any(|(p, _)| *p == mark);
                let mut taken: Arcs = vec![];
                for (place, weight) in &t.inputs {
                    if let Some(stays) = staying.get(place) {
                        taken.push((*stays, least(*weight, tok(*stays))));
                    }
                }
                let mut emptied: Vec<Sym> = t
                    .resets
                    .iter()
                    .chain(t.transfers.iter().map(|(from, _)| from))
                    .filter_map(|p| staying.get(p).copied())
                    .collect();
                let mut kept: Arcs = vec![];
                if begins {
                    // every card there now stays, but one the move itself takes
                    for (_, there, stays) in &cards {
                        if emptied.contains(stays) {
                            continue; // (the move empties that graveyard too)
                        }
                        let gone: f64 = t
                            .inputs
                            .iter()
                            .filter(|(p, _)| p == there)
                            .filter_map(|(_, w)| w.constant())
                            .sum();
                        kept.push((*stays, lin(-gone, [(1.0, *there, false)], 0.0)));
                        emptied.push(*stays);
                    }
                    taken.clear();
                }
                if taken.is_empty() && kept.is_empty() && emptied.is_empty() {
                    continue;
                }
                let listed = self.at(t.id);
                listed.inputs.extend(taken);
                listed.outputs.extend(kept);
                listed.resets.extend(emptied);
            }
            for (card, there, stays) in cards.into_iter().filter(|_| moves) {
                self.net.add(Transition {
                    inputs: vec![(there, one()), (sym!("gy:{q}"), one())],
                    guards: vec![
                        some_in(mark),
                        Guard::ge(there, lin(1.0, [(1.0, stays, false)], 0.0)),
                    ],
                    outputs: vec![(sym!("exile:{q}"), one())],
                    urgent: true,
                    provenance: ir!({"card": card, "path": "replaceGraveyardDestination"}),
                    ..Transition::new(
                        sym!("exileInstead:{q}:{card}@turn"),
                        "replacement",
                        Some(q),
                        Some(card),
                        sym!("{card} is exiled instead"),
                    )
                });
            }
        }
    }

    /// Which card gains flashback, or may be cast (`flashReq:`): one variant of the move per card of the graveyard it may
    /// name, and one with none there (but an ability a player activates: it must have its target, CR 602.2b). All of them:
    /// each card there as the effect resolves. Run once every move is built.
    pub fn flashback_targets(&mut self) {
        let mut requests: Vec<_> = self
            .flash_requests
            .iter()
            .map(|(r, asked)| (*r, asked.clone()))
            .collect();
        requests.sort_by_key(|(request, _)| *request);
        for (request, (side, where_, each, mark)) in requests {
            let cards: Vec<Sym> = self
                .sorted_definitions(side)
                .into_iter()
                .filter(|(c, d)| {
                    self.net.has(sym!("{mark}:{side}:{c}"))
                        && (!where_.truthy() || self.card_matches(d, &where_))
                })
                .map(|(c, _)| c)
                .collect();
            let gains = if mark == "flash" {
                "gains flashback"
            } else {
                "may be cast"
            };
            for t in self.net.transitions.all() {
                let Some(asked) = t
                    .outputs
                    .iter()
                    .find(|(p, _)| *p == request)
                    .map(|(_, w)| *w)
                else {
                    continue;
                };
                let mut kept: Arcs = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| *p != request)
                    .copied()
                    .collect();
                if each {
                    kept.extend(
                        cards
                            .iter()
                            .map(|c| (sym!("{mark}:{side}:{c}"), tok(sym!("gy:{side}:{c}")))),
                    );
                    self.at(t.id).outputs = kept;
                    continue;
                }
                self.net.transitions.remove(t.id);
                for c in &cards {
                    let mut named = Transition {
                        id: sym!("{}>{c}", t.id),
                        label: sym!("{}, {c} {gains}", t.label),
                        outputs: kept.clone(),
                        ..(*t).clone()
                    };
                    named.reads.push((sym!("gy:{side}:{c}"), one()));
                    named.outputs.push((sym!("{mark}:{side}:{c}"), asked));
                    named.tell("flashback", *c);
                    if !t.told("picks").truthy() {
                        named.tell("picks", *c);
                    }
                    self.net.add(named);
                }
                if t.is("activate") {
                    continue;
                }
                let mut none = Transition {
                    outputs: kept,
                    ..(*t).clone()
                };
                none.guards
                    .extend(cards.iter().map(|c| waits_for(sym!("gy:{side}:{c}"))));
                self.net.add(none);
            }
            self.net.drop_place(request);
        }
    }

    /// `sorted(self.offered.items())`.
    fn sorted_offers(&self) -> Vec<(Sym, (Sym, Sym, Ir, i64))> {
        let mut offers: Vec<_> = self
            .offered
            .iter()
            .map(|(offered, asked)| (*offered, asked.clone()))
            .collect();
        offers.sort_by(|a, b| a.0.cmp(&b.0));
        offers
    }

    /// The permanents given up one by one for a cast that sacrifices several (`offered:side:card`, `graveyard_cast`): a move
    /// per creature kind and zone, in one order of the kinds since they are given up together: a creature with a trigger goes
    /// last, so that it sees the others leave with it (CR 603.10a). Each remembers its card (`offers:owner:card`): the
    /// spell's targets were chosen before its costs were paid (CR 601.2c, 601.2h), so it takes none of the cards it
    /// sacrificed.
    pub fn offered_sacrifices(&mut self) {
        for (offered, (side, name, where_, count)) in self.sorted_offers() {
            let mut kinds: Vec<(Sym, Kind, bool)> = Vec::new();
            for ((q, kind), info) in self.sorted_kinds() {
                if q != side || UNKNOWN_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let found = self.definition_of(side, kind, &info);
                let definition = if found.truthy() { found } else { Ir::empty() };
                if self.kind_accepts(Some(&definition), &info, &where_) {
                    let watches = definition
                        .get("rules")
                        .items()
                        .iter()
                        .any(|r| r.kind() == "triggeredAbility");
                    kinds.push((kind, info, watches));
                }
            }
            kinds.sort_by_key(|(_, _, watches)| !watches);
            let mut before: Vec<Guard> = Vec::new();
            let mut there: Vec<(f64, Sym, bool)> = Vec::new(); // what may still be given up once this kind is
            for (kind, info, _) in kinds {
                let zones: Vec<(&str, Sym)> = IDLE_ZONES
                    .iter()
                    .map(|zone| (*zone, sym!("{zone}:{side}:{kind}")))
                    .filter(|(_, place)| self.net.has(*place))
                    .collect();
                there.extend(zones.iter().map(|(_, place)| (-1.0, *place, false)));
                let turn = self
                    .net
                    .place(sym!("offers:{side}:{name}:{kind}"), "rule", Some(side));
                for (zone, place) in zones {
                    let mut outputs = to_graveyard(side, kind, &info);
                    outputs.extend([(offered, one()), (turn, one())]);
                    let guards = [
                        Guard::le(offered, constant((count - 1) as f64)).family(Family::Order),
                        Guard::ge(offered, lin(count as f64, there.iter().copied(), 0.0)),
                    ];
                    self.net.add(Transition {
                        inputs: std::iter::once((place, one())).chain(dies(side)).collect(), outputs,
                        guards: guards.into_iter().chain(before.iter().copied()).collect(),
                        provenance: ir!({"card": name, "offers": card_of(&info, kind), "zone": zone}),
                        ..Transition::new(sym!("offer:{side}:{name}:{kind}{}", tag(zone)), "offer", Some(side), Some(kind),
                                          sym!("{side} sacrifices {kind} for {name}"))
                    });
                }
                before.push(waits_for(turn));
            }
        }
    }

    /// An offer is only made for a cast that can follow (what every way to cast the spell needs is there, and a target for one
    /// of them), and nothing else happens before that cast. Run once every move is built.
    pub fn offers_paid(&mut self) {
        for (offered, (side, name, _, _)) in self.sorted_offers() {
            let moves = self.net.transitions.all();
            let casts: Vec<_> = moves
                .iter()
                .filter(|t| t.inputs.iter().any(|(p, _)| *p == offered))
                .collect();
            let offers: Vec<_> = moves
                .iter()
                .filter(|t| t.is("offer") && t.outputs.iter().any(|(p, _)| *p == offered))
                .collect();
            let Some(first) = casts.first() else {
                self.said("flashback:sacrifices");
                for t in offers {
                    self.net.transitions.remove(t.id);
                }
                continue;
            };
            let mark = format!("offers:{side}:{name}:");
            let turns: Vec<Sym> = self
                .net
                .places
                .keys()
                .filter(|p| p.starts_with(&mark))
                .copied()
                .collect();
            let mut gone: Map<Sym, Vec<Sym>> = Map::default();
            for turn in &turns {
                let kind = Sym::from(&turn.as_str()[mark.len()..]);
                if let Some(info) = self
                    .net
                    .kinds
                    .get(&(side, kind))
                    .filter(|info| info.card_copy)
                {
                    gone.entry(sym!("gy:{}:{}", owner_of(side, kind), who(info.card)))
                        .or_default()
                        .push(*turn);
                }
            }
            let own = sym!("gy:{side}:{name}");
            let named: Vec<Set<Sym>> = casts
                .iter()
                .map(|t| {
                    t.inputs
                        .iter()
                        .map(|(p, _)| *p)
                        .filter(|p| {
                            p.starts_with("gy:") && p.matches(':').count() >= 2 && *p != own
                        })
                        .collect()
                })
                .collect();
            let shared: Arcs = first
                .inputs
                .iter()
                .chain(&first.reads)
                .filter(|arc| {
                    arc.0 != offered
                        && casts
                            .iter()
                            .all(|t| t.inputs.contains(arc) || t.reads.contains(arc))
                })
                .copied()
                .collect();
            let common: Vec<Guard> = first
                .guards
                .iter()
                .filter(|g| casts.iter().all(|t| t.guards.contains(g)))
                .copied()
                .collect();
            let mut aims: Vec<Sym> = if named.iter().all(|places| !places.is_empty()) {
                named
                    .iter()
                    .flatten()
                    .copied()
                    .collect::<Set<Sym>>()
                    .into_iter()
                    .collect()
            } else {
                vec![]
            };
            aims.sort();
            for t in &casts {
                let more: Vec<Guard> = t
                    .inputs
                    .iter()
                    .filter_map(|(place, weight)| {
                        Some(Guard::ge(*place, plus(*weight, gone.get(place)?)))
                    })
                    .collect();
                let listed = self.at(t.id);
                listed.guards.extend(more);
                listed.resets.extend(&turns);
            }
            let aimed = aims.first().map(|aim| {
                let left = aims[1..].iter().map(|p| (-1.0, *p, false)).chain(
                    aims.iter()
                        .filter_map(|a| gone.get(a))
                        .flatten()
                        .map(|p| (1.0, *p, false)),
                );
                Guard::ge(*aim, lin(1.0, left, 0.0))
            });
            for t in &offers {
                let listed = self.at(t.id);
                listed.reads.extend(&shared);
                listed.guards.extend(common.iter().chain(&aimed));
            }
            let casts: Set<Sym> = casts.iter().map(|t| t.id).collect();
            for id in self.net.transitions.ids() {
                let t = self.at(id);
                if t.is("pass")
                    || PRIORITY_MOVES.contains(&t.kind.as_str())
                        && t.side.is_some()
                        && !casts.contains(&id)
                {
                    t.guards.push(waits_for(offered));
                }
            }
        }
    }
}

/// `weight` cards more than those the places hold.
pub fn plus(weight: Expr, places: &[Sym]) -> Expr {
    let more = places.iter().map(|p| Term {
        coef: 1.0,
        place: *p,
        harmful: false,
    });
    match weight.node() {
        Node::Lin(sum) => lin(
            sum.constant,
            sum.terms.iter().copied().chain(more),
            sum.floor,
        ),
        Node::Least(..) => lin(1.0, more, 0.0),
        Node::Unless(..) => weight,
    }
}
