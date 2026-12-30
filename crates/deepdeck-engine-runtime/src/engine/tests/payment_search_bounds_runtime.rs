//! A mana payment the search cannot settle never stops the game: the search
//! is bounded by the abilities the permanents really have, and a cost it
//! still runs out on is paid with the sources it can bound or not offered.
use super::*;

const GUIDE: &str = "Exile this card from your hand: Add {R}.";
const PETAL: &str = "{T}, Sacrifice this artifact: Add one mana of any color.";

fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let power = type_line.contains("Creature").then(|| "2".to_string());
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace(' ', "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: power.clone(),
        toughness: power,
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(compilation.engine_status, "executable", "{name}");
    compilation.card
}

fn petal() -> CardDefinition {
    compiled("Lotus Petal", "Artifact", "{0}", PETAL)
}

fn creature(name: &str, mana_cost: &str) -> CardDefinition {
    compiled(name, "Creature — Angel", mana_cost, "Flying")
}

/// The first player's battlefield (`p-0`, ...) and hand (`h-0`, ...), in
/// their main phase.
fn board(battlefield: Vec<CardDefinition>, hand: Vec<CardDefinition>) -> GameEngine {
    let mut engine = test_engine(2);
    let instances = |prefix: &str, cards: Vec<CardDefinition>| {
        cards
            .into_iter()
            .enumerate()
            .map(|(index, card)| test_instance(&format!("{prefix}-{index}"), card, "player-0"))
            .collect::<Vec<_>>()
    };
    engine.state.players[0].battlefield = instances("p", battlefield);
    engine.state.players[0].hand = instances("h", hand);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine
}

/// The cards of the hand that can be cast.
fn castable(engine: &GameEngine) -> BTreeSet<String> {
    engine
        .try_legal_priority_actions(0)
        .unwrap_or_else(|error| panic!("{}", error.message()))
        .into_iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .filter_map(|action| action.card_instance_id)
        .collect()
}

/// A recorded turn stopped on "exceeded its projection budget": Spirit
/// Guides, whose mana ability functions in the hand only, were on the
/// battlefield.
#[test]
fn a_mana_ability_of_the_hand_does_not_open_the_search_on_the_battlefield() {
    let lands_and_tokens = || {
        vec![
            compiled("Plains", "Basic Land — Plains", "", "({T}: Add {W}.)"),
            compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)"),
            compiled(
                "Ancient Tomb",
                "Land",
                "",
                "{T}: Add {C}{C}. This land deals 2 damage to you.",
            ),
            compiled(
                "Eldrazi Scion",
                "Creature — Eldrazi Scion",
                "",
                "Sacrifice this creature: Add {C}.",
            ),
            petal(),
            petal(),
        ]
    };
    let hand = || {
        vec![
            creature("Unpayable Angel", "{3}{W}{W}{W}{W}"),
            creature("Payable Angel", "{3}{W}{W}"),
        ]
    };
    let guide = || {
        compiled(
            "Simian Spirit Guide",
            "Creature — Ape Spirit",
            "{2}{R}",
            GUIDE,
        )
    };
    let worlds = |mut engine: GameEngine| {
        engine.admit_explicit_test_fixture_objects().unwrap();
        let before = mana_postcost_ordered::projected_mana_worlds();
        let castable = castable(&engine);
        assert_eq!(castable, BTreeSet::from(["h-1".to_string()]));
        mana_postcost_ordered::projected_mana_worlds() - before
    };
    let without = worlds(board(lands_and_tokens(), hand()));
    let mut battlefield = lands_and_tokens();
    battlefield.extend([guide(), guide()]);
    let with = worlds(board(battlefield, hand()));
    eprintln!("[payment-search] {with} worlds with the guides, {without} without");
    assert!(with <= without + 5, "{with} worlds, {without} without");
}

/// The board of `petals` Lotus Petals then an Everflowing Chalice with one
/// counter, with the angels of these costs in hand. With `counts_all` the
/// Chalice counts its counters of every kind, an output the engine does not
/// bound.
fn chalice_board(petals: usize, counts_all: bool, costs: &[&str]) -> GameEngine {
    fn count_all(value: &mut Value) {
        if value["kind"] == "countCounters" {
            value.as_object_mut().unwrap().remove("counter");
        }
        match value {
            Value::Array(values) => values.iter_mut().for_each(count_all),
            Value::Object(fields) => fields.values_mut().for_each(count_all),
            _ => {}
        }
    }
    let mut chalice = compiled(
        "Everflowing Chalice",
        "Artifact",
        "{0}",
        "Multikicker {2} (You may pay an additional {2} any number of times as you cast this spell.)\nThis artifact enters with a charge counter on it for each time it was kicked.\n{T}: Add {C} for each charge counter on this artifact.",
    );
    if counts_all {
        chalice.rules.iter_mut().for_each(count_all);
    }
    let mut battlefield = (0..petals).map(|_| petal()).collect::<Vec<_>>();
    battlefield.push(chalice);
    let hand = costs
        .iter()
        .map(|cost| creature(&format!("Angel {cost}"), cost))
        .collect();
    let mut engine = board(battlefield, hand);
    engine.state.players[0].battlefield[petals]
        .counters
        .insert("charge".to_string(), 1);
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// The ordered search alone on the root state, and the worlds it projected.
fn searched(engine: &GameEngine, cost: &str) -> (bool, usize) {
    let requirement = parse_mana_requirement(cost).unwrap();
    let mut worlds = mana_postcost_ordered::OrderedWorldCache::default();
    let free = CostReservations::new();
    let before = mana_postcost_ordered::projected_mana_worlds();
    let search = GameEngine::try_plan_ordered_mana_requirement(&requirement, &mut |prefix| {
        engine.project_ordered_mana_prefix(0, prefix, &free, None, None, None, &mut worlds, None)
    });
    (
        mana_payment::payment_search_exhausted(&search),
        mana_postcost_ordered::projected_mana_worlds() - before,
    )
}

/// No producer puts a counter on the Chalice while a cost is paid: its output
/// is known, and a cost beyond it is refused at once.
#[test]
fn a_source_that_counts_its_own_counters_is_bounded() {
    let engine = chalice_board(5, false, &["{7}{W}{W}", "{3}{W}{W}"]);
    assert_eq!(engine.unbounded_mana_sources(0), BTreeSet::new());
    let (exhausted, worlds) = searched(&engine, "{7}{W}{W}");
    assert!(!exhausted);
    assert!(worlds <= 3, "{worlds} worlds");
    assert_eq!(castable(&engine), BTreeSet::from(["h-1".to_string()]));
}

/// Beside a source without a bound, an unpayable cost exhausts the search:
/// the other actions stay.
#[test]
fn an_exhausted_search_leaves_the_other_actions() {
    let engine = chalice_board(5, true, &["{7}{W}{W}", "{3}{W}{W}"]);
    assert_eq!(
        engine.unbounded_mana_sources(0),
        BTreeSet::from(["p-5".to_string()])
    );
    assert!(searched(&engine, "{7}{W}{W}").0);
    assert_eq!(castable(&engine), BTreeSet::from(["h-1".to_string()]));
}

/// The search tries the Petals before the Chalice, whose output it cannot
/// bound: it gives up on a payment that needs each Petal for its own color, and the Petals it can bound are not enough: this spell was
/// refused though its needs, read once, tell how to pay it.
#[test]
fn a_payable_spell_is_castable_when_the_search_gives_up() {
    let cost = "{1}{W}{U}{B}{R}{G}{G}{G}";
    let engine = chalice_board(7, true, &[cost]);
    let (exhausted, search_worlds) = searched(&engine, cost);
    assert!(exhausted);
    assert!(search_worlds >= 4096, "{search_worlds} worlds");
    let before = mana_postcost_ordered::projected_mana_worlds();
    assert_eq!(castable(&engine), BTreeSet::from(["h-0".to_string()]));
    let worlds = mana_postcost_ordered::projected_mana_worlds() - before;
    assert!(worlds * 4 < search_worlds, "{worlds} worlds");
}
