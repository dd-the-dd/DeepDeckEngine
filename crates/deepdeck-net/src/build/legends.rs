//! Port of `petri_build_legends.py` (252 live lines): the legend rule (CR 704.5j).
//!
//! A player who controls two or more legendary permanents with the same name keeps one, their choice; the others go to their
//! owners' graveyards, as a state-based action. The permanents of one name a player may control are a group.
//!
//! A move that puts a copy in while another is there marks where it arrived (`legendIn:<zone place>`) and what counters it
//! brought (`legendWith:<counter place>`): the net's counters are the card's, not one copy's. Then either the newcomer leaves
//! with what it brought, or an older one leaves with all the rest. Where neither copy has anything of its own, the better
//! placed one stays at once. Otherwise it is their controller's choice (`owes`): nobody has priority before it is made.

use super::core::Builder;
use super::tools::{none_in, one, parts, rest_after, some_in, text_of, tok, type_line, waits_for};
use crate::cards::readers::is_type;
use crate::kinds::{UNKNOWN_KINDS, in_play_places, owner_of};
use crate::net::BIG_GUARD;
use crate::zones::IDLE_ZONES;
use crate::{
    Arcs, Expr, Guard, Ir, Kind, Map, Set, Sym, Transition, constant, ir, least, lin, sym,
};

/// What a creature has of its own; the marks last until end of turn, or until its damage is removed.
const CREATURE_OWN: [&str; 6] = ["ctr", "mctr", "dmg", "dmgEach", "boostEot", "toughEot"];
const BONUSES: [&str; 2] = ["boost", "tough"];
const ARRIVED: [&str; 3] = ["new", "bf", "tapped"];
/// Where an older copy may leave from, the least useful first. One that blocks or is blocked stays.
const LEAVES_FROM: [&str; 5] = ["tapped", "new", "done", "atk", "bf"];

pub fn is_legendary(definition: &Ir) -> bool {
    let line = type_line(definition);
    let front = line.as_str().split(" // ").next().unwrap_or_default();
    front
        .split('—')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .any(|word| word == "Legendary")
}

/// "This isn't legendary if it's a token" (CR 205.4b): the card keeps the supertype, a token that is a copy of it has not.
pub fn tokens_not_legendary(rule: &Ir) -> bool {
    let (condition, modifiers) = (rule.get("condition"), rule.get("modifiers").items());
    rule.kind() == "staticAbility"
        && condition.kind() == "objectMatchesFilter"
        && condition.get("object").kind() == "self"
        && condition.get("where").kind() == "isToken"
        && !modifiers.is_empty()
        && modifiers.iter().all(|m| {
            m.kind() == "removeSupertype"
                && m.get("objects").kind() == "self"
                && m.get("supertype").text() == "Legendary"
        })
}

/// An instant or sorcery with the supertype legendary: its caster must control a legendary creature or planeswalker.
fn is_legendary_spell(definition: &Ir) -> bool {
    let line = type_line(definition);
    let front = line.as_str().split(" // ").next().unwrap_or_default();
    let types = front.split('—').next().unwrap_or_default();
    is_legendary(definition)
        && types
            .split_whitespace()
            .any(|word| matches!(word, "Instant" | "Sorcery"))
}

/// The permanents of one name `side` may control.
#[derive(Clone)]
pub struct Legend {
    pub side: Sym,
    pub name: Sym,
    pub definition: Ir,
    pub kinds: Vec<Sym>,
}

impl Legend {
    /// The kind of a place of an idle zone of the group; None for another place.
    pub fn of(&self, place: Sym) -> Option<Sym> {
        let (zone, side, kind) = parts(place);
        if !IDLE_ZONES.contains(&zone) || self.side != *side {
            return None;
        }
        self.kinds.iter().copied().find(|k| *k == *kind)
    }
}

fn unique(places: impl IntoIterator<Item = Sym>) -> Vec<Sym> {
    places
        .into_iter()
        .collect::<Set<Sym>>()
        .into_iter()
        .collect()
}

impl Builder {
    /// The name and the definition of the card a creature of `kind` is: the face it shows, a stolen one's in its owner's list.
    pub fn permanent_of(&self, side: Sym, kind: Sym, info: &Kind) -> Option<(Sym, Ir)> {
        let known = |kind: Sym| self.net.kinds.get(&(side, kind));
        if info.not_legendary
            || info
                .parents
                .iter()
                .any(|p| known(*p).is_some_and(|parent| parent.not_legendary))
        {
            return None;
        }
        let root = info
            .parents
            .last()
            .copied()
            .unwrap_or(info.base.unwrap_or(kind));
        let root = known(root).and_then(|info| info.base).unwrap_or(root);
        let shown: Sym = root
            .as_str()
            .strip_prefix("stolen:")
            .map_or(root, Sym::from);
        let owner = owner_of(side, kind);
        [Some(shown), info.card]
            .into_iter()
            .flatten()
            .find_map(|name| Some((name, self.defined(owner, name)?.clone())))
    }

    pub fn groups(&self) -> Vec<Legend> {
        let mut found: Map<(Sym, Sym), Legend> = Map::default();
        for side in self.net.players.iter().copied() {
            for (name, definition) in self.sorted_definitions(side) {
                if is_legendary(&definition)
                    && self.net.has(sym!("bf:{side}:{name}"))
                    && !["Creature", "Instant", "Sorcery"]
                        .iter()
                        .any(|t| is_type(&definition, (*t).into()))
                {
                    found.insert(
                        (side, name),
                        Legend {
                            side,
                            name,
                            definition,
                            kinds: vec![name],
                        },
                    );
                }
            }
        }
        let mut kinds = self.kinds_now();
        kinds.sort_by_key(|(key, _)| *key);
        for ((side, kind), info) in kinds {
            if UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            if let Some((name, definition)) = self
                .permanent_of(side, kind, &info)
                .filter(|(_, d)| is_legendary(d))
            {
                let group = found.entry((side, name)).or_insert_with(|| Legend {
                    side,
                    name,
                    definition,
                    kinds: vec![],
                });
                if !group.kinds.contains(&kind) {
                    group.kinds.push(kind);
                }
            }
        }
        found.into_values().collect()
    }

    /// Every place a permanent of the group is in while on the battlefield.
    pub fn there(&self, group: &Legend) -> Vec<Sym> {
        unique(group.kinds.iter().flat_map(|kind| {
            if self.net.kinds.contains_key(&(group.side, *kind)) {
                in_play_places(&self.net, group.side, *kind)
            } else {
                IDLE_ZONES
                    .iter()
                    .map(|zone| sym!("{zone}:{}:{kind}", group.side))
                    .filter(|p| self.net.has(*p))
                    .collect()
            }
        }))
    }

    /// `legendary_spells`: a legendary instant or sorcery is cast only by a player who controls a legendary creature or a
    /// legendary planeswalker (CR 205.4e).
    pub fn legendary_spells(&mut self) {
        for side in self.net.players.clone() {
            let casts: Vec<Sym> = self
                .net
                .transitions
                .all()
                .iter()
                .filter(|t| {
                    t.is("cast")
                        && t.side == Some(side)
                        && is_legendary_spell(&self.card_of_move(t))
                })
                .map(|t| t.id)
                .collect();
            if casts.is_empty() {
                continue;
            }
            let mut there: Vec<Sym> = vec![];
            for mut group in self.groups() {
                // (a kind of the net is a creature)
                let walker = is_type(&group.definition, "Planeswalker".into());
                group
                    .kinds
                    .retain(|kind| walker || self.net.kinds.contains_key(&(side, *kind)));
                if group.side == side {
                    there.extend(self.there(&group));
                }
            }
            there.sort_unstable();
            there.dedup();
            if there.is_empty() {
                there.push(self.rule_place(sym!("none:{side}"), side));
            }
            let others = there[1..].iter().map(|p| (-1.0, *p, false));
            let one_there = Guard::ge(there[0], lin(1.0, others, -BIG_GUARD));
            for id in casts {
                self.at(id).guards.push(one_there);
            }
        }
    }

    /// No "the legend rule doesn't apply" for the group is in play (`legendRuleDoesNotApply`).
    pub fn waived(&self, group: &Legend) -> Vec<Guard> {
        let mut out = Vec::new();
        for (side, source, rule) in &self.statics {
            for modifier in rule.get("modifiers").items() {
                let kind = modifier.kind();
                if !matches!(
                    kind,
                    "legendRuleDoesNotApply" | "ignoreLegendRuleForSubtype"
                ) {
                    continue;
                }
                let objects = modifier.get("objects");
                let whose = objects.get("controller").kind();
                let mine =
                    kind == "ignoreLegendRuleForSubtype" || matches!(whose, "controllerOf" | "you");
                let subtype = modifier.get("subtype");
                let where_ = if subtype.truthy() {
                    ir!({"kind": "subtypeContains", "value": subtype})
                } else {
                    objects.get("where").clone()
                };
                if (mine && *side != group.side)
                    || (matches!(whose, "opponentsOf" | "opponent") && *side == group.side)
                    || (where_.truthy() && !self.matches(&group.definition, &where_))
                {
                    continue;
                }
                let mut kinds: Vec<Sym> = self
                    .net
                    .kinds
                    .iter()
                    .filter(|((q, _), info)| q == side && info.card == Some(*source))
                    .map(|((_, k), _)| *k)
                    .collect();
                if kinds.is_empty() {
                    kinds.push(*source);
                }
                let there = self.there(&Legend {
                    side: *side,
                    name: *source,
                    definition: Ir::empty(),
                    kinds,
                });
                if !there.is_empty() {
                    out.push(at_most(&there, 0));
                }
            }
        }
        out
    }

    /// The places of what one copy may have of its own: counters, loyalty, damage, a bonus until end of turn.
    pub fn counters(&self, group: &Legend, kind: Sym) -> Vec<Sym> {
        let (side, card) = (group.side, self.card_of_kind(group.side, kind));
        let (own, lore) = (sym!("pctr:{side}:{card}:"), sym!("lore:{side}:{card}:"));
        let mut out: Vec<Sym> = self
            .net
            .places
            .keys()
            .copied()
            .filter(|p| p.starts_with(own.as_str()) || p.starts_with(lore.as_str()))
            .collect();
        out.sort_unstable();
        let names = unique([group.name, card]);
        out.extend(
            ["loyalty", "loyaltyKnown", "echo"]
                .iter()
                .flat_map(|p| names.iter().map(move |n| sym!("{p}:{side}:{n}"))),
        );
        out.extend(CREATURE_OWN.iter().map(|p| sym!("{p}:{side}:{kind}")));
        out.retain(|p| self.net.has(*p));
        out
    }

    /// The state-based action, for each group. Run once every kind and the combat exist, before the passes that read what
    /// each move takes off the battlefield.
    pub fn legend_rule(&mut self) {
        let groups = self.groups();
        self.legends = groups.clone();
        (self.legend_swaps, self.legend_plain, self.legend_choices) = Default::default();
        let expected = self.expected_arrivals(&groups);
        for group in &groups {
            let side = group.side;
            let there = self.there(group);
            let several = at_least(&there, 2);
            let owed = self.rule_place(sym!("owed:legend:{side}"), side);
            let free = self.waived(group);
            let arrived: Vec<Sym> = group
                .kinds
                .iter()
                .flat_map(|kind| ARRIVED.iter().map(move |zone| sym!("{zone}:{side}:{kind}")))
                .filter(|p| self.net.has(*p))
                .collect();
            let marks: Vec<Sym> = arrived
                .into_iter()
                .map(|p| self.rule_place(sym!("legendIn:{p}"), side))
                .collect();
            let guards: Vec<Guard> = [several].into_iter().chain(free.iter().copied()).collect();
            for mark in &marks {
                if !expected.contains(mark) {
                    self.legend_skipped.insert(*mark);
                    continue;
                }
                self.newcomer(group, *mark, &there, &guards, owed);
                let alone = [at_most(&there, 1)]
                    .into_iter()
                    .chain(free.iter().map(|g| Guard::ge(g.place, more(g))));
                for (i, guard) in alone.enumerate() {
                    let n = if i == 0 { String::new() } else { i.to_string() };
                    self.net.add(Transition {
                        urgent: true,
                        inputs: vec![(*mark, tok(*mark)), (owed, tok(*mark))],
                        guards: vec![some_in(*mark), guard],
                        ..Transition::new(
                            sym!("{mark}:alone{n}"),
                            "clear",
                            Some(side),
                            Some(group.name),
                            sym!("{} is the only one, or may be several", group.name),
                        )
                    });
                }
            }
            // several with no newcomer (a card that became a copy, a control change, a permission that ended)
            for zone in LEAVES_FROM {
                for kind in &group.kinds {
                    let place = sym!("{zone}:{side}:{kind}");
                    if self.net.has(place) {
                        let guards: Vec<Guard> = guards
                            .iter()
                            .copied()
                            .chain([none_in(owed)])
                            .chain(marks.iter().map(|p| none_in(*p)))
                            .collect();
                        let t = self.leaves(
                            group,
                            place,
                            "".into(),
                            true,
                            &guards,
                            &[],
                            &[],
                            &[],
                            None,
                        );
                        self.net.add(t);
                    }
                }
            }
        }
    }

    /// The marks of the arrivals the moves written so far make, and of those an earlier build saw. The moves of any other
    /// mark would be removed by `legend_arrivals`: they are not written. It tells the marks a later stage makes all the
    /// same (`legend_missed`), and the net is then built again with them.
    fn expected_arrivals(&self, groups: &[Legend]) -> Set<Sym> {
        let mut group_of: Map<Sym, usize> = Map::default();
        for (i, group) in groups.iter().enumerate() {
            group_of.extend(self.there(group).into_iter().map(|p| (p, i)));
        }
        let mut expected = self.legend_marks.clone();
        for t in self.net.transitions.values().filter(|t| !t.is("pass")) {
            for (place, _) in &t.outputs {
                let Some(group) = group_of.get(place) else {
                    continue;
                };
                if !t.inputs.iter().any(|(p, _)| group_of.get(p) == Some(group)) {
                    expected.insert(sym!("legendIn:{place}"));
                }
            }
        }
        expected
    }

    /// The copy at `place` goes to its owner's graveyard.
    #[allow(clippy::too_many_arguments)]
    pub fn leaves(
        &self,
        group: &Legend,
        place: Sym,
        tag: Sym,
        urgent: bool,
        guards: &[Guard],
        inputs: &[(Sym, Expr)],
        outputs: &[(Sym, Expr)],
        resets: &[Sym],
        provenance: Option<&Ir>,
    ) -> Transition {
        let (zone, side, kind) = parts(place);
        let (side, kind): (Sym, Sym) = (side.into(), kind.into());
        let info = self.net.kinds.get(&(side, kind));
        let count = |what: &str| {
            let place = sym!("{what}:{side}");
            (place, least(one(), tok(place)))
        };
        let mut taken: Arcs = vec![(place, one()), count("perms")];
        if info.is_some() {
            taken.push(count("creatures"));
        }
        taken.extend(inputs);
        let token = info.map_or_else(|| self.is_piece(side, kind), |info| info.token);
        let (owner, card) = (owner_of(side, kind), self.card_of_kind(side, kind));
        let mut given: Arcs = if token {
            vec![]
        } else {
            vec![
                (sym!("gy:{owner}"), one()),
                (sym!("gy:{owner}:{card}"), one()),
            ]
        };
        given.extend(outputs);
        let why = if tag.is_empty() {
            "the legend rule"
        } else if tag.contains(":old") {
            "the new one stays"
        } else {
            "the one there stays"
        };
        let told = ir!({"card": card, "legend": group.name});
        Transition {
            urgent,
            inputs: taken,
            outputs: given,
            guards: guards.to_vec(),
            resets: resets.to_vec(),
            provenance: provenance.map_or_else(|| told.clone(), |more| told.merged(more)),
            ..Transition::new(
                sym!("legend:{side}:{kind}@{zone}{tag}"),
                if urgent { "fall" } else { "trigger" },
                Some(side),
                Some(card),
                sym!("{} leaves ({why})", group.name),
            )
        }
    }

    /// A copy arrived at the place `mark` names: it leaves, or an older one does.
    pub fn newcomer(
        &mut self,
        group: &Legend,
        mark: Sym,
        there: &[Sym],
        guards: &[Guard],
        owed: Sym,
    ) {
        let place: Sym = rest_after(mark).into();
        let (zone, side, kind) = parts(place);
        let (side, kind): (Sym, Sym) = (side.into(), kind.into());
        let taken = [(mark, one()), (owed, one())];
        let kept = format!(":new@{zone}");
        let with = |more: Vec<Guard>| guards.iter().copied().chain(more).collect::<Vec<Guard>>();
        // the newcomer leaves with what it brought: at once when an older one is at least as well placed and neither has
        // anything of its own, or when no other may leave (`legend_arrivals` writes these conditions)
        let mut ready = vec![place];
        ready.extend(
            group
                .kinds
                .iter()
                .map(|k| sym!("bf:{side}:{k}"))
                .filter(|p| *p != place),
        );
        if zone == "tapped" {
            ready.extend(group.kinds.iter().map(|k| sym!("new:{side}:{k}")));
        }
        for (i, other) in ready.into_iter().filter(|p| there.contains(p)).enumerate() {
            let beside = Guard::ge(other, constant(if other == place { 2.0 } else { 1.0 }));
            let t = self.leaves(
                group,
                place,
                sym!("{kept}#{i}"),
                true,
                &with(vec![beside]),
                &taken,
                &[],
                &[],
                None,
            );
            let id = self.net.add(t);
            self.legend_plain.insert(id, (kind, parts(other).2.into()));
        }
        let movable = |p: Sym| {
            LEAVES_FROM
                .iter()
                .any(|z| group.kinds.iter().any(|k| p == sym!("{z}:{side}:{k}")))
        };
        let mut fixed: Vec<Sym> = there.iter().copied().filter(|p| !movable(*p)).collect();
        fixed.extend(
            self.net
                .places_from(&format!("carry:{side}:{}:", group.name)),
        );
        for (i, other) in fixed.iter().enumerate() {
            let t = self.leaves(
                group,
                place,
                sym!("{kept}!{i}"),
                true,
                &with(vec![some_in(*other)]),
                &taken,
                &[],
                &[],
                None,
            );
            self.net.add(t);
        }
        // an older one leaves, and what is left is what the newcomer has
        let owes = ir!({"owes": owed});
        let none_fixed: Vec<Guard> = fixed.iter().map(|p| none_in(*p)).collect();
        for z in LEAVES_FROM {
            for old in &group.kinds {
                let other = sym!("{z}:{side}:{old}");
                if !there.contains(&other) {
                    continue;
                }
                let mut asked = if other == place {
                    vec![Guard::ge(other, constant(2.0))]
                } else {
                    vec![]
                };
                asked.extend(&none_fixed);
                let t = self.leaves(
                    group,
                    other,
                    sym!(":old@{zone}:{kind}"),
                    false,
                    &with(asked),
                    &taken,
                    &[],
                    &[],
                    Some(&owes),
                );
                let id = self.net.add(t);
                self.legend_choices.insert(id, (kind, Some(*old)));
                if z == "tapped" && zone != "tapped" {
                    let t = self.leaves(
                        group,
                        other,
                        sym!(":old@{zone}:{kind}#"),
                        true,
                        &with(none_fixed.clone()),
                        &taken,
                        &[],
                        &[],
                        None,
                    );
                    let id = self.net.add(t);
                    self.legend_plain.insert(id, (kind, *old));
                }
            }
        }
        let t = self.leaves(
            group,
            place,
            kept.into(),
            false,
            guards,
            &taken,
            &[],
            &[],
            Some(&owes),
        );
        let id = self.net.add(t);
        self.legend_choices.insert(id, (kind, None));
    }

    pub fn once(&self, group: &Legend) -> Vec<Sym> {
        [sym!("once:{}:{}", group.side, group.name)]
            .into_iter()
            .filter(|p| self.net.has(*p))
            .collect()
    }

    /// What the moves of the group ask of the counters, once every counter place is known.
    pub fn conditions(&mut self, group: &Legend) {
        let (side, once) = (group.side, self.once(group));
        let own: Map<Sym, Vec<Sym>> = group
            .kinds
            .iter()
            .map(|kind| (*kind, self.counters(group, *kind)))
            .collect();
        let carried = sym!("carry:{side}:{}:", group.name);
        let choice = !once.is_empty()
            || own.values().any(|held| !held.is_empty())
            || group
                .kinds
                .iter()
                .any(|k| self.net.kinds.contains_key(&(side, *k)))
            || self
                .net
                .places
                .keys()
                .any(|p| p.starts_with(carried.as_str()));
        for t in self.net.transitions.all() {
            if !t.of(&side) || *t.told("legend") != Ir::Str(group.name) {
                continue;
            }
            if let Some((new, old)) = self.legend_plain.get(&t.id).copied() {
                let counters = unique([new, old].iter().flat_map(|kind| own[kind].iter().copied()));
                let guards = &mut self.at(t.id).guards;
                guards.extend(once.iter().map(|p| some_in(*p)));
                guards.extend(counters.iter().map(|p| none_in(*p)));
                guards.extend(
                    counters
                        .iter()
                        .filter(|p| p.starts_with("boostEot:") || p.starts_with("toughEot:"))
                        .map(|p| Guard::ge(*p, constant(0.0))),
                );
            } else if let Some((kind, old)) = self.legend_choices.get(&t.id).copied() {
                if !choice {
                    self.net.transitions.remove(t.id);
                } else if let Some(old) = old {
                    let body = format!(":{side}:{old}");
                    let gone: Vec<Sym> = own[&old]
                        .iter()
                        .copied()
                        .filter(|p| old == kind || !p.ends_with(&body))
                        .collect();
                    let listed = self.at(t.id);
                    listed.resets.extend(gone.iter().chain(&once));
                    listed.outputs.extend(once.iter().map(|p| (*p, one())));
                    self.legend_swaps.insert(t.id, (gone, sym!("{side}:{old}")));
                }
            }
        }
    }

    /// Mark each copy a move puts in while another is there, with the counters it brings, and hold every step and every move
    /// until a choice between them is made. Run once every move is built.
    pub fn legend_arrivals(&mut self) {
        let mut seen: Set<Sym> = Set::default();
        let mut brought: Map<Sym, Set<Sym>> = Map::default();
        for group in self.legends.clone() {
            self.conditions(&group);
            let side = group.side;
            let mut there = self.there(&group);
            there.sort_unstable();
            let while_there = lin(0.0, there.iter().map(|p| (BIG_GUARD, *p, false)), 0.0);
            for t in self.net.transitions.all() {
                if t.told("legend").truthy() || t.is("pass") {
                    continue;
                }
                let entering: Vec<(Sym, Expr, Sym)> = t
                    .outputs
                    .iter()
                    .filter_map(|(p, w)| group.of(*p).map(|kind| (*p, *w, kind)))
                    .collect();
                if entering.is_empty() || t.inputs.iter().any(|(p, _)| there.contains(p)) {
                    continue;
                }
                let mut outputs = t.outputs.clone();
                for (place, w, kind) in entering {
                    let amount = least(w, while_there);
                    let mark = sym!("legendIn:{place}");
                    seen.insert(mark);
                    if self.legend_skipped.contains(&mark) {
                        self.legend_missed.insert(mark);
                    }
                    outputs.extend([(mark, amount), (sym!("owed:legend:{side}"), amount)]);
                    let mut own = self.counters(&group, kind);
                    own.extend(
                        BONUSES
                            .iter()
                            .chain(&["loose"])
                            .map(|b| sym!("{b}:{side}:{kind}")),
                    );
                    for (p, n) in outputs.clone() {
                        if own.contains(&p) && n.constant().unwrap_or(0.0) >= 0.0 {
                            let fresh = self.net.place_as(
                                sym!("legendWith:{p}"),
                                "rule",
                                Some(side),
                                "",
                                false,
                            );
                            brought.entry(mark).or_default().insert(p);
                            outputs.push((fresh, least(n, while_there)));
                        }
                    }
                }
                self.at(t.id).outputs = outputs;
            }
        }
        for t in self.net.transitions.all() {
            let Some(marked) = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("legendIn:"))
            else {
                continue;
            };
            if !seen.contains(&marked) {
                self.net.transitions.remove(t.id);
                continue;
            }
            let counted = brought.get(&marked).cloned().unwrap_or_default();
            let mut sorted: Vec<Sym> = counted.iter().copied().collect();
            sorted.sort_unstable();
            let more: Arcs = if self.legend_swaps.contains_key(&t.id) {
                self.newcomers_own(t.id, &counted)
            } else if t.id.contains(":new@") {
                sorted
                    .iter()
                    .map(|p| {
                        (
                            *p,
                            lin(0.0, [(-1.0, sym!("legendWith:{p}"), false)], -BIG_GUARD),
                        )
                    })
                    .collect()
            } else {
                vec![]
            };
            if !sorted.is_empty() || !more.is_empty() {
                let listed = self.at(t.id);
                listed
                    .resets
                    .extend(sorted.iter().map(|p| sym!("legendWith:{p}")));
                listed.outputs.extend(more);
            }
        }
        self.legends_first();
    }

    /// What the card holds once the older copy is gone: the newcomer's counters, and a size without the others.
    pub fn newcomers_own(&self, swap: Sym, fresh: &Set<Sym>) -> Arcs {
        let (gone, body) = &self.legend_swaps[&swap];
        let mut out: Arcs = gone
            .iter()
            .filter(|p| fresh.contains(*p))
            .map(|p| (*p, tok(sym!("legendWith:{p}"))))
            .collect();
        let mut lost: Vec<(f64, Sym, bool)> = Vec::new();
        for (sign, held) in [(-1.0, sym!("ctr:{body}")), (1.0, sym!("mctr:{body}"))] {
            if gone.contains(&held) {
                lost.push((sign, held, false));
                if fresh.contains(&held) {
                    lost.push((-sign, sym!("legendWith:{held}"), false));
                }
            }
        }
        if !lost.is_empty() {
            out.extend(
                BONUSES
                    .iter()
                    .map(|bonus| (sym!("{bonus}:{body}"), lin(0.0, lost.clone(), -BIG_GUARD))),
            );
        }
        out
    }

    pub fn legends_first(&mut self) {
        let mut owes: Vec<Sym> = unique(
            self.net
                .transitions
                .values()
                .filter(|t| t.told("legend").truthy() && t.told("owes").truthy())
                .map(|t| text_of(t.told("owes"))),
        );
        owes.sort_unstable();
        let waits: Vec<Guard> = owes.into_iter().map(waits_for).collect();
        self.nobody_before(&waits);
    }
}

pub fn at_least(places: &[Sym], n: i64) -> Guard {
    Guard::ge(
        places[0],
        lin(
            n as f64,
            places[1..].iter().map(|p| (-1.0, *p, false)),
            -BIG_GUARD,
        ),
    )
}

pub fn at_most(places: &[Sym], n: i64) -> Guard {
    Guard::le(
        places[0],
        lin(
            n as f64,
            places[1..].iter().map(|p| (-1.0, *p, false)),
            -BIG_GUARD,
        ),
    )
}

/// The least that breaks a guard `<=` on whole numbers.
pub fn more(guard: &Guard) -> Expr {
    let rhs = guard.rhs.as_lin().expect("a sum");
    lin(
        rhs.constant + 1.0,
        super::tools::terms_of(guard.rhs),
        rhs.floor,
    )
}
