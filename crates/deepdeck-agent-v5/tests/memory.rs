//! Running out of memory ends the work that asked for it, not the process, and the next match begins again.

use deepdeck_agent_v5::agent::ahead::{Made, Refused, Try, Want};
use deepdeck_agent_v5::native::line::{Failures, Line};
use deepdeck_agent_v5::native::memory::{RESERVE, Reserved};
use deepdeck_net::{Ir, Sym, ir};
use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The system's allocator, on a machine of `MOST` bytes.
struct Small;

static USED: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(usize::MAX);

// SAFETY: each call is the system allocator's, or a refusal. `realloc` is the trait's own, made of the two others.
unsafe impl GlobalAlloc for Small {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let used = USED.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
        let made = if used > MOST.load(Ordering::SeqCst) {
            null_mut()
        } else {
            unsafe { System.alloc(layout) }
        };
        if made.is_null() {
            USED.fetch_sub(layout.size(), Ordering::SeqCst);
        }
        made
    }
    unsafe fn dealloc(&self, held: *mut u8, layout: Layout) {
        unsafe { System.dealloc(held, layout) };
        USED.fetch_sub(layout.size(), Ordering::SeqCst);
    }
}

#[global_allocator]
static MEMORY: Reserved<Small> = Reserved::new(Small);

fn reserve() -> bool {
    MEMORY.reserve()
}

/// What is left on the machine, besides what is held now.
fn room(bytes: usize) {
    MOST.store(USED.load(Ordering::SeqCst) + bytes, Ordering::SeqCst);
}

fn want(key: &str) -> Want {
    let creature = |i: usize| {
        ir!({"id": format!("c{i}"), "name": format!("Creature {i}"), "typeLine": "Creature — Test", "manaCost": "{1}{R}",
             "power": "2", "toughness": "2", "rules": Ir::list(Vec::<Ir>::new())})
    };
    let mut deck: Vec<Ir> = (0..12).map(creature).collect();
    deck.push(ir!({"id": "land", "name": "Mountain", "typeLine": "Basic Land — Mountain", "manaCost": "", "rules": Ir::list(Vec::<Ir>::new())}));
    let way = Try {
        theirs: deck.clone(),
        limit: 0,
        most: 100_000,
        fits: None,
    };
    Want {
        key: Sym::new(key),
        mine: deck,
        wished: vec![],
        ways: vec![way],
        depth: 0,
        near: false,
        wide: false,
        refused: Refused::default(),
    }
}

/// The net asked of `line`, once made: how many moves it has, or why there is none.
fn made(line: &Arc<Line>, key: &str) -> Result<usize, String> {
    let mut done: Vec<Made> = std::mem::take(&mut line.lock().done);
    assert_eq!(done.len(), 1, "one net was asked");
    let done = done.remove(0);
    assert_eq!(done.key, *key);
    done.net
        .map(|(packed, _)| packed.open().net.transitions.len())
        .map_err(|error| error.to_string())
}

#[test]
fn a_thread_with_no_memory_left_stops_and_the_next_match_plays() {
    let failures = Failures::default();
    let line = Line::new(&failures, reserve);
    let told = || std::mem::take(&mut *failures.lock().expect("no panic holds it"));

    // a match on a machine with room: what is expected of the others
    assert!(reserve());
    line.ask(want("first"), false);
    assert!(line.wait("first".into(), None));
    let moves = made(&line, "first").expect("there is room");
    assert!(moves > 100 && told().is_empty());

    // the reserve is held and little else is left: the thread that makes the net is the one refused
    let asked = want("starved");
    room(64 << 10);
    line.ask(asked, false);
    let over = line.wait("starved".into(), None);
    MOST.store(usize::MAX, Ordering::SeqCst);
    assert!(over);
    assert_eq!(made(&line, "starved"), Err("OutOfMemory".to_owned()));
    let said = told();
    assert!(
        said.iter().any(|text| text.contains("MemoryError")),
        "{said:?}"
    );

    // the next match, in the same process
    let line = Line::new(&failures, reserve);
    assert!(reserve());
    line.ask(want("next"), false);
    assert!(line.wait("next".into(), None));
    assert_eq!(made(&line, "next"), Ok(moves));
    assert!(told().is_empty());

    // no room for the reserve itself: nothing begins, and nothing breaks
    room(RESERVE / 2);
    let (small, asked) = (Reserved::new(Small), want("refused"));
    assert!(!small.reserve());
    let line = Line::new(&failures, || false);
    line.ask(asked, false);
    let over = line.wait("refused".into(), None);
    MOST.store(usize::MAX, Ordering::SeqCst);
    assert!(over);
    assert_eq!(made(&line, "refused"), Err("OutOfMemory".to_owned()));
}
