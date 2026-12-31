//! Port of `petri_combat.py`: attacks, blocks, damage and the deaths it causes; and the small helpers lot B's
//! files share (`one`, `tok`, `rest_of`).

use crate::kinds::{
    ALL_MUST_BLOCK, BLOCKS_ONLY_FLYERS, COUNTER_DAMAGE, DESTROYS_DAMAGED, Keywords, LIFE_ON_DAMAGE,
    MUST_BE_BLOCKED, PROTECTION, STILLED, attack_power, owner_of, power_of, protects,
    toughness_left, toughness_of,
};
use crate::net::count;
use crate::pynum::pymax;
use crate::zones::{BATTLEFIELD_ZONES, COMBAT_SCRATCH, phase_place};
use crate::{
    Arcs, Expr, Family, Guard, Kind, Map, PetriNet, Sym, Transition, constant, ir, least, lin, sym,
    tokens,
};

/// The suffix of the pass out of declare blockers into the first-strike damage step.
pub const FIRST_STRIKE_PASS: &str = "#firstStrike";

/// `const(1)`.
pub fn one() -> Expr {
    constant(1.0)
}
/// `tokens(place)`.
pub fn tok(place: impl Into<Sym>) -> Expr {
    tokens(place.into(), 1.0)
}
/// `place.split(':', 2)[2]`.
pub fn rest_of(place: Sym) -> &'static str {
    place.as_str().splitn(3, ':').nth(2).unwrap_or_default()
}
/// `place.split(':', 1)[1]`: what follows the first `:` of a place.
pub fn rest_after(place: Sym) -> &'static str {
    place.as_str().split_once(':').map_or("", |(_, rest)| rest)
}
/// The terms of a plain count, to build another one from them.
pub fn terms_of(weight: Expr) -> impl Iterator<Item = (f64, Sym, bool)> {
    weight
        .as_lin()
        .expect("a plain count")
        .terms
        .iter()
        .map(|t| (t.coef, t.place, t.harmful))
}
/// `Counter(names).items()`.
fn counted(names: &[Sym]) -> Map<Sym, f64> {
    let mut out: Map<Sym, f64> = Map::default();
    names
        .iter()
        .for_each(|b| *out.entry(*b).or_insert(0.0) += 1.0);
    out
}

/// `first_strikers_in_combat`: the places that hold a first or double striker in combat.
pub fn first_strikers_in_combat(net: &PetriNet) -> Vec<Sym> {
    let early = |k: &Kind| k.keywords.has("firstStrike") || k.keywords.has("doubleStrike");
    let mut out: Vec<Sym> = vec![];
    for ((side, kind), _) in net.kinds.iter().filter(|(_, info)| early(info)) {
        out.extend(
            [sym!("atk:{side}:{kind}"), sym!("blocking:{side}:{kind}")]
                .into_iter()
                .filter(|p| net.has(*p)),
        );
    }
    out.extend(
        net.pairs
            .iter()
            .filter(|(_, key)| early(&net.kinds[*key]))
            .map(|(place, _)| *place),
    );
    out.sort();
    out.dedup();
    out
}

/// `defender_of`: who a player's creatures attack, the next player.
pub fn defender_of(net: &PetriNet, player: Sym) -> Sym {
    let index = net
        .players
        .iter()
        .position(|p| *p == player)
        .expect("a player of the net");
    net.players[(index + 1) % net.players.len()]
}

/// `_gains_life`: its damage adds to its controller's life.
pub fn gains_life(keywords: &Keywords) -> bool {
    keywords.has("lifelink") || keywords.has(LIFE_ON_DAMAGE)
}

/// `_doom`: the pending destruction a striker with `DESTROYS_DAMAGED` leaves the creature it damages.
pub fn doom(net: &mut PetriNet, q: Sym, kind: Sym, dealt: Expr, keywords: &Keywords) -> Arcs {
    if !keywords.has(DESTROYS_DAMAGED) {
        return vec![];
    }
    vec![(
        net.place(sym!("doom:{q}:{kind}"), "rule", Some(q)),
        least(one(), dealt),
    )]
}

/// `_strike_steps`.
pub fn strike_steps(keywords: &Keywords) -> Vec<Sym> {
    if keywords.has("doubleStrike") {
        vec!["firstStrikeDamage".into(), "combatDamage".into()]
    } else if keywords.has("firstStrike") {
        vec!["firstStrikeDamage".into()]
    } else {
        vec!["combatDamage".into()]
    }
}

/// `_can_block`. (A creature stopped as it attacked has no other combat this turn.)
pub fn can_block(attacker: &Kind, blocker: &Kind) -> bool {
    let (a, b) = (&attacker.keywords, &blocker.keywords);
    if a.has("unblockable")
        || b.has("cantBlock")
        || b.has(STILLED)
        || (b.has(BLOCKS_ONLY_FLYERS) && !a.has("flying"))
    {
        return false;
    }
    if a.has("shadow") != b.has("shadow") {
        return false; // shadow blocks shadow only, and only it does (CR 702.28b)
    }
    if protected(attacker, blocker) {
        return false; // protection from a colour of the blocker's (CR 702.16f)
    }
    !a.has("flying") || b.has("flying") || b.has("reach")
}

/// Whether a creature has protection from a colour of the source's, or from its having none: that source's damage to it is
/// prevented (CR 702.16e). A source whose colours the net does not know is not protected from.
pub fn protected(creature: &Kind, source: &Kind) -> bool {
    let colors = source.colors.as_ref();
    colors.is_some_and(|held| protects(&creature.keywords, held.iter().map(|c| c.as_str())))
}

/// `b` may not block `a`, but may have blocked it before `a` was given protection from its colour: the attacker stays
/// blocked. It had the other keywords it has now: one with flying was not blocked by a creature that could block it without
/// (given flying once blocked, it stays blocked too, CR 509.1h: no net holds that, `Builder::blocked_grants` says it).
/// Only for the kinds of the proof (`Builder::written`): a model kind is blocked by both (`shields`).
fn blocked_before(net: &PetriNet, p: Sym, a: &Kind, b: &Kind) -> bool {
    let plain = |info: &Kind| -> Keywords {
        let held = info.keywords.iter();
        held.filter(|k| !k.starts_with(PROTECTION)).collect()
    };
    net.written
        && protected(a, b)
        && a.parents
            .iter()
            .filter_map(|parent| net.kinds.get(&(p, *parent)))
            .any(|before| plain(before) == plain(a) && can_block(before, b))
}

/// `block_requirements`: the declare-blockers step of `p`'s combat ends only once each attacker that must be
/// blocked if able is blocked, or no creature that could still block it is left (CR 509.1c).
pub fn block_requirements(net: &PetriNet, p: Sym) -> Vec<Guard> {
    let q = defender_of(net, p);
    let big = 1e6;
    let mut out = vec![];
    for ((side, a), info) in net.kinds.iter() {
        let has = |k: &str| info.keywords.has(k);
        if *side != p || !MUST_BE_BLOCKED.iter().any(|k| has(k)) || has("cantAttack") {
            continue;
        }
        let (menace, alone) = (has("menace"), has("maxOneBlocker"));
        if menace && alone {
            continue; // it can't be blocked
        }
        let able: Vec<Sym> = net
            .kinds
            .iter()
            .filter(|((side, _), b)| *side == q && can_block(info, b))
            .map(|((_, b), _)| *b)
            .collect();
        if able.is_empty() {
            continue;
        }
        let need = if menace { 2.0 } else { 1.0 };
        out.push(
            Guard::le(
                sym!("atk:{p}:{a}"),
                lin(
                    need * big,
                    able.iter().map(|b| (-big, sym!("bf:{q}:{b}"), false)),
                    0.0,
                ),
            )
            .family(Family::Order),
        );
        // every able creature joins the block: not when no more than one creature may block it
        if has(ALL_MUST_BLOCK)
            && !alone
            && !net
                .counter_grants
                .get(&p)
                .is_some_and(|held| held.iter().any(|(keyword, _)| *keyword == "maxOneBlocker"))
        {
            let blocked = lin(big, [(-big, sym!("blockedKind:{p}:{a}"), false)], 0.0);
            out.extend(
                able.iter()
                    .map(|b| Guard::le(sym!("bf:{q}:{b}"), blocked).family(Family::Order)),
            );
        }
    }
    out
}

/// `shielded`: damage dealt to `recipient`, less what its prevention statics take off each (CR 615.7).
pub fn shielded(
    net: &mut PetriNet,
    amount: Expr,
    recipient: Sym,
    source: Sym,
    combat: bool,
) -> Expr {
    let places: Vec<Sym> = net
        .shields
        .get(&(recipient, source))
        .into_iter()
        .flatten()
        .filter(|(_, combat_only)| combat || !combat_only)
        .map(|(place, _)| *place)
        .collect();
    if places.is_empty() {
        return amount;
    }
    let Some(plain) = amount.as_lin() else {
        count(&mut net.unclassified, "replaceDamage:amountNotLinear");
        return amount;
    };
    lin(
        plain.constant,
        terms_of(amount).chain(places.into_iter().map(|p| (-1.0, p, false))),
        pymax(0.0, plain.floor),
    )
}

/// `add_combat`: combat as tokens of creature kinds.
pub fn add_combat(net: &mut PetriNet) {
    let kinds = net.kinds.clone();
    for (&(p, a), info) in kinds.iter() {
        let has = |k: &str| info.keywords.has(k);
        if has("cantAttack") {
            continue; // it can't attack (an Aura's "enchanted creature can't attack")
        }
        if info.blank && !info.may_attack.unwrap_or(true) {
            // blanked by an attack trigger while its controller defends: it only blocks
            add_blocking_deaths(net, p, a, info);
            continue;
        }
        let q = defender_of(net, p);
        let power = attack_power(net, p, a, info);
        net.add(Transition {
            batch: true,
            inputs: vec![(sym!("bf:{p}:{a}"), one()), (sym!("attacks:{p}"), one())],
            reads: vec![(phase_place(&p, "declareAttackers"), one())],
            outputs: vec![(sym!("atk:{p}:{a}"), one()), (sym!("attacked:{p}"), one())],
            ..Transition::new(
                sym!("attack:{p}:{a}"),
                "attack",
                Some(p),
                info.card,
                sym!("{p} attacks with {a}"),
            )
        });
        let steps = strike_steps(&info.keywords);
        // (one that deals no combat damage stays where it is)
        let hits = if has(STILLED) { &[][..] } else { &steps[..] };
        for (i, step) in hits.iter().enumerate() {
            let source = if i == 0 {
                sym!("atk:{p}:{a}")
            } else {
                sym!("struck:{p}:{a}")
            };
            let target = if i < steps.len() - 1 {
                sym!("struck:{p}:{a}")
            } else {
                sym!("done:{p}:{a}")
            };
            let hit = shielded(net, power, q, p, true);
            net.add(Transition {
                batch: true,
                urgent: true,
                priority: 1,
                inputs: vec![(source, one())],
                reads: vec![(phase_place(&p, step), one())],
                outputs: [
                    (target, one()),
                    (player_damage(&info.keywords, q), hit),
                    (sym!("unblockedHits:{p}"), one()),
                ]
                .into_iter()
                .chain(gains_life(&info.keywords).then(|| (sym!("lifeGained:{p}"), power)))
                .collect(),
                ..Transition::new(
                    sym!("hit:{p}:{a}:{step}"),
                    "hit",
                    Some(p),
                    info.card,
                    sym!("{a} hits {q} ({step})"),
                )
            });
        }
        let blockers: Vec<(Sym, &Kind)> = kinds
            .iter()
            .filter(|((side, _), b)| {
                *side == q && (can_block(info, b) || blocked_before(net, p, info, b))
            })
            .map(|((_, b), i)| (*b, i))
            .collect();
        let alone = has("maxOneBlocker"); // it can't be blocked by more than one creature
        // the same, given while the kind has a +1/+1 counter and the source is there
        let big = 1e6;
        let sources: Vec<Sym> = net
            .counter_grants
            .get(&p)
            .into_iter()
            .flatten()
            .filter(|(keyword, _)| *keyword == "maxOneBlocker")
            .map(|(_, source)| *source)
            .collect();
        let one_if: Vec<Guard> = sources
            .into_iter()
            .map(|source| {
                Guard::le(
                    net.place(sym!("ctr:{p}:{a}"), "rule", Some(p)),
                    lin(
                        big,
                        BATTLEFIELD_ZONES
                            .iter()
                            .map(|z| (-big, sym!("{z}:{p}:{source}"), false)),
                        -1e9,
                    ),
                )
            })
            .collect();
        let mut groups: Vec<Vec<(Sym, &Kind)>> = vec![];
        if has("menace") && alone {
            // two blockers needed, one allowed: it can't be blocked
        } else if has("menace") {
            for (x, first) in blockers.iter().enumerate() {
                groups.extend(blockers[x..].iter().map(|second| vec![*first, *second]));
            }
        } else {
            groups = blockers.iter().map(|b| vec![*b]).collect();
        }
        for group in groups {
            let (names, infos): (Vec<Sym>, Vec<&Kind>) = group.into_iter().unzip();
            add_blocked_pair(net, p, a, info, q, &names, &infos, power, &steps);
        }
        if !alone {
            for (b, binfo) in &blockers {
                add_helper(net, p, a, info, q, *b, binfo, &steps, &one_if);
            }
        }
        if has("trample") && !has(STILLED) && !blockers.is_empty() && !alone {
            add_trample_over(
                net,
                p,
                a,
                info,
                q,
                &blockers.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
            );
        }
        if !has(STILLED) {
            add_blocking_deaths(net, p, a, info);
        }
    }
    for p in net.players.clone() {
        let q = defender_of(net, p);
        let eot = sym!("powerEot:{p}");
        net.add(Transition {
            urgent: true,
            priority: 1,
            inputs: vec![(eot, tok(eot))],
            reads: vec![
                (phase_place(&p, "combatDamage"), one()),
                (sym!("unblockedHits:{p}"), one()),
            ],
            guards: vec![Guard::ge(eot, one())],
            outputs: vec![(sym!("lifeLost:{q}"), tok(eot))],
            ..Transition::new(
                sym!("hit:{p}:untilEndOfTurn"),
                "hit",
                Some(p),
                None,
                sym!("{p}'s pumps hit {q}"),
            )
        });
    }
    for id in net.transitions.ids() {
        // a creature dying of its damage takes the -1/-1 counters it was dealt with it
        let t = net.transitions.listed(id).expect("listed");
        if t.is("die") {
            let wilts: Vec<Sym> = t
                .inputs
                .iter()
                .filter_map(|(place, _)| place.as_str().strip_prefix("dmg:"))
                .map(|kind| sym!("wilt:{kind}"))
                .filter(|wilt| net.has(*wilt))
                .collect();
            if !wilts.is_empty() {
                net.transitions
                    .get_mut(id)
                    .expect("listed")
                    .resets
                    .extend(wilts);
            }
        }
    }
}

/// `_add_blocking_deaths`: a blocker of kind `a` dying of the damage marked on it.
pub fn add_blocking_deaths(net: &mut PetriNet, p: Sym, a: Sym, info: &Kind) {
    let q = defender_of(net, p);
    for (suffix, guards, damage) in deaths(p, a, info, sym!("blocking:{p}:{a}")) {
        // it absorbs no more damage from the attacker it blocked (a later damage step)
        let fallen = net.place(sym!("fallen:{q}:{p}:{a}"), "combat", Some(q));
        net.add(Transition {
            urgent: true,
            guards,
            inputs: [
                (sym!("dmg:{p}:{a}"), damage),
                (sym!("blocking:{p}:{a}"), one()),
            ]
            .into_iter()
            .chain(dies(p))
            .collect(),
            outputs: to_graveyard(p, a, info)
                .into_iter()
                .chain([(fallen, one())])
                .collect(),
            ..Transition::new(
                sym!("die:{p}:{a}:blocking{suffix}"),
                "die",
                Some(p),
                info.card,
                sym!("{a} dies blocking"),
            )
        });
    }
}

/// `_deaths`: the ways a creature of a kind dies of the damage marked on the kind: (id suffix, guards, the
/// damage it takes away).
pub fn deaths(p: Sym, a: Sym, info: &Kind, fellows: Sym) -> Vec<(&'static str, Vec<Guard>, Expr)> {
    let toughness = toughness_left(p, a, info);
    let base = toughness.as_lin().expect("a plain count").constant;
    let marked = sym!("dmg:{p}:{a}");
    let doubled = || terms_of(toughness).map(|(c, place, h)| (2.0 * c, place, h));
    let twice_less = lin(2.0 * base - 1e-6, doubled(), -1e9);
    let twice = lin(2.0 * base, doubled(), 0.0);
    vec![
        (
            "",
            vec![Guard::ge(marked, toughness), Guard::le(marked, twice_less)],
            tok(marked),
        ),
        (
            "#alone",
            vec![Guard::ge(marked, twice), Guard::le(fellows, one())],
            tok(marked),
        ),
        (
            "#more",
            vec![Guard::ge(marked, twice), Guard::ge(fellows, constant(2.0))],
            toughness,
        ),
    ]
}

/// `_dies`.
pub fn dies(side: Sym) -> Arcs {
    [sym!("creatures:{side}"), sym!("perms:{side}")]
        .map(|place| (place, least(one(), tok(place))))
        .to_vec()
}

/// `_to_graveyard`: a dying card adds to its owner's graveyard and to its card's copies there; an unlisted
/// creature only to the count; a token to nothing (CR 111.7).
pub fn to_graveyard(side: Sym, kind: Sym, info: &Kind) -> Arcs {
    if info.token {
        return vec![];
    }
    let owner = owner_of(side, kind);
    let mut out = vec![(sym!("gy:{owner}"), one())];
    if info.card_copy {
        out.push((
            sym!("gy:{owner}:{}", info.card.map_or("None", Sym::as_str)),
            one(),
        ));
    }
    out
}

/// `_add_blocked_pair`: a pair place `pair:p:a:q:b` (BlockedBy) holds the blocked attacker; `owedA` and
/// `owedB` count the strikes still due in this combat.
#[allow(clippy::too_many_arguments)]
pub fn add_blocked_pair(
    net: &mut PetriNet,
    p: Sym,
    a: Sym,
    info: &Kind,
    q: Sym,
    names: &[Sym],
    infos: &[&Kind],
    power: Expr,
    steps: &[Sym],
) {
    let label = names
        .iter()
        .map(|n| n.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let (me, foe) = (Some(p), Some(q));
    let pair = net.place(sym!("pair:{p}:{a}:{q}:{label}"), "combat", me);
    net.pairs_mut().insert(pair, (p, a));
    let owed_a = net.place(sym!("owedA:{p}:{a}:{q}:{label}"), "combat", me);
    let keywords = &info.keywords;
    let has = |k: &str| keywords.has(k);
    // lethal damage counts the damage already marked on the blocker (CR 702.2c, 702.19c)
    let tough = toughness_left(q, names[0], infos[0]);
    let marked = sym!("dmg:{q}:{}", names[0]);
    let lethal = if has("deathtouch") {
        one()
    } else {
        lin(
            tough.as_lin().expect("a plain count").constant,
            terms_of(tough).chain([(-1.0, marked, false)]),
            0.0,
        )
    };
    let mut inputs = vec![(sym!("atk:{p}:{a}"), one())];
    let mut outputs = vec![
        (pair, one()),
        (owed_a, constant(steps.len() as f64)),
        (net.place(sym!("blockedKind:{p}:{a}"), "combat", me), one()),
    ];
    for (b, times) in counted(names) {
        inputs.push((sym!("bf:{q}:{b}"), constant(times)));
        outputs.push((sym!("blocking:{q}:{b}"), constant(times)));
        outputs.push((
            net.place(sym!("firstB:{p}:{a}:{q}:{b}"), "combat", me),
            constant(times),
        ));
    }
    for (b, binfo) in names.iter().zip(infos) {
        let owed_b = net.place(sym!("owedB:{p}:{a}:{q}:{label}:{b}"), "combat", foe);
        outputs.push((owed_b, constant(strike_steps(&binfo.keywords).len() as f64)));
    }
    let blocker = net.kinds[&(q, names[0])].card;
    if !infos.iter().any(|b| protected(info, b)) {
        net.add(Transition {
            batch: true,
            inputs,
            reads: vec![(phase_place(&p, "declareBlockers"), one())],
            outputs,
            ..Transition::new(
                sym!("block:{p}:{a}:{q}:{label}"),
                "block",
                foe,
                blocker,
                sym!("{q} blocks {a} with {label}"),
            )
        });
    }
    // the attacker's strikes: lethal damage to the first blocker, the excess to the player with trample
    let to_blocker = if has("deathtouch") {
        tough // any damage is lethal: mark the toughness left
    } else if has("trample") {
        least(power, lethal)
    } else {
        power
    };
    let prevented = protected(infos[0], info);
    let mut strike_out = vec![];
    if !prevented {
        strike_out.push((marked, to_blocker));
        strike_out.extend(doom(net, q, names[0], to_blocker, keywords));
        strike_out.extend(counter_damage(net, keywords, q, names[0], to_blocker));
    }
    let mut dealt = (!prevented).then_some(power);
    if has("trample") {
        // with trample, only what is left once every blocker has lethal damage goes to the player (CR 702.19c)
        let mut shares: Vec<(f64, Sym, bool)> = vec![];
        let mut base = 0.0;
        for (b, times) in counted(names) {
            let binfo = infos[names.iter().position(|n| *n == b).expect("one of them")];
            let unit = if has("deathtouch") {
                1.0
            } else {
                binfo.toughness
            };
            base += times * unit;
            shares.push((
                -unit,
                net.place(sym!("gone:{p}:{q}:{b}"), "combat", me),
                false,
            ));
            if !has("deathtouch") {
                shares.extend(
                    terms_of(toughness_left(q, b, binfo))
                        .map(|(c, place, h)| (times * c, place, h)),
                );
                shares.push((
                    -1.0,
                    net.place(sym!("marked:{p}:{q}:{b}"), "combat", me),
                    false,
                ));
            }
        }
        let helped = net.place(sym!("helpTough:{p}:{a}"), "combat", me);
        let less = shares
            .into_iter()
            .map(|(c, place, h)| (-c, place, h))
            .chain([(-1.0, helped, false)]);
        let excess = lin(
            power.as_lin().expect("a plain count").constant - base,
            terms_of(power).chain(less),
            0.0,
        );
        let over = shielded(net, excess, q, p, true);
        strike_out.push((player_damage(keywords, q), over));
        dealt = dealt.or(Some(over));
    }
    let gains = |dealt: Expr| gains_life(keywords).then(|| (sym!("lifeGained:{p}"), dealt));
    strike_out.extend(dealt.and_then(gains));
    let gained = gains(power);
    // once its controller has assigned the damage among several blockers (CR 510.1c): all of it to the pool
    let split_out: Arcs = std::iter::once((sym!("pool:{p}:{a}"), power))
        .chain(gained)
        .collect();
    // no combat damage between a stopped attacker and its blockers: no strike either way
    let still = has(STILLED);
    for (i, step) in steps.iter().enumerate().filter(|_| !still) {
        // one strike per damage step (double strike: the first-strike step takes one of the two)
        let due = vec![Guard::ge(owed_a, constant((steps.len() - i) as f64))];
        let reads = vec![(phase_place(&p, step), one()), (pair, one())];
        net.add(Transition {
            batch: true,
            urgent: true,
            priority: 1,
            inputs: vec![(owed_a, one())],
            guards: due.clone(),
            reads: reads.clone(),
            outputs: strike_out.clone(),
            ..Transition::new(
                sym!("strike:{p}:{a}:{q}:{label}:{step}"),
                "strike",
                me,
                info.card,
                sym!("{a} strikes {label} ({step})"),
            )
        });
        net.add(Transition {
            batch: true,
            urgent: true,
            priority: 2,
            inputs: vec![(owed_a, one()), (sym!("split:{p}:{a}"), one())],
            guards: due,
            reads,
            outputs: split_out.clone(),
            ..Transition::new(
                sym!("strike:{p}:{a}:{q}:{label}:{step}#split"),
                "strike",
                me,
                info.card,
                sym!("{a} strikes {label} and its helpers ({step})"),
            )
        });
    }
    // the blockers' strikes on the attacker
    for (b, binfo) in names.iter().zip(infos).filter(|_| !still) {
        let owed_b = sym!("owedB:{p}:{a}:{q}:{label}:{b}");
        let theirs = &binfo.keywords;
        let dealt = if theirs.has("deathtouch") {
            toughness_of(p, a, info)
        } else {
            power_of(q, *b, binfo)
        };
        let b_steps = strike_steps(theirs);
        for (i, step) in b_steps.iter().enumerate() {
            let mut outputs = vec![];
            if !protected(info, binfo) {
                outputs.push((sym!("dmg:{p}:{a}"), dealt));
                outputs.extend(counter_damage(net, theirs, p, a, dealt));
                outputs.extend(gains_life(theirs).then(|| (sym!("lifeGained:{q}"), dealt)));
                outputs.extend(doom(net, p, a, dealt, theirs));
            }
            net.add(Transition {
                batch: true,
                urgent: true,
                priority: 1,
                inputs: vec![(owed_b, one())],
                guards: vec![Guard::ge(owed_b, constant((b_steps.len() - i) as f64))],
                reads: vec![
                    (phase_place(&p, step), one()),
                    (sym!("blocking:{q}:{b}"), one()),
                ],
                outputs,
                ..Transition::new(
                    sym!("strike:{q}:{b}:{p}:{a}:{label}:{step}"),
                    "strike",
                    foe,
                    binfo.card,
                    sym!("{b} strikes {a} ({step})"),
                )
            });
        }
    }
    let blocked = sym!("blockedKind:{p}:{a}");
    for (suffix, guards, damage) in deaths(p, a, info, blocked) {
        net.add(Transition {
            urgent: true,
            guards,
            // it leaves the kind's blocked attackers: the last one takes all the damage left
            inputs: [(sym!("dmg:{p}:{a}"), damage), (pair, one())]
                .into_iter()
                .chain(dies(p))
                .chain([(blocked, least(one(), tok(blocked)))])
                .collect(),
            outputs: to_graveyard(p, a, info),
            ..Transition::new(
                sym!("die:{p}:{a}:{q}:{label}{suffix}"),
                "die",
                me,
                info.card,
                sym!("{a} dies blocked by {label}"),
            )
        });
    }
}

/// `_add_helper`: a creature joining a block already made (CR 509.1a), and the division of the attacker's
/// damage among its blockers (CR 510.1c). Bounded approximation: blocks, assignments and the pool are per kind.
#[allow(clippy::too_many_arguments)]
pub fn add_helper(
    net: &mut PetriNet,
    p: Sym,
    a: Sym,
    info: &Kind,
    q: Sym,
    b: Sym,
    binfo: &Kind,
    steps: &[Sym],
    guards: &[Guard],
) {
    let (me, foe) = (Some(p), Some(q));
    let deathtouch = info.keywords.has("deathtouch");
    let left = toughness_left(q, b, binfo);
    let help_place = net.place(sym!("help:{p}:{a}:{q}:{b}"), "combat", foe);
    let owed = net.place(sym!("owedH:{p}:{a}:{q}:{b}"), "combat", foe);
    let pool = net.place(sym!("pool:{p}:{a}"), "combat", me);
    let split = net.place(sym!("split:{p}:{a}"), "combat", me);
    let assigned = net.place(sym!("assigned:{p}:{a}:{q}:{b}"), "combat", me);
    let first = net.place(sym!("firstB:{p}:{a}:{q}:{b}"), "combat", me);
    let theirs = &binfo.keywords;
    let h_steps = strike_steps(theirs);
    let (blocking, helped) = (sym!("blocking:{q}:{b}"), sym!("helped:{p}:{a}"));
    let mut outputs = vec![
        (blocking, one()),
        (help_place, one()),
        (net.place(helped, "combat", me), one()),
    ];
    if info.keywords.has("trample") {
        // the lethal damage the helper needs before any tramples over (CR 702.19c)
        let share = if deathtouch { one() } else { left };
        outputs.push((net.place(sym!("helpTough:{p}:{a}"), "combat", me), share));
    }
    outputs.push((owed, constant(h_steps.len() as f64)));
    let joins = Transition {
        inputs: vec![(sym!("bf:{q}:{b}"), one())],
        guards: guards.to_vec(),
        reads: vec![
            (phase_place(&p, "declareBlockers"), one()),
            (sym!("blockedKind:{p}:{a}"), one()),
        ],
        outputs,
        ..Transition::new(
            sym!("block:{p}:{a}:{q}:{b}#help"),
            "block",
            foe,
            binfo.card,
            sym!("{q} also blocks {a} with {b}"),
        )
    };
    if !protected(info, binfo) {
        net.add(joins);
    }
    if info.keywords.has(STILLED) {
        // it stays blocked by one more, and no damage is dealt; what was assigned before it was stopped goes with it
        for title in ["Lethal", "Rest"] {
            for step in steps {
                net.place(sym!("take{title}:{p}:{a}:{q}:{b}:{step}"), "combat", me);
            }
        }
        return;
    }
    let dealt = if theirs.has("deathtouch") {
        toughness_of(p, a, info)
    } else {
        power_of(q, b, binfo)
    };
    for (i, step) in h_steps.iter().enumerate() {
        let mut outputs = vec![];
        if !protected(info, binfo) {
            outputs.push((sym!("dmg:{p}:{a}"), dealt));
            outputs.extend(gains_life(theirs).then(|| (sym!("lifeGained:{q}"), dealt)));
            outputs.extend(doom(net, p, a, dealt, theirs));
            outputs.extend(counter_damage(net, theirs, p, a, dealt));
        }
        net.add(Transition {
            batch: true,
            urgent: true,
            priority: 1,
            inputs: vec![(owed, one())],
            // one strike per helper and damage step: the strikes of the later steps stay owed
            guards: vec![Guard::ge(
                owed,
                lin(
                    1.0,
                    [((h_steps.len() - i) as f64 - 1.0, help_place, false)],
                    0.0,
                ),
            )],
            reads: vec![
                (phase_place(&p, step), one()),
                (help_place, one()),
                (blocking, one()),
            ],
            outputs,
            ..Transition::new(
                sym!("strike:{q}:{b}:{p}:{a}:help:{step}"),
                "strike",
                foe,
                binfo.card,
                sym!("{b} strikes {a} ({step})"),
            )
        });
    }
    // lethal damage counts the damage already marked (CR 702.19c, 510.1c), at least 1; `carried` is a snapshot
    // the passes into the damage steps take, spent by one share of the kind
    let carried = net.place(sym!("carried:{p}:{q}:{b}"), "combat", me);
    let lethal = if deathtouch {
        one()
    } else {
        lin(
            left.as_lin().expect("a plain count").constant,
            terms_of(left).chain([(-1.0, carried, false)]),
            1.0,
        )
    };
    let pooled = tok(pool);
    for (mode, title, priority, taken) in [
        ("lethal", "Lethal", 2, least(pooled, lethal)),
        ("rest", "Rest", 1, pooled),
    ] {
        let spent = (mode == "lethal" && !deathtouch).then(|| (carried, tok(carried)));
        // a share per damage step: a double striker's second strike takes again from the blockers still there
        let takes: Vec<(Sym, Sym)> = steps
            .iter()
            .map(|step| {
                (
                    *step,
                    net.place(sym!("take{title}:{p}:{a}:{q}:{b}:{step}"), "combat", me),
                )
            })
            .collect();
        net.add(Transition {
            reads: vec![(phase_place(&p, "declareBlockers"), one()), (helped, one()), (blocking, one())],
            // one share per blocker of the kind blocking this attacker kind; none for a kind that blocks another
            guards: vec![Guard::le(assigned, lin(-1.0, [(1.0, first, false), (1.0, help_place, false)], -1.0))],
            outputs: std::iter::once((assigned, one())).chain(takes.iter().map(|(_, take)| (*take, one())))
                .chain([(split, constant(steps.len() as f64))]).collect(),
            provenance: ir!({"split": split, "attacker": a, "blocker": b, "lethal": mode == "lethal"}),
            ..Transition::new(sym!("assign:{p}:{a}:{q}:{b}:{mode}"), "assign", me, info.card, sym!("{a} assigns {mode} damage to {b}"))
        });
        for (step, take) in takes {
            let marks = if deathtouch { left } else { taken };
            let mut outputs = vec![];
            if !protected(binfo, info) {
                outputs.push((sym!("dmg:{q}:{b}"), marks));
                outputs.extend(counter_damage(net, &info.keywords, q, b, marks));
            }
            net.add(Transition {
                urgent: true,
                priority,
                inputs: [(pool, taken), (take, one())]
                    .into_iter()
                    .chain(spent)
                    .collect(),
                reads: vec![(phase_place(&p, &step), one()), (blocking, one())],
                guards: vec![Guard::ge(pool, one())],
                outputs,
                ..Transition::new(
                    sym!("take:{p}:{a}:{q}:{b}:{mode}:{step}"),
                    "strike",
                    me,
                    info.card,
                    sym!("{b} takes {mode} damage from {a} ({step})"),
                )
            });
        }
    }
}

/// `_add_trample_over`: the damage left in the pool once every blocker was assigned a share goes to the player.
pub fn add_trample_over(net: &mut PetriNet, p: Sym, a: Sym, info: &Kind, q: Sym, kinds: &[Sym]) {
    let pool = sym!("pool:{p}:{a}");
    let mut guards = vec![Guard::ge(pool, one())];
    for b in kinds.iter().copied().collect::<crate::Set<Sym>>() {
        let first = net.place(sym!("firstB:{p}:{a}:{q}:{b}"), "combat", Some(p));
        let due = lin(
            0.0,
            [
                (1.0, first, false),
                (1.0, sym!("help:{p}:{a}:{q}:{b}"), false),
            ],
            0.0,
        );
        guards.push(Guard::ge(sym!("assigned:{p}:{a}:{q}:{b}"), due));
    }
    let over = shielded(net, tok(pool), q, p, true);
    net.add(Transition {
        urgent: true,
        inputs: vec![(pool, tok(pool))],
        guards,
        outputs: vec![(player_damage(&info.keywords, q), over)],
        ..Transition::new(
            sym!("trample:{p}:{a}:{q}"),
            "strike",
            Some(p),
            info.card,
            sym!("{a} tramples over its blockers"),
        )
    });
}

/// `_player_damage`: poison counters with infect (CR 702.90b), else life lost.
pub fn player_damage(keywords: &Keywords, player: Sym) -> Sym {
    if keywords.has("infect") {
        sym!("poison:{player}")
    } else {
        sym!("lifeLost:{player}")
    }
}

/// `_counter_damage`: damage dealt to a creature by a source with infect or wither, as -1/-1 counters.
pub fn counter_damage(
    net: &mut PetriNet,
    keywords: &Keywords,
    side: Sym,
    kind: Sym,
    amount: Expr,
) -> Arcs {
    if !COUNTER_DAMAGE.iter().any(|k| keywords.has(k)) {
        return vec![];
    }
    vec![(
        net.place(sym!("wilt:{side}:{kind}"), "combat", Some(side)),
        amount,
    )]
}

/// `lasting_counters`: at the end of combat, the -1/-1 counters dealt to another player's kind last only while
/// that kind has a single creature.
pub fn lasting_counters(net: &mut PetriNet) {
    let mut kinds: Vec<(Sym, Sym)> = net.kinds.keys().copied().collect();
    kinds.sort();
    for (side, kind) in kinds {
        let wilt = sym!("wilt:{side}:{kind}");
        if !net.has(wilt) || side == "me" {
            continue;
        }
        let ending: Vec<Guard> = net
            .players
            .iter()
            .map(|p| phase_place(p, "endCombat"))
            .filter(|place| net.has(*place))
            .map(|place| Guard::ge(place, one()))
            .collect();
        if ending.is_empty() {
            continue;
        }
        let zones: Vec<Sym> = BATTLEFIELD_ZONES
            .iter()
            .map(|z| sym!("{z}:{side}:{kind}"))
            .filter(|z| net.has(*z))
            .collect();
        if zones.is_empty() {
            continue;
        }
        // how many of the kind are out: the first zone against the others
        let rest = |base: f64| lin(base, zones[1..].iter().map(|z| (-1.0, *z, false)), -1e9);
        let single = Guard::le(zones[0], rest(1.0));
        let several = Guard::ge(zones[0], rest(2.0));
        let plus = net.place(sym!("ctr:{side}:{kind}"), "rule", Some(side));
        let minus = net.place(sym!("mctr:{side}:{kind}"), "rule", Some(side));
        let approx = net.place_as("approxCounters", "rule", None, "", false);
        for guard in ending {
            let (inputs, outputs) = wilted(side, kind, wilt, plus, minus);
            net.add(Transition {
                urgent: true,
                guards: vec![guard, Guard::ge(wilt, one()), single],
                inputs: std::iter::once((wilt, tok(wilt))).chain(inputs).collect(),
                outputs: outputs.to_vec(),
                provenance: ir!({"path": "counterDamage"}),
                ..Transition::new(
                    sym!("wilt:{side}:{kind}:lasts@{}", guard.place),
                    "combat",
                    Some(side),
                    Some(kind),
                    sym!("{kind} keeps its -1/-1 counters"),
                )
            });
            net.add(Transition {
                urgent: true,
                guards: vec![guard, Guard::ge(wilt, one()), several],
                inputs: vec![(wilt, tok(wilt))],
                outputs: vec![(approx, one())],
                provenance: ir!({"path": "counterDamage", "approx": "counters"}),
                ..Transition::new(
                    sym!("wilt:{side}:{kind}:dropped@{}", guard.place),
                    "combat",
                    Some(side),
                    Some(kind),
                    sym!("{kind}'s -1/-1 counters are not kept (several of its kind)"),
                )
            });
        }
    }
}

/// What the -1/-1 counters dealt this combat change as they last: the +1/+1 counters they cancel out
/// (CR 704.5q) and the marked damage they were; the kind's lasting power and toughness, and the counters left.
fn wilted(
    side: Sym,
    kind: Sym,
    wilt: Sym,
    plus: Sym,
    minus: Sym,
) -> ([(Sym, Expr); 2], [(Sym, Expr); 3]) {
    let down = lin(0.0, [(-1.0, wilt, false)], -1e9);
    let dmg = sym!("dmg:{side}:{kind}");
    (
        [
            (plus, least(tok(wilt), tok(plus))),
            (dmg, least(tok(wilt), tok(dmg))),
        ],
        [
            (sym!("boost:{side}:{kind}"), down),
            (sym!("tough:{side}:{kind}"), down),
            (
                minus,
                lin(0.0, [(1.0, wilt, false), (-1.0, plus, false)], 0.0),
            ),
        ],
    )
}

/// `combat_pass_arcs`: the control net's combat arcs.
pub fn combat_pass_arcs(
    net: &mut PetriNet,
    t: &mut Transition,
    player: Sym,
    step: Sym,
    nxt_step: Sym,
) {
    if nxt_step == "declareAttackers" {
        t.resets.push(sym!("attacks:{player}"));
        t.outputs
            .push((sym!("attacks:{player}"), tok(sym!("creatures:{player}"))));
    }
    if step == "declareAttackers" {
        t.resets.push(sym!("attacks:{player}"));
    }
    if step == "declareBlockers" || step == "firstStrikeDamage" {
        // as a damage step begins: the damage marked on each blocker kind a trampler's pair reads, and how many
        // of the kind died blocking; the damage one lethal share of the kind does not need again
        for (side, kind) in net.kinds.keys() {
            for (snapshot, source) in [
                ("marked", sym!("dmg:{side}:{kind}")),
                ("carried", sym!("dmg:{side}:{kind}")),
                ("gone", sym!("fallen:{player}:{side}:{kind}")),
            ] {
                let place = sym!("{snapshot}:{player}:{side}:{kind}");
                if net.has(place) {
                    t.resets.push(place);
                    t.outputs.push((place, tok(source)));
                }
            }
        }
    }
    if step != "endCombat" {
        return;
    }
    for (side, kind) in net.kinds.keys().copied().collect::<Vec<_>>() {
        let wilt = sym!("wilt:{side}:{kind}");
        if !net.has(wilt) || side != "me" {
            continue; // the other players' kinds: `lasting_counters`
        }
        let plus = net.place(sym!("ctr:{side}:{kind}"), "rule", Some(side));
        let minus = net.place(sym!("mctr:{side}:{kind}"), "rule", Some(side));
        let (inputs, outputs) = wilted(side, kind, wilt, plus, minus);
        t.inputs.extend(inputs);
        t.outputs.extend(outputs);
        t.resets.push(wilt);
    }
    let home = |info: &Kind| {
        if info.keywords.has("vigilance") || info.keywords.has(STILLED) {
            "bf"
        } else {
            "tapped"
        }
    };
    for ((side, kind), info) in net.kinds.iter() {
        if *side == player {
            let rest = sym!("{}:{side}:{kind}", home(info));
            t.transfers
                .extend(["atk", "struck", "done"].map(|zone| (sym!("{zone}:{side}:{kind}"), rest)));
        } else {
            t.transfers
                .push((sym!("blocking:{side}:{kind}"), sym!("bf:{side}:{kind}")));
        }
    }
    for (place, (p, a)) in net.pairs.iter().filter(|(_, (p, _))| *p == player) {
        t.transfers
            .push((*place, sym!("{}:{p}:{a}", home(&net.kinds[&(*p, *a)]))));
    }
    let scratch: Vec<String> = COMBAT_SCRATCH
        .iter()
        .map(|prefix| format!("{prefix}:{player}:"))
        .collect();
    t.resets.extend(
        net.places
            .keys()
            .copied()
            .filter(|place| scratch.iter().any(|s| place.starts_with(s.as_str()))),
    );
    t.resets.push(sym!("unblockedHits:{player}"));
}
