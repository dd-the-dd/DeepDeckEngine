//! The copies of a storm spell: each asks for its target, and does what the net has it do.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::{Expr, Sym, sym};
use serde_json::json;

pub const TENDRILS: Printed = (
    "Tendrils of Agony",
    "Sorcery",
    "{2}{B}{B}",
    "",
    "Target player loses 2 life and you gain 2 life.\nStorm (When you cast this spell, copy it for each spell cast before it this turn. You may choose new targets for the copies.)",
);
pub const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
// (never cast: a player with nothing to play is asked nothing, and the end would not be seen)
const ORNITHOPTER: Printed = (
    "Ornithopter",
    "Artifact Creature — Thopter",
    "{0}",
    "0/2",
    "Flying",
);
pub const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn each_copy_keeps_the_target_of_the_spell() {
    let cards = Match::new(&[TENDRILS, MEMNITE, ORNITHOPTER, SWAMP], &[SWAMP]);
    let library = vec![at("Swamp", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20,
         "hand": [at("Memnite", json!({})), at("Memnite", json!({})), at("Tendrils of Agony", json!({})),
                  at("Ornithopter", json!({}))],
         "battlefield": vec![at("Swamp", json!({})); 4], "library": library.clone()},
        {"playerId": "opponent", "life": 20, "library": library}
    ]});
    let agent = cards.agent();
    let (mut copies, mut lives) = (0, (0, 0));
    cards.play(&there, |state, request| {
        lives = (state.players[0].life, state.players[1].life);
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        if request.kind != DecisionKind::Priority {
            let copy = request.id.contains("chooseOption:");
            copies += usize::from(copy);
            return Some(if copy {
                answer(&agent, state, request)
            } else {
                nothing(request)
            });
        }
        if !state.stack.is_empty() {
            return Some(nothing(request));
        }
        let offered = asked(state, request).actions();
        let cast = |name: &str, aim: &str| {
            offered.iter().position(|a| {
                a.label().as_str().contains(&format!("Cast {name}"))
                    && a.targets().json(true).contains(aim)
            })
        };
        Some(
            cast("Memnite", "")
                .or_else(|| cast("Tendrils", "opponent"))
                .unwrap_or_else(|| nothing(request)),
        )
    });
    assert_eq!(copies, 2, "one question a copy");
    assert_eq!(lives, (26, 14));
}

pub const BESEECH: Printed = (
    "Beseech the Mirror",
    "Sorcery",
    "{1}{B}{B}{B}",
    "",
    "Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)\nSearch your library for a card, exile it face down, then shuffle. If this spell was bargained, you may cast the exiled card without paying its mana cost if that spell's mana value is 4 or less. Put the exiled card into your hand if it wasn't cast this way.",
);

/// The card found waits where its free cast takes it from, or goes to hand.
#[test]
fn a_card_beseech_finds_can_be_cast_in_the_net() {
    let net = Match::new(&[BESEECH, TENDRILS, MEMNITE, SWAMP], &[SWAMP]).net();
    let given = sym!("givenKept:me:Tendrils of Agony");
    let moves = net.transitions.all();
    let named = |arcs: &[(Sym, Expr)]| arcs.iter().any(|(place, _)| *place == given);
    let (mut found, mut cast, mut kept) = (0, 0, 0);
    for t in moves {
        found += usize::from(named(&t.outputs) && t.id.contains("Beseech"));
        cast += usize::from(named(&t.inputs) && t.is("cast"));
        kept += usize::from(named(&t.inputs) && t.id.starts_with("leave:"));
    }
    assert!(found > 0 && cast > 0 && kept == 1, "{found} {cast} {kept}");
}

/// Four mana and an artifact: Beseech, bargained, casts Tendrils for the last four points.
#[test]
fn a_bargained_beseech_wins_with_tendrils() {
    let cards = Match::new(&[BESEECH, TENDRILS, MEMNITE, SWAMP], &[SWAMP]);
    let mut library = vec![at("Swamp", json!({})); 8];
    library.extend(vec![at("Tendrils of Agony", json!({})); 2]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Beseech the Mirror", json!({}))],
         "battlefield": [at("Swamp", json!({})), at("Swamp", json!({})), at("Swamp", json!({})), at("Swamp", json!({})),
                         at("Memnite", json!({"tapped": true}))], "library": library},
        {"playerId": "opponent", "life": 4, "library": vec![at("Swamp", json!({})); 12]}
    ]});
    let agent = cards.agent();
    let mut done: Vec<String> = vec![];
    let winner = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        done.push(format!(
            "{:?} {} | {} | {:?}",
            request.kind,
            request.id,
            request.options[taken].label,
            request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        ));
        taken
    });
    assert_eq!(winner.as_deref(), Some("me"), "{done:#?}");
}
