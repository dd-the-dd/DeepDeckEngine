//! Real Oracle text -> primitive IR -> engine behavior of a spell whose
//! payment may not use mana (`prohibitManaPayment`, CR 601.2g-h) and that
//! has convoke (CR 702.51a) and delve (CR 702.66a) in one keyword line.
use super::*;

const NECROPOLIS_ORACLE: &str = "You can't spend mana to cast this spell.\nConvoke, delve (Each creature you tap while casting this spell pays for {1} or one mana of that creature's color. Each card you exile from your graveyard pays for {1}.)\nYou may cast this card from your graveyard.\nTrample";
const SPELL: &str = "necropolis";

fn necropolis(oracle: &str) -> CardInstance {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Hogaak, Arisen Necropolis".to_string(),
        type_line: "Legendary Creature — Avatar".to_string(),
        mana_cost: Some("{5}{B/G}{B/G}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let mut definition = test_definition(SPELL, "Legendary Creature — Avatar");
    definition.name = "Hogaak, Arisen Necropolis".to_string();
    definition.mana_cost = "{5}{B/G}{B/G}".to_string();
    definition.power = Some("8".to_string());
    definition.toughness = Some("8".to_string());
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    test_instance(SPELL, definition, "player-0")
}

/// A main phase with one untapped creature per mana cost of `creatures`,
/// `fuel` other graveyard cards and ample floating mana and lands: only the
/// spell's own restriction keeps mana out of its payment.
fn board(zone: &str, creatures: &[&str], fuel: usize, oracle: &str) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    let player = &mut engine.state.players[0];
    player.graveyard = (0..fuel)
        .map(|index| {
            let id = format!("fuel-{index}");
            test_instance(&id, test_definition(&id, "Instant"), "player-0")
        })
        .collect();
    player.hand = Vec::new();
    match zone {
        "hand" => player.hand.push(necropolis(oracle)),
        "graveyard" => player.graveyard.push(necropolis(oracle)),
        other => panic!("unexpected zone {other}"),
    }
    for (index, cost) in creatures.iter().enumerate() {
        let id = format!("creature-{index}");
        let mut definition = test_definition(&id, "Creature — Zombie");
        definition.mana_cost = cost.to_string();
        definition.power = Some("1".to_string());
        definition.toughness = Some("3".to_string());
        player
            .battlefield
            .push(test_instance(&id, definition, "player-0"));
    }
    for index in 0..7 {
        let id = format!("swamp-{index}");
        player.battlefield.push(test_instance(
            &id,
            test_definition(&id, "Basic Land — Swamp"),
            "player-0",
        ));
    }
    player.mana_pool = (0..7)
        .map(|_| FloatingMana {
            symbol: "B".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine
}

fn casts(engine: &GameEngine) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action.card_instance_id.as_deref() == Some(SPELL)
        })
        .collect()
}

/// `(convoked creatures, delved cards)` of every offered cast.
fn payments(engine: &GameEngine) -> BTreeSet<(u64, u64)> {
    casts(engine)
        .iter()
        .map(|action| {
            let count = |key: &str| action.decisions.get(key).and_then(Value::as_u64);
            (
                count("convokeCount").unwrap_or(0),
                count("delveCardsCount").unwrap_or(0),
            )
        })
        .collect()
}

struct FirstCards;

impl DecisionProvider for FirstCards {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }
}

/// Two black creatures pay {B/G}{B/G} and five of the seven other graveyard
/// cards pay {5}: the only payment, from either zone.
#[test]
fn creatures_and_exiled_cards_pay_the_whole_cost_from_graveyard_and_hand() {
    for zone in ["graveyard", "hand"] {
        let mut engine = board(zone, &["{B}", "{1}{B}"], 7, NECROPOLIS_ORACLE);
        assert_eq!(payments(&engine), BTreeSet::from([(2, 5)]), "{zone}");
        let cast = casts(&engine).remove(0);
        assert_eq!(cast.decisions["castSourceZone"], zone);
        assert_eq!(
            cast.payment_sources
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["creature-0".to_string(), "creature-1".to_string()]),
        );
        engine.admit_explicit_test_fixture_objects().unwrap();
        engine
            .apply_priority_action(&cast, &mut FirstCards)
            .expect("the cast is paid without mana");
        let player = &engine.state.players[0];
        assert_eq!(player.mana_pool.len(), 7, "{zone}: no mana is spent");
        assert_eq!(player.exile.len(), 5, "{zone}");
        assert_eq!(player.graveyard.len(), 2, "{zone}");
        for permanent in &player.battlefield {
            assert_eq!(
                permanent.tapped,
                permanent.instance_id.starts_with("creature-"),
                "{zone}: {}",
                permanent.instance_id
            );
        }
        assert_eq!(engine.state.stack.last().unwrap().card.instance_id, SPELL);
        engine.resolve_top_stack(&mut FirstCards).unwrap();
        assert!(
            engine.state.players[0]
                .battlefield
                .iter()
                .any(|card| card.instance_id == SPELL)
        );
    }
}

/// The unpayable neighbors of that board: delve pays generic mana only, the
/// hybrid symbols need black or green creatures, and the spell itself is
/// never one of the exiled cards.
#[test]
fn an_unpayable_cost_offers_no_cast_whatever_mana_is_available() {
    for (creatures, fuel, reason) in [
        (vec!["{B}"], 7, "one creature cannot pay two hybrid symbols"),
        (vec![], 12, "delve cannot pay a hybrid symbol"),
        (vec!["{B}", "{U}"], 7, "a blue creature cannot pay {B/G}"),
        (vec!["{B}", "{G}"], 4, "the spell cannot exile itself"),
        (vec!["{U}"; 9], 7, "no creature pays {B/G}"),
    ] {
        for zone in ["graveyard", "hand"] {
            assert_eq!(
                payments(&board(zone, &creatures, fuel, NECROPOLIS_ORACLE)),
                BTreeSet::new(),
                "{zone}: {reason}"
            );
        }
    }
}

/// Every split of {5} between creatures and exiled cards is offered; a
/// creature of any color pays a generic unit.
#[test]
fn each_split_of_the_generic_cost_is_offered() {
    let engine = board(
        "graveyard",
        &["{B}", "{U}", "{G}", "{W}"],
        7,
        NECROPOLIS_ORACLE,
    );
    assert_eq!(payments(&engine), BTreeSet::from([(2, 5), (3, 4), (4, 3)]));
    let creatures_only = board("hand", &["{B}"; 7], 0, NECROPOLIS_ORACLE);
    assert_eq!(payments(&creatures_only), BTreeSet::from([(7, 0)]));
}

/// Without its restriction the same spell is paid with mana as usual, and a
/// restricted action edited to spend mana is refused.
#[test]
fn only_the_restriction_keeps_mana_out_of_the_payment() {
    let unrestricted = NECROPOLIS_ORACLE.split_once('\n').unwrap().1;
    assert!(payments(&board("hand", &[], 0, unrestricted)).contains(&(0, 0)));

    let mut engine = board("hand", &["{B}", "{B}"], 7, NECROPOLIS_ORACLE);
    let mut cast = casts(&engine).remove(0);
    cast.decisions
        .insert("manaPoolPayment".to_string(), json!([0]));
    engine.admit_explicit_test_fixture_objects().unwrap();
    let error = engine
        .apply_priority_action(&cast, &mut FirstCards)
        .expect_err("mana cannot be spent on this spell");
    assert!(error.to_string().contains("mana"), "{error}");
}
