//! One legal-priority computation collects the battlefield static modifiers
//! once and shares them (`statics::StaticModifierFrame`); every other read
//! (another engine, after the frame) collects its own. The layer-6 grant
//! collection is shared in a slot of its own.
use super::*;

fn engine_with_an_anthem() -> GameEngine {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Fervor".to_string(),
        type_line: "Enchantment".to_string(),
        mana_cost: Some("{2}{R}".to_string()),
        oracle_text: Some("Creatures you control have haste.".to_string()),
        layout: None,
        faces: Vec::new(),
    });
    let rule = parsed.abilities[0].rule.clone().expect("the anthem parses");
    let mut definition = test_definition("fervor", "Enchantment");
    definition.rules = vec![rule];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        test_instance("fervor", definition, "player-0"),
        test_instance(
            "bear",
            test_definition("bear", "Creature - Bear"),
            "player-0",
        ),
    ];
    engine
}

fn collected_while(read: impl FnOnce()) -> usize {
    let before = statics::static_modifier_collections();
    read();
    statics::static_modifier_collections() - before
}

#[test]
fn a_frame_collects_the_static_modifiers_once_for_its_engine() {
    let engine = engine_with_an_anthem();
    let unframed = engine.battlefield_static_modifiers();
    assert!(!unframed.is_empty(), "the board has a static modifier");

    let frame = statics::StaticModifierFrame::enter(&engine);
    let collections = collected_while(|| {
        assert_eq!(engine.battlefield_static_modifiers(), unframed);
        assert_eq!(engine.battlefield_static_modifiers(), unframed);
    });
    assert_eq!(collections, 1, "the second read is shared");

    // A projected world is another engine: it reads its own board.
    let mut projected = engine.clone();
    projected.state.players[0].battlefield.remove(0);
    assert!(projected.battlefield_static_modifiers().is_empty());

    // The layer-6 grant collection hides granted statics: it has its own
    // shared read, which never answers the ordinary one.
    engine.collecting_rule_grants.set(true);
    assert_eq!(
        collected_while(|| {
            engine.battlefield_static_modifiers();
            engine.battlefield_static_modifiers();
        }),
        1,
        "the grant-layer read is collected once per frame too"
    );
    engine.collecting_rule_grants.set(false);
    assert_eq!(
        collected_while(|| {
            assert_eq!(engine.battlefield_static_modifiers(), unframed);
        }),
        0
    );

    drop(frame);
    assert_eq!(
        collected_while(|| {
            engine.battlefield_static_modifiers();
        }),
        1,
        "without a frame every read collects"
    );
}

#[test]
fn a_legal_priority_computation_reads_the_shared_list() {
    let engine = engine_with_an_anthem();
    let bear = engine.state.players[0].battlefield[1].clone();
    assert!(engine.permanent_has_effective_keyword(&bear, "haste"));
    let unframed = engine.try_legal_priority_actions(0).unwrap();

    // The computation installs its own frame; inside an outer frame of the
    // same engine it reads the list collected once.
    let _frame = statics::StaticModifierFrame::enter(&engine);
    engine.battlefield_static_modifiers();
    let mut framed = Vec::new();
    let collections = collected_while(|| {
        framed = engine.try_legal_priority_actions(0).unwrap();
    });
    assert_eq!(framed, unframed);
    assert!(engine.permanent_has_effective_keyword(&bear, "haste"));
    assert_eq!(collections, 0, "the board's list is never rebuilt");
}

/// A board with a granted activated ability, an observer of creatures
/// entering, and `tokens` creature tokens of the other player, whose ids
/// are returned.
fn entering_tokens_board(tokens: usize) -> (GameEngine, Vec<String>) {
    let mut grantor = test_definition("grantor", "Enchantment");
    grantor.rules = vec![json!({"kind":"staticAbility","source":{"kind":"self"},
        "activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},
        "modifiers":[{"kind":"grantActivatedAbility",
            "objects":{"kind":"permanents","where":{"kind":"subtypeContains","value":"Wall"}},
            "ability":{"kind":"activatedAbility","source":{"kind":"self"},
                "costs":[{"kind":"tap","object":{"kind":"self"}}],
                "declaration":{"kind":"castingDeclaration","decisions":[]},
                "effects":[{"kind":"gainLife","amount":{"kind":"integer","value":1},
                    "player":{"kind":"controllerOf","object":{"kind":"self"}}}]}}]})];
    let mut observer = test_definition("observer", "Creature - Wall");
    observer.rules = vec![json!({"kind":"triggeredAbility","source":{"kind":"self"},
        "event":{"kind":"permanentEntered","anyController":true,"excludeSource":true,
            "where":{"kind":"cardTypeContains","value":"Creature"}},
        "effects":[{"kind":"untapPermanent","permanent":{"kind":"self"}}]})];
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        test_instance("grantor", grantor, "player-0"),
        test_instance("observer", observer, "player-0"),
    ];
    let entering = (0..tokens)
        .map(|index| format!("token-{index}"))
        .collect::<Vec<_>>();
    for id in &entering {
        let mut token = test_definition("token", "Token Creature - Elf");
        token.is_token = true;
        engine.state.players[1]
            .battlefield
            .push(test_instance(id, token, "player-1"));
    }
    (engine, entering)
}

/// Publishing the entry of many permanents (a position's setup) reads
/// every observer's effective rules. With a granted ability on the
/// battlefield, each permanent's read used to collect the static modifiers
/// again, so one entry cost a collection per permanent and N entries cost
/// N² (a position with a thousand tokens took minutes). One entry now
/// costs the same number of collections whatever the board's size.
#[test]
fn entry_publication_collects_the_static_modifiers_per_entry_not_per_permanent() {
    let collections = |tokens: usize| {
        let (mut engine, entering) = entering_tokens_board(tokens);
        let collections = collected_while(|| engine.publish_position_entries(&entering));
        assert_eq!(engine.state.stack.len(), tokens, "one trigger per entry");
        collections
    };
    let (small, large) = (collections(10), collections(40));
    assert_eq!(large, 4 * small, "{small} for 10 entries, {large} for 40");
}

/// A view's table of every permanent's power, toughness and keywords reads
/// one board: its static modifiers are collected a bounded number of times,
/// not once per characteristic of every permanent (a thousand creatures
/// under an anthem took seconds per view), and the values do not change.
#[test]
fn a_view_table_collects_the_static_modifiers_once_for_the_whole_board() {
    let collections = |creatures: usize| {
        let mut engine = engine_with_an_anthem();
        for index in 0..creatures {
            engine.state.players[1].battlefield.push(test_instance(
                &format!("elf-{index}"),
                test_definition("elf", "Creature - Elf"),
                "player-1",
            ));
        }
        let mut table = BTreeMap::new();
        let collections = collected_while(|| {
            table = GameEngine::calculated_permanent_stats(&engine.state);
        });
        let bear = &engine.state.players[0].battlefield[1];
        assert!(table["bear"].keywords.iter().any(|k| k == "haste"));
        assert_eq!(
            table["bear"].current_power,
            Some(engine.current_power(bear)),
            "the table shows the layered value"
        );
        assert_eq!(table.len(), creatures + 2);
        collections
    };
    let (small, large) = (collections(5), collections(50));
    assert!(small <= 2, "{small} collections for 7 permanents");
    assert_eq!(small, large, "{small} for 7 permanents, {large} for 52");
}

/// The anthem board with `creatures` more creatures of its controller.
fn anthem_board_with(creatures: usize) -> GameEngine {
    let mut engine = engine_with_an_anthem();
    for index in 0..creatures {
        engine.state.players[0].battlefield.push(test_instance(
            &format!("elf-{index}"),
            test_definition("elf", "Creature - Elf"),
            "player-0",
        ));
    }
    // Moving a permanent needs its battlefield incarnation (CR 400.7).
    let mut battlefield = std::mem::take(&mut engine.state.players[0].battlefield);
    for card in &mut battlefield {
        engine.prepare_battlefield_entry_identity(card);
    }
    engine.state.players[0].battlefield = battlefield;
    engine
}

/// The lethal-damage check of a state-based-action pass (CR 704.5f-g) and
/// the attacker options read every creature of one unchanged board: the
/// number of static-modifier collections does not grow with the board.
#[test]
fn lethal_damage_and_attacker_checks_do_not_collect_per_creature() {
    let sba = |creatures: usize, damaged: bool| {
        let mut engine = anthem_board_with(creatures);
        if damaged {
            engine.state.players[0].battlefield[1].damage_marked = 5;
        }
        let collections = collected_while(|| {
            engine
                .check_state_based_actions_with_provider(None)
                .unwrap();
        });
        assert_eq!(engine.permanent_position("bear").is_none(), damaged);
        collections
    };
    // A dying creature's zone change does its own reads; the check alone
    // is measured on boards where nothing dies.
    sba(5, true);
    let (small, large) = (sba(5, false), sba(50, false));
    assert_eq!(small, large, "{small} for 5 creatures, {large} for 50");

    let attackers = |creatures: usize| {
        let engine = anthem_board_with(creatures);
        let mut actions = Vec::new();
        let collections = collected_while(|| {
            actions = engine.legal_attacker_actions(&BTreeSet::new());
        });
        let declarations = actions
            .iter()
            .filter(|action| action.kind == ActionKind::DeclareAttacker)
            .count();
        assert!(declarations > creatures, "every hasty creature may attack");
        collections
    };
    let (small, large) = (attackers(5), attackers(50));
    assert_eq!(small, large, "{small} for 5 creatures, {large} for 50");
}

/// A legal-priority computation with a targeted spell in hand reads the
/// effective rules of every candidate creature. With a granted ability on
/// the battlefield each read collected the grant-layer statics again, so N
/// candidates cost N collections (a thousand tokens took minutes). The
/// number of collections no longer grows with the board.
#[test]
fn target_enumeration_does_not_collect_the_statics_per_candidate() {
    let collections = |tokens: usize| {
        let (mut engine, _) = entering_tokens_board(tokens);
        let mut spell = test_definition("tapper", "Instant");
        spell.rules = vec![json!({"kind":"spellAbility","source":{"kind":"self"},
            "declaration":{"kind":"castingDeclaration","decisions":[{"kind":"chooseTargets",
                "id":"targetCreature","minimum":1,"maximum":1,
                "candidates":{"kind":"permanents",
                    "where":{"kind":"cardTypeContains","value":"Creature"}}}]},
            "effects":[{"kind":"tapPermanent",
                "permanent":{"kind":"chosenTarget","id":"targetCreature"}}]})];
        engine.state.players[0]
            .hand
            .push(test_instance("tapper", spell, "player-0"));
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut casts = 0;
        let collections = collected_while(|| {
            casts = engine
                .try_legal_priority_actions(0)
                .unwrap()
                .iter()
                .filter(|action| action.kind == ActionKind::CastSpell)
                .count();
        });
        assert_eq!(casts, tokens + 1, "one cast per creature target");
        collections
    };
    let (small, large) = (collections(10), collections(40));
    assert_eq!(small, large, "{small} for 10 tokens, {large} for 40");
}

/// Tokens whose colour is a rules marker have rules, so every rule,
/// keyword and power read of each one asks what the battlefield's printed
/// rules declare (an ability grant, a land subtype set, an ability loss).
/// Each answer scanned the whole battlefield, so a view of N tokens cost N²
/// and the static-modifier collection itself grew with N². Within one frame
/// those printed facts are read once, however large the board.
#[test]
fn a_view_of_marked_tokens_reads_the_printed_board_facts_once() {
    let facts_read = |tokens: usize| {
        let (mut engine, _) = entering_tokens_board(0);
        for index in 0..tokens {
            let mut token = test_definition("elf", "Token Creature - Elf");
            token.is_token = true;
            token.rules = vec![json!({"kind":"colorSetModification","colors":["G"],
                "copiable":true})];
            engine.state.players[1].battlefield.push(test_instance(
                &format!("elf-{index}"),
                token,
                "player-1",
            ));
        }
        let before = statics::printed_board_fact_collections();
        let table = GameEngine::calculated_permanent_stats(&engine.state);
        assert_eq!(table.len(), tokens + 2);
        assert_eq!(table["elf-0"].current_power, Some(2));
        statics::printed_board_fact_collections() - before
    };
    let (small, large) = (facts_read(5), facts_read(50));
    assert!(small <= 2, "{small} reads for 7 permanents");
    assert_eq!(small, large, "{small} for 7 permanents, {large} for 52");
}

/// A board of `tokens` creature tokens whose colour is a rules marker, with
/// a granted activated ability on the battlefield (as in a position with a
/// thousand identical tokens and an aura granting a token maker).
fn marked_tokens_board(tokens: usize) -> GameEngine {
    let (mut engine, _) = entering_tokens_board(0);
    for index in 0..tokens {
        let mut token = test_definition("elf", "Token Creature - Elf");
        token.is_token = true;
        token.rules = vec![json!({"kind":"colorSetModification","colors":["G"],
            "copiable":true})];
        engine.state.players[1].battlefield.push(test_instance(
            &format!("elf-{index}"),
            token,
            "player-1",
        ));
    }
    engine
}

/// Each permanent's power and toughness read its own characteristic-
/// defining abilities, and each keyword read whether a keyword loss or a
/// keyword grant is printed. Those reads collected every permanent's static
/// sites, or scanned every permanent's rules, so a view of N tokens cost N².
/// The battlefield is now scanned a bounded number of times per view.
#[test]
fn a_view_of_many_tokens_scans_the_battlefield_a_bounded_number_of_times() {
    let scans = |tokens: usize| {
        let engine = marked_tokens_board(tokens);
        let sites = static_modifier_site::battlefield_site_scans();
        let facts = statics::printed_board_fact_collections();
        let table = GameEngine::calculated_permanent_stats(&engine.state);
        assert_eq!(table.len(), tokens + 2);
        assert_eq!(table["elf-0"].current_power, Some(2));
        assert_eq!(table["elf-0"].current_toughness, Some(2));
        (
            static_modifier_site::battlefield_site_scans() - sites,
            statics::printed_board_fact_collections() - facts,
        )
    };
    let (small, large) = (scans(5), scans(60));
    assert!(
        small.0 <= 2 && small.1 <= 2,
        "{small:?} scans for 7 permanents"
    );
    assert_eq!(small, large, "{small:?} for 7 permanents, {large:?} for 62");
}

/// Every state-based action check looks for state triggers among the rules
/// of every permanent. With a granted ability on the battlefield each
/// permanent's effective rules collected the static modifiers and the
/// printed board facts again: N collections per check, every priority
/// pass. One check now collects them a bounded number of times.
#[test]
fn the_state_trigger_scan_does_not_collect_per_permanent() {
    let collections = |tokens: usize| {
        let mut engine = marked_tokens_board(tokens);
        let facts = statics::printed_board_fact_collections();
        let modifiers = collected_while(|| engine.enqueue_state_triggers());
        assert!(engine.state.stack.is_empty(), "no state trigger is printed");
        (modifiers, statics::printed_board_fact_collections() - facts)
    };
    let (small, large) = (collections(10), collections(40));
    assert_eq!(small, large, "{small:?} for 10 tokens, {large:?} for 40");
}

/// A read-only computation of a projected world enters its own frame; the
/// enclosing engine's collection is still shared when that frame ends.
#[test]
fn a_projected_worlds_frame_gives_the_enclosing_one_back() {
    let engine = engine_with_an_anthem();
    let _frame = statics::StaticModifierFrame::enter(&engine);
    let unframed = engine.battlefield_static_modifiers();
    let mut projected = engine.clone();
    projected.state.players[0].battlefield.remove(0);
    let inner = collected_while(|| {
        let _frame = statics::StaticModifierFrame::enter(&projected);
        // Entering it again shares it, and leaves it installed.
        drop(statics::StaticModifierFrame::enter(&projected));
        assert!(projected.battlefield_static_modifiers().is_empty());
        assert!(projected.battlefield_static_modifiers().is_empty());
    });
    assert_eq!(inner, 1);
    let outer = collected_while(|| assert_eq!(engine.battlefield_static_modifiers(), unframed));
    assert_eq!(outer, 0, "the enclosing collection is still shared");
}
