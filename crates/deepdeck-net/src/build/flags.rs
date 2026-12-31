//! Port of `petri_build_flags.py` (560 live lines).
//!
//! Keywords read as flags, and what a permanent's state adds late. A keyword a whole team gains, a keyword counter, or a
//! keyword that changes no block is a place read by the moves it changes: it adds no kind.

use super::core::{Builder, counters_entered_with};
use super::tools::{
    holds, none_in, one, parts, rest_after, some_in, terms_of, text_of, tok, waits_for, who,
};
use crate::cards::readers::{
    is_type, keyword_abilities, keyword_counter, keywords, number, own_entry,
    toughness as printed_toughness, untaps_entered,
};
use crate::expr::Node;
use crate::kinds::{UNKNOWN_KINDS, in_play_places, owner_of, power_of, toughness_of};
use crate::net::{BIG_GUARD, Family};
use crate::zones::{
    BATTLEFIELD_ZONES, IDLE_ZONES, PRIORITY_MOVES, SACRIFICE_ZONES, sorcery_window,
};
use crate::{
    Arcs, Expr, Guard, Ir, Map, Set, Sym, Transition, constant, ir, least, lin, sym, unless,
};

const INDESTRUCTIBLE: &str = "indestructible";
type Key = (Sym, Sym);

/// The +1/+1 (1) or -1/-1 (-1) counters a permanent always enters with, when their number is counted on the board.
pub fn counted_entry(definition: &Ir) -> Vec<(Ir, i64)> {
    let mut out = Vec::new();
    for rule in definition.get("rules").items() {
        let event = rule.get("event");
        if rule.kind() != "replacementEffect"
            || event.kind() != "wouldEnterBattlefield"
            || event.get("object").kind() != "self"
            || rule.get("condition").truthy()
        {
            continue;
        }
        for effect in rule.get("replacement").items() {
            let (counter, count) = (effect.get("counter").text(), effect.get("count"));
            if effect.kind() == "putEnteringCounters" && matches!(counter, "+1/+1" | "-1/-1") {
                let written = count.repr();
                if [
                    "'countCards'",
                    "'countPermanents'",
                    "'lifeGainedThisTurn'",
                    "'lifeLostThisTurn'",
                ]
                .iter()
                .any(|k| written.contains(k))
                {
                    out.push((count.clone(), if counter == "+1/+1" { 1 } else { -1 }));
                }
            }
        }
    }
    out
}

/// Whether a number is only counts of what the net keeps, and numbers.
pub fn reads_places(count: &Ir) -> bool {
    match count.kind() {
        _ if !count.is_map() => false,
        "add" | "multiply" | "subtract" => {
            let (left, right) = (count.get("left"), count.get("right"));
            reads_places(left)
                && reads_places(right)
                && (count.kind() != "multiply"
                    || left.kind() == "integer"
                    || right.kind() == "integer")
        }
        "integer" | "lifeGainedThisTurn" | "lifeLostThisTurn" => true,
        "countCards" | "countPermanents" => of_types(count.get("where")),
        _ => false,
    }
}

/// Whether a filter reads types and subtypes only.
pub fn of_types(where_: &Ir) -> bool {
    if !where_.truthy() {
        return true;
    }
    match where_.kind() {
        "and" | "or" => where_.get("operands").items().iter().all(of_types),
        kind => matches!(kind, "cardTypeContains" | "subtypeContains"),
    }
}

/// The effects of a rule, those of its only "you may" read in its place.
pub fn effects_done(rule: &Ir) -> Vec<Ir> {
    let maps = |of: &Ir| {
        of.get("effects")
            .items()
            .iter()
            .filter(|e| e.is_map())
            .cloned()
            .collect::<Vec<Ir>>()
    };
    let effects = maps(rule);
    if effects.len() == 1 && effects[0].kind() == "optionalEffects" {
        maps(&effects[0])
    } else {
        effects
    }
}

/// "You may tap or untap target creature": what a trigger that only does one of these to its one target untaps.
pub fn untap_chosen(rule: &Ir) -> Option<Ir> {
    let effects = effects_done(rule);
    let [choice] = &effects[..] else { return None };
    if rule.kind() != "triggeredAbility" || choice.kind() != "chooseOneEffect" {
        return None;
    }
    let ways: Option<Vec<&Ir>> = choice
        .get("options")
        .items()
        .iter()
        .map(|option| match option.get("effects").items() {
            [only] if matches!(only.kind(), "tapPermanent" | "untapPermanent") => Some(only),
            _ => None,
        })
        .collect();
    let ways = ways?;
    let aimed = ways.first()?.get("permanent");
    let same = aimed.kind() == "chosenTarget" && ways.iter().all(|e| e.get("permanent") == aimed);
    let untaps = ways.iter().find(|e| e.kind() == "untapPermanent");
    untaps.filter(|_| same).map(|e| (*e).clone())
}

/// The effects of a trigger that untap something whenever it resolves, "you may" included.
pub fn own_untaps(rule: &Ir) -> Vec<Ir> {
    if rule.kind() != "triggeredAbility" || untaps_entered(rule) {
        return vec![];
    }
    if let Some(untaps) = untap_chosen(rule) {
        return vec![untaps];
    }
    effects_done(rule)
        .into_iter()
        .filter(|e| matches!(e.kind(), "untapPermanent" | "untapPermanents"))
        .collect()
}

/// The sum of the constant weights of the arcs `on` accepts (`w.constant() or 0.0`).
fn sure(arcs: &Arcs, on: impl Fn(Sym) -> bool) -> f64 {
    arcs.iter()
        .filter(|(p, _)| on(*p))
        .fold(0.0, |held, (_, w)| held + w.constant().unwrap_or(0.0))
}

fn idle(side: Sym, kind: Sym) -> Vec<Sym> {
    IDLE_ZONES
        .iter()
        .map(|zone| sym!("{zone}:{side}:{kind}"))
        .collect()
}

/// One of the arcs is on an idle place of `kind`.
pub fn from_idle(arcs: &Arcs, side: Sym, kind: Sym) -> bool {
    arcs.iter()
        .any(|(p, _)| holds(*p, side, kind) && IDLE_ZONES.contains(&parts(*p).0))
}

impl Builder {
    /// Per keyword, the creature kinds each flag reaches and its places: a team's, one static's or one creature's
    /// (`keyword_flags`), and the keyword counters on a card (`pctr:side:card:<keyword>`, CR 122.1b), on every kind of the card.
    pub fn flags_of(&self) -> Map<Sym, Map<Key, Vec<Sym>>> {
        let mut flags = self.keyword_flags.clone();
        for place in self.net.places_from("pctr:") {
            let rest = rest_after(place);
            let (q, rest) = rest.split_once(':').unwrap_or((rest, ""));
            let (card, counter) = rest.rsplit_once(':').unwrap_or(("", rest));
            if let Some(keyword) = keyword_counter(counter) {
                flags.push((
                    place,
                    keyword.into(),
                    q.into(),
                    Ir::Null,
                    Some(card.into()),
                    None,
                ));
            }
        }
        let mut out: Map<Sym, Map<Key, Vec<Sym>>> = Map::default();
        for (side, kind) in self.net.kinds.keys() {
            let own = sym!("indestEot:{side}:{kind}");
            if self.net.has(own) {
                out.entry(INDESTRUCTIBLE.into())
                    .or_default()
                    .entry((*side, *kind))
                    .or_default()
                    .push(own);
            }
        }
        let mut kinds = self.kinds_now();
        kinds.sort_by_key(|(key, _)| *key);
        for (place, keyword, q, where_, only, but) in &flags {
            for ((side, kind), info) in &kinds {
                let card = info.card.unwrap_or(*kind);
                if side != q
                    || UNKNOWN_KINDS.contains(&kind.as_str())
                    || info.keywords.has(keyword)
                    || only.is_some_and(|only| card != only)
                    || Some(card) == *but
                {
                    continue;
                }
                let definition = self.defined(*q, card);
                if where_.truthy()
                    && definition.is_some()
                    && !self.kind_accepts(definition, info, where_)
                {
                    continue;
                }
                let held = out
                    .entry(*keyword)
                    .or_default()
                    .entry((*side, *kind))
                    .or_default();
                if !held.contains(place) {
                    held.push(*place);
                }
            }
        }
        out
    }

    /// Each flag on the moves it changes: a flagged flyer is not blocked by a creature without flying or reach; lifelink's
    /// strikes and unblocked hits gain life; deathtouch's strikes mark a lethal damage; haste makes ready at once;
    /// indestructible is `indestructible`. The keywords that change which steps and blocks exist are not read by a flag.
    pub fn read_flags(&mut self) {
        let flags = self.flags_of();
        let of = |keyword: &str| flags.get(&Sym::new(keyword)).cloned().unwrap_or_default();
        let (flying, lifelink, deathtouch) = (of("flying"), of("lifelink"), of("deathtouch"));
        let any = !flying.is_empty() || !lifelink.is_empty() || !deathtouch.is_empty();
        for t in if any {
            self.net.transitions.all()
        } else {
            vec![]
        } {
            if t.is("block") && !flying.is_empty() {
                let attacker = t
                    .inputs
                    .iter()
                    .chain(&t.reads)
                    .map(|(p, _)| *p)
                    .find(|p| p.starts_with("atk:") || p.starts_with("blockedKind:"))
                    .map(parts);
                let grounded =
                    t.inputs
                        .iter()
                        .filter(|(p, _)| p.starts_with("bf:"))
                        .any(|(p, _)| {
                            let (_, q, kind) = parts(*p);
                            self.net
                                .kinds
                                .get(&(q.into(), kind.into()))
                                .is_some_and(|b| {
                                    !b.keywords.has("flying") && !b.keywords.has("reach")
                                })
                        });
                if let (Some((_, q, kind)), true) = (attacker, grounded) {
                    if let Some(places) = flying.get(&(q.into(), kind.into())) {
                        self.at(t.id).guards.extend(
                            places
                                .iter()
                                .map(|place| none_in(*place).family(Family::Prohibition)),
                        );
                    }
                }
            } else if t.is("hit") || t.is("strike") {
                let Some(striker) = self.striker(&t) else {
                    continue;
                };
                let mut outputs = t.outputs.clone();
                if let Some(places) = lifelink.get(&striker) {
                    let power = power_of(striker.0, striker.1, &self.net.kinds[&striker]);
                    outputs.push((
                        sym!("lifeGained:{}", striker.0),
                        least(power, while_(places)),
                    ));
                }
                if let Some(places) = deathtouch.get(&striker) {
                    for (place, _) in outputs
                        .clone()
                        .iter()
                        .filter(|(p, _)| p.starts_with("dmg:"))
                    {
                        let (_, q, struck) = parts(*place);
                        let (q, struck): Key = (q.into(), struck.into());
                        outputs.push((
                            *place,
                            least(
                                toughness_of(q, struck, &self.net.kinds[&(q, struck)]),
                                while_(places),
                            ),
                        ));
                    }
                }
                if outputs.len() != t.outputs.len() {
                    self.at(t.id).outputs = outputs;
                }
            }
        }
        let mut hasty: Vec<(Key, Vec<Sym>)> = of("haste").into_iter().collect();
        hasty.sort_by_key(|(key, _)| *key);
        for ((q, kind), places) in hasty {
            for (n, place) in places.iter().enumerate() {
                let card = self.net.kinds[&(q, kind)].card;
                self.net.add(Transition {
                    urgent: true,
                    guards: vec![some_in(*place)],
                    inputs: vec![(sym!("new:{q}:{kind}"), one())],
                    outputs: vec![(sym!("bf:{q}:{kind}"), one())],
                    provenance: ir!({"card": kind, "path": "haste"}),
                    ..Transition::new(
                        sym!("haste:{q}:{kind}:{n}"),
                        "clear",
                        Some(q),
                        card,
                        sym!("{kind} has haste"),
                    )
                });
            }
        }
        self.indestructible(&of(INDESTRUCTIBLE));
    }

    /// The creature kind whose damage a `hit` or a `strike` deals.
    pub fn striker(&self, t: &Transition) -> Option<Key> {
        for (place, _) in t.reads.iter().chain(&t.inputs) {
            let (zone, q, kind) = parts(*place);
            if (t.is("strike") && zone == "blocking")
                || (t.is("hit") && matches!(zone, "atk" | "struck"))
            {
                let key: Key = (q.into(), kind.into());
                return self.net.kinds.contains_key(&key).then_some(key);
            }
        }
        if t.is("strike") {
            t.reads
                .iter()
                .find_map(|(p, _)| self.net.pairs.get(p))
                .copied()
        } else {
            None
        }
    }

    /// Indestructible (CR 702.12b): no destroy effect and no lethal damage destroys the creature. On a kind whose card has
    /// it printed, those moves are dropped; on a flagged kind they wait until the flag is gone. What waited to destroy it
    /// (a sweep's damage, a pending destruction, a move held on the stack) is spent.
    pub fn indestructible(&mut self, flagged: &Map<Key, Vec<Sym>>) {
        let kinds = self.kinds_now();
        let mut printed: Set<Key> = kinds
            .iter()
            .filter(|((q, kind), info)| {
                !info.blank
                    && !info.token
                    && !UNKNOWN_KINDS.contains(&kind.as_str())
                    && keywords(&self.definition_of(*q, *kind, info))
                        .contains(&Sym::new(INDESTRUCTIBLE))
            })
            .map(|(key, _)| *key)
            .collect();
        // a token whose maker says so (Marit Lage)
        let made: Set<Key> = self
            .token_kinds
            .iter()
            .filter(|((_, key), _)| {
                Ir::parse(key).is_ok_and(|token| {
                    token
                        .get("abilities")
                        .items()
                        .iter()
                        .any(|a| a.kind() == INDESTRUCTIBLE)
                })
            })
            .map(|((q, _), name)| (*q, *name))
            .collect();
        printed.extend(
            kinds
                .iter()
                .filter(|((q, kind), info)| {
                    !info.blank
                        && info.token
                        && made.contains(&(owner_of(*q, *kind), who(info.card)))
                })
                .map(|(key, _)| *key),
        );
        if printed.is_empty() && flagged.is_empty() {
            return;
        }
        let spare = |t: &mut Transition, spared: &Set<Sym>| {
            for (_, w) in t.inputs.iter_mut().chain(t.outputs.iter_mut()) {
                *w = without(*w, spared);
            }
        };
        let mut waiting: Map<Sym, (Transition, Key)> = Map::default();
        for id in self.net.transitions.ids() {
            let mut t = (*self.net.transitions.need(id)).clone();
            let mut changed = false;
            if !printed.is_empty() && !t.transfers.is_empty() {
                let kept: Vec<(Sym, Sym)> = t
                    .transfers
                    .iter()
                    .copied()
                    .filter(|(a, b)| {
                        !(b.starts_with("gy:")
                            && self.kind_in(*a).is_some_and(|k| printed.contains(&k)))
                    })
                    .collect();
                if kept.len() != t.transfers.len() {
                    let spared: Set<Sym> = t
                        .transfers
                        .iter()
                        .map(|(a, _)| *a)
                        .filter(|a| !kept.iter().any(|(k, _)| k == a))
                        .collect();
                    t.transfers = kept;
                    spare(&mut t, &spared);
                    changed = true;
                }
            }
            let spared: Set<Sym> = t
                .told("destroysTokens")
                .items()
                .iter()
                .filter_map(Ir::sym)
                .filter(|p| self.kind_in(*p).is_some_and(|k| printed.contains(&k)))
                .collect();
            if !spared.is_empty() {
                t.resets.retain(|p| !spared.contains(p));
                spare(&mut t, &spared);
                changed = true;
            }
            if let Some(kind) = self
                .destroyed(&t)
                .filter(|k| printed.contains(k) || flagged.contains_key(k))
            {
                if printed.contains(&kind) {
                    self.net.transitions.remove(id);
                    changed = false;
                    if t.is("resolve") {
                        if let Some(steps) = self.net.resolvers.get_mut(&text_of(t.told("held"))) {
                            steps.retain(|s| *s != id);
                        }
                    }
                } else {
                    t.guards
                        .extend(flagged[&kind].iter().map(|place| none_in(*place)));
                    changed = true;
                }
                if t.is("resolve") || t.is("trigger") {
                    let mark = if t.told("held").truthy() {
                        text_of(t.told("held"))
                    } else {
                        t.inputs[0].0
                    };
                    waiting.entry(mark).or_insert_with(|| (t.clone(), kind));
                }
            }
            if changed {
                *self.at(id) = t;
            }
        }
        for (mark, (t, kind)) in waiting {
            let mut guards: Vec<Guard> = flagged
                .get(&kind)
                .into_iter()
                .flatten()
                .take(1)
                .map(|place| some_in(*place))
                .collect();
            let label = sym!("{} (it is indestructible)", t.label);
            if t.is("resolve") {
                let steps = self.net.resolvers.get(&mark).cloned().unwrap_or_default();
                let fizzle = steps
                    .iter()
                    .filter_map(|s| self.net.transitions.get(*s))
                    .find(|s| s.told("fizzle").truthy());
                if let Some(fizzle) = fizzle {
                    let id = sym!("{}~{INDESTRUCTIBLE}", fizzle.id);
                    let added = self.net.add(Transition {
                        id,
                        guards,
                        label,
                        ..(*fizzle).clone()
                    });
                    self.net.resolvers.entry(mark).or_default().push(added);
                }
            } else {
                guards.push(some_in(sym!("creatures:{}", kind.0)));
                self.net.add(Transition {
                    inputs: vec![t.inputs[0]],
                    guards,
                    provenance: t.provenance.with("declined", true),
                    ..Transition::new(
                        sym!("{}~{INDESTRUCTIBLE}", t.id),
                        "trigger",
                        t.side,
                        t.card,
                        label,
                    )
                });
            }
        }
        let mut all: Vec<Key> = printed
            .iter()
            .chain(flagged.keys())
            .copied()
            .collect::<Set<Key>>()
            .into_iter()
            .collect();
        all.sort_unstable();
        for (q, name) in all {
            let card = self.net.kinds[&(q, name)].card;
            let while_on = flagged
                .get(&(q, name))
                .and_then(|places| places.first())
                .map(|place| some_in(*place));
            for mark in ["swept", "doom", "fought"] {
                let place = sym!("{mark}:{q}:{name}");
                if self.net.has(place) {
                    self.net.add(Transition {
                        urgent: true,
                        priority: -1,
                        inputs: vec![(place, tok(place))],
                        guards: while_on
                            .into_iter()
                            .chain([Guard::ge(place, constant(1e-9))])
                            .collect(),
                        ..Transition::new(
                            sym!("{place}:{INDESTRUCTIBLE}"),
                            "sweep",
                            Some(q),
                            card,
                            sym!("{name} is indestructible"),
                        )
                    });
                }
            }
            let own = sym!("indestEot:{q}:{name}");
            if self.net.has(own) {
                let there = in_play_places(&self.net, q, name);
                let none = Guard::le(
                    there[0],
                    lin(
                        0.0,
                        there[1..].iter().map(|p| (-1.0, *p, false)),
                        -BIG_GUARD,
                    ),
                );
                self.net.add(Transition {
                    urgent: true,
                    guards: vec![some_in(own), none],
                    inputs: vec![(own, tok(own))],
                    ..Transition::new(
                        sym!("{own}:leaves"),
                        "clear",
                        Some(q),
                        card,
                        sym!("{name} is gone"),
                    )
                });
            }
        }
    }

    pub fn kind_in(&self, place: Sym) -> Option<Key> {
        if let Some(pair) = self.net.pairs.get(&place) {
            return Some(*pair);
        }
        let (zone, q, kind) = parts(place);
        let key: Key = (q.into(), kind.into());
        (place.matches(':').count() >= 2
            && (BATTLEFIELD_ZONES.contains(&zone) || matches!(zone, "struck" | "done"))
            && self.net.kinds.contains_key(&key))
        .then_some(key)
    }

    /// The creature kind a move destroys: a death of marked damage or of a pending destruction, a destroy or a damage
    /// spell's variant that takes its target away.
    pub fn destroyed(&self, t: &Transition) -> Option<Key> {
        if t.is("die") {
            let marked = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("dmg:") || p.starts_with("doom:"))?;
            return self.kind_in(sym!("bf:{}", rest_after(marked)));
        }
        if !matches!(t.told("effect").text(), "destroyPermanent" | "dealDamage")
            || t.told("regenerated").truthy()
            || t.told("fizzle").truthy()
        {
            return None;
        }
        let target = text_of(t.told("target"));
        t.inputs
            .iter()
            .filter_map(|(p, _)| self.kind_in(*p))
            .find(|k| {
                let (grave, died) = (sym!("gy:{}", k.0), sym!("creaturesDied:{}", k.0));
                let token = self.net.kinds[k].token;
                k.1 == target
                    && t.outputs.iter().any(|(p, _)| {
                        p.starts_with(grave.as_str()) || (token && p.starts_with(died.as_str()))
                    })
            })
    }

    /// "You may pay 2 life. If you don't, it enters tapped", "it enters tapped unless you control ..." (`own_entry`): each
    /// move that puts the card there tapped has a second one where it enters untapped, the life paid or the condition met,
    /// and its triggers that ask for that (`ready_etb`). Run once every move that puts a card onto the battlefield is made.
    pub fn own_entries(&mut self) {
        let asked: Map<Key, (Sym, Ir)> = self
            .definitions
            .iter()
            .flat_map(|(q, cards)| {
                cards
                    .iter()
                    .filter(|(_, d)| is_type(d, "Land".into()))
                    .filter_map(|(name, d)| Some(((*q, *name), own_entry(d)?)))
            })
            .collect();
        let mut read: Map<Key, Option<(Vec<Guard>, Vec<Guard>)>> = Map::default();
        for t in if asked.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            for (place, _) in &t.outputs {
                let (zone, q, name) = parts(*place);
                let (q, name): Key = (q.into(), name.into());
                let perms = sym!("perms:{q}");
                let Some((how, what)) = asked.get(&(q, name)).filter(|_| zone == "tapped") else {
                    continue;
                };
                if !t.outputs.iter().any(|(p, _)| *p == perms) || from_idle(&t.inputs, q, name) {
                    continue;
                }
                let life = *how == "life";
                let (tapped, ready) = if life {
                    (
                        vec![],
                        super::turn::life_payable(q, &[constant(number(what))]),
                    )
                } else {
                    if !read.contains_key(&(q, name)) {
                        let gates = self.condition_read(what, q, name, 0);
                        if gates.is_none() {
                            self.said("entersTapped:condition");
                        }
                        read.insert((q, name), gates);
                    }
                    let Some(found) = read[&(q, name)].clone() else {
                        continue;
                    };
                    found
                };
                let entered = sym!("bf:{q}:{name}");
                let mut outputs: Arcs = t
                    .outputs
                    .iter()
                    .map(|(p, x)| (if p == place { entered } else { *p }, *x))
                    .collect();
                if life {
                    outputs.push((sym!("lifeLost:{q}"), constant(number(what))));
                }
                for (index, entry, optional) in self
                    .ready_etb
                    .get(&sym!("{q}:{name}"))
                    .cloned()
                    .unwrap_or_default()
                {
                    outputs.push((
                        self.pending_enter(
                            q,
                            name,
                            &format!("ready{index}"),
                            &entry,
                            None,
                            optional,
                        ),
                        one(),
                    ));
                }
                self.net.add(Transition {
                    id: sym!("{}:untapped", t.id),
                    guards: t.guards.iter().copied().chain(ready).collect(),
                    outputs,
                    provenance: t.provenance.with("untapped", name),
                    ..(*t).clone()
                });
                let listed = self.at(t.id);
                listed.guards.extend(tapped);
                if life {
                    listed.tell("tapped", name);
                }
                break;
            }
        }
    }

    /// "This enters with a +1/+1 counter on it for each creature card in your graveyard": each move that puts it onto the
    /// battlefield puts as many as there are then, the cards the same move puts there (its costs) included, and itself when
    /// it comes from there. Run once every move that puts a card onto the battlefield is made.
    pub fn counted_entries(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (count, sign) in counted_entry(&definition) {
                    if !self.net.kinds.contains_key(&(side, name)) || !reads_places(&count) {
                        self.now_reading(side, name, -1);
                        self.said("entersWith:counters");
                        self.reading = None;
                        continue;
                    }
                    // a toughness under 1 is written 1 (`register_kind`): the counters are counted from the printed one
                    let fixed: f64 = counters_entered_with(&definition, true)
                        .iter()
                        .map(|(counter, n)| if *counter == "+1/+1" { *n } else { -*n })
                        .sum();
                    let live = self.net.kinds[&(side, name)].toughness;
                    let under = (printed_toughness(&definition) + fixed - live).min(0.0);
                    let amount = self.board_number(&count, side);
                    let base = amount.as_lin().map_or(0.0, |a| a.constant);
                    let (here, sign) = (idle(side, name), sign as f64);
                    let (perms, own) = (
                        sym!("perms:{side}"),
                        [sym!("gy:{side}"), sym!("gy:{side}:{name}")],
                    );
                    for t in self.net.transitions.all() {
                        if !t.outputs.iter().any(|(p, _)| here.contains(p))
                            || !t.outputs.iter().any(|(p, _)| *p == perms)
                            || t.inputs.iter().any(|(p, _)| here.contains(p))
                        {
                            continue;
                        }
                        let (mut added, mut gone) = (0.0, 0.0);
                        for (c, place, _) in terms_of(amount) {
                            for (_, w) in t
                                .outputs
                                .iter()
                                .filter(|(p, _)| *p == place && place.starts_with("gy:"))
                            {
                                added += c * w.constant().unwrap_or(0.0);
                            }
                            for (_, w) in t
                                .inputs
                                .iter()
                                .filter(|(p, _)| *p == place && !own.contains(p))
                            {
                                gone += c * w.constant().unwrap_or(0.0);
                            }
                        }
                        let held = base + added - gone;
                        let floor = if sign > 0.0 { 0.0 } else { -BIG_GUARD };
                        let size = |more: f64| {
                            lin(
                                sign * held + more,
                                terms_of(amount).map(|(c, p, h)| (sign * c, p, h)),
                                floor + more,
                            )
                        };
                        let counters = self.rule_place(
                            sym!("{}:{side}:{name}", if sign > 0.0 { "ctr" } else { "mctr" }),
                            side,
                        );
                        self.at(t.id).outputs.extend([
                            (sym!("boost:{side}:{name}"), size(0.0)),
                            (sym!("tough:{side}:{name}"), size(under)),
                            (counters, lin(held, terms_of(amount), 0.0)),
                        ]);
                    }
                }
            }
        }
    }

    /// A number `reads_places` accepts, as the board stands before the permanent is there.
    pub fn board_number(&mut self, count: &Ir, side: Sym) -> Expr {
        let kind = count.kind();
        let base = |n: Expr| n.as_lin().map_or(0.0, |n| n.constant);
        if kind == "integer" {
            return constant(number(count.get("value")));
        }
        if matches!(kind, "add" | "multiply" | "subtract") {
            let (left, right) = (
                self.board_number(count.get("left"), side),
                self.board_number(count.get("right"), side),
            );
            if kind == "multiply" {
                let (by, n) = if terms_of(left).next().is_none() {
                    (base(left), right)
                } else {
                    (base(right), left)
                };
                return lin(
                    by * base(n),
                    terms_of(n).map(|(c, p, h)| (by * c, p, h)),
                    0.0,
                );
            }
            let by = if kind == "subtract" { -1.0 } else { 1.0 };
            return lin(
                base(left) + by * base(right),
                terms_of(left).chain(terms_of(right).map(|(c, p, h)| (by * c, p, h))),
                0.0,
            );
        }
        let read = count.without(&["excludeSource"]);
        let found: Vec<Expr> = if kind == "countPermanents" || !count.get("allPlayers").truthy() {
            vec![self.quantity(&read, side)]
        } else {
            let each = read.with("allPlayers", false);
            self.net
                .players
                .clone()
                .into_iter()
                .map(|q| self.quantity(&each, q))
                .collect()
        };
        let sums: Vec<Expr> = found.into_iter().filter(|n| n.as_lin().is_some()).collect();
        lin(
            sums.iter().fold(0.0, |held, n| held + base(*n)),
            sums.iter().flat_map(|n| terms_of(*n)),
            0.0,
        )
    }

    /// "Creatures your opponents control enter tapped" (`permanentsEnterTapped`, CR 614.13): while a source is there
    /// (`entersTapped:`), what the filter accepts enters on its `tapped` place rather than ready or just arrived. A creature
    /// entering attacking keeps its place.
    pub fn enters_tapped(&mut self) {
        let mut reached: Map<Sym, Vec<Sym>> = Map::default();
        for (place, q, where_) in self.enter_tapped.clone() {
            let mut cards: Map<Sym, Ir> = self
                .cards_of(q)
                .into_iter()
                .filter(|(_, d)| !is_type(d, "Creature".into()))
                .collect();
            for ((side, kind), info) in self.net.kinds.iter() {
                if *side == q && !UNKNOWN_KINDS.contains(&kind.as_str()) {
                    cards.insert(*kind, self.card_def(q, info.card.unwrap_or(*kind)));
                }
            }
            for (name, definition) in &cards {
                let accepted = !where_.truthy()
                    || match self.net.kinds.get(&(q, *name)) {
                        Some(body) if definition.truthy() => {
                            self.kind_accepts(Some(definition), body, &where_)
                        }
                        _ => self.matches(definition, &where_),
                    };
                for zone in if accepted { &["bf", "new"][..] } else { &[] } {
                    let entered = sym!("{zone}:{q}:{name}");
                    if self.net.has(entered) {
                        reached.entry(entered).or_default().push(place);
                    }
                }
            }
        }
        for t in if reached.is_empty() {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            if t.is("clear")
                || t.is("pass")
                || !t.outputs.iter().any(|(p, _)| reached.contains_key(p))
            {
                continue;
            }
            let entering: Vec<Sym> = self
                .net
                .players
                .iter()
                .copied()
                .filter(|q| t.outputs.iter().any(|(p, _)| *p == sym!("perms:{q}")))
                .collect();
            let mut outputs = Arcs::new();
            for (p, w) in &t.outputs {
                let (_, q, name) = parts(*p);
                let (q, name): Key = (q.into(), name.into());
                let places = reached.get(p).filter(|_| {
                    entering.contains(&q)
                        && (!from_idle(&t.inputs, q, name) || t.told("picks").truthy())
                });
                let Some(places) = places else {
                    outputs.push((*p, *w));
                    continue;
                };
                outputs.push((
                    *p,
                    places.iter().fold(*w, |held, place| unless(*place, held)),
                ));
                outputs.push((sym!("tapped:{q}:{name}"), least(*w, while_(places))));
            }
            self.at(t.id).outputs = outputs;
        }
    }

    /// "Whenever a permanent enters tapped and under your control, untap it" (`untapped_entries`): each move that puts one
    /// there tapped asks for one untap per copy of the card (`untapOwed:side:kind`). Each resolves in its turn: between two,
    /// the permanent may be tapped again for its mana, but no land is played, nothing is cast at sorcery speed and no step
    /// ends. Run once every entry's zone is known.
    pub fn untaps_entered(&mut self) {
        for side in self.net.players.clone() {
            let sources: Vec<(Sym, i64)> = self
                .untapped_entries
                .iter()
                .filter(|(q, ..)| *q == side)
                .map(|(_, name, index)| (*name, *index))
                .collect();
            let Some((name, index)) = sources.first().copied() else {
                continue;
            };
            let each: Vec<Expr> = sources
                .iter()
                .map(|(name, _)| self.on_battlefield(side, *name))
                .collect();
            let present = lin(0.0, each.into_iter().flat_map(terms_of), 0.0);
            let mut owed: Map<Sym, Sym> = Map::default();
            let perms = sym!("perms:{side}");
            for t in self.net.transitions.all() {
                if !t.outputs.iter().any(|(p, _)| *p == perms) {
                    continue;
                }
                for (p, w) in &t.outputs {
                    let (zone, q, kind) = parts(*p);
                    let kind: Sym = kind.into();
                    if zone != "tapped"
                        || side != *q
                        || p.matches(':').count() < 2
                        || (from_idle(&t.inputs, side, kind) && !t.told("picks").truthy())
                    {
                        continue;
                    }
                    let place = self.rule_place(sym!("untapOwed:{side}:{kind}"), side);
                    owed.insert(kind, place);
                    self.at(t.id)
                        .outputs
                        .push((place, least(present, wherever(*w))));
                }
            }
            let mut waits: Vec<Sym> = owed.values().copied().collect();
            waits.sort_unstable();
            let waits: Vec<Guard> = waits.into_iter().map(waits_for).collect();
            let window = sorcery_window(&side);
            for id in if waits.is_empty() {
                vec![]
            } else {
                self.net.transitions.ids()
            } {
                let t = self.net.transitions.need(id);
                let slow = || {
                    PRIORITY_MOVES.contains(&t.kind.as_str())
                        && t.reads.iter().any(|(p, _)| *p == window)
                };
                if t.is("pass") || (t.of(&side) && (t.is("land") || slow())) {
                    self.at(id).guards.extend(&waits);
                }
            }
            owed.sort_keys();
            for (kind, place) in owed {
                let sick = self
                    .net
                    .kinds
                    .get(&(side, kind))
                    .is_some_and(|body| !body.keywords.has("haste"));
                let there = least(one(), tok(sym!("tapped:{side}:{kind}")));
                let ready = self.net.place(
                    sym!("{}:{side}:{kind}", if sick { "new" } else { "bf" }),
                    "card",
                    Some(side),
                );
                self.net.add(Transition {
                    inputs: vec![(place, one()), (sym!("tapped:{side}:{kind}"), there)], outputs: vec![(ready, there)],
                    provenance: ir!({"card": name, "ability": index, "path": sym!("rules[{index}]"), "owes": place}),
                    ..Transition::new(sym!("trigger:{side}:{name}:{index}:{kind}"), "trigger", Some(side), Some(name), sym!("{name} untaps {kind}"))
                });
            }
        }
    }

    /// Annihilator N (CR 702.86a): as it attacks, the defending player sacrifices N permanents, their choice, before blocks
    /// (`annihilated:side`, N per attacker; a trigger first when a player may counter it). Everything but the other attacks
    /// waits. A creature kind and zone, or another card, per move; in one order of them (`annihilatedAt:`), since they leave
    /// together.
    pub fn annihilators(&mut self) {
        let mut asked: Vec<Sym> = Vec::new();
        let mut waiting: Map<Sym, Vec<Sym>> = Map::default();
        for t in self.net.transitions.all() {
            if !t.is("attack") || t.id.matches(':').count() < 2 {
                continue;
            }
            let (side, kind): Key = (who(t.side), parts(t.id).2.into());
            let Some(info) = self
                .net
                .kinds
                .get(&(side, kind))
                .filter(|info| !info.blank && !info.token)
            else {
                continue;
            };
            let count = keyword_abilities(&self.definition_of(side, kind, info))
                .iter()
                .filter(|a| a.kind() == "annihilator")
                .fold(0.0, |held, a| held + number(a.get("quantity").get("value")));
            if count != 0.0 {
                let foe: Sym = crate::cards::graph::other(side);
                let place = self.rule_place(sym!("annihilated:{foe}"), foe);
                if self.ability_counters.is_empty() {
                    self.at(t.id).outputs.push((place, constant(count)));
                } else {
                    // a triggered ability, which a player may counter: it resolves once no permanent is owed for another
                    let trig = self.net.place(
                        sym!("trig:{side}:{kind}:annihilator"),
                        "trigger",
                        Some(side),
                    );
                    self.at(t.id).outputs.push((trig, one()));
                    let id = sym!("trigger:{side}:{kind}:annihilator");
                    if !self.net.transitions.contains(id) {
                        self.net.add(Transition {
                            urgent: true,
                            guards: vec![waits_for(place)],
                            inputs: vec![(trig, one())],
                            outputs: vec![(place, constant(count))],
                            provenance: ir!({"card": kind, "keyword": "annihilator"}),
                            ..Transition::new(
                                id,
                                "trigger",
                                Some(side),
                                Some(kind),
                                sym!("{kind}'s annihilator resolves"),
                            )
                        });
                        waiting.insert(trig, vec![id]);
                    }
                }
                if !asked.contains(&foe) {
                    asked.push(foe);
                }
            }
        }
        asked.sort_unstable();
        for side in asked {
            let owed = sym!("annihilated:{side}");
            let base = Transition {
                inputs: vec![(owed, one())],
                provenance: ir!({"edict": true, "owes": owed}),
                ..Transition::new(
                    owed,
                    "sacrifice",
                    Some(side),
                    None,
                    sym!("{side} sacrifices a permanent"),
                )
            };
            for t in self.net.transitions.all() {
                if !t.urgent && !t.is("attack") {
                    self.at(t.id).guards.push(waits_for(owed));
                }
            }
            let mut cards = self.own_card_sacrifices(&base, side, "".into(), &Ir::Null, false);
            for t in &mut cards {
                t.inputs.push((sym!("perms:{side}"), one()));
            }
            let mut moves = self.own_sacrifices(&base, side, "".into(), &Ir::Null, false, false);
            moves.extend(cards);
            moves.retain(|m| m.inputs.iter().all(|(p, _)| self.net.has(*p)));
            let before: Vec<Sym> = (0..moves.len())
                .map(|n| self.rule_place(sym!("annihilatedAt:{side}:{n}"), side))
                .collect();
            // (the next trigger resolves with the order of the last one's sacrifices cleared)
            for id in waiting.values().flatten() {
                let resolves = self.at(*id);
                if resolves.outputs.iter().any(|(p, _)| *p == owed) {
                    let cleared = before.iter().map(|turn| waits_for(*turn));
                    resolves.guards.extend(cleared);
                }
            }
            let taken: Vec<Sym> = moves
                .iter()
                .map(|m| {
                    m.inputs
                        .iter()
                        .map(|(p, _)| *p)
                        .find(|p| SACRIFICE_ZONES.contains(&parts(*p).0))
                        .expect("a permanent")
                })
                .collect();
            for (n, mut t) in moves.into_iter().enumerate() {
                t.outputs.push((before[n], one()));
                // what is left to choose from, this one and those after it, covers what is still owed
                t.guards
                    .extend(before[n + 1..].iter().map(|turn| waits_for(*turn)));
                t.guards.push(
                    Guard::le(
                        owed,
                        lin(0.0, taken[n..].iter().map(|p| (1.0, *p, false)), 0.0),
                    )
                    .family(Family::Order),
                );
                self.net.add(t);
            }
            self.net.add(Transition {
                urgent: true,
                guards: vec![Guard::ge(
                    owed,
                    lin(1.0, taken.iter().map(|p| (1.0, *p, false)), 0.0),
                )],
                inputs: vec![(owed, one())],
                ..Transition::new(
                    sym!("{owed}:none"),
                    "clear",
                    Some(side),
                    None,
                    sym!("{side} has nothing left to sacrifice"),
                )
            });
            for turn in &before {
                self.net.add(Transition {
                    urgent: true,
                    guards: vec![none_in(owed), some_in(*turn)],
                    resets: before.clone(),
                    ..Transition::new(
                        sym!("{turn}:done"),
                        "clear",
                        Some(side),
                        None,
                        sym!("{side}'s sacrifices are made"),
                    )
                });
            }
        }
        self.counter_waiting(waiting);
    }

    /// What a trigger untaps ("whenever you cast a green spell, you may untap this creature", "untap target creature"): the
    /// tapped ones are ready again. One that attacks stays in its combat place. With nothing tapped, the trigger resolves
    /// and does nothing (CR 608.2). Run once every trigger is built, before the forced ones are told apart.
    pub fn triggered_untaps(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let found = own_untaps(rule);
                    let either = untap_chosen(rule).is_some(); // (its tapping has its moves; its entering waits)
                    let (base, place) = (
                        sym!("trigger:{side}:{name}:{index}"),
                        sym!("trig:{side}:{name}:{index}"),
                    );
                    if found.is_empty()
                        || (rule.get("event").kind() == "enterBattlefield"
                            && !either
                            && !self.entry_feeds(side, name, rule, place))
                        || !self.net.has(place)
                    {
                        continue;
                    }
                    let mut moves: Vec<Sym> = self
                        .net
                        .transitions
                        .iter()
                        .filter(|(i, t)| {
                            *i == base
                                || (i
                                    .strip_prefix(base.as_str())
                                    .is_some_and(|rest| rest.starts_with([':', '@', '#']))
                                    && t.is("trigger")
                                    && !t.told("declined").truthy())
                        })
                        .map(|(i, _)| i)
                        .collect();
                    if either {
                        moves.retain(|i| *i == base);
                    }
                    if moves.iter().any(|i| {
                        i.strip_prefix(base.as_str())
                            .is_some_and(|rest| rest.starts_with(['@', '#']))
                    }) && found
                        .iter()
                        .any(|e| e.get("permanent").kind() == "chosenTarget")
                    {
                        self.now_reading(side, name, index as i64);
                        self.said("untap:withTarget"); // (another effect chose the target already)
                        self.reading = None;
                        continue;
                    }
                    if moves.is_empty() {
                        // (a trigger that does nothing else was not there)
                        moves.push(self.net.add(Transition {
                            inputs: vec![(place, one())],
                            provenance: ir!({"card": name, "ability": index, "path": sym!("rules[{index}].effects")}),
                            ..Transition::new(base, "trigger", Some(side), Some(name), sym!("{name} trigger"))
                        }));
                    }
                    // nothing to choose: which of its moves is taken depends on the board alone (`forced_triggers`)
                    let forced = moves.len() == 1
                        && !rule
                            .get("effects")
                            .items()
                            .iter()
                            .any(|e| e.kind() == "optionalEffects")
                        && found.iter().all(|e| {
                            matches!(
                                e.get("permanent").or(e.get("objects")).kind(),
                                "self" | "eachPermanent" | "decisionResult"
                            )
                        });
                    self.now_reading(side, name, index as i64);
                    for effect in &found {
                        moves = moves
                            .into_iter()
                            .flat_map(|t| self.untapping(t, side, name, rule, effect))
                            .collect();
                    }
                    self.reading = None;
                    for id in if forced { moves } else { vec![] } {
                        self.at(id).urgent = true;
                    }
                }
            }
        }
    }

    /// The own enter trigger of `name` that only untaps ("when this enters, untap up to five lands"): each move that puts it
    /// onto the battlefield feeds it, one that casts it only for "if you cast it".
    pub fn entry_feeds(&mut self, side: Sym, name: Sym, rule: &Ir, place: Sym) -> bool {
        let cast_only = rule.get("condition").kind() == "wasCast";
        if rule.get("event").get("object").kind() != "self"
            || (!rule.get("condition").is_null() && !cast_only)
            || effects_done(rule).iter().any(|e| {
                !matches!(
                    e.kind(),
                    "untapPermanent" | "untapPermanents" | "choosePermanents"
                )
            })
        {
            self.said("untap:entering");
            return false;
        }
        let land = is_type(&self.definitions[&side][&name], "Land".into());
        let (quiet, always) = self.quiet_places(side, name, side, land);
        let fed = lin(1.0, quiet.iter().map(|q| (-BIG_GUARD, *q, false)), 0.0);
        let (here, perms) = (idle(side, name), sym!("perms:{side}"));
        for t in if always {
            vec![]
        } else {
            self.net.transitions.all()
        } {
            if (t.is("cast") || !cast_only)
                && t.outputs.iter().any(|(p, _)| *p == perms)
                && t.outputs.iter().any(|(p, _)| here.contains(p))
                && !t.inputs.iter().any(|(p, _)| here.contains(p))
            {
                let place = self
                    .net
                    .place_as(place, "event", Some(side), "enters", true);
                self.at(t.id).outputs.push((place, fed));
            }
        }
        true
    }

    /// The move with what `effect` untaps: a variant for each permanent it may be, and the move itself when none is tapped.
    pub fn untapping(&mut self, id: Sym, side: Sym, name: Sym, rule: &Ir, effect: &Ir) -> Vec<Sym> {
        let what = effect.get("permanent").or(effect.get("objects"));
        let owner = what.get("player").or(what.get("controller")).kind();
        if matches!(what.kind(), "eachPermanent" | "permanents")
            && matches!(owner, "controllerOf" | "you")
        {
            let mut every = self.tappable(side, what.get("where"));
            every.retain(|k| {
                !(what.get("excludeSource").truthy() && self.card_of_kind(side, *k) == name)
            });
            if every.is_empty() {
                self.said("untap:noTarget");
            }
            self.at(id).transfers.extend(
                every
                    .iter()
                    .map(|k| (sym!("tapped:{side}:{k}"), sym!("bf:{side}:{k}"))),
            );
            return vec![id];
        }
        let mut kinds;
        if what.kind() == "self" {
            kinds = self.tappable(side, &Ir::Null);
            kinds.retain(|k| self.card_of_kind(side, *k) == name);
        } else if what.kind() == "chosenTarget" {
            let decisions = rule.get("declaration").get("decisions").items();
            let candidates = decisions
                .iter()
                .find(|d| d.get("id") == what.get("id"))
                .map_or(Ir::Null, |d| d.get("candidates").clone());
            if candidates.get("controller").kind() == "opponentsOf"
                || candidates.kind() != "permanents"
            {
                self.said("untap:target");
                return vec![id];
            }
            kinds = self.tappable(side, candidates.get("where"));
            kinds.retain(|k| {
                !(candidates.get("excludeSource").truthy() && self.card_of_kind(side, *k) == name)
            });
        } else {
            let chosen = if what.kind() == "decisionResult" {
                self.land_untaps(side, &Ir::map([("effects", Ir::list(effects_done(rule)))]))
            } else {
                vec![]
            };
            if chosen.is_empty() {
                self.said(sym!("untap:{}", text_of(what.get("kind"))));
            } else if !self.at(id).outputs.iter().any(|(p, _)| *p == chosen[0].0) {
                self.at(id).outputs.extend(chosen);
                self.add_land_untaps(Some(side));
            }
            return vec![id];
        }
        let t = self.net.transitions.need(id);
        let mut out = vec![id];
        for kind in &kinds {
            let ready = self.net.place(sym!("bf:{side}:{kind}"), "card", Some(side));
            let mut v = Transition {
                id: sym!("{id}^{kind}"),
                label: sym!("{}, untapping {kind}", t.label),
                ..(*t).clone()
            };
            v.inputs.push((sym!("tapped:{side}:{kind}"), one()));
            v.outputs.push((ready, one()));
            v.tell("untaps", *kind);
            if untap_chosen(rule).is_some() {
                // (told apart from the moves that tap the same target)
                v.tell("target", *kind);
                v.tell("effect", "untapPermanent");
            }
            out.push(self.net.add(v));
        }
        if what.kind() == "self" {
            self.at(id)
                .guards
                .extend(kinds.iter().map(|k| none_in(sym!("tapped:{side}:{k}"))));
        }
        out
    }

    pub fn card_of_kind(&self, side: Sym, kind: Sym) -> Sym {
        self.net
            .kinds
            .get(&(side, kind))
            .and_then(|info| info.card)
            .unwrap_or(kind)
    }

    /// The kinds and cards of `side`'s that have a tapped place and that the filter accepts (Null: every one).
    pub fn tappable(&self, side: Sym, where_: &Ir) -> Vec<Sym> {
        let start = sym!("tapped:{side}:");
        let mut found = Vec::new();
        for place in self.net.places_from(&start) {
            let kind: Sym = place.as_str()[start.len()..].into();
            if UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            let accepted = !where_.truthy()
                || match self.net.kinds.get(&(side, kind)) {
                    Some(info) => {
                        self.kind_accepts(Some(&self.definition_of(side, kind, info)), info, where_)
                    }
                    None => self
                        .defined(side, kind)
                        .is_some_and(|definition| self.matches(definition, where_)),
                };
            if accepted {
                found.push(kind);
            }
        }
        found
    }

    /// "As long as you have one or fewer cards in hand, if you would draw one or more cards, you draw that many cards plus one
    /// instead" (`more_drawn`, CR 614.11): every request to draw asks for one more, the hand counted as the request is made
    /// (what the move takes from it and puts into it included). Run last.
    pub fn draws_replaced(&mut self) {
        for (side, name, more, most) in self.more_drawn.clone() {
            let (request, hand, idle) = (
                sym!("drawReq:{side}"),
                sym!("hand:{side}"),
                idle(side, name),
            );
            for t in self.net.transitions.all() {
                let Some((_, asked)) = t
                    .outputs
                    .iter()
                    .find(|(p, _)| *p == request)
                    .filter(|_| !t.takes(request))
                else {
                    continue;
                };
                let here = self.on_battlefield(side, name);
                let arriving = sure(&t.outputs, |p| idle.contains(&p));
                let held = sure(&t.outputs, |p| p == hand) - sure(&t.inputs, |p| p == hand);
                let small = lin(
                    BIG_GUARD * (most + 1.0 - held),
                    [(-BIG_GUARD, hand, false)],
                    0.0,
                );
                let base = here.as_lin().map_or(0.0, |h| h.constant);
                let again = lin(
                    more * (base + arriving),
                    terms_of(here).map(|(c, p, h)| (more * c, p, h)),
                    0.0,
                );
                self.at(t.id)
                    .outputs
                    .push((request, least(least(again, small), wherever(*asked))));
            }
        }
    }

    /// How many creatures of a card attacked this turn (`attackedThisTurn:`), for a condition that asks it of its own source:
    /// each declared attack counts, from a turn's start. Its copies are not told apart: after one attacked, one that stayed
    /// home passes for it. Run once every move is built.
    pub fn own_attacks_counted(&mut self) {
        let asked: Vec<Sym> = self
            .net
            .places
            .keys()
            .copied()
            .filter(|p| p.starts_with("attackedThisTurn:"))
            .collect();
        if asked.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            let place = sym!("attackedThisTurn:{}:{}", who(t.side), who(t.card));
            if t.is("attack") && self.net.has(place) {
                self.at(t.id).outputs.push((place, one()));
            } else if t.resets.iter().any(|p| p.starts_with("attacked:")) {
                self.at(t.id).resets.extend(&asked);
            }
        }
    }

    /// "If a card was put into exile this turn" (`cardEnteredExile`): every move that puts cards into exile counts them
    /// (`exiledThisTurn`, reset as a turn starts), one that returns at once included. Only when a rule reads it.
    pub fn exiles_counted(&mut self) {
        let counted: Sym = "exiledThisTurn".into();
        if !self.net.has(counted) {
            return;
        }
        let zones: Vec<Sym> = self.net.players.iter().map(|q| sym!("exile:{q}")).collect();
        for t in self.net.transitions.all() {
            let mut put: Vec<Expr> = t
                .outputs
                .iter()
                .filter(|(p, _)| zones.contains(p))
                .map(|(_, w)| *w)
                .collect();
            put.extend(
                t.transfers
                    .iter()
                    .filter(|(_, b)| zones.contains(b))
                    .map(|(a, _)| tok(*a)),
            );
            if put.is_empty()
                && t.told("effect").text() == "exilePermanent"
                && t.told("picks").truthy()
            {
                put.push(one());
            }
            if !put.is_empty() {
                self.at(t.id)
                    .outputs
                    .extend(put.into_iter().map(|w| (counted, w)));
            }
        }
    }
}

impl Builder {
    /// `weight`, and nothing while the cards that would go to `q`'s graveyard are exiled instead, by a permanent (`gyExile`)
    /// or for the turn (`gyExileEot`): the event is the exile, nothing reached the graveyard and nothing died (CR 614.6,
    /// 700.4). The net still moves the card there and on (`exile_instead`); what watches for the event reads this.
    pub fn if_it_arrives(&self, q: Sym, weight: Expr) -> Expr {
        [sym!("gyExile:{q}"), sym!("gyExileEot:{q}")]
            .into_iter()
            .filter(|mark| self.net.has(*mark))
            .fold(weight, |weight, mark| unless(mark, weight))
    }

    /// "If three or more cards were put into an opponent's graveyard this turn" (`cardsEnteredGraveyard`): every move that
    /// puts cards into a player's graveyard counts them (`gyArrived`, reset as a turn starts), but those a replacement
    /// exiles instead (CR 614.6, `gyExile`). Only when a rule reads it.
    pub fn graveyards_counted(&mut self) {
        for q in self.net.players.clone() {
            let (counted, yard) = (sym!("gyArrived:{q}"), sym!("gy:{q}"));
            if !self.net.has(counted) {
                continue;
            }
            for t in self.net.transitions.all() {
                let put: Vec<Expr> = t
                    .outputs
                    .iter()
                    .filter(|(p, _)| *p == yard)
                    .map(|(_, w)| *w)
                    .chain(
                        t.transfers
                            .iter()
                            .filter(|(_, b)| *b == yard)
                            .map(|(a, _)| tok(*a)),
                    )
                    .map(|w| self.if_it_arrives(q, w))
                    .collect();
                if !put.is_empty() {
                    let put = put.into_iter().map(|w| (counted, w));
                    self.at(t.id).outputs.extend(put);
                }
            }
        }
    }
}

/// Without bound where a weight is one or more, 0 where it is 0.
pub fn wherever(weight: Expr) -> Expr {
    match weight.node() {
        Node::Least(a, b) => least(wherever(*a), wherever(*b)),
        Node::Unless(place, inner) => unless(*place, wherever(*inner)),
        Node::Lin(sum) => lin(
            BIG_GUARD * sum.constant,
            terms_of(weight).map(|(c, p, h)| (BIG_GUARD * c, p, h)),
            0.0,
        ),
    }
}

/// Without bound while one of these places holds a token, 0 otherwise (Python's `_while`).
pub fn while_(places: &[Sym]) -> Expr {
    lin(0.0, places.iter().map(|p| (BIG_GUARD, *p, false)), 0.0)
}

/// A count of what a sweep takes, less the places it spares.
pub fn without(weight: Expr, spared: &Set<Sym>) -> Expr {
    match weight.as_lin() {
        Some(sum) if !sum.terms.is_empty() => lin(
            sum.constant,
            terms_of(weight).filter(|(_, p, _)| !spared.contains(p)),
            sum.floor,
        ),
        _ => weight,
    }
}
