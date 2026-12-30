//! An additional cost its caster may decline (kicker, bargain): the Engine offers the cast without it and with it, and v5
//! takes the one its line has.

use crate::storm::{BESEECH, MEMNITE, SWAMP, TENDRILS};
use crate::{Match, Printed, answer, at, nothing};
use serde_json::{Value, json};

const BURST: Printed = (
    "Burst Lightning",
    "Instant",
    "{R}",
    "",
    "Kicker {4} (You may pay an additional {4} as you cast this spell.)\nBurst Lightning deals 2 damage to any target. If this spell was kicked, it deals 4 damage instead.",
);
const FIRE: Printed = (
    "Open Fire",
    "Instant",
    "{2}{R}",
    "",
    "Open Fire deals 3 damage to any target.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

/// v5 plays my turn: it wins, and here is each option it took, among those that cast `spell`, with how many there were.
fn won_casting(cards: &Match, there: &Value, spell: &str) -> Vec<(String, usize)> {
    let agent = cards.agent();
    let mut done: Vec<String> = vec![];
    let mut casts = vec![];
    let winner = cards.outcome(there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        let is_cast = |label: &str| label.contains(&format!("Cast {spell}"));
        let label = &request.options[taken].label;
        done.push(format!("{label}: {:?}", agent.explanation.borrow()));
        if is_cast(label) {
            let ways = request.options.iter().filter(|o| is_cast(&o.label)).count();
            let decisions = serde_json::to_string(&request.options[taken].decisions);
            casts.push((decisions.expect("decisions"), ways));
        }
        taken
    });
    assert_eq!(winner.as_deref(), Some("me"), "{done:#?}");
    casts
}

fn main_phase(hand: &[&str], battlefield: &[&str], library: &[&str], life: i64) -> Value {
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let land = battlefield[0];
    json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named(hand), "battlefield": named(battlefield),
         "library": named(library)},
        {"playerId": "opponent", "life": life, "library": named(&[land; 12])}
    ]})
}

/// The one cast of the spell, offered in both ways, was of this one.
fn assert_paid(casts: &[(String, usize)], word: &str) {
    let [(decisions, ways)] = casts else {
        panic!("one cast: {casts:?}")
    };
    assert!(*ways > 1 && decisions.contains(word), "{casts:?}");
}

/// Five Mountains, four points left: only the kicked Burst Lightning wins.
#[test]
fn the_kicker_is_paid_when_it_wins() {
    let cards = Match::new(&[BURST, FIRE, MOUNTAIN], &[MOUNTAIN]);
    let there = main_phase(&["Burst Lightning"], &["Mountain"; 5], &["Mountain"; 12], 4);
    let casts = won_casting(&cards, &there, "Burst Lightning");
    assert_paid(&casts, r#""kicked":true"#);
}

/// Five points left: the kicker would take the mana of Open Fire, and four are not enough.
#[test]
fn the_kicker_is_declined_when_it_costs_the_win() {
    let cards = Match::new(&[BURST, FIRE, MOUNTAIN], &[MOUNTAIN]);
    let hand = ["Burst Lightning", "Open Fire"];
    let there = main_phase(&hand, &["Mountain"; 5], &["Mountain"; 12], 5);
    let casts = won_casting(&cards, &there, "Burst Lightning");
    assert_paid(&casts, r#""kicked":false"#);
}

const STORM: [Printed; 4] = [BESEECH, TENDRILS, MEMNITE, SWAMP];
const LIBRARY: [&str; 9] = [
    "Swamp",
    "Swamp",
    "Swamp",
    "Swamp",
    "Tendrils of Agony",
    "Swamp",
    "Swamp",
    "Swamp",
    "Swamp",
];

/// Four Swamps, four points left: Tendrils must be cast for free.
#[test]
fn the_bargain_is_paid_when_it_wins() {
    let cards = Match::new(&STORM, &[SWAMP]);
    let mine = ["Swamp", "Swamp", "Swamp", "Swamp", "Memnite"];
    let there = main_phase(&["Beseech the Mirror"], &mine, &LIBRARY, 4);
    let casts = won_casting(&cards, &there, "Beseech the Mirror");
    assert_paid(&casts, "pay");
}

/// Eight Swamps, five points left: Tendrils can be paid for, and the fifth point is the attack of the Memnite the bargain
/// would sacrifice.
#[test]
fn the_bargain_is_declined_when_it_costs_the_win() {
    let cards = Match::new(&STORM, &[SWAMP]);
    let mut mine = ["Swamp"; 9];
    mine[8] = "Memnite";
    let there = main_phase(&["Beseech the Mirror"], &mine, &LIBRARY, 5);
    let casts = won_casting(&cards, &there, "Beseech the Mirror");
    assert_paid(&casts, "decline");
}
