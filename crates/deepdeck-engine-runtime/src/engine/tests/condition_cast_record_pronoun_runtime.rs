//! A cast-record pronoun with no proven antecedent names the spell itself
//! (CR 702.166b): `This spell costs {2} less to cast if it's bargained`
//! reads the bargain the casting declaration announced (CR 601.2b) while
//! the total cost is determined (CR 601.2f).
use super::*;

const HAMLET_GLUTTON: &str = "Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)\nThis spell costs {2} less to cast if it's bargained.\nTrample\nWhen this creature enters, you gain 3 life.";

fn hamlet_glutton() -> CardDefinition {
    hamlet_glutton_with(HAMLET_GLUTTON)
}

fn hamlet_glutton_with(oracle_text: &str) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: "hamlet-glutton".to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("6".to_string()),
        toughness: Some("6".to_string()),
        oracle: OracleCardParseRequest {
            card_name: "Hamlet Glutton".to_string(),
            type_line: "Creature — Giant".to_string(),
            mana_cost: Some("{5}{G}{G}".to_string()),
            oracle_text: Some(oracle_text.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

/// The reduction applies only when the casting declaration announced the
/// bargain cost; a declined bargain, or no announcement, pays the printed
/// cost.
#[test]
fn bargained_reduction_follows_the_announced_bargain() {
    let engine = test_engine(2);
    let glutton = hamlet_glutton();
    for (decisions, expected) in [
        (
            BTreeMap::from([("additionalCostMode".to_string(), json!(["pay"]))]),
            "{3}{G}{G}",
        ),
        (
            BTreeMap::from([("additionalCostMode".to_string(), json!("pay"))]),
            "{3}{G}{G}",
        ),
        (
            BTreeMap::from([("additionalCostMode".to_string(), json!(["decline"]))]),
            "{5}{G}{G}",
        ),
        (BTreeMap::new(), "{5}{G}{G}"),
    ] {
        let costs = engine
            .checked_casting_mana_costs(&glutton, "player-0", &decisions, None)
            .expect("the total cost is determined");
        assert_eq!(costs.concat(), expected, "{decisions:?}");
    }
}

/// The resolving spell and the permanent it became keep the same record:
/// the casting-time reading agrees with the flag the record keeps.
#[test]
fn bargain_announcement_and_cast_record_agree() {
    let engine = test_engine(2);
    let glutton = hamlet_glutton();
    let paid = BTreeMap::from([("additionalCostMode".to_string(), json!(["pay"]))]);
    let condition =
        json!({ "kind": "castChoiceMade", "spell": { "kind": "self" }, "choice": "bargain" });
    assert!(engine.condition_value(&condition, "player-0", &paid));
    assert!(
        engine
            .cast_choice_flags(&glutton, &paid)
            .contains(&"castChoice:bargain".to_string())
    );
    assert!(!engine.condition_value(&condition, "player-0", &BTreeMap::new()));
}

/// A kicker payment is its own optional additional cost (CR 702.33): a
/// kicked but not bargained spell keeps the printed generic cost, and the
/// bargain reduction follows only the bargain rule's own announcement
/// (CR 702.166b), whether or not the spell was also kicked.
#[test]
fn a_kicker_payment_is_not_read_as_a_bargain() {
    let engine = test_engine(2);
    let glutton = hamlet_glutton_with(&format!("Kicker {{1}}\n{HAMLET_GLUTTON}"));
    for (decisions, expected) in [
        (BTreeMap::from([("kicked".to_string(), json!(true))]), 6),
        (
            BTreeMap::from([
                ("kicked".to_string(), json!(true)),
                ("additionalCostMode".to_string(), json!(["pay"])),
            ]),
            4,
        ),
        (
            BTreeMap::from([
                ("kicked".to_string(), json!(false)),
                ("additionalCostMode".to_string(), json!(["decline"])),
            ]),
            5,
        ),
    ] {
        let costs = engine
            .checked_casting_mana_costs(&glutton, "player-0", &decisions, None)
            .expect("the total cost is determined");
        // The kicker cost is its own segment: the total generic amount and
        // the two green symbols are what the bargain reduction changes.
        let total = costs.concat();
        let generic: u32 = total
            .split(['{', '}'])
            .filter_map(|symbol| symbol.parse::<u32>().ok())
            .sum();
        assert_eq!(generic, expected, "{decisions:?}: {total}");
        assert_eq!(total.matches("{G}").count(), 2, "{decisions:?}: {total}");
    }
}
