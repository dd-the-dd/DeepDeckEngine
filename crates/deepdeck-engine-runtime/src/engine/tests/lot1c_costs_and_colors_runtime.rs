//! Played from real Oracle text: an X paid in energy (CR 107.3a, 118.3),
//! colors of color-counted permanents (CR 105.2), a union of spells and
//! abilities (CR 115.1), a hand discarded as an `unless` payment (CR 701.9a)
//! and the commander taken from the command zone (CR 408.1).
use super::lot1c_play_support::*;
use super::*;

const VISTA: &str = "This land enters tapped. As it enters, choose a color.\n{T}: Add one mana of the chosen color.\n{1}, {T}: For each color among monocolored permanents you control, add one mana of that color.";
const HELIOS: &str = "{T}: Add {C}.\n{1}, {T}: You get {E} (an energy counter).\n{3}, {T}, Pay X {E}, Sacrifice this land: Destroy target nonland permanent with mana value X. Activate only as a sorcery.";
const REVERSAL: &str = "Counter up to four target spells and/or abilities.\nUntap up to four target artifacts and/or creatures.";
const PERPLEX: &str = "Counter target spell unless its controller discards their hand.";
const BEACON: &str = "{T}: Add {C}.\n{T}, Sacrifice this land: Put your commander into your hand from the command zone.";

fn permanent(id: &str, type_line: &str, mana_cost: &str, player: usize) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    card_of(definition, player)
}

fn on_battlefield(engine: &GameEngine, player: usize, id: &str) -> bool {
    engine.state.players[player]
        .battlefield
        .iter()
        .any(|card| card.instance_id == id)
}

#[test]
fn only_monocolored_permanents_give_their_colors() {
    let mut engine = table(0);
    let vista = card_of(compiled("vista", "Land", "", None, VISTA), 0);
    let value = vista
        .definition
        .rules
        .iter()
        .map(|rule| &rule["effects"][0]["mana"])
        .find(|mana| mana["kind"] == "eachColorAmongPermanents")
        .expect("the ability of the permanents' colors")
        .clone();
    engine.state.players[0].battlefield = vec![
        vista,
        permanent("red", "Artifact", "{1}{R}", 0),
        permanent("green", "Artifact", "{G}{G}", 0),
        permanent("gold", "Artifact", "{W}{U}", 0),
        permanent("plain", "Artifact", "{2}", 0),
    ];
    engine.state.players[1].battlefield = vec![permanent("black", "Artifact", "{B}", 1)];
    admit(&mut engine);
    let colors = engine
        .checked_color_set_query(&value, "player-0")
        .expect("the colors are read");
    assert_eq!(colors.symbols(), vec!["R", "G"]);
}

#[test]
fn the_announced_energy_is_the_mana_value_destroyed() {
    let mut engine = table(4);
    let helios = compiled("helios", "Land", "", None, HELIOS);
    engine.state.players[0].battlefield = vec![card_of(helios, 0)];
    engine.state.players[0]
        .counters
        .insert("energy".to_string(), 3);
    engine.state.players[1].battlefield = vec![
        permanent("two", "Artifact", "{2}", 1),
        permanent("four", "Artifact", "{4}", 1),
    ];
    admit(&mut engine);
    let destroys = |action: &LegalAction, id: &str| {
        action.targets.values().any(
            |target| matches!(target, TargetRef::Permanent { instance_id } if instance_id == id),
        )
    };
    // Three energy can't pay for a permanent of mana value 4.
    assert!(
        !offers(&engine, 0, "helios")
            .iter()
            .any(|action| destroys(action, "four"))
    );
    play(&mut engine, 0, "helios", |action| destroys(action, "two"));
    assert!(!on_battlefield(&engine, 1, "two"));
    assert!(on_battlefield(&engine, 1, "four"));
    assert_eq!(engine.state.players[0].counters.get("energy"), Some(&1));
    assert_eq!(ids(&engine.state.players[0].graveyard), vec!["helios"]);
}

#[test]
fn spells_and_abilities_are_countered_together() {
    let mut engine = table(6);
    let gain = compiled("gain", "Instant", "{1}", None, "You gain 1 life.");
    let relic = compiled("relic", "Artifact", "{1}", None, "{1}: You gain 5 life.");
    let reversal = compiled("reversal", "Instant", "{2}{U}{U}", None, REVERSAL);
    engine.state.players[0].hand = vec![card_of(gain, 0), card_of(reversal, 0)];
    engine.state.players[0].battlefield = vec![card_of(relic, 0)];
    let mut provider = EmeritusDecisionProvider;
    act(&mut engine, 0, "gain", is_cast, &mut provider);
    act(&mut engine, 0, "relic", is_activation, &mut provider);
    assert_eq!(engine.state.stack.len(), 2);
    play(&mut engine, 0, "reversal", |action| {
        let countered = action
            .targets
            .values()
            .filter(|target| matches!(target, TargetRef::StackObject { .. }))
            .count();
        is_cast(action) && countered == 2
    });
    assert_eq!(engine.state.players[0].life, 20, "neither one resolved");
    assert_eq!(engine.state.players[0].graveyard.len(), 2);
}

#[test]
fn the_whole_hand_pays_for_the_spell() {
    for (pays, held) in [(true, 2), (true, 0), (false, 2)] {
        let mut engine = table(4);
        let gain = compiled("gain", "Instant", "{1}", None, "You gain 1 life.");
        let perplex = compiled("perplex", "Instant", "{1}{U}{B}", None, PERPLEX);
        engine.state.players[1].hand = vanilla("held", "Instant", 1, held);
        engine.state.players[1].hand.push(card_of(gain, 1));
        engine.state.players[0].hand = vec![card_of(perplex, 0)];
        act(
            &mut engine,
            1,
            "gain",
            is_cast,
            &mut EmeritusDecisionProvider,
        );
        act(
            &mut engine,
            0,
            "perplex",
            is_cast,
            &mut EmeritusDecisionProvider,
        );
        settle(&mut engine, &mut WardDecisionProvider { pay: pays });
        let (life, hand) = if pays { (21, 0) } else { (20, held) };
        assert_eq!(engine.state.players[1].life, life, "pays: {pays}");
        assert_eq!(engine.state.players[1].hand.len(), hand);
    }
}

#[test]
fn the_commander_moves_from_the_command_zone_to_the_hand() {
    let mut engine = table(0);
    let beacon = compiled("beacon", "Land", "", None, BEACON);
    engine.state.players[0].battlefield = vec![card_of(beacon, 0)];
    let mut general = test_definition("general", "Legendary Creature \u{2014} Knight");
    general.is_commander = true;
    engine.state.players[0].command_zone = vec![card_of(general, 0)];
    play(&mut engine, 0, "beacon", is_activation);
    assert_eq!(ids(&engine.state.players[0].hand), vec!["general"]);
    assert!(engine.state.players[0].command_zone.is_empty());
    assert_eq!(ids(&engine.state.players[0].graveyard), vec!["beacon"]);
}
