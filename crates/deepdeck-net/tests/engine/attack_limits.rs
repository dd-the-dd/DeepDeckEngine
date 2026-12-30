//! "Creatures ... can't attack" while a permanent is there: the Engine and the net let the same creatures attack, whatever the
//! hand that limits them, and from one declaration to the next.

use super::same_moves::{compare, say};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::build::turn::set_phase;

const BRIDGE: Printed = (
    "Ensnaring Bridge",
    "Artifact",
    "{3}",
    "",
    "Creatures with power greater than the number of cards in your hand can't attack.",
);
const RELIC: Printed = ("Plain Relic", "Artifact", "{3}", "", "");
const MOAT: Printed = (
    "Moat",
    "Enchantment",
    "{2}{W}{W}",
    "",
    "Creatures without flying can't attack.",
);
const MAGUS: Printed = (
    "Magus of the Moat",
    "Creature — Human Wizard",
    "{2}{W}{W}",
    "0/3",
    "Creatures without flying can't attack.",
);
const CHAINS: Printed = (
    "Plain Chains",
    "Enchantment",
    "{2}",
    "",
    "Creatures you control can't attack.",
);
const LEVIATHAN: Printed = (
    "Plain Leviathan",
    "Creature — Leviathan",
    "{5}{U}",
    "8/8",
    "Creatures without flying or islandwalk can't attack.",
);
const ANTHEM: Printed = (
    "Glorious Anthem",
    "Enchantment",
    "{1}{W}{W}",
    "",
    "Creatures you control get +1/+1.",
);
const SCOUT: Printed = (
    "Plain Scout",
    "Creature — Elf Scout",
    "{1}{G}",
    "2/2",
    "This creature can't be blocked by creatures with power 2 or less.",
);
const EGG: Printed = ("Egg", "Creature — Egg", "{0}", "0/1", "");
const RAT: Printed = ("Rat", "Creature — Rat", "{1}", "1/1", "");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const DRAKE: Printed = ("Drake", "Creature — Drake", "{2}{U}", "3/2", "Flying");
const OX: Printed = ("Ox", "Creature — Ox", "{4}", "4/4", "");
const BALM: Printed = ("Balm", "Instant", "{0}", "", "You gain 1 life.");
const GIVER: Printed = super::compact::GIVER;

const ATTACKERS: [Printed; 5] = [EGG, RAT, BEAR, DRAKE, OX];

fn table() -> Table {
    let mut deck = vec![BRIDGE, BRIDGE, MOAT, MAGUS, CHAINS, LEVIATHAN, ANTHEM];
    deck.extend(ATTACKERS);
    deck.extend([BALM; 12]);
    Table::new(&deck, &deck)
}

fn hand(cards: usize) -> Vec<Value> {
    vec![json!({"definitionId": BALM.0}); cards]
}

/// Copies of permanents, each told apart.
fn row(names: &[&str]) -> Vec<Value> {
    let placed = names.iter().enumerate().map(|(n, name)| {
        let mut card = at(name, json!({}));
        card["localId"] = json!(format!("{name} {n}"));
        card
    });
    placed.collect()
}

fn attacking(state: &GameState, request: &EngineDecisionRequest) -> BTreeSet<String> {
    let attacks = request.options.iter();
    attacks
        .filter(|o| o.kind == ActionKind::DeclareAttacker)
        .filter_map(|o| Some(name_of(state, o.card_instance_id.as_ref()?)))
        .collect()
}

fn attacking_in_the_net(table: &Table, state: &GameState, side: &str) -> BTreeSet<String> {
    let moves = table.net().enabled_transitions(&table.marking(state, "me"));
    let attacks = moves.iter().filter(|t| t.is("attack") && t.of(side));
    attacks
        .filter_map(|t| t.card.map(|c| c.to_string()))
        .collect()
}

/// Who may attack first on the turn of `active`, with these permanents and hands, me first: asked of the Engine, then of the net.
#[track_caller]
fn attackers(
    table: &Table,
    active: &str,
    boards: [Vec<Value>; 2],
    hands: [usize; 2],
) -> BTreeSet<String> {
    let library = vec![json!({"definitionId": BALM.0}); 5];
    let [mine, theirs] = boards;
    let position = json!({"turnNumber": 5, "activePlayerId": active, "step": "declareAttackers", "beginStep": true, "players": [
        {"playerId": "me", "life": 20, "battlefield": mine, "hand": hand(hands[0]), "library": library},
        {"playerId": "opponent", "life": 20, "battlefield": theirs, "hand": hand(hands[1]), "library": library}]});
    let (state, request) = table.play(&position, |_, request| {
        (request.kind != DecisionKind::Attackers).then_some(0)
    });
    assert_eq!(request.kind, DecisionKind::Attackers);
    let engine = attacking(&state, &request);
    let net = attacking_in_the_net(table, &state, active);
    assert_eq!(net, engine, "{active} attacks, hands {hands:?}");
    engine
}

fn names(cards: &[Printed]) -> BTreeSet<String> {
    cards.iter().map(|c| c.0.to_owned()).collect()
}

/// Either player's creatures, whoever has the Bridge, against the hand of the one who has it.
#[test]
fn the_hand_of_the_bridge_s_player_limits_every_attacker() {
    let table = table();
    let herd = ATTACKERS.map(|c| c.0);
    for (active, other) in [("me", "opponent"), ("opponent", "me")] {
        for holder in [active, other] {
            for cards in 0..=5 {
                let seat = |player: &str| {
                    let mut there = if player == active {
                        herd.to_vec()
                    } else {
                        vec![]
                    };
                    if player == holder {
                        there.push(BRIDGE.0);
                    }
                    row(&there)
                };
                // the other hand has a size of its own: it is not the one that counts
                let held = |player: &str| if player == holder { cards } else { 2 };
                let seen = attackers(
                    &table,
                    active,
                    ["me", "opponent"].map(seat),
                    ["me", "opponent"].map(held),
                );
                assert_eq!(seen, names(&ATTACKERS[..(cards + 1).min(5)]));
            }
        }
    }
}

/// Two Bridges are one limit, one of each player's are two; a bonus counts, a permanent one or a counter.
#[test]
fn several_bridges_and_larger_creatures() {
    let table = table();
    let herd = ATTACKERS.map(|c| c.0);
    let with = |more: &[&str]| row(&[&herd[..], more].concat());
    let twice = attackers(&table, "me", [with(&[]), row(&[BRIDGE.0; 2])], [0, 3]);
    assert_eq!(twice, names(&ATTACKERS[..4]));
    let each = attackers(&table, "me", [with(&[BRIDGE.0]), row(&[BRIDGE.0])], [1, 3]);
    assert_eq!(each, names(&ATTACKERS[..2]));
    let grown = attackers(&table, "me", [with(&[ANTHEM.0]), row(&[BRIDGE.0])], [0, 3]);
    assert_eq!(grown, names(&ATTACKERS[..3]));
    let counted = json!({"counters": {"+1/+1": 2}});
    let mut mine = row(&[EGG.0, DRAKE.0]);
    mine.push(at(RAT.0, counted));
    let counted = attackers(&table, "me", [mine, row(&[BRIDGE.0])], [0, 2]);
    assert_eq!(counted, names(&[EGG]));
}

/// The limit is read again at each turn's declaration, as the hand of its player is played and drawn; an attacker declared
/// stays one when the hand shrinks after.
#[test]
fn the_limit_follows_the_hand() {
    let table = table();
    let library = vec![json!({"definitionId": BALM.0}); 5];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "declareAttackers", "beginStep": true, "players": [
        {"playerId": "me", "life": 20, "battlefield": row(&[EGG.0, DRAKE.0]), "library": library},
        {"playerId": "opponent", "life": 20, "battlefield": row(&[BRIDGE.0]), "hand": hand(3), "library": library}]});
    let (mut seen, mut declared, mut still) = (vec![], false, None);
    let (end, _) = table.play_turns(&position, 3, |state, request| {
        if request.kind == DecisionKind::Attackers {
            let engine = attacking(state, request);
            if !declared || state.turn_number > 5 {
                let net = attacking_in_the_net(&table, state, "me");
                assert_eq!(net, engine, "turn {}", state.turn_number);
                seen.push(engine.contains(DRAKE.0));
            }
            let drake = request.options.iter().position(|o| {
                let card = o.card_instance_id.as_ref();
                card.is_some_and(|id| name_of(state, id) == DRAKE.0)
            });
            let finish = |o: &LegalAction| o.kind == ActionKind::FinishAttackers;
            let taken = drake.filter(|_| !declared);
            declared = true;
            return taken.or_else(|| request.options.iter().position(finish));
        }
        let hand = state.players[1].hand.len();
        if state.turn_number == 5 && hand == 2 && state.stack.is_empty() && still.is_none() {
            still = Some(table.marking(state, "me").at("atk:me:Drake".into()));
        }
        // the Bridge's player gains life in answer to the attack, and keeps two cards from then on
        let balm = |o: &LegalAction| o.kind == ActionKind::CastSpell;
        let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
        let casts = request.player_id == "opponent" && declared && hand > 2;
        let cast = request.options.iter().position(balm).filter(|_| casts);
        cast.or_else(|| request.options.iter().position(pass))
            .or(Some(0))
    });
    assert_eq!(still, Some(1.0), "the net keeps the attacker declared");
    assert_eq!(seen, [true, false], "3 cards, then 2");
    // three damage of the attacker declared before, one life for each Balm
    let lives = end.players[1].life;
    assert_eq!(lives, 20 - 3 + 2, "it hit once");
}

/// The same reading without a size: by keyword, by whose creature it is.
#[test]
fn creatures_that_can_t_attack_at_all() {
    let table = table();
    let herd = ATTACKERS.map(|c| c.0);
    let with = |more: &str| row(&[&herd[..], &[more]].concat());
    for wall in [MOAT, MAGUS] {
        let seen = attackers(&table, "me", [row(&herd), row(&[wall.0])], [0, 0]);
        assert_eq!(seen, names(&[DRAKE]), "{}", wall.0);
    }
    let free = attackers(&table, "me", [row(&herd), row(&[CHAINS.0])], [0, 0]);
    assert_eq!(free, names(&ATTACKERS));
    // (mine stop all of mine: the Engine asks for no attack)
    let bound = with(CHAINS.0);
    let library = vec![json!({"definitionId": BALM.0}); 5];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": bound, "library": library},
        {"playerId": "opponent", "life": 20, "library": library}]});
    let mut asked = false;
    let _ = table.try_turns(&position, 1, |state, request| {
        if request.kind == DecisionKind::Attackers {
            asked |= !attacking(state, request).is_empty();
        }
        Some(0)
    });
    assert!(!asked);
    let mut marking = table.marking(&table.placed(&position), "me");
    let net = table.net();
    marking.set("phase:me:precombatMain".into(), 0.0);
    set_phase(
        &mut marking,
        &net.players,
        "me".into(),
        "declareAttackers".into(),
    );
    marking.set("attacks:me".into(), 5.0);
    let attacks = |marking: &Marking| {
        net.enabled_transitions(marking)
            .iter()
            .any(|t| t.is("attack"))
    };
    assert!(!attacks(&marking));
    let chains = "bf:me:Plain Chains".into();
    assert_eq!(marking.at(chains), 1.0);
    marking.set(chains, 0.0);
    assert!(attacks(&marking), "without the Chains they may");
}

/// What is not read is said, and stops nothing.
#[test]
fn a_test_the_net_does_not_follow_is_said() {
    let net = table().net;
    let said = |card: Printed| {
        net.unread
            .get(&Sym::new(card.0))
            .cloned()
            .unwrap_or_default()
    };
    let key = Sym::new("modifier:grantKeyword");
    assert!(said(LEVIATHAN).contains(&key), "{:?}", said(LEVIATHAN));
    for card in [BRIDGE, MOAT, MAGUS, CHAINS] {
        assert!(!said(card).contains(&key), "{}: {:?}", card.0, said(card));
    }
}

/// The limit is a condition on the attacks: no move and no place more than with an artifact that does nothing.
#[test]
fn the_net_is_no_larger() {
    let size = |artifact: Printed| {
        let mine = [artifact, EGG, BEAR, ANTHEM, BALM];
        let net = Table::new(&mine, &[DRAKE, RAT, OX, BALM]).net;
        (net.transitions.len(), net.places.len())
    };
    let (with, without) = (size(BRIDGE), size(RELIC));
    say(&format!(
        "moves and places: {with:?} with the limit, {without:?} without"
    ));
    assert_eq!(with, without);
}

/// The moves written on demand for a creature given protection have the same conditions as those of the whole net.
#[test]
fn the_compact_net_has_the_same_limits() {
    let four = |cards: &[Printed]| -> Vec<Ir> {
        let read = |card: &Printed| {
            let json = serde_json::to_string(&compiled(*card)).expect("a definition");
            vec![Ir::parse(&json).expect("a definition"); 4]
        };
        cards.iter().flat_map(read).collect()
    };
    let (mine, theirs) = (four(&[GIVER, BEAR]), four(&[BRIDGE, MOAT]));
    assert_eq!(compare("a limit on attacks", &mine, &theirs, 1), 0);
    assert_eq!(compare("the other way", &theirs, &mine, 1), 0);
    let theirs = four(&[SCOUT]);
    assert_eq!(compare("a limit on blocks", &mine, &theirs, 1), 0);
}
