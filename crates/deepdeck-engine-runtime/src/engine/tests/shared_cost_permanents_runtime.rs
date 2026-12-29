//! One permanent and several costs of the same spell or ability (CR
//! 601.2g-h, 602.2b): mana is made before the other costs are paid, so a
//! permanent that makes mana and stays (a Mox) can still be sacrificed, and
//! one that leaves as it makes mana (a Lotus Petal) cannot. Every action the
//! Engine offers is one it can carry out.
use super::*;

const PETAL: &str = "{T}, Sacrifice this artifact: Add one mana of any color.";
const DEPLETION: &str = "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {B}{B}. If there are no depletion counters on this land, sacrifice it.";

fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace([' ', ',', '\''], "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: type_line.contains("Creature").then(|| "1".to_string()),
        toughness: type_line.contains("Creature").then(|| "1".to_string()),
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

fn beseech() -> CardDefinition {
    compiled(
        "Beseech the Mirror",
        "Sorcery",
        "{1}{B}{B}{B}",
        "Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)\nSearch your library for a card, exile it face down, then shuffle. If this spell was bargained, you may cast the exiled card without paying its mana cost if that spell's mana value is 4 or less. Put the exiled card into your hand if it wasn't cast this way.",
    )
}

fn petal() -> CardDefinition {
    compiled("Lotus Petal", "Artifact", "{0}", PETAL)
}

fn mox() -> CardDefinition {
    compiled("Mox Pearl", "Artifact", "{0}", "{T}: Add {W}.")
}

fn swamp() -> CardDefinition {
    compiled("Swamp", "Basic Land — Swamp", "", "({T}: Add {B}.)")
}

/// A creature that leaves as it makes mana.
fn blood_pet() -> CardDefinition {
    compiled(
        "Blood Pet",
        "Creature — Thrull",
        "{B}",
        "Sacrifice this creature: Add {B}.",
    )
}

/// A creature that stays as it makes mana.
fn elves() -> CardDefinition {
    compiled(
        "Llanowar Elves",
        "Creature — Elf Druid",
        "{G}",
        "{T}: Add {G}.",
    )
}

fn thalia() -> CardDefinition {
    compiled(
        "Thalia, Guardian of Thraben",
        "Legendary Creature — Human Soldier",
        "{1}{W}",
        "First strike\nNoncreature spells cost {1} more to cast.",
    )
}

/// The first player's battlefield (`p-0`, `p-1`, ...), hand (`h-0`, ...) and
/// floating mana, in their main phase; the opponent controls `against`.
fn board(
    battlefield: Vec<CardDefinition>,
    hand: Vec<CardDefinition>,
    pool: &str,
    against: Vec<CardDefinition>,
) -> GameEngine {
    let mut engine = test_engine(2);
    let instances = |prefix: &str, owner: &str, cards: Vec<CardDefinition>| {
        cards
            .into_iter()
            .enumerate()
            .map(|(index, definition)| {
                let mut card = test_instance(&format!("{prefix}-{index}"), definition, owner);
                card.summoning_sick = false;
                card
            })
            .collect::<Vec<_>>()
    };
    engine.state.players[0].battlefield = instances("p", "player-0", battlefield);
    engine.state.players[0].hand = instances("h", "player-0", hand);
    engine.state.players[0].library =
        instances("l", "player-0", vec![swamp(), swamp(), swamp(), swamp()]);
    engine.state.players[1].hand.clear();
    engine.state.players[1].battlefield = instances("o", "player-1", against);
    engine.state.players[0].mana_pool = pool
        .chars()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn on_battlefield(engine: &GameEngine, id: &str) -> bool {
    engine.permanent_position(id).is_some()
}

/// Whether a cost other than mana names the permanent.
fn names(action: &LegalAction, id: &str) -> bool {
    let mut decisions = action.decisions.clone();
    decisions.remove("manaPayment");
    json!([decisions, action.targets])
        .to_string()
        .contains(&format!("\"{id}\""))
}

/// The casts and activations of `source`, each one carried out on a copy of
/// the game: the Engine offers no action it cannot pay.
fn offers(engine: &GameEngine, source: &str) -> Vec<(LegalAction, GameEngine)> {
    engine
        .try_legal_priority_actions(0)
        .unwrap_or_else(|error| panic!("{}", error.message()))
        .into_iter()
        .filter(|action| {
            action.card_instance_id.as_deref() == Some(source)
                && matches!(
                    action.kind,
                    ActionKind::CastSpell | ActionKind::ActivateAbility
                )
                && action.decisions.get("manaAbility").is_none()
        })
        .map(|action| {
            let mut after = engine.clone();
            after
                .apply_checked_priority_action(&action, &mut RandomAi::seeded(7))
                .unwrap_or_else(|error| panic!("{}: {}", action.label, error.message()));
            (action, after)
        })
        .collect()
}

/// Whether `source` is offered with `cost` paying a cost other than mana;
/// `cost` has then left the battlefield.
fn paid_with(engine: &GameEngine, source: &str, cost: &str) -> bool {
    let paid = offers(engine, source)
        .into_iter()
        .filter(|(action, _)| names(action, cost))
        .collect::<Vec<_>>();
    for (action, after) in &paid {
        assert!(!on_battlefield(after, cost), "{}", action.label);
    }
    !paid.is_empty()
}

/// The recorded turn: a tapped Swamp, a Lotus Petal and three black mana.
/// The Petal makes the fourth mana or is sacrificed for bargain, not both.
#[test]
fn a_petal_that_pays_the_mana_is_not_there_to_bargain() {
    let mut engine = board(vec![swamp(), petal()], vec![beseech()], "BBB", vec![]);
    engine.state.players[0].battlefield[0].tapped = true;
    assert!(!paid_with(&engine, "h-0", "p-1"));
    assert_eq!(offers(&engine, "h-0").len(), 1, "without bargain");
    // The Swamp makes the mana instead.
    engine.state.players[0].battlefield[0].tapped = false;
    assert!(paid_with(&engine, "h-0", "p-1"));
    // So does another Petal; either is the one sacrificed for bargain.
    let engine = board(vec![petal(), petal()], vec![beseech()], "BBB", vec![]);
    assert!(paid_with(&engine, "h-0", "p-0"));
    assert!(paid_with(&engine, "h-0", "p-1"));
    // With the whole cost in the pool, the only Petal bargains.
    let engine = board(vec![petal()], vec![beseech()], "BBBB", vec![]);
    assert!(paid_with(&engine, "h-0", "p-0"));
}

/// A Mox makes mana, stays, and is then sacrificed (CR 601.2g-h). A tapped
/// one still bargains but makes nothing.
#[test]
fn a_mox_makes_mana_and_then_bargains() {
    let mut engine = board(vec![mox()], vec![beseech()], "BBB", vec![]);
    assert!(paid_with(&engine, "h-0", "p-0"));
    engine.state.players[0].battlefield[0].tapped = true;
    assert!(offers(&engine, "h-0").is_empty(), "a mana is missing");
    engine.state.players[0].mana_pool.push(FloatingMana {
        symbol: "B".to_string(),
        spend_restriction: None,
    });
    assert!(paid_with(&engine, "h-0", "p-0"));
}

/// Casualty (CR 702.153a) and an additional sacrifice.
#[test]
fn a_creature_sacrificed_as_an_additional_cost_makes_mana_only_if_it_stays() {
    let archives = || {
        compiled(
            "Rob the Archives",
            "Sorcery",
            "{1}{R}",
            "Casualty 1 (As you cast this spell, you may sacrifice a creature with power 1 or greater. When you do, copy this spell.)\nExile the top two cards of your library. You may play those cards this turn.",
        )
    };
    let reap = || {
        compiled(
            "Altar's Reap",
            "Instant",
            "{1}{B}",
            "As an additional cost to cast this spell, sacrifice a creature.\nDraw two cards.",
        )
    };
    for (creature, stays) in [(blood_pet(), false), (elves(), true)] {
        let engine = board(vec![creature.clone()], vec![archives()], "R", vec![]);
        assert_eq!(paid_with(&engine, "h-0", "p-0"), stays, "casualty");
        assert!(!offers(&engine, "h-0").is_empty(), "without casualty");
        let engine = board(vec![creature.clone()], vec![reap()], "B", vec![]);
        assert_eq!(paid_with(&engine, "h-0", "p-0"), stays, "additional");
        let engine = board(vec![creature], vec![reap()], "BB", vec![]);
        assert!(paid_with(&engine, "h-0", "p-0"), "the mana is there");
    }
}

/// Emerge (CR 702.119a): its creature also reduces the cost.
#[test]
fn an_emerging_creature_makes_mana_only_if_it_stays() {
    for (creature, stays) in [(blood_pet(), false), (elves(), true)] {
        let gryff = compiled(
            "Wretched Gryff",
            "Creature — Eldrazi Hippogriff",
            "{7}",
            "Emerge {5}{U} (You may cast this spell by sacrificing a creature and paying the emerge cost reduced by that creature's mana value.)\nWhen you cast this spell, draw a card.\nFlying",
        );
        let mut engine = board(vec![creature], vec![gryff], "UCCC", vec![]);
        assert_eq!(paid_with(&engine, "h-0", "p-0"), stays);
        engine.state.players[0].mana_pool.push(FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        });
        assert!(paid_with(&engine, "h-0", "p-0"));
    }
}

/// An alternative cost that sacrifices, with a tax left to pay in mana.
#[test]
fn an_alternative_sacrifice_beside_a_tax() {
    let flare = || {
        compiled(
            "Flare of Malice",
            "Instant",
            "{2}{B}{B}",
            "You may sacrifice a nontoken black creature rather than pay this spell's mana cost.\nEach opponent sacrifices a creature or planeswalker with the greatest mana value among creatures and planeswalkers they control.",
        )
    };
    let engine = board(vec![blood_pet()], vec![flare()], "", vec![]);
    assert!(paid_with(&engine, "h-0", "p-0"), "no tax");
    let engine = board(vec![blood_pet()], vec![flare()], "", vec![thalia()]);
    assert!(offers(&engine, "h-0").is_empty(), "the Pet pays only once");
    let engine = board(vec![blood_pet(); 2], vec![flare()], "", vec![thalia()]);
    assert!(paid_with(&engine, "h-0", "p-0"));
    assert!(paid_with(&engine, "h-0", "p-1"));

    // A Mountain taps for the tax and is then sacrificed.
    let mountain = compiled("Mountain", "Basic Land — Mountain", "", "({T}: Add {R}.)");
    let fireblast = compiled(
        "Fireblast",
        "Instant",
        "{4}{R}{R}",
        "You may sacrifice two Mountains rather than pay this spell's mana cost.\nFireblast deals 4 damage to any target.",
    );
    let mut engine = board(vec![mountain; 2], vec![fireblast], "", vec![thalia()]);
    assert!(paid_with(&engine, "h-0", "p-0"));
    for land in &mut engine.state.players[0].battlefield {
        land.tapped = true;
    }
    assert!(offers(&engine, "h-0").is_empty());
}

/// Phyrexian Altar takes another permanent: automatic payment never uses it,
/// and once activated by its controller, the creature it took is gone.
#[test]
fn a_creature_given_to_an_altar_is_not_there_for_the_spell() {
    let altar = compiled(
        "Phyrexian Altar",
        "Artifact",
        "{3}",
        "Sacrifice a creature: Add one mana of any color.",
    );
    let reap = compiled(
        "Altar's Reap",
        "Instant",
        "{1}{B}",
        "As an additional cost to cast this spell, sacrifice a creature.\nDraw two cards.",
    );
    let bear = compiled("Runeclaw Bear", "Creature — Bear", "{1}{G}", "");
    for creatures in 1..=2 {
        let mut battlefield = vec![altar.clone()];
        battlefield.extend(vec![bear.clone(); creatures]);
        let mut engine = board(battlefield, vec![reap.clone()], "B", vec![]);
        assert!(offers(&engine, "h-0").is_empty(), "one mana is missing");
        let activation = engine
            .try_legal_priority_actions(0)
            .unwrap()
            .into_iter()
            .find(|action| {
                action.card_instance_id.as_deref() == Some("p-0") && names(action, "p-1")
            })
            .expect("the altar takes the first creature");
        engine
            .apply_checked_priority_action(&activation, &mut RandomAi::seeded(7))
            .unwrap();
        assert!(!on_battlefield(&engine, "p-1"));
        assert_eq!(offers(&engine, "h-0").is_empty(), creatures == 1);
        assert_eq!(paid_with(&engine, "h-0", "p-2"), creatures == 2);
    }
}

/// A land that its last depletion counter sacrifices leaves as it makes
/// mana; with a counter to spare it stays and pays the other cost.
#[test]
fn a_land_that_may_sacrifice_itself_is_read_as_it_stands() {
    let bog = || compiled("Peat Bog", "Land", "", DEPLETION);
    let rotation = compiled(
        "Crop Rotation",
        "Instant",
        "{G}",
        "As an additional cost to cast this spell, sacrifice a land.\nSearch your library for a land card, put that card onto the battlefield, then shuffle.",
    );
    let meloku = compiled(
        "Meloku the Clouded Mirror",
        "Legendary Creature — Moonfolk Wizard",
        "{4}{U}",
        "Flying\n{1}, Return a land you control to its owner's hand: Create a 1/1 blue Illusion creature token with flying.",
    );
    for (counters, stays) in [(1, false), (2, true)] {
        let mut engine = board(
            vec![bog(), meloku.clone()],
            vec![rotation.clone()],
            "G",
            vec![thalia()],
        );
        engine.state.players[0].battlefield[0]
            .counters
            .insert("depletion".to_string(), counters);
        assert_eq!(paid_with(&engine, "h-0", "p-0"), stays, "a cast");
        engine.state.players[0].mana_pool.clear();
        assert_eq!(paid_with(&engine, "p-1", "p-0"), stays, "an activation");
    }
    // One of two such lands leaves for the mana, the other for the spell.
    let mut engine = board(vec![bog(), bog()], vec![rotation], "G", vec![thalia()]);
    for land in &mut engine.state.players[0].battlefield {
        land.counters.insert("depletion".to_string(), 1);
    }
    assert!(paid_with(&engine, "h-0", "p-0"));
    assert!(paid_with(&engine, "h-0", "p-1"));
}

/// The same for the costs of an activated ability (CR 602.2b), its own
/// source included.
#[test]
fn an_activation_shares_a_permanent_the_same_way() {
    let rites = || {
        compiled(
            "Vampiric Rites",
            "Enchantment",
            "{B}",
            "{1}{B}, Sacrifice a creature: You gain 1 life and draw a card.",
        )
    };
    for (creature, stays) in [(blood_pet(), false), (elves(), true)] {
        let engine = board(vec![rites(), creature.clone()], vec![], "B", vec![]);
        assert_eq!(paid_with(&engine, "p-0", "p-1"), stays);
        let engine = board(vec![rites(), creature], vec![], "BB", vec![]);
        assert!(paid_with(&engine, "p-0", "p-1"));
    }
    let wall = |ability: &str| {
        compiled(
            "Two-Way Relic",
            "Artifact",
            "{2}",
            &format!("{ability}\n{{1}}, Sacrifice this artifact: Draw a card."),
        )
    };
    let leaves = board(vec![wall(PETAL)], vec![], "", vec![]);
    assert!(offers(&leaves, "p-0").is_empty());
    let stays = board(vec![wall("{T}: Add {C}.")], vec![], "", vec![]);
    let drawn = offers(&stays, "p-0");
    assert_eq!(drawn.len(), 1);
    assert!(!on_battlefield(&drawn[0].1, "p-0"));
}

/// Food Chain exiles a creature the player controls and reads its mana value
/// as it was on the battlefield; the mana casts creature spells only.
#[test]
fn a_creature_exiled_for_mana_is_worth_its_mana_value_and_one() {
    let chain = compiled(
        "Food Chain",
        "Enchantment",
        "{2}{G}",
        "Exile a creature you control: Add X mana of any one color, where X is 1 plus the exiled creature's mana value. Spend this mana only to cast creature spells.",
    );
    let bear = compiled("Runeclaw Bear", "Creature — Bear", "{1}{G}", "");
    let ogre = compiled("Gray Ogre", "Creature — Ogre", "{2}{R}", "");
    let spark = compiled("Spark", "Instant", "{R}", "You gain 1 life.");
    let mut engine = board(
        vec![chain, bear.clone(), swamp()],
        vec![ogre, spark],
        "",
        vec![bear],
    );
    let activations = engine
        .try_legal_priority_actions(0)
        .unwrap()
        .into_iter()
        .filter(|action| action.card_instance_id.as_deref() == Some("p-0"))
        .collect::<Vec<_>>();
    // One creature of the player, five colors; no land, no opposing creature.
    assert_eq!(activations.len(), 5);
    assert!(activations.iter().all(|action| names(action, "p-1")));
    let red = activations
        .iter()
        .find(|action| action.decisions["manaProduced"] == json!(["R", "R", "R"]))
        .expect("three red mana");
    engine
        .apply_checked_priority_action(red, &mut RandomAi::seeded(7))
        .unwrap();
    assert!(!on_battlefield(&engine, "p-1"));
    assert_eq!(engine.state.players[0].exile[0].instance_id, "p-1");
    assert_eq!(engine.state.players[0].mana_pool.len(), 3);
    engine.state.players[0].battlefield[1].tapped = true;
    assert_eq!(offers(&engine, "h-0").len(), 1);
    assert!(offers(&engine, "h-1").is_empty());
}

#[test]
fn a_land_exiles_a_creature_for_a_storage_counter() {
    let city = compiled(
        "City of Shadows",
        "Land",
        "",
        "{T}, Exile a creature you control: Put a storage counter on this land.\n{T}: Add {C} for each storage counter on this land.",
    );
    let engine = board(vec![city.clone(), blood_pet()], vec![], "", vec![elves()]);
    assert!(paid_with(&engine, "p-0", "p-1"));
    let alone = board(vec![city], vec![], "", vec![elves()]);
    assert!(offers(&alone, "p-0").is_empty());
}

/// Chooses the graveyard replacement of `preferred`; any other question gets
/// its first answer.
struct GraveyardOrder {
    preferred: &'static str,
    asked: Vec<String>,
}
impl DecisionProvider for GraveyardOrder {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind != DecisionKind::ReplacementChoice {
            return Ok(0);
        }
        self.asked.push(request.player_id.clone());
        request
            .options
            .iter()
            .position(|option| option.card_instance_id.as_deref() == Some(self.preferred))
            .ok_or_else(|| EngineError::new("preferred replacement is not offered"))
    }
}

/// Leyline of the Void (`o-0`) and Dauthi Voidwalker (`o-1`) both replace the
/// opponent's cards going to the graveyard, one with a counter and one
/// without.
fn leyline_and_voidwalker() -> Vec<CardDefinition> {
    vec![
        compiled(
            "Leyline of the Void",
            "Enchantment",
            "{2}{B}{B}",
            "If a card would be put into an opponent's graveyard from anywhere, exile it instead.",
        ),
        compiled(
            "Void Walker",
            "Creature — Rogue",
            "{B}{B}",
            "If a card would be put into an opponent's graveyard from anywhere, instead exile it with a void counter on it.",
        ),
    ]
}

fn void_counters(engine: &GameEngine, id: &str) -> Option<i32> {
    engine.state.players[0]
        .exile
        .iter()
        .find(|card| card.instance_id == id)
        .map(|card| card.counters.get("void").copied().unwrap_or(0))
}

/// A card sacrificed, discarded or spent for mana as a cost under two
/// different replacements: the payer, whose card it is, chooses (CR 616.1)
/// and the payment goes on.
#[test]
fn a_payer_chooses_between_two_replacements_of_a_paid_card() {
    let fetch = || {
        compiled(
            "Polluted Delta",
            "Land",
            "",
            "{T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Swamp card, put it onto the battlefield, then shuffle.",
        )
    };
    let spark = || compiled("Spark", "Instant", "{R}", "You gain 1 life.");
    let rite = || {
        compiled(
            "Costly Rite",
            "Sorcery",
            "{R}",
            "As an additional cost to cast this spell, discard a card.\nYou gain 1 life.",
        )
    };
    let boards: [(
        fn() -> CardDefinition,
        Vec<CardDefinition>,
        &str,
        &str,
        &str,
    ); 3] = [
        (fetch, vec![], "", "p-0", "p-0"),
        (petal, vec![spark()], "", "h-0", "p-0"),
        (swamp, vec![rite(), spark()], "R", "h-0", "h-1"),
    ];
    for (permanent, hand, pool, source, paid) in boards {
        for (preferred, expected) in [("o-0", 0), ("o-1", 1)] {
            let mut engine = board(
                vec![permanent()],
                hand.clone(),
                pool,
                leyline_and_voidwalker(),
            );
            let action = engine
                .try_legal_priority_actions(0)
                .unwrap()
                .into_iter()
                .find(|action| action.card_instance_id.as_deref() == Some(source))
                .expect("the action is offered");
            let mut chooser = GraveyardOrder {
                preferred,
                asked: Vec::new(),
            };
            engine
                .apply_checked_priority_action(&action, &mut chooser)
                .expect("the payment goes on");
            assert_eq!(chooser.asked, vec!["player-0".to_string()], "{paid}");
            assert_eq!(void_counters(&engine, paid), Some(expected), "{paid}");
        }
    }
}

/// An Aura left attached to nothing waits for the state-based action that
/// puts it into a graveyard (CR 704.5m), where its controller chooses.
#[test]
fn an_aura_left_alone_is_moved_by_a_state_based_action_that_asks() {
    let aura = compiled(
        "Plain Mantle",
        "Enchantment — Aura",
        "{G}",
        "Enchant creature\nEnchanted creature gets +1/+1.",
    );
    let mut engine = board(vec![elves(), aura], vec![], "", leyline_and_voidwalker());
    engine.state.players[0].battlefield[1].attached_to = Some("p-0".to_string());
    let mut chooser = GraveyardOrder {
        preferred: "o-1",
        asked: Vec::new(),
    };
    engine
        .move_permanent_to_graveyard_with("p-0", "destroyed", Some(&mut chooser))
        .unwrap();
    engine
        .check_state_based_actions_with_provider(Some(&mut chooser))
        .unwrap();
    assert_eq!(chooser.asked.len(), 2);
    assert_eq!(void_counters(&engine, "p-0"), Some(1));
    assert_eq!(void_counters(&engine, "p-1"), Some(1));
}
