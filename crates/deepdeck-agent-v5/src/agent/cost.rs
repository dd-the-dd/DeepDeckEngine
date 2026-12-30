//! Temporary, never merged: what each stage of a net's build takes, which nets are made again, and which stages do other work
//! when a card is added.
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, PetriNet, Sym, Transition};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn hash_of(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

/// (stage, ms) in the order they ran, every pass.
pub type Times = Arc<Mutex<(Instant, Vec<(&'static str, f64)>)>>;

pub fn timed(breath: &Breath) -> (Breath, Times) {
    let times: Times = Arc::new(Mutex::new((Instant::now(), vec![])));
    let held = times.clone();
    let breath = breath.clone().looking(move |name, _| {
        let mut held = held.lock().expect("times");
        let ms = 1000.0 * held.0.elapsed().as_secs_f64();
        held.1.push((name, ms));
        held.0 = Instant::now();
    });
    (breath, times)
}

type Card = (u8, String);
fn cards_of(mine: &[Ir], theirs: &[Ir]) -> BTreeSet<Card> {
    let name = |c: &Ir| c.get("name").py_str().to_string();
    let of_mine = |c: &Ir| (u8::from(c.get("isToken").truthy()), name(c));
    (mine.iter().map(of_mine))
        .chain(theirs.iter().map(|c| (2, name(c))))
        .collect()
}

pub fn tell(
    (mine, theirs, depth, near): (&[Ir], &[Ir], usize, bool),
    net: Option<&PetriNet>,
    ms: f64,
    times: &Times,
) {
    let texts: Vec<String> = (mine.iter().map(|c| c.json(false)))
        .chain(["|".to_string()])
        .chain(theirs.iter().map(|c| c.json(false)))
        .collect();
    let cards = cards_of(mine, theirs);
    let held = times.lock().expect("times");
    let passes = held
        .1
        .iter()
        .filter(|(n, _)| *n == "copy_token_kinds")
        .count();
    let mut by: Vec<(&str, f64)> = vec![];
    for (name, ms) in &held.1 {
        match by.iter_mut().find(|(n, _)| n == name) {
            Some(at) => at.1 += ms,
            None => by.push((name, *ms)),
        }
    }
    let told: f64 = by.iter().map(|(_, ms)| ms).sum();
    by.push(("the end", ms - told));
    let stages: Vec<String> = by
        .iter()
        .filter(|(_, ms)| *ms >= 0.05)
        .map(|(n, ms)| format!("[{n:?},{ms:.2}]"))
        .collect();
    println!(
        "COST|{{\"near\":{near},\"thread\":\"{:?}\",\"depth\":{depth},\"key\":\"{:016x}\",\"names\":\"{:016x}\",\"cards\":{:?},\"moves\":{},\"ms\":{ms:.1},\"passes\":{passes},\"stages\":[{}]}}",
        std::thread::current().id(),
        hash_of((&texts, depth)),
        hash_of((&cards, depth)),
        cards
            .iter()
            .map(|(who, name)| format!("{who} {name}"))
            .collect::<Vec<_>>(),
        net.map_or(0, |net| net.transitions.len()),
        stages.join(",")
    );
    if std::env::var_os("PRINT").is_some() {
        let print = net.map_or(0, |net| hash_of(net.to_ir().json(false)));
        println!(
            "PRINT|{:016x} {depth} {} {print:016x}",
            hash_of((&texts, depth)),
            net.map_or(0, |net| net.transitions.len())
        );
    }
    if std::env::var_os("TRACE").is_some() && net.is_some_and(|n| n.transitions.len() < 6000) {
        trace(mine, theirs, depth, cards);
    }
}

/// What one stage did: the moves it made or changed (with their text then), and those it took out.
type Done = HashSet<(Sym, u64)>;
struct Past {
    cards: BTreeSet<Card>,
    depth: usize,
    stages: Vec<(&'static str, Done)>,
}

fn trace(mine: &[Ir], theirs: &[Ir], depth: usize, cards: BTreeSet<Card>) {
    static PAST: Mutex<Vec<Past>> = Mutex::new(vec![]);
    type State = (HashMap<Sym, Arc<Transition>>, Vec<(&'static str, Done)>);
    let mut past = PAST.lock().expect("past");
    if past.iter().any(|p| p.cards == cards && p.depth == depth) {
        return;
    }
    let state: Arc<Mutex<State>> = Arc::default();
    let held = state.clone();
    let breath = Breath::default().looking(move |name, net| {
        let mut held = held.lock().expect("state");
        let (moves, stages) = &mut *held;
        if name == "copy_token_kinds" {
            // another pass: only the last one counts
            moves.clear();
            stages.clear();
        }
        let mut done = Done::default();
        for (id, t) in net.transitions.iter() {
            match moves.get(&id) {
                Some(old) if Arc::ptr_eq(old, t) => {}
                old => {
                    let text = t.to_ir().json(false);
                    if old.is_none_or(|old| old.to_ir().json(false) != text) {
                        done.insert((id, hash_of(&text)));
                    }
                    moves.insert(id, t.clone());
                }
            }
        }
        if moves.len() > net.transitions.len() {
            let gone: Vec<Sym> = moves
                .keys()
                .filter(|id| net.transitions.listed(**id).is_none())
                .copied()
                .collect();
            for id in gone {
                moves.remove(&id);
                done.insert((id, 0));
            }
        }
        stages.push((name, done));
    });
    build_petri_net(mine, theirs, false, depth, None, &breath);
    drop(breath);
    let stages = std::mem::take(&mut state.lock().expect("state").1);
    let less = past
        .iter()
        .filter(|p| p.depth == depth && p.cards.is_subset(&cards))
        .max_by_key(|p| p.cards.len());
    if let Some(less) = less {
        let empty = Done::default();
        let told: Vec<String> = stages
            .iter()
            .map(|(name, done)| {
                let old = less.stages.iter().find(|(n, _)| n == name);
                (name, old.map_or(&empty, |o| &o.1), done)
            })
            .filter(|(_, old, new)| !old.is_empty() || !new.is_empty())
            .map(|(name, old, new)| {
                let same = old.intersection(new).count();
                format!("[{name:?},{},{},{same}]", old.len(), new.len())
            })
            .collect();
        println!(
            "ADDED|{{\"added\":{:?},\"cards\":{},\"stages\":[{}]}}",
            cards
                .difference(&less.cards)
                .map(|c| &c.1)
                .collect::<Vec<_>>(),
            cards.len(),
            told.join(",")
        );
    }
    if past.len() == 24 {
        past.remove(0);
    }
    past.push(Past {
        cards,
        depth,
        stages,
    });
}
