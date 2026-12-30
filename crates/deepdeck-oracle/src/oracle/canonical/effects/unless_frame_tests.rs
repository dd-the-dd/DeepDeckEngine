//! `EFFECT unless PAYER COST` (CR 118.12) through every program parent that
//! lowers the shared sequence: one `tryPayCost` by the bound payer, then the
//! guarded actions when it was not paid.
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};
use serde_json::{Value, json};

fn parse(type_line: &str, text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: "Unless Witness".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    })
}

fn rule(type_line: &str, text: &str) -> Value {
    let parsed = parse(type_line, text);
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    parsed.abilities[0].rule.clone().expect("canonical rule")
}

fn self_controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn target_controller(id: &str) -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "chosenTarget", "id": id } })
}

/// The two steps an `unless` payment frame lowers to.
fn unless_payment(id: &str, player: Value, cost: Value, guarded: Value) -> [Value; 2] {
    [
        json!({ "kind": "tryPayCost", "id": id, "player": player, "cost": cost }),
        json!({
            "kind": "conditional",
            "condition": {
                "kind": "costWasPaid", "decisionId": id, "value": false, "required": true,
            },
            "then": guarded,
            "else": [],
        }),
    ]
}

#[test]
fn the_controller_pays_with_ordinary_payment_actions() {
    // Archway Commons and the upkeep-tax creatures: payer `you`.
    for (type_line, text, cost) in [
        (
            "Land",
            "When this land enters, sacrifice it unless you pay {1}.",
            json!({ "kind": "payMana", "manaCost": "{1}" }),
        ),
        (
            "Creature — Spirit",
            "At the beginning of your upkeep, sacrifice this creature unless you discard a card.",
            json!({ "kind": "discardCard", "where": null }),
        ),
        (
            "Creature — Elemental",
            "At the beginning of your upkeep, sacrifice this creature unless you sacrifice a land.",
            json!({
                "kind": "sacrificePermanent",
                "where": { "kind": "cardTypeContains", "value": "Land" },
            }),
        ),
    ] {
        let rule = rule(type_line, text);
        assert_eq!(
            rule["effects"],
            json!(unless_payment(
                "unlessPayment0",
                self_controller(),
                cost,
                json!([{ "kind": "sacrificePermanent", "permanent": { "kind": "self" } }]),
            )),
            "{text}"
        );
    }
}

#[test]
fn the_guarded_action_target_controller_pays_in_every_ability_context() {
    // Activated ability (Daring Apprentice family): `its controller`.
    let activated = rule(
        "Creature — Wizard",
        "{T}: Counter target spell unless its controller pays {1}.",
    );
    assert_eq!(
        activated["effects"],
        json!(unless_payment(
            "unlessPayment0",
            target_controller("targetSpell"),
            json!({ "kind": "payMana", "manaCost": "{1}" }),
            json!([{ "kind": "counterSpell", "spell": { "kind": "chosenTarget", "id": "targetSpell" } }]),
        ))
    );
    // A tapped permanent target (Icy Manipulator-style tax).
    let tap = rule(
        "Artifact",
        "{1}, {T}: Tap target creature unless its controller pays 2 life.",
    );
    assert_eq!(
        tap["effects"][0]["player"],
        target_controller("targetPermanent")
    );
    assert_eq!(
        tap["effects"][0]["cost"],
        json!({ "kind": "payLife", "amount": { "kind": "integer", "value": 2 } })
    );
    // Modal spell: the payment result id is local to its mode.
    let modal = rule(
        "Instant",
        "Choose one —\n• Counter target spell unless its controller pays {4}.\n• Draw two cards.",
    );
    let mode = &modal["effects"][0]["then"];
    assert_eq!(mode[0]["id"], "mode1:unlessPayment0");
    assert_eq!(mode[1]["condition"]["decisionId"], "mode1:unlessPayment0");
    assert_eq!(mode[0]["player"], target_controller("mode1:targetSpell"));
}

#[test]
fn a_later_sentence_and_a_postposed_x_compose_with_the_frame() {
    // Dissolve-like spell with a tax: the following sentence is unguarded.
    let spell = rule(
        "Instant",
        "Counter target spell unless its controller pays {1}. Scry 1.",
    );
    let effects = spell["effects"].as_array().expect("effects");
    assert_eq!(effects[0]["kind"], "tryPayCost");
    assert_eq!(effects[1]["then"][0]["kind"], "counterSpell");
    assert_eq!(effects[2]["kind"], "lookAtTopCards");
    // `where X` defines the payment amount before the attempt (CR 107.3).
    let tax = rule(
        "Creature — Wizard",
        "Sacrifice this creature: Counter target instant or sorcery spell unless its controller pays {X}, where X is this creature's power.",
    );
    assert_eq!(tax["effects"][0]["kind"], "bind");
    assert_eq!(
        tax["effects"][1]["cost"],
        json!({ "kind": "payMana", "genericAmount": { "kind": "boundValue", "id": "whereX" } })
    );
    // Alpharael: the frame guards only its own sentence's action.
    let discard = rule(
        "Creature — Angel",
        "When this creature enters, draw two cards. Then discard two cards unless you discard an artifact card.",
    );
    let effects = discard["effects"].as_array().expect("effects");
    assert_eq!(effects[0]["kind"], "drawCards");
    assert_eq!(effects[1]["id"], "unlessPayment1");
    assert_eq!(
        effects[1]["cost"],
        json!({ "kind": "discardCard", "where": { "kind": "cardTypeContains", "value": "Artifact" } })
    );
    assert_eq!(effects[2]["then"][0]["kind"], "discardCards");
}

#[test]
fn new_payer_and_cost_combinations_need_no_new_production() {
    // A third-person sacrifice by the controller of a destroyed target.
    let destroy = rule(
        "Sorcery",
        "Destroy target artifact unless its controller sacrifices a creature of their choice.",
    );
    assert_eq!(
        destroy["effects"],
        json!(unless_payment(
            "unlessPayment0",
            target_controller("targetPermanent"),
            json!({
                "kind": "sacrificePermanent",
                "where": { "kind": "cardTypeContains", "value": "Creature" },
            }),
            json!([{ "kind": "destroyPermanent", "permanent": { "kind": "chosenTarget", "id": "targetPermanent" } }]),
        ))
    );
    // A bounce taxed with a discard by the returned creature's controller.
    let bounce = rule(
        "Instant",
        "Return target creature to its owner's hand unless its controller discards a card.",
    );
    assert_eq!(
        bounce["effects"][0]["player"],
        target_controller("targetPermanent")
    );
    assert_eq!(bounce["effects"][0]["cost"]["kind"], "discardCard");
}

#[test]
fn an_unless_condition_negates_the_shared_controller_guard() {
    let pirate = rule(
        "Creature — Pirate",
        "When this creature enters, you lose 2 life unless you control another Pirate.",
    );
    let effects = pirate["effects"].as_array().expect("effects");
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0]["kind"], "conditional");
    assert_eq!(effects[0]["condition"]["kind"], "not");
    assert_eq!(effects[0]["then"][0]["kind"], "loseLife");
}

#[test]
fn the_single_sentence_counter_tax_keeps_its_promoted_ir() {
    let rule = rule(
        "Instant",
        "Counter target spell unless its controller pays {3}.",
    );
    assert_eq!(rule["effects"][0]["id"], "resolutionPayment0");
    assert_eq!(rule["effects"][1]["then"][0]["kind"], "counterStackObject");
}

/// The entering source is the only object the condition's `it` can denote
/// (CR 603.2, 608.2c).
#[test]
fn the_event_source_is_the_pronoun_of_an_unless_condition() {
    let rule = rule(
        "Creature — Zombie",
        "When this creature enters, sacrifice it unless it's attacking.",
    );
    let source = serde_json::json!({"kind": "self"});
    assert_eq!(
        rule["effects"][0]["condition"]["operand"],
        serde_json::json!({"kind": "isAttacking", "object": source}),
        "{rule:#}"
    );
    assert_eq!(rule["effects"][0]["then"][0]["permanent"], source);
}

#[test]
fn unsupported_unless_shapes_stay_explicit_failures() {
    for (type_line, text, state) in [
        (
            "Enchantment",
            "At the beginning of your upkeep, sacrifice this enchantment unless each opponent pays {3}.",
            "sequence.unless.payer.indefinite-player",
        ),
        (
            "Creature — Zombie",
            "When this creature enters, destroy target creature unless it's attacking.",
            // Read as a state condition; its `it` has no proven antecedent
            // beside a declared target.
            "condition.sentence.object.antecedent",
        ),
        // `that player` without a triggering player, a declared player or
        // a player the guarded action acts on: never guessed. (The event's
        // player pays: `the_event_player_and_the_acting_player_pay`.)
        (
            "Enchantment",
            "When this enchantment enters, you may draw a card unless that player pays {4}.",
            "sequence.unless.payer.bound-player",
        ),
    ] {
        let parsed = parse(type_line, text);
        assert_ne!(parsed.status, "canonical", "{text}");
        assert!(
            parsed.abilities[0]
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.state.as_deref() == Some(state)),
            "{text}: {:#?}",
            parsed.abilities[0].diagnostics
        );
    }
    // A payment scaled by `for each` is one repeated payment (CR 118.12),
    // not an unclosed suffix of the exception.
    let scaled = rule(
        "Creature — Beast",
        "At the beginning of your upkeep, put a wind counter on this creature, then sacrifice this creature unless you pay {G} for each wind counter on it.",
    )
    .to_string();
    assert!(scaled.contains("\"times\""), "{scaled}");
}

/// Escape creatures (`When this creature enters, sacrifice it unless it
/// escaped.`, CR 702.138c): the guarded sacrifice is skipped when the
/// source's cast record says it escaped.
#[test]
fn escape_cast_record_guards_the_entry_sacrifice() {
    let rule = rule(
        "Creature \u{2014} Zombie",
        // The face's own escape keyword produces the cast record it reads.
        "When this creature enters, sacrifice it unless it escaped.\nEscape\u{2014}{3}{B}{B}, Exile three other cards from your graveyard.",
    );
    let text = rule.to_string();
    assert!(text.contains("sacrifice"), "{rule:#}");
    assert!(text.contains("scape"), "{rule:#}");
}

/// The first step of `kind`, searching nested programs in order.
fn find_kind<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) if map.get("kind").and_then(Value::as_str) == Some(kind) => Some(value),
        Value::Object(map) => map.values().find_map(|child| find_kind(child, kind)),
        Value::Array(items) => items.iter().find_map(|child| find_kind(child, kind)),
        _ => None,
    }
}

/// CR 118.12 with payers the binding environment or the guarded action
/// names: the event's player (Nether Void), the player the guarded action
/// acts on (Painful Quandary, Mogis), the controller of the event's object
/// (Plague Fiend).
#[test]
fn the_event_player_and_the_acting_player_pay() {
    let triggering_player = json!({ "kind": "triggeringPlayer" });
    for (type_line, text, guarded, payer) in [
        (
            "Enchantment",
            "Whenever a player casts a spell, counter it unless that player pays {3}.",
            None,
            triggering_player.clone(),
        ),
        (
            "Enchantment",
            "Whenever an opponent casts a spell, that player loses 5 life unless they discard a card.",
            Some("loseLife"),
            triggering_player.clone(),
        ),
        (
            "Legendary Enchantment Creature \u{2014} God",
            "At the beginning of each opponent's upkeep, this creature deals 2 damage to that player unless they sacrifice a creature of their choice.",
            Some("dealDamage"),
            triggering_player.clone(),
        ),
        (
            "Creature \u{2014} Horror",
            "Whenever this creature deals combat damage to a creature, destroy that creature unless its controller pays {2}.",
            Some("destroyPermanent"),
            json!({ "kind": "controllerOf", "object": { "kind": "triggeringPermanent" } }),
        ),
    ] {
        let rule = rule(type_line, text);
        let payment = find_kind(&rule["effects"], "tryPayCost")
            .unwrap_or_else(|| panic!("{text}: a payment step in {rule:#}"));
        assert_eq!(payment["player"], payer, "{text}");
        if let Some(guarded) = guarded {
            let unpaid = find_kind(&rule["effects"], "conditional").expect("guard");
            assert_eq!(unpaid["then"][0]["kind"], guarded, "{text}: {rule:#}");
        }
    }
}

/// `unless they sacrifice a permanent or discard a card` (CR 118.12): the
/// payer may pay each alternative in turn; paying none performs the
/// guarded actions. In a distributed frame each player chooses.
#[test]
fn alternative_payments_nest_one_attempt_per_written_payment() {
    let hag = rule(
        "Creature \u{2014} Hag",
        "At the beginning of your upkeep, each opponent loses 3 life unless that player sacrifices a nonland permanent or discards a card.",
    );
    let each = find_kind(&hag["effects"], "forEachPlayer").expect("distributed frame");
    let steps = &each["effects"];
    assert_eq!(steps[0]["kind"], "tryPayCost");
    assert_eq!(steps[0]["id"], "unlessPayment0");
    let second = &steps[1]["then"];
    assert_eq!(second[0]["kind"], "tryPayCost");
    assert_eq!(second[0]["id"], "unlessPayment0:alternative1");
    assert_eq!(second[0]["player"], steps[0]["player"]);
    assert_eq!(second[0]["cost"]["kind"], "discardCard");
    assert_eq!(
        second[1]["condition"]["decisionId"],
        "unlessPayment0:alternative1"
    );
    assert_eq!(second[1]["then"][0]["kind"], "loseLife");
    // Unprinted combination: a declared target's controller with an elided
    // payment verb.
    let erosion = rule(
        "Sorcery",
        "Destroy target land unless its controller pays {1} or 1 life.",
    );
    let first = find_kind(&erosion["effects"], "tryPayCost").expect("payment");
    assert_eq!(
        first["cost"],
        json!({ "kind": "payMana", "manaCost": "{1}" })
    );
    let text = erosion.to_string();
    assert!(text.contains("unlessPayment0:alternative1"), "{erosion:#}");
    assert!(text.contains("payLife"), "{erosion:#}");
}

/// `unless any player pays`, `unless an opponent pays` (CR 118.12, 101.4):
/// the payment is offered to the population, and the guarded actions are
/// what happens when nobody pays.
#[test]
fn an_indefinite_payer_is_offered_the_payment() {
    for (payer, players) in [
        ("any player", "eachPlayer"),
        ("a player", "eachPlayer"),
        ("an opponent", "opponentsOf"),
    ] {
        let rule = rule(
            "Enchantment",
            &format!(
                "At the beginning of your upkeep, sacrifice this enchantment unless {payer} pays {{3}}."
            ),
        );
        let offer = &rule["effects"][0];
        assert_eq!(offer["kind"], "offerAction", "{rule:#}");
        assert_eq!(offer["players"]["kind"], players);
        assert_eq!(offer["action"]["kind"], "payCost");
        assert_eq!(offer["action"]["cost"]["manaCost"], "{3}");
        assert!(offer.get("onPerformed").is_none());
        assert_eq!(offer["onDeclined"].as_array().map(Vec::len), Some(1));
    }
}
