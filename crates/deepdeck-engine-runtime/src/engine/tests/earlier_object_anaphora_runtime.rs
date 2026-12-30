//! Cards whose later sentence names an object of an earlier part of the
//! program, compiled from their Oracle text and played: suspend given by an
//! effect (CR 702.62), a countered spell's mana value (CR 202.3e, 608.2h), a
//! created token, the permanent that dealt the damage, the lands or creatures
//! an action affected, and the cards exiled with a permanent (CR 607.2a).
use super::super::source_damage_observation::DamageRecipientRef;
use super::*;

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
            mana_cost: Some(mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(compilation.engine_status, "executable", "{name}");
    compilation.card
}

/// Takes the declaration with a target and the last option of every other
/// choice, which performs an optional action.
struct Willing;

impl DecisionProvider for Willing {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| !option.targets.is_empty())
            .unwrap_or(request.options.len() - 1))
    }
}

/// Takes, in order, the first option whose decisions name each given text,
/// and is `Willing` for every other choice.
struct Picks(Vec<&'static str>);

impl DecisionProvider for Picks {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let named = self.0.first().and_then(|wanted| {
            request
                .options
                .iter()
                .position(|option| json!(option.decisions).to_string().contains(wanted))
        });
        match named {
            Some(index) => {
                self.0.remove(0);
                Ok(index)
            }
            None => Willing.choose(state, request),
        }
    }
}

fn creature(id: &str, owner: &str) -> CardInstance {
    let mut card = test_instance(id, test_definition(id, "Creature - Bear"), owner);
    card.summoning_sick = false;
    card
}

/// The first player's battlefield (`p-0`, ...), hand (`h-0`, ...) and mana,
/// and the second player's creatures, in the first player's main phase.
fn board(
    battlefield: Vec<CardDefinition>,
    hand: Vec<CardDefinition>,
    mana: &str,
    opposing: &[&str],
) -> GameEngine {
    let mut engine = test_engine(2);
    let instances = |prefix: &str, cards: Vec<CardDefinition>| {
        cards
            .into_iter()
            .enumerate()
            .map(|(index, card)| {
                let mut card = test_instance(&format!("{prefix}-{index}"), card, "player-0");
                card.summoning_sick = false;
                card
            })
            .collect::<Vec<_>>()
    };
    engine.state.players[0].battlefield = instances("p", battlefield);
    engine.state.players[0].hand = instances("h", hand);
    engine.state.players[0].mana_pool = mana
        .chars()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.players[1].battlefield =
        opposing.iter().map(|id| creature(id, "player-1")).collect();
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    admit(&mut engine);
    engine
}

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

fn play(engine: &mut GameEngine, wanted: impl Fn(&LegalAction) -> bool) {
    let action = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| wanted(action))
        .expect("the wanted action is legal");
    engine
        .apply_priority_action(&action, &mut Willing)
        .expect("the action is taken");
}

fn cast(engine: &mut GameEngine, id: &str) {
    play(engine, |action| {
        action.kind == ActionKind::CastSpell && action.card_instance_id.as_deref() == Some(id)
    });
}

fn resolve_stack(engine: &mut GameEngine) {
    resolve_stack_with(engine, &mut Willing);
}

fn resolve_stack_with(engine: &mut GameEngine, provider: &mut dyn DecisionProvider) {
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(provider)
            .expect("the top object resolves");
    }
}

fn settle(engine: &mut GameEngine) {
    engine
        .check_state_based_actions_with_provider(Some(&mut Willing))
        .expect("state-based actions are performed");
    resolve_stack(engine);
}

fn exiled<'a>(engine: &'a GameEngine, player: usize, id: &str) -> Option<&'a CardInstance> {
    engine.state.players[player]
        .exile
        .iter()
        .find(|card| card.instance_id == id)
}

fn controller(engine: &GameEngine, id: &str) -> Option<usize> {
    engine.permanent_position(id).map(|(player, _)| player)
}

/// The exiled card is suspended: its owner's next upkeep removes one time
/// counter (CR 702.62a).
fn assert_counts_down(engine: &mut GameEngine, player: usize, id: &str, counters: i32) {
    assert_eq!(
        exiled(engine, player, id).map(|card| card.counters["time"]),
        Some(counters)
    );
    engine.state.active_player = player;
    engine.enqueue_step_triggers("upkeep");
    resolve_stack(engine);
    assert_eq!(
        exiled(engine, player, id).map(|card| card.counters["time"]),
        Some(counters - 1)
    );
}

#[test]
fn suspend_gives_suspend_to_the_exiled_creature() {
    let suspend = compiled(
        "Suspend",
        "Instant",
        "{U}",
        "Exile target creature and put two time counters on it. If it doesn't have suspend, it gains suspend.",
    );
    let mut engine = board(vec![], vec![suspend], "U", &["victim"]);
    cast(&mut engine, "h-0");
    resolve_stack(&mut engine);
    assert_counts_down(&mut engine, 1, "victim", 2);
}

#[test]
fn epochrasite_exiles_itself_with_suspend_when_it_dies() {
    let epochrasite = compiled(
        "Epochrasite",
        "Artifact Creature \u{2014} Construct",
        "{2}",
        "This creature enters with three +1/+1 counters on it if you didn't cast it from your hand.\nWhen this creature dies, exile it with three time counters on it and it gains suspend.",
    );
    let mut engine = board(vec![epochrasite], vec![], "", &[]);
    engine
        .move_permanent_to_graveyard("p-0", "destroyed")
        .expect("it dies");
    settle(&mut engine);
    assert_counts_down(&mut engine, 0, "p-0", 3);
}

#[test]
fn taigam_copies_the_second_spell_and_suspends_it() {
    let taigam = compiled(
        "Taigam, Master Opportunist",
        "Legendary Creature \u{2014} Human Monk",
        "{1}{U}",
        "Flurry \u{2014} Whenever you cast your second spell each turn, copy it, then exile the spell you cast with four time counters on it. If it doesn't have suspend, it gains suspend.",
    );
    let salve = || compiled("Small Salve", "Instant", "{W}", "You gain 1 life.");
    let mut engine = board(vec![taigam], vec![salve(), salve()], "WW", &[]);
    for (id, life) in [("h-0", 21), ("h-1", 22)] {
        cast(&mut engine, id);
        resolve_stack(&mut engine);
        // The second spell itself never resolves; its copy does.
        assert_eq!(engine.state.players[0].life, life, "{id}");
    }
    assert!(exiled(&engine, 0, "h-0").is_none());
    assert_counts_down(&mut engine, 0, "h-1", 4);
}

/// An opponent's creature spell on the stack.
fn opposing_spell(engine: &mut GameEngine, mana_cost: &str, x: Option<i64>) {
    let mut card = creature("spell", "player-1");
    card.definition.mana_cost = mana_cost.to_string();
    engine.state.stack.push(StackObject {
        id: "stack:spell".to_string(),
        controller: "player-1".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: x
            .map(|x| BTreeMap::from([("xValue".to_string(), Value::from(x))]))
            .unwrap_or_default(),
        targets: BTreeMap::new(),
    });
    admit(engine);
}

/// The mana of the next main phase counts the X the countered spell had on
/// the stack (CR 202.3e).
#[test]
fn countered_spells_give_their_mana_value_in_mana() {
    let cards = [
        (
            "Mana Drain",
            "{U}{U}",
            "UU",
            "Counter target spell. At the beginning of your next main phase, add an amount of {C} equal to that spell's mana value.",
        ),
        (
            "Plasm Capture",
            "{G}{G}{U}{U}",
            "GGUU",
            "Counter target spell. At the beginning of your next first main phase, add X mana in any combination of colors, where X is that spell's mana value.",
        ),
    ];
    for (name, cost, mana, oracle) in cards {
        for (spell_cost, x, value) in [("{2}{G}", None, 3), ("{X}{R}", Some(4), 5)] {
            let counter = compiled(name, "Instant", cost, oracle);
            let mut engine = board(vec![], vec![counter], mana, &[]);
            opposing_spell(&mut engine, spell_cost, x);
            cast(&mut engine, "h-0");
            resolve_stack(&mut engine);
            assert!(controller(&engine, "spell").is_none(), "it was countered");
            engine.state.players[0].mana_pool.clear();
            engine.state.active_player = 0;
            engine.fire_delayed_step_triggers("precombatMain");
            resolve_stack(&mut engine);
            assert_eq!(engine.state.players[0].mana_pool.len(), value, "{name}");
        }
    }
}

#[test]
fn storm_kings_thunder_copies_the_next_spell_x_times() {
    let thunder = compiled(
        "Storm King's Thunder",
        "Instant",
        "{X}{R}{R}{R}",
        "When you next cast an instant or sorcery spell this turn, copy that spell X times. You may choose new targets for the copies.",
    );
    let salve = compiled("Small Salve", "Instant", "{W}", "You gain 1 life.");
    let mut engine = board(vec![], vec![thunder, salve], "RRRRR", &[]);
    play(&mut engine, |action| {
        action.kind == ActionKind::CastSpell
            && action.card_instance_id.as_deref() == Some("h-0")
            && action.decisions.get("xValue") == Some(&json!(2))
    });
    resolve_stack(&mut engine);
    engine.state.players[0].mana_pool = vec![FloatingMana {
        symbol: "W".to_string(),
        spend_restriction: None,
    }];
    cast(&mut engine, "h-1");
    resolve_stack(&mut engine);
    assert_eq!(engine.state.players[0].life, 23, "the spell and two copies");
}

/// The creature that dealt the damage is destroyed, not the damaged source.
#[test]
fn the_creature_that_damaged_the_source_is_destroyed() {
    let vraska = compiled(
        "Vraska the Unseen",
        "Legendary Planeswalker \u{2014} Vraska",
        "{3}{B}{G}",
        "+1: Until your next turn, whenever a creature deals combat damage to Vraska, destroy that creature.\n\u{2212}3: Destroy target nonland permanent.\n\u{2212}7: Create three 1/1 black Assassin creature tokens with \"Whenever this token deals combat damage to a player, that player loses the game.\"",
    );
    let guard = compiled(
        "Vengeful Guard",
        "Creature \u{2014} Human",
        "{2}",
        "Whenever a creature deals combat damage to this creature, destroy that creature.",
    );
    for (source, activated) in [(vraska, true), (guard, false)] {
        let mut engine = board(vec![source], vec![], "", &["striker", "idle"]);
        engine.state.players[0].battlefield[0]
            .counters
            .insert("loyalty".to_string(), 5);
        if activated {
            play(&mut engine, |action| {
                action.kind == ActionKind::ActivateAbility
                    && action.card_instance_id.as_deref() == Some("p-0")
                    && action.targets.is_empty()
            });
            resolve_stack(&mut engine);
        }
        let damaged = engine.state.players[0].battlefield[0].clone();
        engine.enqueue_source_damage_observers(
            "striker",
            Some("player-1"),
            DamageRecipientRef::Permanent(&damaged),
            2,
            true,
        );
        settle(&mut engine);
        assert_eq!(controller(&engine, "striker"), None);
        assert_eq!(controller(&engine, "idle"), Some(1));
        assert_eq!(controller(&engine, "p-0"), Some(0));
    }
}

#[test]
fn jaxis_sacrifices_the_copy_and_its_quoted_ability_draws() {
    let jaxis = compiled(
        "Jaxis, the Troublemaker",
        "Legendary Creature \u{2014} Human Warrior",
        "{3}{R}",
        "{R}, {T}, Discard a card: Create a token that's a copy of another target creature you control. It gains haste and \"When this token dies, draw a card.\" Sacrifice it at the beginning of the next end step. Activate only as a sorcery.\nBlitz {1}{R}",
    );
    let bear = test_definition("Bear", "Creature - Bear");
    let fuel = test_definition("Fuel", "Artifact");
    let mut engine = board(vec![jaxis, bear], vec![fuel], "R", &[]);
    play(&mut engine, |action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("p-0")
    });
    resolve_stack(&mut engine);
    let token = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.definition.is_token)
        .expect("the copy was created")
        .clone();
    assert!(engine.permanent_has_effective_keyword(&token, "haste"));
    assert!(engine.state.players[0].hand.is_empty());
    engine.fire_delayed_step_triggers("endStep");
    settle(&mut engine);
    assert_eq!(engine.state.players[0].battlefield.len(), 2);
    assert_eq!(engine.state.players[0].hand.len(), 1, "it drew a card");
}

#[test]
fn stormsinger_copies_each_token_that_entered_this_turn() {
    let singer = compiled(
        "Redoubled Stormsinger",
        "Creature \u{2014} Orc Wizard",
        "{2}{R}",
        "First strike\nWhenever this creature attacks, for each creature token you control that entered this turn, create a tapped and attacking token that's a copy of that token. At the beginning of the next end step, sacrifice those tokens.",
    );
    let token = |name: &str| {
        let mut definition = test_definition(name, "Creature - Goblin");
        definition.is_token = true;
        definition
    };
    let mut engine = board(vec![singer, token("New"), token("Old")], vec![], "", &[]);
    engine.state.players[0].battlefield[1]
        .flags
        .insert("enteredThisTurn".to_string(), true);
    engine.state.players[0].battlefield[2]
        .flags
        .insert("enteredThisTurn".to_string(), false);
    engine.enqueue_declared_attacker_triggers(&["p-0".to_string()]);
    settle(&mut engine);
    let count = |engine: &GameEngine, name: &str| {
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.definition.name == name)
            .count()
    };
    assert_eq!([count(&engine, "New"), count(&engine, "Old")], [2, 1]);
    engine.fire_delayed_step_triggers("endStep");
    settle(&mut engine);
    assert_eq!([count(&engine, "New"), count(&engine, "Old")], [1, 1]);
}

/// The returned card enters under its owner's control, not the caster's.
#[test]
fn reincarnation_returns_a_card_to_the_dead_creatures_owner() {
    let reincarnation = compiled(
        "Reincarnation",
        "Instant",
        "{1}{G}{G}",
        "Choose target creature. When that creature dies this turn, return a creature card from its owner's graveyard to the battlefield under the control of that creature's owner.",
    );
    let mut engine = board(vec![], vec![reincarnation], "GGG", &["victim"]);
    cast(&mut engine, "h-0");
    resolve_stack(&mut engine);
    engine
        .move_permanent_to_graveyard("victim", "destroyed")
        .expect("it dies");
    settle(&mut engine);
    assert_eq!(controller(&engine, "victim"), Some(1));
    assert!(engine.state.players[1].graveyard.is_empty());
}

#[test]
fn limousine_returns_only_the_other_exiled_cards() {
    let limousine = compiled(
        "Mysterious Limousine",
        "Artifact \u{2014} Vehicle",
        "{3}{W}{W}",
        "Whenever this Vehicle enters or attacks, exile up to one other target creature until this Vehicle leaves the battlefield. If a creature is put into exile this way, return each other card exiled with this Vehicle to the battlefield under its owner's control.\nCrew 2",
    );
    let mut engine = board(vec![limousine], vec![], "", &["first"]);
    let vehicle = engine.state.players[0].battlefield[0].clone();
    engine.enqueue_enter_battlefield_triggers(&vehicle);
    settle(&mut engine);
    assert!(exiled(&engine, 1, "first").is_some());
    engine.state.players[1]
        .battlefield
        .push(creature("second", "player-1"));
    admit(&mut engine);
    engine.enqueue_declared_attacker_triggers(&["p-0".to_string()]);
    settle(&mut engine);
    assert!(exiled(&engine, 1, "second").is_some());
    assert_eq!(controller(&engine, "first"), Some(1));
}

#[test]
fn animists_awakening_untaps_the_lands_it_put_onto_the_battlefield() {
    let oracle = "Reveal the top X cards of your library. Put all land cards from among them onto the battlefield tapped and the rest on the bottom of your library in a random order.\nSpell mastery \u{2014} If there are two or more instant and/or sorcery cards in your graveyard, untap those lands.";
    for (spells, tapped) in [(0, true), (2, false)] {
        let awakening = compiled("Animist's Awakening", "Sorcery", "{X}{G}", oracle);
        let mut engine = board(vec![], vec![awakening], "GGG", &[]);
        engine.state.players[0].library = ["Land", "Land"]
            .iter()
            .enumerate()
            .map(|(index, type_line)| {
                let id = format!("land-{index}");
                test_instance(&id, test_definition(&id, type_line), "player-0")
            })
            .collect();
        engine.state.players[0].graveyard = (0..spells)
            .map(|index| {
                let id = format!("lesson-{index}");
                test_instance(&id, test_definition(&id, "Sorcery"), "player-0")
            })
            .collect();
        admit(&mut engine);
        play(&mut engine, |action| {
            action.kind == ActionKind::CastSpell
                && action.decisions.get("xValue") == Some(&json!(2))
        });
        resolve_stack(&mut engine);
        let lands = &engine.state.players[0].battlefield;
        assert_eq!(lands.len(), 2);
        assert!(lands.iter().all(|land| land.tapped == tapped), "{spells}");
    }
}

/// The second creature that dies is exiled and only the first one's card
/// goes to its owner's graveyard. The exiling ability stands alone here: the
/// card's other ability is not read yet.
#[test]
fn mimic_vat_keeps_only_the_card_it_exiled_last() {
    let vat = compiled(
        "Mimic Vat",
        "Artifact",
        "{3}",
        "Imprint \u{2014} Whenever a nontoken creature dies, you may exile that card. If you do, return each other card exiled with this artifact to its owner's graveyard.",
    );
    let mut engine = board(vec![vat], vec![], "", &["first", "second"]);
    for id in ["first", "second"] {
        engine
            .move_permanent_to_graveyard(id, "destroyed")
            .expect("it dies");
        settle(&mut engine);
        assert!(exiled(&engine, 1, id).is_some());
    }
    assert!(exiled(&engine, 1, "first").is_none());
    assert_eq!(
        engine.state.players[1]
            .graveyard
            .iter()
            .map(|card| card.instance_id.as_str())
            .collect::<Vec<_>>(),
        ["first"]
    );
}

/// `untap a land` targets nothing: the land is chosen as the spell resolves,
/// among those of every player (CR 608.2d).
#[test]
fn a_land_to_untap_is_chosen_on_resolution_among_all_lands() {
    let rite = compiled(
        "Quiet Rite",
        "Sorcery",
        "{G}",
        "If you control four or more lands, untap a land.",
    );
    for (lands, tapped) in [(3, true), (4, false)] {
        let isle = || test_definition("Isle", "Land");
        let mut engine = board(
            (0..lands).map(|_| isle()).collect(),
            vec![rite.clone()],
            "G",
            &[],
        );
        let mut far = test_instance("far", isle(), "player-1");
        far.tapped = true;
        engine.state.players[1].battlefield = vec![far];
        admit(&mut engine);
        play(&mut engine, |action| {
            action.kind == ActionKind::CastSpell && action.targets.is_empty()
        });
        resolve_stack_with(&mut engine, &mut Picks(vec!["\"far\""]));
        assert_eq!(engine.state.players[1].battlefield[0].tapped, tapped);
    }
}

/// A regeneration shield saves a creature from the destruction (CR 701.19a)
/// unless the ability says those creatures can't be regenerated (CR
/// 701.19c).
#[test]
fn mageta_destroys_the_others_without_regeneration() {
    let destroy = "{2}{W}{W}, {T}, Discard two cards: Destroy all creatures except for Mageta.";
    for (rider, survivors) in [
        (" Those creatures can't be regenerated.", vec![]),
        ("", vec!["one"]),
    ] {
        let mageta = compiled(
            "Mageta the Lion",
            "Legendary Creature \u{2014} Human Spellshaper",
            "{3}{W}{W}",
            &format!("{destroy}{rider}"),
        );
        let fuel = || test_definition("Fuel", "Artifact");
        let mut engine = board(vec![mageta], vec![fuel(), fuel()], "WWWW", &["one", "two"]);
        engine.install_regeneration_shield("one");
        play(&mut engine, |action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("p-0")
        });
        resolve_stack(&mut engine);
        assert_eq!(
            engine.state.players[1]
                .battlefield
                .iter()
                .map(|card| card.instance_id.as_str())
                .collect::<Vec<_>>(),
            survivors
        );
        assert_eq!(controller(&engine, "p-0"), Some(0));
    }
}

/// Only an Aura is attached to the created token.
#[test]
fn ajanis_chosen_attaches_the_entering_aura_to_its_cat() {
    let oracle = "Whenever an enchantment you control enters, create a 2/2 white Cat creature token. If that enchantment is an Aura, you may attach it to the token.";
    let aura = compiled(
        "Holy Strength",
        "Enchantment \u{2014} Aura",
        "{W}",
        "Enchant creature\nEnchanted creature gets +1/+2.",
    );
    let shrine = test_definition("Shrine", "Enchantment");
    for (enchantment, attaches) in [(aura, true), (shrine, false)] {
        let chosen = compiled(
            "Ajani's Chosen",
            "Creature \u{2014} Cat Soldier",
            "{2}{W}{W}",
            oracle,
        );
        let mut engine = board(vec![chosen, enchantment], vec![], "", &["host"]);
        if attaches {
            engine.state.players[0].battlefield[1].attached_to = Some("host".to_string());
        }
        let entered = engine.state.players[0].battlefield[1].clone();
        engine.enqueue_enter_battlefield_triggers(&entered);
        resolve_stack(&mut engine);
        let cat = engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.definition.is_token)
            .expect("the Cat was created")
            .instance_id
            .clone();
        let attached = engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == "p-1")
            .and_then(|card| card.attached_to.clone());
        assert_eq!(attached, attaches.then_some(cat));
    }
}

/// The player whose upkeep it is untaps one land, whoever controls the
/// enchantment.
#[test]
fn rising_waters_untaps_one_land_of_the_upkeeps_player() {
    let waters = compiled(
        "Rising Waters",
        "Enchantment",
        "{3}{U}",
        "Lands don't untap during their controllers' untap steps.\nAt the beginning of each player's upkeep, that player untaps a land they control.",
    );
    let land = || test_definition("Isle", "Land");
    let mut engine = board(vec![waters, land()], vec![], "", &[]);
    engine.state.players[0].battlefield[1].tapped = true;
    engine.state.players[1].battlefield = ["far-0", "far-1"]
        .iter()
        .map(|id| {
            let mut card = test_instance(id, land(), "player-1");
            card.tapped = true;
            card
        })
        .collect();
    admit(&mut engine);
    engine.state.active_player = 1;
    engine.enqueue_step_triggers("upkeep");
    resolve_stack(&mut engine);
    let untapped = |engine: &GameEngine, player: usize| {
        engine.state.players[player]
            .battlefield
            .iter()
            .filter(|card| card.definition.name == "Isle" && !card.tapped)
            .count()
    };
    assert_eq!([untapped(&engine, 0), untapped(&engine, 1)], [0, 1]);
}

/// The opponent's spell gets a new target, and its copy, which the caster of
/// Wild Ricochet controls, another one (CR 115.7d, 707.10c).
#[test]
fn wild_ricochet_copies_the_spell_it_redirects() {
    let ricochet = compiled(
        "Wild Ricochet",
        "Instant",
        "{2}{R}{R}",
        "You may choose new targets for target instant or sorcery spell. Then copy that spell. You may choose new targets for the copy.",
    );
    let removal = compiled("Small Doom", "Instant", "{B}", "Destroy target creature.");
    let mut engine = board(
        vec![test_definition("Bear", "Creature - Bear")],
        vec![ricochet],
        "RRRR",
        &["one", "two", "three"],
    );
    engine.state.players[1].hand = vec![test_instance("doom", removal, "player-1")];
    engine.state.players[1].mana_pool = vec![FloatingMana {
        symbol: "B".to_string(),
        spend_restriction: None,
    }];
    admit(&mut engine);
    engine.state.priority_player = Some(1);
    let bear = TargetRef::Permanent {
        instance_id: "p-0".to_string(),
    };
    let doom = engine
        .legal_priority_actions(1)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.targets.values().any(|target| *target == bear)
        })
        .expect("the opponent casts its spell at the creature");
    engine
        .apply_priority_action(&doom, &mut Willing)
        .expect("it is cast");
    engine.state.priority_player = Some(0);
    cast(&mut engine, "h-0");
    let mut picks = Picks(vec!["permanent:one", "permanent:two"]);
    resolve_stack_with(&mut engine, &mut picks);
    assert!(picks.0.is_empty(), "both new targets were chosen");
    assert_eq!(
        ["p-0", "one", "two", "three"].map(|id| controller(&engine, id)),
        [Some(0), None, None, Some(1)]
    );
}
