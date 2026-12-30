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

/// My main phase with these Islands, the bird in my hand and these creatures: what is done, and the
/// line it is the start of.
fn planned(lands: usize, mine: Vec<Ir>, theirs: Vec<Ir>) -> (String, String) {
    let agent = agent(&[bird(), guide(), island()], Rc::<AtOnce>::default());
    let mut board: Vec<Ir> = (0..lands)
        .map(|i| card(&format!("l{i}"), island(), "p1"))
        .collect();
    let there = |cards: Vec<Ir>, owner: &str| -> Vec<Ir> {
        let each = cards.into_iter().enumerate();
        each.map(|(i, c)| card(&format!("{owner}c{i}"), c, owner))
            .collect()
    };
    board.extend(there(mine, "p1"));
    let mut options: Vec<Ir> = (0..lands as i64)
        .map(|x| {
            offer("castSpell", "h1")
                .with("id", format!("cast:x{x}"))
                .with("decisions", deepdeck_net::ir!({"xValue": x}))
        })
        .collect();
    options.push(deepdeck_net::ir!({"id": "pass", "kind": "passPriority", "label": "Pass"}));
    let decision: Decision = asked(
        "priority",
        options,
        position(
            "precombatMain",
            20,
            vec![card("h1", bird(), "p1")],
            board,
            there(theirs, "p2"),
            &[],
        ),
    );
    let action = chosen(&agent, &decision);
    let record = agent.decision_record().expect("it was weighed");
    let best = record.get("best").items().first().expect("a line");
    let line = best.items().first().expect("its label").py_str();
    println!(
        "PLAN|{lands} lands|{action}|{}",
        record.get("best").json(false)
    );
    for l in &agent.choice.borrow().as_ref().expect("lines").lines {
        println!("LINE|{}|{}", l.label, l.value);
    }
    let seat = agent.seat(&decision).ok().expect("a net");
    let search = agent.search(&seat.net, &seat.andor);
    let first = search.choose(
        &seat.marking,
        None,
        true,
        Some(2),
        true,
        5.0,
        None,
        None,
        false,
        false,
        false,
    );
    for l in &first.lines {
        println!("FIRST|{}|{}|{}", l.label, l.value, l.weighed);
    }
    (action, line)
}

#[test]
fn it_copies_the_best_creature_it_pays_for() {
    let (action, line) = planned(1, vec![guide()], vec![]);
    assert!(line.contains("as a copy of Soul Guide"), "{line}");
    assert_eq!(action, "cast:x0");
    let (action, line) = planned(3, vec![guide()], vec![goyf()]);
    assert!(line.contains("as a copy of Goyf"), "{line}");
    assert_eq!(action, "cast:x2");
    // (one more land changes nothing: no more is paid than the copy takes)
    let (action, line) = planned(4, vec![guide()], vec![goyf()]);
    assert!(line.contains("as a copy of Goyf"), "{line}");
    assert_eq!(action, "cast:x2");
}

#[test]
fn what_it_cannot_copy_yet_is_waited_for_by_value() {
    let (_, line) = planned(1, vec![], vec![goyf()]);
    assert!(!line.contains("as a copy"), "{line}");
}
