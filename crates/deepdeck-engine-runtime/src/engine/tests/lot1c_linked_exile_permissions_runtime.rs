//! Played from real Oracle text: the cards exiled with a permanent, whoever
//! owns them, cast or played through it (CR 607.2a, 601.2a, 305.1), as
//! though they had flash (CR 702.8a) or with mana of any type (CR 609.4b).
use super::lot1c_play_support::*;
use super::*;

const SPECTER: &str = "Flying\nWhenever this creature deals combat damage to a player, that player exiles the top card of their library.\nYou may play lands and cast spells from among cards exiled with this creature.";
const AZULA: &str = "When Azula enters, target opponent exiles a nontoken creature they control, then they exile a nonland card from their graveyard.\nDuring your turn, you may cast cards exiled with Azula and you may cast them as though they had flash. Mana of any type can be spent to cast those spells.";
const VAULT: &str =
    "{T}: Exile target card from a graveyard.\nYou may play cards exiled with this artifact.";
const ROGUE_CLASS: &str = "(Gain the next level as a sorcery to add its ability.)\nWhenever a creature you control deals combat damage to a player, exile the top card of that player's library face down. You may look at it for as long as it remains exiled.\n{1}{U}{B}: Level 2\nCreatures you control have menace.\n{2}{U}{B}: Level 3\nYou may play cards exiled with this Class, and you may spend mana as though it were mana of any color to cast those spells.";

/// `player`'s card in exile, exiled with `source`.
fn exiled_with(engine: &mut GameEngine, source: &str, player: usize, card: CardDefinition) {
    let id = card.id.clone();
    engine.state.players[player]
        .exile
        .push(card_of(card, player));
    engine.state.rule_modifiers.push(json!({
        "kind": "exiledWithSource",
        "sourceCardInstanceId": source,
        "cardInstanceId": id,
        "returnWhenSourceLeaves": false,
    }));
}

fn spell(id: &str, cost: &str) -> CardDefinition {
    compiled(id, "Sorcery", cost, None, "You gain 1 life.")
}

#[test]
fn the_exiled_lands_are_played_and_the_exiled_spells_cast_by_its_controller() {
    let mut engine = table(1);
    let specter = compiled(
        "specter",
        "Creature \u{2014} Specter",
        "{U/B}{U/B}{U/B}",
        Some(("2", "3")),
        SPECTER,
    );
    engine.state.players[0].battlefield = vec![card_of(specter, 0)];
    exiled_with(&mut engine, "specter", 1, spell("stolen", "{R}"));
    exiled_with(
        &mut engine,
        "specter",
        1,
        test_definition("isle", "Basic Land - Island"),
    );
    // Exiled by something else: not permitted.
    engine.state.players[1]
        .exile
        .push(card_of(spell("elsewhere", "{R}"), 1));
    admit(&mut engine);
    assert!(offers(&engine, 0, "elsewhere").is_empty());
    engine.state.priority_player = Some(1);
    assert!(offers(&engine, 1, "stolen").is_empty(), "its owner may not");
    play(&mut engine, 0, "stolen", is_cast);
    assert_eq!(engine.state.players[0].life, 21);
    // The card goes to its owner's graveyard (CR 400.3).
    assert_eq!(ids(&engine.state.players[1].graveyard), ["stolen"]);
    play(&mut engine, 0, "isle", |action| {
        action.kind == ActionKind::PlayLand
    });
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.definition.id == "isle" && card.owner == "player-1")
    );
}

#[test]
fn the_exiled_cards_are_cast_with_flash_and_any_mana_on_its_controllers_turn_only() {
    let mut engine = table(0);
    let azula = compiled(
        "Azula",
        "Legendary Creature \u{2014} Human Noble Rogue",
        "{2}{U}{B}{B}",
        Some(("4", "4")),
        AZULA,
    );
    engine.state.players[0].battlefield = vec![card_of(azula, 0)];
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "B".to_string(),
        spend_restriction: None,
    }];
    exiled_with(&mut engine, "Azula", 1, spell("stolen", "{G}"));
    admit(&mut engine);
    // Not a time a sorcery could be cast, but its controller's turn.
    engine.state.step = GameStep::EndStep;
    assert!(offers(&engine, 0, "stolen").iter().any(is_cast));
    engine.state.active_player = 1;
    assert!(
        offers(&engine, 0, "stolen").is_empty(),
        "an opponent's turn"
    );
    engine.state.active_player = 0;
    play(&mut engine, 0, "stolen", is_cast);
    assert_eq!(engine.state.players[0].life, 21);
}

#[test]
fn a_card_exiled_by_the_ability_is_linked_and_playable_until_the_source_leaves() {
    let mut engine = table(1);
    let vault = compiled("vault", "Artifact", "{2}", None, VAULT);
    engine.state.players[0].battlefield = vec![card_of(vault, 0)];
    engine.state.players[1].graveyard = vec![card_of(spell("buried", "{R}"), 1)];
    admit(&mut engine);
    assert!(
        offers(&engine, 0, "buried").is_empty(),
        "still in the graveyard"
    );
    play(&mut engine, 0, "vault", is_activation);
    assert_eq!(ids(&engine.state.players[1].exile), ["buried"]);
    engine.state.priority_player = Some(0);
    assert!(offers(&engine, 0, "buried").iter().any(is_cast));
    engine.state.players[0].battlefield.clear();
    assert!(
        offers(&engine, 0, "buried").is_empty(),
        "no source, no permission"
    );
}

/// A face-down exiled card is played for its own characteristics (CR
/// 406.3a), only from the level that grants the permission (CR 717.4).
#[test]
fn the_cards_a_class_exiled_face_down_are_played_from_its_third_level() {
    let mut engine = table(0);
    let class = compiled(
        "class",
        "Enchantment \u{2014} Class",
        "{U}{B}",
        None,
        ROGUE_CLASS,
    );
    engine.state.players[0].battlefield = vec![card_of(class, 0)];
    engine.state.players[0]
        .battlefield
        .extend(vanilla("thief", "Creature \u{2014} Rogue", 0, 1));
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "B".to_string(),
        spend_restriction: None,
    }];
    engine.state.players[1].library = vec![card_of(spell("stolen", "{G}"), 1)];
    admit(&mut engine);
    engine
        .deal_damage_amount_with_kind_and_origin(
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            2,
            "thief-0",
            true,
            QuantityOrigin::Effect,
            None,
        )
        .expect("the damage is dealt");
    settle(&mut engine, &mut EmeritusDecisionProvider);
    assert_eq!(ids(&engine.state.players[1].exile), ["stolen"]);
    engine.state.priority_player = Some(0);
    assert!(offers(&engine, 0, "stolen").is_empty(), "level 1");
    engine.state.players[0].battlefield[0]
        .counters
        .insert("classLevel".to_string(), 3);
    play(&mut engine, 0, "stolen", is_cast);
    assert_eq!(engine.state.players[0].life, 21);
}
