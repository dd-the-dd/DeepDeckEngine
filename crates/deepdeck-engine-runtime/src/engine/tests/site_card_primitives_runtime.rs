//! Primitives the site deck cards need, run from real Oracle text: the
//! per-event casting increase of any caster (CR 601.2f), the cross-zone
//! colour-setting characteristic and spend-as-any-color permissions (CR
//! 105.2c, 609.4b), damage history read for one source (CR 120.2), the
//! `another` action-result quantifier, the countered-this-way follow-up and
//! meld (CR 701.42, 712.4).
use super::*;

fn parsed_rules(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect()
}

/// The first value of `kind` anywhere in `value`, depth first.
fn find_kind<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    if value["kind"].as_str() == Some(kind) {
        return Some(value);
    }
    match value {
        Value::Object(fields) => fields.values().find_map(|child| find_kind(child, kind)),
        Value::Array(items) => items.iter().find_map(|child| find_kind(child, kind)),
        _ => None,
    }
}

fn permanent(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

const DAMPING_SPHERE: &str = "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.\nEach spell a player casts costs {1} more to cast for each other spell that player has cast this turn.";

fn spell_cast(engine: &mut GameEngine, player: &str, card: &str) {
    engine.record_event(
        "spellCast",
        Some(player.to_string()),
        Some(card.to_string()),
        json!({}),
    );
}

/// CR 601.2f: each player's spells cost {1} more per spell that same
/// player already cast this turn; the static source's controller is not
/// the counted player.
#[test]
fn a_per_spell_increase_counts_only_the_casting_players_spells_this_turn() {
    let rules = parsed_rules("Damping Sphere", "Artifact", "{2}", DAMPING_SPHERE);
    let modifier = find_kind(&rules[1], "additionalCastingCost").expect("the increase");
    assert_eq!(modifier["players"], json!({ "kind": "eachPlayer" }));
    assert_eq!(
        modifier["perEvent"]["player"],
        json!({ "kind": "castingPlayer" })
    );
    assert!(rules.iter().all(rule_is_executable));
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield =
        vec![permanent("damping-sphere", "Artifact", rules, "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let spell = test_definition("probe-spell", "Instant");
    let none = BTreeMap::new();
    assert!(
        engine
            .casting_additional_mana_costs(&spell, "player-0", &none)
            .is_empty()
    );
    spell_cast(&mut engine, "player-0", "first");
    spell_cast(&mut engine, "player-0", "second");
    spell_cast(&mut engine, "player-1", "theirs");
    assert_eq!(
        engine.casting_additional_mana_costs(&spell, "player-0", &none),
        vec!["{1}".to_string(), "{1}".to_string()]
    );
    assert_eq!(
        engine.casting_additional_mana_costs(&spell, "player-1", &none),
        vec!["{1}".to_string()],
        "the sphere's controller is taxed for its own spells too"
    );
}

const MYCOSYNTH_LATTICE: &str = "All permanents are artifacts in addition to their other types.\nAll cards that aren't on the battlefield, spells, and permanents are colorless.\nPlayers may spend mana as though it were mana of any color.";

fn colored(id: &str, type_line: &str, mana_cost: &str, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    let mut instance = test_instance(id, definition, owner);
    instance.summoning_sick = false;
    instance
}

/// CR 105.2c, 613.1e: the colour effect reaches cards in every zone, spells
/// and permanents, and ends with its source.
#[test]
fn a_cross_zone_colorless_effect_reaches_hands_spells_and_permanents() {
    let rules = parsed_rules("Mycosynth Lattice", "Artifact", "{6}", MYCOSYNTH_LATTICE);
    assert!(rules.iter().all(rule_is_executable), "{rules:#?}");
    let card_colors = find_kind(&rules[1], "setCardColors").expect("the card colour effect");
    assert_eq!(card_colors["colors"], json!([]));
    assert_eq!(
        card_colors["cards"]["sets"],
        json!([{ "kind": "cardsOutsideBattlefield" }, { "kind": "spellsOnStack" }])
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("mycosynth-lattice", "Artifact", rules, "player-0"),
        colored("red-bear", "Creature - Bear", "{1}{R}", "player-0"),
    ];
    engine.state.players[1].hand = vec![colored("blue-card", "Instant", "{U}", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.refresh_card_color_effects();
    assert!(card_color_symbols(&engine.state.players[1].hand[0].definition).is_empty());
    let bear = engine.state.players[0].battlefield[1].clone();
    assert!(engine.permanent_color_symbols(&bear).is_empty());

    // CR 609.4b: every player's mana pays coloured symbols, spells and
    // abilities alike; {C} still needs colourless mana.
    let spell = engine.state.players[1].hand[0].definition.clone();
    assert_eq!(
        engine.apply_mana_spending_allowances("player-1", &spell, None, vec!["{U}{C}".to_string()]),
        vec!["{1}{C}".to_string()]
    );
    assert_eq!(
        engine.apply_activation_mana_spending_allowances("player-0", None, vec!["{G}".to_string()]),
        vec!["{1}".to_string()]
    );

    // Without its source the effect and the allowance end.
    engine.state.players[0].battlefield.remove(0);
    engine.refresh_card_color_effects();
    assert_eq!(
        card_color_symbols(&engine.state.players[1].hand[0].definition),
        BTreeSet::from(["U".to_string()])
    );
    let bear = engine.state.players[0].battlefield[0].clone();
    assert_eq!(
        engine.permanent_color_symbols(&bear),
        BTreeSet::from(["R".to_string()])
    );
}

const PAINTERS_SERVANT: &str = "As this creature enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors.";

/// CR 105.3: `in addition to their other colors` adds the stored colour to
/// every object, on and off the battlefield.
#[test]
fn a_chosen_color_added_in_every_zone_keeps_the_other_colors() {
    let rules = parsed_rules(
        "Painter's Servant",
        "Artifact Creature - Scarecrow",
        "{2}",
        PAINTERS_SERVANT,
    );
    assert!(rules.iter().all(rule_is_executable), "{rules:#?}");
    let added = find_kind(&rules[1], "addCardColors").expect("the card colour addition");
    let decision_id = added["colors"]["decisionId"]
        .as_str()
        .expect("the stored colour")
        .to_string();
    assert!(
        find_kind(&rules[1], "addColor").is_some(),
        "the permanents' addition"
    );
    let mut painter = permanent(
        "painters-servant",
        "Artifact Creature - Scarecrow",
        rules,
        "player-0",
    );
    painter.definition.rules.push(json!({
        "kind": "storedDecisionValue",
        "decisionId": decision_id,
        "value": "blue",
    }));
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        painter,
        colored("red-bear", "Creature - Bear", "{1}{R}", "player-0"),
    ];
    engine.state.players[1].library = vec![colored("green-card", "Sorcery", "{G}", "player-1")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.refresh_card_color_effects();
    assert_eq!(
        card_color_symbols(&engine.state.players[1].library[0].definition),
        BTreeSet::from(["G".to_string(), "U".to_string()])
    );
    let bear = engine.state.players[0].battlefield[1].clone();
    assert_eq!(
        engine.permanent_color_symbols(&bear),
        BTreeSet::from(["R".to_string(), "U".to_string()])
    );
}

/// CR 609.4b: an allowance scoped to the abilities of creatures its holder
/// controls rewrites only their activation costs.
#[test]
fn an_activation_scoped_allowance_covers_only_the_matching_permanents() {
    let rules = parsed_rules(
        "Probe Cauldron",
        "Artifact",
        "{2}",
        "You may spend mana as though it were mana of any color to activate abilities of creatures you control.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("probe-cauldron", "Artifact", rules, "player-0"),
        colored("my-bear", "Creature - Bear", "{1}{G}", "player-0"),
        colored("my-rock", "Artifact", "{2}", "player-0"),
    ];
    engine.state.players[1].battlefield = vec![colored(
        "their-bear",
        "Creature - Bear",
        "{1}{G}",
        "player-1",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let bear = engine.state.players[0].battlefield[1].clone();
    let rock = engine.state.players[0].battlefield[2].clone();
    let theirs = engine.state.players[1].battlefield[0].clone();
    let cost = || vec!["{B}".to_string()];
    assert_eq!(
        engine.apply_activation_mana_spending_allowances("player-0", Some(&bear), cost()),
        vec!["{1}".to_string()]
    );
    assert_eq!(
        engine.apply_activation_mana_spending_allowances("player-0", Some(&rock), cost()),
        cost()
    );
    assert_eq!(
        engine.apply_activation_mana_spending_allowances("player-1", Some(&theirs), cost()),
        cost(),
        "only the source's controller holds it"
    );
    // A spell is not an activation.
    let spell = test_definition("probe-spell", "Instant");
    assert_eq!(
        engine.apply_mana_spending_allowances("player-0", &spell, None, cost()),
        cost()
    );
}

const HOPE_OF_GHIRAPUR: &str = "Flying\nSacrifice Hope of Ghirapur: Until your next turn, target player who was dealt combat damage by Hope of Ghirapur this turn can't cast noncreature spells.";

fn damage_record(engine: &mut GameEngine, player: &str, source: &str, combat: bool) {
    engine.record_event(
        "damageDealt",
        Some(player.to_string()),
        None,
        json!({ "amount": 1, "combat": combat, "source": source }),
    );
}

/// CR 120.2, 510.2: `dealt combat damage by SOURCE this turn` reads only the
/// combat damage records whose source is the ability's source.
#[test]
fn a_damage_history_by_the_source_ignores_other_sources_and_noncombat_damage() {
    let rules = parsed_rules(
        "Hope of Ghirapur",
        "Legendary Artifact Creature - Thopter",
        "{1}",
        HOPE_OF_GHIRAPUR,
    );
    assert!(rules.iter().all(rule_is_executable), "{rules:#?}");
    let history = rules
        .iter()
        .find_map(|rule| find_kind(rule, "countEventsThisTurn"))
        .expect("the damage history")
        .clone();
    assert_eq!(history["damageSource"], json!({ "kind": "self" }));
    assert_eq!(history["detail"], json!({ "combat": true }));

    let mut engine = test_engine(2);
    let hope = permanent(
        "hope",
        "Legendary Artifact Creature - Thopter",
        rules,
        "player-0",
    );
    engine.state.players[0].battlefield = vec![hope.clone()];
    let mut counted = history.clone();
    counted["player"] = json!({ "kind": "eachPlayer" });
    let count = |engine: &GameEngine| engine.event_history_count(&counted, "player-0", Some(&hope));
    damage_record(&mut engine, "player-1", "other-creature", true);
    damage_record(&mut engine, "player-1", "hope", false);
    assert_eq!(count(&engine), Some(0));
    damage_record(&mut engine, "player-1", "hope", true);
    assert_eq!(count(&engine), Some(1));
}

const ARID_ARCHWAY: &str = "This land enters tapped.\nWhen this land enters, return a land you control to its owner's hand. If another Desert was returned this way, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)\n{T}: Add {C}{C}.";

/// CR 109.1: `another Desert was returned this way` counts the returned
/// Deserts other than the source. A card keeps its instance id when it
/// moves to a hand, so the source returned by its own trigger is left out
/// of the count.
#[test]
fn another_restated_object_leaves_the_source_out_of_the_count() {
    let rules = parsed_rules("Arid Archway", "Land - Desert", "", ARID_ARCHWAY);
    assert!(rules.iter().all(rule_is_executable), "{rules:#?}");
    let count = rules
        .iter()
        .find_map(|rule| find_kind(rule, "setDifference"))
        .expect("the count without the source");
    assert_eq!(count["right"], json!({ "kind": "self" }));
    assert_eq!(count["left"]["kind"], json!("filterObjects"));
}
