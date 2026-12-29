//! Free casts that chain: `each player exiles cards from the top of their
//! library until ...` then casting any number of those cards, cascade (CR
//! 702.85a) finding a counterspell whose only target is the spell that
//! cascaded, and that counterspell's own exile-until and free cast. Compiled
//! from real Oracle text; the provider records every decision it is asked.
use super::*;

const ETALI: &str = "Trample\nWhen Etali, Primal Conqueror enters, each player exiles cards from the top of their library until they exile a nonland card. You may cast any number of spells from among the nonland cards exiled this way without paying their mana costs.";
const OUTBURST: &str = "Cascade\nCreatures you control get +1/+0 until end of turn.";
const TRICKERY: &str = "Counter target spell. Choose 1, 2, or 3 at random. Its controller mills that many cards, then exiles cards from the top of their library until they exile a nonland card with a different name than that spell. They may cast that card without paying its mana cost. Then they put the exiled cards on the bottom of their library in a random order.";

fn compiled(id: &str, name: &str, type_line: &str, mana: &str, text: &str) -> CardDefinition {
    let mut definition = test_definition(id, type_line);
    definition.name = name.to_string();
    definition.mana_cost = mana.to_string();
    if text.is_empty() {
        return definition;
    }
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana.to_string()),
        oracle_text: Some(text.to_string()),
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
        "{name}: {:#?}",
        parsed.abilities
    );
    definition.rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect();
    definition
}

/// Casts whenever a cast is offered, preferring the cards of `order`, accepts
/// every `may`, and records the cards each request offers to cast.
struct CastFrom {
    order: Vec<&'static str>,
    offers: Vec<(String, Vec<String>)>,
}

impl CastFrom {
    fn new(order: &[&'static str]) -> Self {
        Self {
            order: order.to_vec(),
            offers: Vec::new(),
        }
    }
}

impl DecisionProvider for CastFrom {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let cast = |action: &LegalAction| {
            (action.kind == ActionKind::CastSpell)
                .then(|| action.card_instance_id.clone())
                .flatten()
        };
        let mut offered = request.options.iter().filter_map(cast).collect::<Vec<_>>();
        offered.dedup();
        if offered.is_empty() {
            let declines = |values: &Value| values == &json!(["Decline"]);
            let accept = request
                .options
                .iter()
                .position(|action| !action.decisions.values().any(declines));
            return Ok(accept.unwrap_or(0));
        }
        self.offers.push((request.player_id.clone(), offered));
        Ok(self
            .order
            .iter()
            .find_map(|card| {
                request
                    .options
                    .iter()
                    .position(|action| cast(action).as_deref() == Some(*card))
            })
            .unwrap_or(request.options.len() - 1))
    }
}

/// The enters trigger of `Etali` on the stack over the given libraries, each
/// listed from its top card.
fn etali_trigger(libraries: [Vec<(&'static str, CardDefinition)>; 2]) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    for (index, cards) in libraries.into_iter().enumerate() {
        let owner = format!("player-{index}");
        engine.state.players[index].hand.clear();
        engine.state.players[index].library = cards
            .into_iter()
            .rev()
            .map(|(id, definition)| test_instance(id, definition, &owner))
            .collect();
    }
    let etali = compiled(
        "etali",
        "Etali, Primal Conqueror",
        "Legendary Creature \u{2014} Elder Dinosaur",
        "{5}{R}{R}",
        ETALI,
    );
    let trigger = etali
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("triggeredAbility"))
        .cloned()
        .expect("the enters trigger");
    let source = test_instance("etali", etali, "player-0");
    engine.state.players[0].battlefield = vec![source.clone()];
    engine.state.stack.push(StackObject {
        id: "etali-trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(trigger),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn land(id: &'static str) -> (&'static str, CardDefinition) {
    (id, test_definition(id, "Basic Land \u{2014} Forest"))
}

fn creature(id: &'static str, mana: &str) -> (&'static str, CardDefinition) {
    (id, compiled(id, id, "Creature \u{2014} Beast", mana, ""))
}

fn stack_ids(engine: &GameEngine) -> Vec<&str> {
    engine
        .state
        .stack
        .iter()
        .map(|object| object.card.instance_id.as_str())
        .collect()
}

/// Every player's exiled nonland card is offered, whoever owns it, and each
/// can be cast.
#[test]
fn the_cards_each_player_exiled_until_a_nonland_are_offered_for_free() {
    let mut engine = etali_trigger([
        vec![land("own-land"), creature("own-beast", "{4}{G}")],
        vec![creature("their-beast", "{6}{U}"), land("their-land")],
    ]);
    let mut provider = CastFrom::new(&["their-beast", "own-beast"]);
    engine
        .resolve_top_stack(&mut provider)
        .expect("the trigger resolves");
    assert_eq!(provider.offers.len(), 2, "{:?}", provider.offers);
    assert_eq!(
        provider.offers[0]
            .1
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["own-beast", "their-beast"])
    );
    assert_eq!(provider.offers[1].1, ["own-beast"]);
    assert_eq!(stack_ids(&engine), ["their-beast", "own-beast"]);
    assert!(
        engine
            .state
            .stack
            .iter()
            .all(|object| object.controller == "player-0")
    );
    // The untouched library card stays, and the land remains in exile.
    assert_eq!(engine.state.players[1].library.len(), 1);
    assert_eq!(engine.state.players[0].exile.len(), 1);
}

/// A free spell with cascade cascades into a counterspell that counters the
/// cascading spell itself; its controller then casts the card they exile.
#[test]
fn a_cascaded_counterspell_can_counter_its_cascading_spell_for_another_free_cast() {
    let outburst = compiled(
        "outburst",
        "Violent Outburst",
        "Instant",
        "{1}{R}{G}",
        OUTBURST,
    );
    let trickery = compiled(
        "trickery",
        "Tibalt's Trickery",
        "Instant",
        "{1}{R}",
        TRICKERY,
    );
    let mut lengths = BTreeSet::new();
    for seed in 0..12 {
        let mut engine = etali_trigger([
            vec![
                ("outburst", outburst.clone()),
                land("cascade-land"),
                ("trickery", trickery.clone()),
                creature("milled-1", "{1}"),
                creature("milled-2", "{1}"),
                creature("milled-3", "{1}"),
                land("passed-land"),
                // The countered spell's name: exiled, but not the stop card.
                ("second-outburst", outburst.clone()),
                creature("prize", "{8}{G}"),
                land("untouched"),
            ],
            vec![creature("their-beast", "{6}{U}")],
        ]);
        engine.rng = StdRng::seed_from_u64(seed);
        let mut provider =
            CastFrom::new(&["outburst", "trickery", "prize", "milled-2", "milled-3"]);
        engine
            .resolve_top_stack(&mut provider)
            .expect("the enters trigger resolves");
        // Outburst below, then the opponent's card, then the cascade trigger
        // is on the stack; cascade resolves before the spell that caused it.
        while !stack_ids(&engine).contains(&"trickery") {
            engine
                .resolve_top_stack(&mut provider)
                .expect("the stack resolves");
            assert!(
                stack_ids(&engine).contains(&"outburst"),
                "{:?}",
                stack_ids(&engine)
            );
        }
        let object = engine.state.stack.last().expect("the counterspell");
        assert_eq!(object.card.instance_id, "trickery");
        let countered = object.targets.values().next().cloned();
        let outburst_stack_id = engine
            .state
            .stack
            .iter()
            .find(|object| object.card.instance_id == "outburst")
            .map(|object| object.id.clone())
            .expect("the cascading spell is still on the stack");
        assert_eq!(
            countered,
            Some(TargetRef::StackObject {
                stack_id: outburst_stack_id
            })
        );
        engine
            .resolve_top_stack(&mut provider)
            .expect("the counterspell resolves");
        assert!(!stack_ids(&engine).contains(&"outburst"));
        let milled = engine.state.players[0]
            .graveyard
            .iter()
            .filter(|card| card.instance_id.starts_with("milled"))
            .count();
        assert!((1..=3).contains(&milled), "{milled}");
        lengths.insert(milled);
        // The first card left that is neither a land nor the same name.
        let stop = ["milled-2", "milled-3", "prize"][milled - 1];
        assert_eq!(
            provider.offers.last().map(|offer| offer.1.clone()),
            Some(vec![stop.to_string()])
        );
        assert_eq!(stack_ids(&engine).last(), Some(&stop));
        assert!(engine.state.players[0].exile.iter().all(|card| {
            !matches!(card.instance_id.as_str(), "passed-land" | "second-outburst")
        }));
        engine
            .resolve_top_stack(&mut provider)
            .expect("the free creature resolves");
        assert!(
            engine.state.players[0]
                .battlefield
                .iter()
                .any(|card| card.instance_id == stop)
        );
    }
    assert_eq!(lengths, BTreeSet::from([1, 2, 3]));
}

const BESEECH_THE_MIRROR: &str = "Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)\nSearch your library for a card, exile it face down, then shuffle. If this spell was bargained, you may cast the exiled card without paying its mana cost if that spell's mana value is 4 or less. Put the exiled card into your hand if it wasn't cast this way.";

/// Casts the offered card when `cast` is set and declines the offer
/// otherwise; records every card a request offers to cast.
struct OfferedCast {
    cast: bool,
    offers: Vec<String>,
}

impl DecisionProvider for OfferedCast {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let is_cast = |action: &LegalAction| action.kind == ActionKind::CastSpell;
        let offered = request
            .options
            .iter()
            .filter(|action| is_cast(action))
            .filter_map(|action| action.card_instance_id.clone())
            .collect::<Vec<_>>();
        if offered.is_empty() {
            return Ok(0);
        }
        self.offers.extend(offered);
        let chosen = request
            .options
            .iter()
            .position(|action| is_cast(action) == self.cast);
        Ok(chosen.unwrap_or(0))
    }
}

/// `If this spell was bargained, you may cast the exiled card without
/// paying its mana cost if that spell's mana value is 4 or less. Put the
/// exiled card into your hand if it wasn't cast this way.` (CR 702.166b,
/// 608.2c, 608.2g): the free cast is offered only for a bargained spell and
/// a card of mana value 4 or less; the card goes to its owner's hand
/// whenever it was not cast, whether the offer was declined, refused by the
/// mana value limit, or never made.
#[test]
fn beseech_the_mirror_casts_a_bargained_find_or_puts_it_into_hand() {
    // The playable-card compiler keeps the bargain keyword, whose cost the
    // casting declaration announces (CR 702.166a, 601.2b).
    let compilation = compile_playable_card(PlayableCardInput {
        id: "beseech".to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: "Beseech the Mirror".to_string(),
            type_line: "Sorcery".to_string(),
            mana_cost: Some("{1}{B}{B}{B}".to_string()),
            oracle_text: Some(BESEECH_THE_MIRROR.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("Beseech the Mirror compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{:#?}",
        compilation.parser_result.diagnostics
    );
    let beseech = compilation.card;
    // (bargained, found card mana cost, accept the offer, cast expected)
    for (bargained, mana, accept, cast) in [
        (true, "{2}{G}{G}", true, true),
        (true, "{2}{G}{G}", false, false),
        (true, "{3}{G}{G}", true, false),
        (false, "{2}{G}{G}", true, false),
    ] {
        let label = format!("bargained={bargained} mana={mana} accept={accept}");
        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        engine.state.players[0].hand.clear();
        let (found, definition) = creature("found", mana);
        engine.state.players[0].library = vec![test_instance(found, definition, "player-0")];
        let mut decisions = BTreeMap::new();
        if bargained {
            decisions.insert("additionalCostMode".to_string(), json!(["pay"]));
        }
        engine.state.stack.push(StackObject {
            id: "stack:beseech".to_string(),
            controller: "player-0".to_string(),
            card: test_instance("beseech", beseech.clone(), "player-0"),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            // A spell resolves its own spell ability and reads its own
            // cast decisions (the bargain announcement).
            ability_kind: None,
            ability_rule: None,
            decisions,
            targets: BTreeMap::new(),
        });
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let mut provider = OfferedCast {
            cast: accept,
            offers: Vec::new(),
        };
        engine
            .resolve_top_stack(&mut provider)
            .expect("Beseech the Mirror resolves");
        // The offer exists only for a bargained spell within the limit.
        let offered = bargained && mana == "{2}{G}{G}";
        assert_eq!(
            provider.offers.iter().any(|card| card == "found"),
            offered,
            "{label}: {:?}",
            provider.offers
        );
        let in_hand = engine.state.players[0]
            .hand
            .iter()
            .any(|card| card.instance_id == "found");
        assert_eq!(stack_ids(&engine).contains(&"found"), cast, "{label}");
        assert_eq!(in_hand, !cast, "{label}");
        assert!(engine.state.players[0].exile.is_empty(), "{label}");
        assert!(engine.state.players[0].library.is_empty(), "{label}");
    }
}
