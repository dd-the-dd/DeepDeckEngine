//! A card that may enter as a copy, with a good creature in play or none.

use super::whole::{AtOnce, agent, asked, card, chosen, offer, position};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_card_compiler::{PlayableCardInput, compile_playable_card};
use deepdeck_net::Ir;
use deepdeck_oracle::oracle::OracleCardParseRequest;
use std::rc::Rc;

fn compiled(name: &str, type_line: &str, cost: &str, size: &str, text: &str) -> Ir {
    let (power, toughness) = size
        .split_once('/')
        .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())));
    let card = compile_playable_card(PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: vec![],
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(card.unexecutable_rule_count, 0, "{name}");
    let json = serde_json::to_string(&card.card).expect("a definition");
    Ir::parse(&json).expect("a definition")
}

fn bird() -> Ir {
    compiled(
        "Mockingbird",
        "Creature — Bird Bard",
        "{X}{U}",
        "1/1",
        "Flying\nYou may have this creature enter as a copy of any creature on the battlefield with mana value less than or equal to the amount of mana spent to cast this creature, except it's a Bird in addition to its other types and it has flying.",
    )
}
fn guide() -> Ir {
    compiled(
        "Soul Guide",
        "Creature — Human Cleric",
        "{W}",
        "1/2",
        "Whenever another creature you control enters, you gain 1 life and get {E}.",
    )
}
fn goyf() -> Ir {
    compiled(
        "Goyf",
        "Creature — Lhurgoyf",
        "{2}{B}",
        "5/6",
        "Deathtouch, lifelink",
    )
}
fn island() -> Ir {
    compiled("Island", "Basic Land — Island", "", "", "")
}

/// My main phase with these Islands, the bird in my hand and these creatures: what is done, the line it
/// is the start of, and what is copied when the Engine asks (Playbook v2 is never asked: `Quiet`).
fn planned(lands: usize, mine: Vec<Ir>, theirs: Vec<Ir>) -> (String, String, String) {
    let agent = agent(&[bird(), guide(), island()], Rc::<AtOnce>::default());
    let mut board: Vec<Ir> = (0..lands)
        .map(|i| card(&format!("l{i}"), island(), "p1"))
        .collect();
    let there = |cards: Vec<Ir>, owner: &str| -> Vec<Ir> {
        let each = cards.into_iter().enumerate();
        each.map(|(i, c)| card(&format!("{owner}c{i}"), c, owner))
            .collect()
    };
    board.extend(there(mine.clone(), "p1"));
    let mut options: Vec<Ir> = (0..lands as i64)
        .map(|x| {
            offer("castSpell", "h1")
                .with("id", format!("cast:x{x}"))
                .with("decisions", deepdeck_net::ir!({"xValue": x}))
        })
        .collect();
    options.push(deepdeck_net::ir!({"id": "pass", "kind": "passPriority", "label": "Pass"}));
    let mut copied: Vec<(Vec<&str>, usize)> = vec![(vec![], 0)];
    copied.extend((!mine.is_empty()).then_some((vec!["p1c0"], 1)));
    copied.extend((!theirs.is_empty()).then_some((vec!["p2c0"], 2)));
    let copied: Vec<Ir> = copied
        .into_iter()
        .map(|(ids, n)| {
            offer("chooseReplacement", "h1")
                .with("id", format!("copy:{n}"))
                .with("decisions", deepdeck_net::ir!({"entryCopy": Ir::list(ids)}))
        })
        .collect();
    let hand = vec![card("h1", bird(), "p1")];
    let there_now = position("precombatMain", 20, hand, board, there(theirs, "p2"), &[]);
    let decision: Decision = asked("priority", options, there_now.clone());
    let action = chosen(&agent, &decision);
    let record = agent.decision_record().expect("it was weighed");
    let best = record.get("best").items().first().expect("a line");
    let line = best.items().first().expect("its label").py_str();
    let copy = if line.contains("as a copy") {
        chosen(&agent, &asked("replacementChoice", copied, there_now))
    } else {
        String::new()
    };
    (action, line, copy)
}

#[test]
fn it_copies_the_best_creature_it_pays_for() {
    let (action, line, copy) = planned(1, vec![guide()], vec![]);
    assert!(line.contains("as a copy of Soul Guide"), "{line}");
    assert_eq!((action.as_str(), copy.as_str()), ("cast:x0", "copy:1"));
    let (action, line, copy) = planned(3, vec![guide()], vec![goyf()]);
    assert!(line.contains("as a copy of Goyf"), "{line}");
    assert_eq!((action.as_str(), copy.as_str()), ("cast:x2", "copy:2"));
    // (one more land changes nothing: no more is paid than the copy takes)
    let (action, line, copy) = planned(4, vec![guide()], vec![goyf()]);
    assert!(line.contains("as a copy of Goyf"), "{line}");
    assert_eq!((action.as_str(), copy.as_str()), ("cast:x2", "copy:2"));
}

#[test]
fn what_costs_more_than_it_may_pay_is_not_copied() {
    let (_, line, _) = planned(1, vec![], vec![goyf()]);
    assert!(!line.contains("as a copy"), "{line}");
}
