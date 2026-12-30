//! Who may attack and who may block, under a permanent that says it of others by their kind or their power: the Engine's lists
//! and the net's are the same (CR 508.1c, 509.1b).

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const WURM: Printed = ("Craw Wurm", "Creature — Wurm", "{4}{G}{G}", "6/4", "");
const DRAKE: Printed = ("Wind Drake", "Creature — Drake", "{2}{U}", "2/2", "Flying");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "");

fn deck(cards: &[Printed]) -> Vec<Printed> {
    let mut deck: Vec<Printed> = cards.iter().flat_map(|c| [*c; 2]).collect();
    deck.extend([PLAINS; 24]);
    deck
}
/// Each player has a land: the Engine gives no priority to one who can do nothing.
fn position(step: &str, hand: usize, mut mine: Vec<Value>, mut foes: Vec<Value>) -> Value {
    mine.push(at(PLAINS.0, json!({})));
    foes.push(at(PLAINS.0, json!({"localId": "their Plains"})));
    let library = vec![json!({"definitionId": "Plains"}); 15];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": step, "players": [
        {"playerId": "me", "life": 20, "hand": vec![json!({"definitionId": "Plains"}); hand],
         "battlefield": mine, "library": library},
        {"playerId": "opponent", "life": 20, "battlefield": foes, "library": library},
    ]})
}
fn names(cards: impl Iterator<Item = String>) -> BTreeSet<String> {
    cards.filter(|name| !name.is_empty()).collect()
}
fn net_moves(table: &Table, marking: &Marking, kind: &str) -> BTreeSet<String> {
    let moves = table.net.enabled_transitions(marking).into_iter();
    names(
        moves
            .filter(|t| t.is(kind))
            .filter_map(|t| t.card.map(|c| c.to_string())),
    )
}

/// My creatures that may attack with this hand and this other permanent of mine.
fn attackers(rule: Printed, hand: usize) -> BTreeSet<String> {
    let table = Table::new(&deck(&[rule, BEARS, GIANT, WURM]), &deck(&[BEARS]));
    let mine = [BEARS.0, GIANT.0, WURM.0, rule.0].map(|c| at(c, json!({})));
    let position = position("beginningOfCombat", hand, mine.to_vec(), vec![]);
    let mut asked = None;
    let mut last = None;
    let _ = table.try_turns(&position, 1, |state, request| {
        if request.kind == DecisionKind::Attackers && request.player_id == "me" {
            let options = request.options.iter();
            let engine = options.filter_map(|o| Some(name_of(state, o.attacker_id.as_ref()?)));
            asked = Some((names(engine), table.marking(state, "me")));
            return None;
        }
        if state.step == deepdeck_engine_runtime::engine::GameStep::BeginningOfCombat {
            last = Some(table.marking(state, "me"));
        }
        Some(super::lasting::idle(request))
    });
    // (the Engine asks nobody when no creature may attack)
    let (engine, marking) = asked.unwrap_or_else(|| {
        let before = last.expect("a beginning of combat");
        let pass = table.net.transitions.need("pass:me:beginCombat".into());
        let there = table.net.settle(&table.net.fire(&before, &pass));
        assert!(there.of("phase:me:declareAttackers") > 0.0);
        (BTreeSet::new(), there)
    });
    assert_eq!(
        net_moves(&table, &marking, "attack"),
        engine,
        "{}, {hand} cards in hand",
        rule.0
    );
    engine
}

#[test]
fn no_more_power_than_the_hand_under_ensnaring_bridge() {
    let bridge: Printed = (
        "Ensnaring Bridge",
        "Artifact",
        "{3}",
        "",
        "Creatures with power greater than the number of cards in your hand can't attack.",
    );
    assert_eq!(attackers(bridge, 0).len(), 0);
    assert_eq!(attackers(bridge, 2).len(), 1);
    assert_eq!(attackers(bridge, 3).len(), 2);
    assert_eq!(attackers(bridge, 6).len(), 3);
}
#[test]
fn no_attack_beside_peacekeeper() {
    let peacekeeper: Printed = (
        "Peacekeeper",
        "Creature — Human",
        "{2}{W}",
        "1/1",
        "At the beginning of your upkeep, sacrifice this creature unless you pay {1}{W}.\nCreatures can't attack.",
    );
    assert_eq!(attackers(peacekeeper, 0).len(), 0);
}
#[test]
fn no_attack_of_mine_over_glacial_chasm() {
    let chasm: Printed = (
        "Glacial Chasm",
        "Land",
        "",
        "",
        "Cumulative upkeep—Pay 2 life. (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)\nWhen this land enters, sacrifice a land.\nCreatures you control can't attack.\nPrevent all damage that would be dealt to you.",
    );
    assert_eq!(attackers(chasm, 0).len(), 0);
}

/// The other player's creatures that may block `attacker`, `beside` it another permanent of mine.
fn blockers(attacker: Printed, beside: &[Printed]) -> BTreeSet<String> {
    let mut cards = vec![attacker];
    cards.extend(beside);
    let table = Table::new(&deck(&cards), &deck(&[BEARS, GIANT, DRAKE]));
    let mut mine = vec![at(
        attacker.0,
        json!({"attacking": "opponent", "tapped": true}),
    )];
    mine.extend(beside.iter().map(|c| at(c.0, json!({}))));
    let foes = [BEARS.0, GIANT.0, DRAKE.0].map(|c| at(c, json!({})));
    let position = position("declareAttackers", 0, mine, foes.to_vec());
    let (state, request) = table.play(&position, |_, request| {
        (request.kind != DecisionKind::Blockers).then(|| super::lasting::idle(request))
    });
    assert_eq!(request.kind, DecisionKind::Blockers, "{}", attacker.0);
    let options = request.options.iter();
    let engine = names(options.filter_map(|o| Some(name_of(&state, o.blocker_id.as_ref()?))));
    let net = net_moves(&table, &table.marking(&state, "me"), "block");
    assert_eq!(net, engine, "{}", attacker.0);
    engine
}
fn set(cards: &[&str]) -> BTreeSet<String> {
    cards.iter().map(|c| (*c).to_owned()).collect()
}

#[test]
fn no_flyer_blocks_over_bower_passage() {
    let passage: Printed = (
        "Bower Passage",
        "Enchantment",
        "{1}{G}",
        "",
        "Creatures with flying can't block creatures you control.",
    );
    assert_eq!(blockers(WURM, &[passage]), set(&[BEARS.0, GIANT.0]));
    assert_eq!(blockers(WURM, &[]), set(&[BEARS.0, GIANT.0, DRAKE.0]));
}
#[test]
fn flyers_alone_block_silhana_ledgewalker() {
    let ledgewalker: Printed = (
        "Silhana Ledgewalker",
        "Creature — Elf Rogue",
        "{1}{G}",
        "1/1",
        "Hexproof (This creature can't be the target of spells or abilities your opponents control.)\nThis creature can't be blocked except by creatures with flying.",
    );
    assert_eq!(blockers(ledgewalker, &[]), set(&[DRAKE.0]));
}
#[test]
fn power_three_blocks_legolas_greenleaf() {
    let legolas: Printed = (
        "Legolas Greenleaf",
        "Legendary Creature — Elf Archer",
        "{2}{G}",
        "2/2",
        "Reach\nLegolas can't be blocked by creatures with power 2 or less.\nWhenever another legendary creature you control enters, put a +1/+1 counter on Legolas.\nWhenever Legolas deals combat damage to a player, draw a card.",
    );
    assert_eq!(blockers(legolas, &[]), set(&[GIANT.0]));
}
