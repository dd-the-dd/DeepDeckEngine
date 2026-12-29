//! Real Oracle text -> primitive IR -> engine behavior for static casting
//! permissions with an additional cost (CR 601.2f), spending allowances and
//! X payment restrictions (CR 609.4b, 107.3) and the replacement of what a
//! tapped land produces (CR 106.8, 614.1a).
use super::*;
use std::convert::Infallible;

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

fn definition(id: &str, type_line: &str, rules: Vec<Value>) -> CardDefinition {
    serde_json::from_value(json!({"id":id,"name":id,"typeLine":type_line,"rules":rules}))
        .expect("bounded test definition")
}

fn tapping_land(id: &str, type_line: &str, mana: &str) -> CardDefinition {
    let rule = json!({"kind":"manaAbility","source":{"kind":"self"},
        "costs":[{"kind":"tap","object":{"kind":"self"}}],
        "effects":[{"kind":"addMana","player":{"kind":"abilityController"},"mana":mana}]});
    assert!(rule_is_executable(&rule));
    definition(id, type_line, vec![rule])
}

fn static_holder(id: &str, modifier: &Value) -> CardDefinition {
    definition(
        id,
        "Enchantment",
        vec![json!({
            "kind":"staticAbility","source":{"kind":"self"},
            "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
            "modifiers":[modifier],
        })],
    )
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Land", vec![]);
    GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player{i}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 4],
                })
                .collect(),
        },
        609,
    )
    .expect("bounded engine")
}

fn put_onto_battlefield(e: &mut GameEngine, player: usize, card: &CardDefinition) -> CardInstance {
    let instance = card_instance(&format!("player-{player}"), card, 0);
    e.state.players[player].battlefield.push(instance.clone());
    instance
}

/// The distinct productions offered for one land: a basic land's intrinsic
/// ability and an explicit one may offer the same production.
fn produced(e: &GameEngine, land: &CardInstance) -> Vec<Vec<String>> {
    e.mana_choices_for_permanent(land, None, false, false)
        .into_iter()
        .map(|choice| choice.symbols)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn symbols(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

/// The single modifier of a created-rule effect of a spell or ability.
fn created_modifier(rule: &Value) -> Value {
    let effect = &rule["effects"][0];
    assert_eq!(effect["kind"], "installTemporaryStaticModifiers");
    assert_eq!(
        effect_created_rules::created_rule_effect_supported(effect),
        Some(true),
        "{effect:#}"
    );
    effect["modifiers"][0].clone()
}

#[test]
fn pale_moon_makes_nonbasic_lands_produce_colorless_and_leaves_basics() {
    let rules = parsed_rules(
        "Pale Moon",
        "Instant",
        "{1}{U}",
        "Until end of turn, if a player taps a nonbasic land for mana, it produces colorless mana instead of any other type.",
    );
    assert_eq!(
        rules[0]["effects"][0]["duration"]["kind"],
        "untilEndOfCurrentTurn"
    );
    let modifier = created_modifier(&rules[0]);
    let mut e = engine();
    put_onto_battlefield(&mut e, 1, &static_holder("pale-moon-effect", &modifier));
    let nonbasic = put_onto_battlefield(&mut e, 0, &tapping_land("vivid", "Land", "{G}{G}"));
    let basic = put_onto_battlefield(
        &mut e,
        0,
        &tapping_land("forest", "Basic Land — Forest", "{G}"),
    );
    // The amount is kept; each mana becomes colorless.
    assert_eq!(produced(&e, &nonbasic), vec![symbols(&["C", "C"])]);
    assert_eq!(produced(&e, &basic), vec![symbols(&["G"])]);
}

#[test]
fn contamination_replaces_type_and_amount_with_one_black() {
    let rules = parsed_rules(
        "Contamination",
        "Enchantment",
        "{2}{B}",
        "If a land is tapped for mana, it produces {B} instead of any other type and amount.",
    );
    let modifier = rules[0]["modifiers"][0].clone();
    assert!(
        battlefield_static_modifier_supported(&modifier),
        "{modifier:#}"
    );
    let mut e = engine();
    put_onto_battlefield(
        &mut e,
        1,
        &definition("contamination", "Enchantment", rules),
    );
    let land = put_onto_battlefield(&mut e, 0, &tapping_land("temple", "Land", "{G}{G}"));
    assert_eq!(produced(&e, &land), vec![symbols(&["B"])]);
}

#[test]
fn chosen_color_offers_each_color_for_the_whole_production() {
    let rules = parsed_rules(
        "Pulse of Llanowar",
        "Enchantment",
        "{3}{G}",
        "If a basic land you control is tapped for mana, it produces mana of a color of your choice instead of any other type.",
    );
    let mut e = engine();
    put_onto_battlefield(&mut e, 0, &definition("pulse", "Enchantment", rules));
    let mine = put_onto_battlefield(
        &mut e,
        0,
        &tapping_land("island", "Basic Land — Island", "{U}"),
    );
    let theirs = put_onto_battlefield(
        &mut e,
        1,
        &tapping_land("swamp", "Basic Land — Swamp", "{B}"),
    );
    assert_eq!(
        produced(&e, &mine),
        ["B", "G", "R", "U", "W"]
            .iter()
            .map(|color| symbols(&[color]))
            .collect::<Vec<_>>()
    );
    // `you control` scopes the lands; the opponent's basic is unchanged.
    assert_eq!(produced(&e, &theirs), vec![symbols(&["B"])]);
}

#[test]
fn a_controller_tapper_replaces_only_its_controllers_lands() {
    let rules = parsed_rules(
        "Deep Water",
        "Enchantment",
        "{U}{U}",
        "{U}: Until end of turn, if you tap a land you control for mana, it produces {U} instead of any other type.",
    );
    let modifier = created_modifier(&rules[0]);
    let mut e = engine();
    put_onto_battlefield(&mut e, 0, &static_holder("deep-water-effect", &modifier));
    let mine = put_onto_battlefield(&mut e, 0, &tapping_land("mine", "Land", "{R}"));
    let theirs = put_onto_battlefield(&mut e, 1, &tapping_land("theirs", "Land", "{R}"));
    assert_eq!(produced(&e, &mine), vec![symbols(&["U"])]);
    assert_eq!(produced(&e, &theirs), vec![symbols(&["R"])]);
}

#[test]
fn a_permitted_cast_is_paid_with_off_color_mana() {
    let rules = parsed_rules(
        "Siphon Insight",
        "Instant",
        "{U}{B}",
        "Look at the top two cards of target opponent's library. Exile one of them face down and put the other on the bottom of that library. You may play the exiled card for as long as it remains exiled, and you may spend mana as though it were mana of any color to cast that spell.\nFlashback {1}{U}{B}",
    );
    let allowance = serde_json::to_string(&rules[0]).expect("rule serializes");
    assert!(allowance.contains("spendManaAsThough"), "{allowance}");
    let allowance = json!({"spent":"any","asThough":"anyColor"});
    assert!(mana_spending_policy::spend_as_though_supported(&allowance));
    let rewritten = mana_spending_policy::apply_spend_as_though("{1}{W}{U}", &allowance);
    assert_eq!(rewritten, "{1}{1}{1}");
    let mut e = engine();
    for id in ["mountain-a", "mountain-b", "mountain-c"] {
        put_onto_battlefield(&mut e, 0, &tapping_land(id, "Land", "{R}"));
    }
    let mut resolve = |source: &CardInstance, spending: Option<&CardDefinition>| {
        Ok::<_, Infallible>(e.mana_choices_for_permanent(source, spending, false, false))
    };
    let original = e
        .try_plan_mana_payment(
            0,
            &["{1}{W}{U}".to_string()],
            &CostReservations::new(),
            None,
            None,
            None,
            &mut resolve,
        )
        .expect("infallible");
    assert!(
        original.is_none(),
        "red mana cannot pay {{W}}{{U}} without the allowance"
    );
    let permitted = e
        .try_plan_mana_payment(
            0,
            &[rewritten],
            &CostReservations::new(),
            None,
            None,
            None,
            &mut resolve,
        )
        .expect("infallible");
    assert!(
        permitted.is_some(),
        "the allowance lets red mana pay the colored symbols"
    );
}

#[test]
fn a_non_black_x_payment_is_refused() {
    let rules = parsed_rules(
        "Consume Spirit",
        "Sorcery",
        "{X}{1}{B}",
        "Spend only black mana on X.\nConsume Spirit deals X damage to any target and you gain X life.",
    );
    let card = definition("consume-spirit", "Sorcery", rules);
    let decisions = BTreeMap::from([("xValue".to_string(), json!(2))]);
    let costs =
        mana_spending_policy::restrict_cast_x_payment(&card, &decisions, vec!["{3}{B}".into()]);
    assert_eq!(costs, vec!["{1}{B}{B}{B}".to_string()]);
    let mut e = engine();
    for id in ["swamp", "forest-a", "forest-b", "forest-c"] {
        let mana = if id == "swamp" { "{B}" } else { "{G}" };
        put_onto_battlefield(&mut e, 0, &tapping_land(id, "Land", mana));
    }
    let mut resolve = |source: &CardInstance, spending: Option<&CardDefinition>| {
        Ok::<_, Infallible>(e.mana_choices_for_permanent(source, spending, false, false))
    };
    let unrestricted = e
        .try_plan_mana_payment(
            0,
            &["{3}{B}".into()],
            &CostReservations::new(),
            None,
            None,
            None,
            &mut resolve,
        )
        .expect("infallible");
    assert!(unrestricted.is_some(), "green mana pays an unrestricted X");
    let restricted = e
        .try_plan_mana_payment(
            0,
            &costs,
            &CostReservations::new(),
            None,
            None,
            None,
            &mut resolve,
        )
        .expect("infallible");
    assert!(restricted.is_none(), "green mana cannot pay a black X");
}

#[test]
fn festival_of_embers_adds_a_life_payment_to_graveyard_casts() {
    let rules = parsed_rules(
        "Festival of Embers",
        "Enchantment",
        "{4}{R}",
        "During your turn, you may cast instant and sorcery spells from your graveyard by paying 1 life in addition to their other costs.\nIf a card or token would be put into your graveyard from anywhere, exile it instead.\n{1}{R}: Sacrifice this enchantment.",
    );
    let modifier = &rules[0]["modifiers"][0];
    assert_eq!(modifier["kind"], "castingPermission");
    assert_eq!(modifier["sourceZone"], "graveyard");
    assert!(
        battlefield_static_modifier_supported(modifier),
        "{modifier:#}"
    );
    let cost = &modifier["additionalCost"];
    assert!(casting_permission_modes::permission_additional_cost_supported(cost));
    let decisions = BTreeMap::from([(
        casting_permission_modes::STATIC_CASTING_LIFE_COST.to_string(),
        json!(1),
    )]);
    assert_eq!(
        casting_permission_modes::static_casting_life_cost(&decisions),
        1
    );
    assert_eq!(
        casting_permission_modes::static_casting_life_cost(&BTreeMap::new()),
        0
    );
}

/// CR 107.3: each X of `{X}{X}` is the chosen value, so the restriction
/// covers twice X generic units.
#[test]
fn a_repeated_x_restricts_every_x_unit() {
    let rules = parsed_rules(
        "Test Double Drain",
        "Sorcery",
        "{X}{X}{B}",
        "Spend only black mana on X.\nTest Double Drain deals X damage to any target.",
    );
    let mut card = definition("double-drain", "Sorcery", rules);
    card.mana_cost = "{X}{X}{B}".to_string();
    let decisions = BTreeMap::from([("xValue".to_string(), json!(2))]);
    let costs =
        mana_spending_policy::restrict_cast_x_payment(&card, &decisions, vec!["{4}{B}".into()]);
    assert_eq!(costs, vec!["{B}{B}{B}{B}{B}".to_string()]);
}

/// `a spell from your graveyard` (CR 601.2a): the produced mana pays only
/// for a spell cast from the caster's own graveyard; another player's
/// graveyard, another zone, and a non-cast payment are refused.
#[test]
fn a_graveyard_origin_restriction_pays_only_casts_from_your_graveyard() {
    let rules = parsed_rules(
        "Lord of the Forsaken",
        "Legendary Creature — Demon",
        "{3}{B}{B}",
        "Pay 1 life: Add {C}. Spend this mana only to cast a spell from your graveyard.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let restriction = rules[0]["effects"][0]["spendRestriction"].clone();
    assert_eq!(restriction["kind"], "castSpellFromZone", "{restriction:#}");
    assert_eq!(restriction["zone"], "graveyard");
    assert_eq!(restriction["zoneOwner"], "caster");
    assert!(mana_spending_policy::cast_from_zone_supported(&restriction));
    let spell = definition("reanimated-spell", "Sorcery", vec![]);
    let foreign = mana_spending_policy::cast_payment_zone("graveyard", false);
    assert_eq!(foreign, "foreignGraveyard");
    assert_eq!(
        mana_spending_policy::cast_payment_zone("exile", false),
        "exile",
        "exile is one shared zone"
    );
    let mut e = engine();
    e.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "C".to_string(),
        spend_restriction: Some(restriction),
    }];
    let mut resolve = |source: &CardInstance, spending: Option<&CardDefinition>| {
        Ok::<_, Infallible>(e.mana_choices_for_permanent(source, spending, false, false))
    };
    let mut pays = |zone: Option<&str>| {
        e.try_plan_mana_payment(
            0,
            &["{1}".to_string()],
            &CostReservations::new(),
            Some(&spell),
            None,
            zone,
            &mut resolve,
        )
        .expect("infallible")
        .is_some()
    };
    assert!(pays(Some("graveyard")), "a cast from your graveyard");
    assert!(!pays(Some(foreign)), "a cast from another graveyard");
    assert!(!pays(Some("hand")), "a cast from your hand");
    assert!(!pays(None), "a payment that is not such a cast");
}

/// A zone restriction with a spell filter and no owner (`creature spells
/// from exile`): the filter and the shared zone are both read.
#[test]
fn an_exile_origin_restriction_reads_its_spell_filter() {
    let restriction = json!({
        "kind": "castSpellFromZone",
        "zone": "exile",
        "where": {"kind": "cardTypeContains", "value": "Creature"},
    });
    assert!(mana_spending_policy::cast_from_zone_supported(&restriction));
    let creature = definition("exiled-creature", "Creature — Bear", vec![]);
    let sorcery = definition("exiled-sorcery", "Sorcery", vec![]);
    let foreign_exile = mana_spending_policy::cast_payment_zone("exile", false);
    assert!(mana_spending_policy::cast_from_zone_permits(
        &restriction,
        Some(&creature),
        Some(foreign_exile)
    ));
    assert!(!mana_spending_policy::cast_from_zone_permits(
        &restriction,
        Some(&sorcery),
        Some("exile")
    ));
    assert!(!mana_spending_policy::cast_from_zone_supported(&json!({
        "kind": "castSpellFromZone",
        "zone": "exile",
        "zoneOwner": "caster",
    })));
}

/// `Choose a color. Add an amount of mana of that color equal to your
/// devotion to that color.` (CR 700.5): the chosen-color group folds into
/// one production whose amount is the devotion to the chosen color.
#[test]
fn a_chosen_color_production_adds_the_devotion_to_that_color() {
    let rules = parsed_rules(
        "Nyx Lotus",
        "Legendary Artifact",
        "{4}",
        "{T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.",
    );
    assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
    let mut e = engine();
    let lotus = put_onto_battlefield(&mut e, 0, &definition("nyx-lotus", "Artifact", rules));
    let mut bear = definition("green-bear", "Creature — Bear", vec![]);
    bear.mana_cost = "{1}{G}{G}".to_string();
    put_onto_battlefield(&mut e, 0, &bear);
    let produced = produced(&e, &lotus);
    assert!(
        produced.contains(&symbols(&["G", "G"])),
        "devotion to green is two: {produced:?}"
    );
    assert!(
        !produced.iter().any(|choice| choice.len() > 2),
        "{produced:?}"
    );
}

/// `Add two mana of any one color and two mana of any other color` and
/// `Add two mana of different colors`: the constrained groups enumerate
/// exactly the legal productions.
#[test]
fn constrained_mana_groups_enumerate_their_legal_productions() {
    let groups = |oracle: &str| {
        let rules = parsed_rules("Test Group Mana", "Artifact", "{3}", oracle);
        assert!(rule_is_executable(&rules[0]), "{:#}", rules[0]);
        let mut e = engine();
        let source = put_onto_battlefield(&mut e, 0, &definition("group-mana", "Artifact", rules));
        produced(&e, &source)
    };
    let pairs = groups("{T}: Add two mana of different colors.");
    assert_eq!(pairs.len(), 10, "five colors choose two: {pairs:?}");
    assert!(
        pairs
            .iter()
            .all(|choice| choice.len() == 2 && choice[0] != choice[1])
    );
    let split = groups("{T}: Add two mana of any one color and two mana of any other color.");
    assert_eq!(
        split.len(),
        10,
        "unordered pairs of distinct colors: {split:?}"
    );
    assert!(split.iter().all(|choice| choice.len() == 4));
    let combination = groups("{T}: Add two mana in any combination of {R} and/or {G}.")
        .into_iter()
        .map(|mut choice| {
            choice.sort();
            choice
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(
        combination,
        BTreeSet::from([
            symbols(&["G", "G"]),
            symbols(&["G", "R"]),
            symbols(&["R", "R"])
        ])
    );
}

/// `If that mana is spent on an instant or sorcery spell, that spell can't
/// be countered` (Boseiju, Who Shelters All; CR 106.6, 701.6): the mana pays
/// for anything; only a matching spell it pays for becomes uncounterable.
/// The automatic payment taps the land and pays its 2 life.
#[test]
fn a_spent_mana_rider_protects_only_the_matching_spell_it_pays_for() {
    let rules = parsed_rules(
        "Boseiju, Who Shelters All",
        "Legendary Land",
        "",
        "Boseiju, Who Shelters All enters tapped.\n{T}, Pay 2 life: Add {C}. If that mana is spent on an instant or sorcery spell, that spell can't be countered.",
    );
    let mana_rule = rules
        .iter()
        .find(|rule| rule["kind"] == "manaAbility")
        .expect("a mana ability")
        .clone();
    assert!(rule_is_executable(&mana_rule), "{mana_rule:#}");
    let restriction = mana_rule["effects"][0]["spendRestriction"].clone();
    assert!(restriction.get("kind").is_none(), "{restriction:#}");
    assert_eq!(restriction["cantBeCountered"], true, "{restriction:#}");
    assert!(mana_spend_restriction_supported(&restriction));
    let instant = definition("instant", "Instant", vec![]);
    let sorcery = definition("sorcery", "Sorcery", vec![]);
    let creature = definition("creature", "Creature — Bear", vec![]);

    let land = definition("boseiju", "Legendary Land", vec![mana_rule]);
    let mut e = engine();
    put_onto_battlefield(&mut e, 0, &land);
    let plan = |e: &GameEngine, spell: &CardDefinition| {
        let mut resolve = |source: &CardInstance, spending: Option<&CardDefinition>| {
            Ok::<_, Infallible>(e.mana_choices_for_permanent(source, spending, false, false))
        };
        e.try_plan_mana_payment(
            0,
            &["{1}".to_string()],
            &CostReservations::new(),
            Some(spell),
            None,
            Some("hand"),
            &mut resolve,
        )
        .expect("infallible")
        .expect("the land pays {1}")
    };
    for (spell, protected) in [(&instant, true), (&sorcery, true), (&creature, false)] {
        let payment = plan(&e, spell);
        assert_eq!(payment.cant_be_countered, protected, "{}", spell.type_line);
        assert_eq!(payment.activations.len(), 1);
        assert_eq!(
            payment.activations[0].life_cost, 2,
            "the 2-life cost is paid"
        );
        let decision = mana_payment_decision(&payment);
        assert_eq!(decision[0]["lifePaid"], 2, "{decision:#}");
    }

    // The same unit floating in the pool keeps its rider.
    let mut e = engine();
    e.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "C".to_string(),
        spend_restriction: Some(restriction),
    }];
    for (spell, protected) in [(&instant, true), (&creature, false)] {
        let payment = plan(&e, spell);
        assert_eq!(payment.cant_be_countered, protected, "{}", spell.type_line);
        assert_eq!(payment.pool_indices, vec![0]);
    }
}

/// `If any of that mana is spent on a creature spell, it gains haste until
/// end of turn` (Arena of Glory, Generator Servant; CR 106.6, 611.2a): the
/// mana pays for anything; only a matching spell it pays for records the
/// keywords in its payment, from the land and from the pool alike.
#[test]
fn a_spent_mana_rider_grants_keywords_only_to_the_matching_spell() {
    let rules = parsed_rules(
        "Haste Font",
        "Land",
        "",
        "{T}: Add {R}. If that mana is spent on a creature spell, it gains haste until end of turn.",
    );
    let mana_rule = rules
        .iter()
        .find(|rule| rule["kind"] == "manaAbility")
        .expect("a mana ability")
        .clone();
    assert!(rule_is_executable(&mana_rule), "{mana_rule:#}");
    let restriction = mana_rule["effects"][0]["spendRestriction"].clone();
    assert!(restriction.get("kind").is_none(), "{restriction:#}");
    assert_eq!(
        restriction["spentOnSpellGains"]["keywords"],
        json!(["haste"]),
        "{restriction:#}"
    );
    assert!(mana_spend_restriction_supported(&restriction));
    let instant = definition("instant", "Instant", vec![]);
    let creature = definition("creature", "Creature — Bear", vec![]);

    let land = definition("font", "Land", vec![mana_rule]);
    let mut e = engine();
    put_onto_battlefield(&mut e, 0, &land);
    let plan = |e: &GameEngine, spell: &CardDefinition| {
        let mut resolve = |source: &CardInstance, spending: Option<&CardDefinition>| {
            Ok::<_, Infallible>(e.mana_choices_for_permanent(source, spending, false, false))
        };
        e.try_plan_mana_payment(
            0,
            &["{1}".to_string()],
            &CostReservations::new(),
            Some(spell),
            None,
            Some("hand"),
            &mut resolve,
        )
        .expect("infallible")
        .expect("the land pays {1}")
    };
    for (spell, keywords) in [(&creature, vec!["haste"]), (&instant, vec![])] {
        let payment = plan(&e, spell);
        assert_eq!(
            payment.spent_spell_keywords, keywords,
            "{}",
            spell.type_line
        );
        assert!(!payment.cant_be_countered);
        let decision = mana_payment_decision(&payment);
        let metadata = decision
            .as_array()
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry["kind"] == "manaPaymentMetadata")
            })
            .cloned()
            .unwrap_or(Value::Null);
        if keywords.is_empty() {
            assert!(metadata.get("spentSpellKeywords").is_none(), "{decision:#}");
        } else {
            assert_eq!(
                metadata["spentSpellKeywords"],
                json!(keywords),
                "{decision:#}"
            );
        }
    }

    // The same unit floating in the pool keeps its rider.
    let mut e = engine();
    e.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "R".to_string(),
        spend_restriction: Some(restriction),
    }];
    for (spell, keywords) in [(&creature, vec!["haste"]), (&instant, vec![])] {
        let payment = plan(&e, spell);
        assert_eq!(
            payment.spent_spell_keywords, keywords,
            "{}",
            spell.type_line
        );
        assert_eq!(payment.pool_indices, vec![0]);
    }
}

struct FirstOption;

impl DecisionProvider for FirstOption {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }
}

/// Airbend (keyword action, card reminder text): while the exiled card is
/// exiled, its owner may cast it for {2} rather than its mana cost. The
/// permission is the one the compiler emits for the real card. Its owner is
/// then offered the cast from exile with the {2} alternative cost, payable by
/// two lands that could never pay the card's own {4}{R}{R}.
#[test]
fn an_airbended_card_is_cast_by_its_owner_for_two() {
    let rules = parsed_rules(
        "Airbending Lesson",
        "Instant — Lesson",
        "{1}{W}",
        "Airbend target nonland permanent. (Exile it. While it's exiled, its owner may cast it for {2} rather than its mana cost.)\nDraw a card.",
    );
    let grant = rules[0]["effects"]
        .as_array()
        .expect("effects")
        .iter()
        .find(|effect| effect["kind"] == "grantPermission")
        .cloned()
        .expect("airbend grants a cast permission");
    let binding = grant["action"]["card"]["binding"]
        .as_str()
        .expect("the exiled card binding")
        .to_string();
    let mut e = engine();
    let expensive: CardDefinition = serde_json::from_value(json!({
        "id":"exiled-blast","name":"exiled-blast","typeLine":"Instant",
        "manaCost":"{4}{R}{R}","rules":[{"kind":"spellAbility","source":{"kind":"self"},
            "effects":[{"kind":"gainLife","player":{"kind":"abilityController"},"amount":1}]}]}))
    .expect("bounded definition");
    let exiled = card_instance("player-1", &expensive, 0);
    e.state.players[1].exile.push(exiled.clone());
    for id in ["mountain-a", "mountain-b"] {
        put_onto_battlefield(&mut e, 1, &tapping_land(id, "Land", "{R}"));
    }
    e.state.step = GameStep::PrecombatMain;
    e.state.active_player = 1;
    e.state.priority_player = Some(1);
    e.admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted with an incarnation");
    let stack = StackObject {
        id: "airbend".to_string(),
        controller: "player-0".to_string(),
        card: card_instance("player-0", &definition("lesson", "Instant", vec![]), 0),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut bindings = BTreeMap::new();
    bindings.insert(
        binding,
        RuntimeBinding::Objects(vec![exiled.instance_id.clone()]),
    );
    assert!(effect_supported(&grant), "{grant:#}");
    e.execute_effects(
        &json!([grant]),
        &stack,
        &mut bindings,
        &mut BTreeMap::new(),
        &mut FirstOption,
    )
    .expect("the permission resolves");
    let permission = e
        .state
        .permissions
        .iter()
        .find(|permission| permission["cardInstanceId"] == exiled.instance_id.as_str())
        .expect("the owner's permission");
    assert_eq!(permission["playerId"], "player-1");
    assert_eq!(permission["alternativeManaCost"], "{2}");
    let casts = e
        .legal_priority_actions(1)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(exiled.instance_id.as_str())
        })
        .collect::<Vec<_>>();
    assert!(!casts.is_empty(), "the owner may cast the airbended card");
    for cast in &casts {
        assert_eq!(
            cast.decisions["castSourceZone"], "exile",
            "{:#?}",
            cast.decisions
        );
        assert_eq!(
            cast.decisions["alternativeManaCost"], "{2}",
            "{:#?}",
            cast.decisions
        );
    }
    assert!(
        !e.legal_priority_actions(0).iter().any(|action| {
            action.card_instance_id.as_deref() == Some(exiled.instance_id.as_str())
        }),
        "only its owner may cast it"
    );
}

#[test]
fn a_land_tapped_for_two_or_more_mana_produces_one_colorless_and_smaller_taps_keep_theirs() {
    let rules = parsed_rules(
        "Probe Damping Field",
        "Artifact",
        "{2}",
        "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.",
    );
    let modifier = rules[0]["modifiers"][0].clone();
    assert_eq!(modifier["minimumAmount"], json!(2));
    assert!(
        battlefield_static_modifier_supported(&modifier),
        "{modifier:#}"
    );
    let mut e = engine();
    put_onto_battlefield(&mut e, 1, &definition("damping-field", "Artifact", rules));
    let temple = put_onto_battlefield(&mut e, 0, &tapping_land("temple", "Land", "{G}{G}"));
    let grove = put_onto_battlefield(&mut e, 0, &tapping_land("grove", "Land", "{G}"));
    // CR 106.8: two mana from one tap becomes exactly one {C}.
    assert_eq!(produced(&e, &temple), vec![symbols(&["C"])]);
    // One mana is below the minimum: unchanged.
    assert_eq!(produced(&e, &grove), vec![symbols(&["G"])]);
}
