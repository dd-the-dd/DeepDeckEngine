//! Port of `relevant.py`: which of the many numbers a move may choose (an X) are worth a playout first.

use crate::search::mover::Mover;
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Expr, Map, Marking, Set, Sym, Transition, constant, sym};
use std::sync::Arc;

/// A move's id without the numbers it chose (`:n3` followed by the end or one of `@#~:^+`), and their sum and count.
fn unnumbered(name: &str) -> (Sym, i64, usize) {
    let (mut out, mut total, mut count) = (String::with_capacity(name.len()), 0, 0);
    let mut rest = name;
    while let Some(at) = rest.find(":n") {
        let after = &rest[at + 2..];
        let end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        out.push_str(&rest[..at + 2]);
        if end > 0
            && after[end..]
                .chars()
                .next()
                .is_none_or(|c| "@#~:^+".contains(c))
        {
            total += after[..end].parse::<i64>().unwrap_or(0);
            count += 1;
            rest = &after[end..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    (out.into(), total, count)
}

/// The moves without the numbers they chose, and the sum of those numbers (-1: none chosen).
pub fn family(names: &[Sym]) -> (Vec<Sym>, i64) {
    let read: Vec<(Sym, i64, usize)> = names.iter().map(|name| unnumbered(name)).collect();
    let chosen = read.iter().any(|(_, _, count)| *count > 0);
    (
        read.iter().map(|(name, _, _)| *name).collect(),
        if chosen {
            read.iter().map(|(_, n, _)| n).sum()
        } else {
            -1
        },
    )
}

/// What mana left may still pay: the cheapest way to cast each card of the hand, each ability with a mana cost of a permanent
/// in play, each tax. Only their mana is kept.
pub fn bills(mover: &Mover, marking: &Marking, taxes: &[i64]) -> Vec<Arc<Transition>> {
    let p = mover.player;
    let pool = sym!("mana:{p}");
    let bill =
        |id: Sym, card: Option<Sym>, inputs: Vec<(Sym, Expr)>, generic: Option<(Sym, Expr)>| {
            Arc::new(Transition {
                inputs,
                generic,
                ..Transition::new(id, "cast", Some(p), card, "")
            })
        };
    let costly = mover.costly();
    let mut here: Vec<&(usize, Arc<Transition>, Vec<(Sym, Expr)>)> = marking
        .iter()
        .filter(|(_, n)| *n > 0.0)
        .filter_map(|(place, _)| costly.get(&place))
        .flatten()
        .collect();
    here.sort_by_key(|(i, _, _)| *i);
    here.dedup_by_key(|(i, _, _)| *i);
    let mut cheapest: Map<(Sym, Option<Sym>, Option<&str>), (f64, Arc<Transition>)> =
        Map::default();
    for (_, t, cost) in here {
        let amount = cost
            .iter()
            .filter(|(place, _)| *place == pool)
            .fold(0.0, |sum, (_, w)| sum + w.value(marking))
            + t.generic.map_or(0.0, |(_, w)| w.value(marking));
        let ability = (!t.is("cast")).then(|| t.id.as_str().split('@').next().unwrap_or(""));
        let key = (t.kind, t.card, ability);
        if cheapest.get(&key).is_none_or(|(known, _)| amount < *known) {
            cheapest.insert(
                key,
                (
                    amount,
                    bill(sym!("bill:{}", t.id), t.card, cost.clone(), t.generic),
                ),
            );
        }
    }
    let mut taxes: Vec<i64> = taxes.iter().copied().filter(|n| *n > 0).collect();
    taxes.sort_unstable();
    taxes.dedup();
    let owed = taxes.into_iter().map(|n| {
        bill(
            sym!("bill:tax:{n}"),
            None,
            vec![(pool, constant(n as f64))],
            None,
        )
    });
    cheapest.into_values().map(|(_, t)| t).chain(owed).collect()
}

/// The indices of the `moves` (the plays made, the position they lead to) that differ from others only by a number that
/// changes nothing in kind.
pub fn postponed(
    mover: &Mover,
    moves: &[(Vec<Sym>, Marking)],
    taxes: &[i64],
    values: Option<&[f64]>,
) -> Set<usize> {
    let mut groups: Map<Vec<Sym>, Vec<(i64, usize)>> = Map::default();
    for (i, (names, _)) in moves.iter().enumerate() {
        let (base, number) = family(names);
        if number >= 0 {
            groups.entry(base).or_default().push((number, i));
        }
    }
    let written = mover.written();
    let mut out: Set<usize> = Set::default();
    for mut group in groups.into_values().filter(|group| group.len() >= 3) {
        group.sort_unstable();
        let mut kept: Set<usize> = [group[0].1, group[group.len() - 1].1].into_iter().collect();
        let owed = bills(mover, &moves[group[0].1].1, taxes);
        let mut there: Option<Set<Sym>> = None;
        let mut level: Map<Vec<Sym>, usize> = Map::default();
        for (_, i) in &group {
            let position = &moves[*i].1;
            let now: Set<Sym> = position
                .iter()
                .filter(|(p, v)| *v > 0.0 && !written.contains(p))
                .map(|(p, _)| p)
                .collect();
            if there.as_ref().is_some_and(|before| *before != now) {
                kept.insert(*i);
            }
            there = Some(now);
            let mut paid: Vec<Sym> = owed
                .iter()
                .filter(|t| mover.with_mana(position, t).is_some())
                .map(|t| t.id)
                .collect();
            paid.sort_unstable();
            level.insert(paid, *i);
        }
        kept.extend(level.into_values());
        if let Some(values) = values {
            kept.extend(first_max(group.iter().map(|(_, i)| *i), |i| values[*i]));
        }
        out.extend(group.iter().map(|(_, i)| *i).filter(|i| !kept.contains(i)));
    }
    out
}
