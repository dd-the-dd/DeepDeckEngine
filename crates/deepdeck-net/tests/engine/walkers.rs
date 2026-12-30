//! What a planeswalker's abilities do, asked of the Engine and of the net: attackers weakened until my next turn, a spell
//! back from the graveyard with a mana if it is green, half a library drawn and no maximum hand size.

use super::*;
use deepdeck_card_compiler::starting_loyalty_marker;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::expr::Node;
use deepdeck_net::zones::phase_place;

const SCHOLAR: Printed = (
    "Seasoned Scholar",
    "Legendary Planeswalker — Scholar",
    "{1}{U}",
    "",
    "+2: Until your next turn, whenever a creature attacks you or a planeswalker you control, it gets -1/-0 until end of turn.\n−3: Return target instant or sorcery card from your graveyard to your hand. If it's a green card, add one mana of any color.\n−7: Draw cards equal to half the number of cards in your library, rounded up. You get an emblem with \"You have no maximum hand size.\"",
);
const RISK: Printed = (
    "Plain Risk",
    "Sorcery",
    "{B}",
    "",
    "You lose half your life, rounded up.",
);
const GROWTH: Printed = ("Plain Growth", "Instant", "{G}", "", "You gain 1 life.");
const BALM: Printed = ("Balm", "Instant", "{0}", "", "You gain 1 life.");
const EGG: Printed = ("Egg", "Creature — Egg", "{0}", "0/1", "");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const OX: Printed = ("Ox", "Creature — Ox", "{4}", "4/4", "");
const LEECH: Printed = ("Leech", "Creature — Leech", "{2}{B}", "3/3", "Lifelink");
const WALL: Printed = ("Wall", "Creature — Wall", "{1}", "0/4", "Defender");

fn table() -> Table {
    let mut deck: Vec<Printed> = [SCHOLAR, RISK, GROWTH, EGG, BEAR, OX, LEECH, WALL]
        .iter()
        .flat_map(|c| [*c; 4])
        .collect();
    deck.extend([BALM; 60]);
    let deck: Vec<CardDefinition> = deck.into_iter().map(printed).collect();
    Table::of([deck.clone(), deck])
}
/// The card, with the loyalty its text does not say.
fn printed(card: Printed) -> CardDefinition {
    let mut made = serde_json::to_value(compiled(card)).expect("a definition");
    let marker = starting_loyalty_marker(card.1, Some("2"));
    let rules = made["rules"].as_array_mut().expect("rules");
    rules.extend(marker);
    serde_json::from_value(made).expect("a definition")
}

fn cards(name: &str, count: usize) -> Vec<Value> {
    vec![json!({"definitionId": name}); count]
}
fn row(names: &[&str]) -> Vec<Value> {
    let placed = names.iter().enumerate().map(|(n, name)| {
        let mut card = at(name, json!({}));
        card["localId"] = json!(format!("{name} {n}"));
        card
    });
    placed.collect()
}
fn mine_at_priority(state: &GameState, request: &EngineDecisionRequest) -> bool {
    request.player_id == "me" && request.kind == DecisionKind::Priority && state.stack.is_empty()
}
fn quiet(request: &EngineDecisionRequest) -> usize {
    super::lasting::idle(request)
}

/// What each ability of the Scholar leaves, by the Engine then by the net: the same outcomes, returned.
fn each_ability(loyalty: u32, library: usize, graveyard: &[&str]) -> BTreeSet<Vec<String>> {
    let table = table();
    let walker = at(SCHOLAR.0, json!({"counters": {"loyalty": loyalty}}));
    let yard: Vec<Value> = graveyard.iter().flat_map(|c| cards(c, 1)).collect();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": [walker], "graveyard": yard, "library": cards(BALM.0, library)},
        {"playerId": "opponent", "life": 20, "library": cards(BALM.0, 5)}]});
    let lasting = "lasting:me:attackersWeakened:next:Seasoned Scholar:rules[0].effects[0]";
    let places = [
        "loyalty:me:Seasoned Scholar",
        "hand:me",
        "hand:me:Plain Growth",
        "lib:me",
        "gy:me",
        "mana:me",
        "noMaxHand:me",
        lasting,
    ];
    let (engine, net) = super::whole_cards::ends(&table, &position, SCHOLAR.0, 0, &places);
    assert_eq!(net, engine);
    engine
}

#[test]
fn every_ability_leaves_the_same() {
    // +2 alone, then with a card to return, green or not
    assert_eq!(each_ability(2, 15, &[]).len(), 1);
    assert_eq!(each_ability(3, 15, &["Balm"]).len(), 2);
    let green = each_ability(4, 15, &["Balm", "Plain Growth"]);
    assert_eq!(green.len(), 3, "{green:?}");
    assert!(green.iter().any(|left| left.contains(&"mana:me=1".into())));
}

#[test]
fn half_a_library_is_drawn_in_whole_cards() {
    for (library, drawn) in [(1, 1), (2, 1), (15, 8), (16, 8), (41, 21), (60, 30)] {
        let seen = each_ability(7, library, &[]);
        let hand = format!("hand:me={drawn}");
        assert!(
            seen.iter()
                .any(|left| left.contains(&hand) && left.contains(&"noMaxHand:me=1".into())),
            "{library} cards: {seen:?}"
        );
    }
}

#[test]
fn half_of_one_s_own_life_is_lost_in_whole_points() {
    let table = table();
    for life_now in [1, 7, 20] {
        let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": life_now, "manaPool": ["B"], "hand": cards(RISK.0, 1), "library": cards(BALM.0, 5)},
            {"playerId": "opponent", "life": 20, "library": cards(BALM.0, 5)}]});
        let mut start = None;
        let (state, _) = table.play(&position, |state, request| {
            if start.is_none() && mine_at_priority(state, request) {
                start = Some(table.marking(state, "me"));
                return super::lasting::option_of(state, request, RISK.0);
            }
            (!state.stack.is_empty()).then(|| quiet(request))
        });
        let start = start.expect("a first priority");
        let moves = table.net.enabled_transitions(&start);
        let cast = moves.iter().find(|t| t.is("cast")).expect("a cast");
        let after = table.net.resolve_held(&table.net.fire(&start, cast));
        let net = outcomes(&table.net, &after, "phase:me:main1", |m| {
            held(m, &["life:me"])
        });
        let engine = held(&table.marking(&state, "me"), &["life:me"]);
        assert_eq!(net, BTreeSet::from([engine]), "at {life_now}");
    }
}

/// The turn of the other player after the Scholar's first ability, or without it: every creature of theirs attacks, and my
/// Wall blocks the Ox or nothing. The net reads each decision on the way, and its end is the Engine's.
fn attacked(weakened: bool, blocks: bool) -> Vec<String> {
    let table = table();
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "library": cards(BALM.0, 9),
         "battlefield": [at(SCHOLAR.0, json!({"counters": {"loyalty": 2}})), at(WALL.0, json!({}))]},
        {"playerId": "opponent", "life": 20, "library": cards(BALM.0, 9),
         "battlefield": row(&["Egg", "Bear", "Bear", "Ox", "Leech"])}]});
    let places = ["life:me", "life:opponent", "gy:me", "gy:opponent"];
    let mut used = !weakened;
    let mut before = None; // as attackers are declared
    let mut read = vec![]; // each decision of mine once they are
    let (state, _) = table.play_turns(&position, 3, |state, request| {
        if state.turn_number == 5 {
            if !used && mine_at_priority(state, request) {
                used = true;
                let plus = |o: &LegalAction| o.kind == ActionKind::ActivateAbility;
                return request.options.iter().position(plus);
            }
            return Some(quiet(request));
        }
        if state.turn_number == 7 {
            let over = table.marking(state, "me");
            let weak = |p: &&Sym| p.starts_with("lasting:me:attackersWeakened");
            assert!(
                table
                    .net
                    .places
                    .keys()
                    .filter(weak)
                    .all(|p| over.at(*p) == 0.0)
            );
            return None;
        }
        match request.kind {
            DecisionKind::Attackers => {
                before.get_or_insert_with(|| table.marking(state, "me"));
                // (the Scholar is attacked by no one: the net has the player alone attacked)
                let me = |o: &LegalAction| {
                    o.kind == ActionKind::DeclareAttacker
                        && matches!(o.targets.get("defender"), Some(TargetRef::Player { .. }))
                };
                Some(
                    request
                        .options
                        .iter()
                        .position(me)
                        .unwrap_or_else(|| quiet(request)),
                )
            }
            DecisionKind::Blockers => {
                read.push((true, table.marking(state, "me")));
                let ox = |o: &LegalAction| {
                    o.kind == ActionKind::DeclareBlocker && o.label.starts_with("Block Ox ")
                };
                let found = request.options.iter().position(ox).filter(|_| blocks);
                Some(found.unwrap_or_else(|| quiet(request)))
            }
            _ => {
                if state.step == deepdeck_engine_runtime::engine::GameStep::DeclareAttackers {
                    read.push((false, table.marking(state, "me")));
                }
                Some(quiet(request))
            }
        }
    });
    assert_eq!(state.turn_number, 7);
    let engine = held(&table.marking(&state, "me"), &places);
    let net = table.net;
    let end: &str = &phase_place("opponent", "main2");
    let ending = |start: &Marking| {
        // up to the blocks, those of the Engine made, then to the end of combat
        let to_blocks: &str = &phase_place("opponent", "declareBlockers");
        let mut found = BTreeSet::new();
        let mut waiting = vec![start.clone()];
        while let Some(m) = waiting.pop() {
            let moves = net.enabled_transitions(&m);
            let block = moves.iter().find(|t| {
                blocks && m.of("blocking:me:Wall") == 0.0 && t.is("block") && t.id.contains(":Ox:")
            });
            if m.of(to_blocks) == 0.0 {
                let on = moves
                    .iter()
                    .find(|t| t.urgent || t.is("pass"))
                    .expect("a pass");
                waiting.push(net.resolve_held(&net.fire(&m, on)));
            } else if let Some(block) = block {
                waiting.push(net.resolve_held(&net.fire(&m, block)));
            } else {
                found.extend(outcomes(net, &m, end, |m| held(m, &places)));
            }
        }
        found
    };
    let mut declared = before.expect("attackers are declared");
    loop {
        let moves = net.enabled_transitions(&declared);
        let Some(attack) = moves.iter().find(|t| t.is("attack")) else {
            break;
        };
        declared = net.resolve_held(&net.fire(&declared, attack));
    }
    let expected = BTreeSet::from([engine.clone()]);
    assert_eq!(ending(&declared), expected, "from the declaration");
    assert!(!read.is_empty());
    for (at_blocks, marking) in &read {
        assert_eq!(ending(marking), expected, "blocks asked: {at_blocks}");
    }
    engine
}

#[test]
fn attackers_lose_power_until_my_next_turn() {
    // 0 + 2 + 2 + 4 + 3, then each one less but the Egg
    assert_eq!(
        attacked(false, false)[..2],
        ["life:me=9", "life:opponent=23"]
    );
    assert_eq!(
        attacked(true, false)[..2],
        ["life:me=13", "life:opponent=22"]
    );
    // the Wall stands before an Ox of power 3
    assert_eq!(
        attacked(false, true),
        ["life:me=13", "life:opponent=23", "gy:me=1", "gy:opponent=0"]
    );
    assert_eq!(
        attacked(true, true),
        ["life:me=16", "life:opponent=22", "gy:me=0", "gy:opponent=0"]
    );
}

#[test]
fn nothing_of_the_scholar_is_left_out() {
    let table = table();
    assert_eq!(table.net.unread.get(&Sym::from(SCHOLAR.0)), None);
    assert_eq!(table.net.unread.get(&Sym::from(RISK.0)), None);
    // an attack reads the loss once for the kind, however many attack
    let moves = table.net.transitions.all();
    let hit = moves
        .iter()
        .find(|t| t.id == *"hit:opponent:Bear:combatDamage");
    let hit = hit.expect("a hit");
    let lost = hit
        .outputs
        .iter()
        .find(|(p, _)| *p == *"lifeLost:me")
        .expect("life lost")
        .1;
    let Node::Lin(lost) = lost.node() else {
        panic!("a sum: {lost:?}");
    };
    assert!(
        lost.terms
            .iter()
            .any(|t| t.place.starts_with("lasting:me:attackersWeakened") && t.coef == -1.0)
    );
}

/// The moves written on demand for an attacker given protection lose the same power.
#[test]
fn the_compact_net_weakens_the_same_attackers() {
    let four = |cards: &[Printed]| -> Vec<Ir> {
        let read = |card: &Printed| {
            let json = serde_json::to_string(&compiled(*card)).expect("a definition");
            vec![Ir::parse(&json).expect("a definition"); 4]
        };
        cards.iter().flat_map(read).collect()
    };
    let theirs = four(&[super::compact::GIVER, LEECH]);
    let mine = four(&[SCHOLAR, WALL]);
    let differ = super::same_moves::compare("attackers weakened", &mine, &theirs, 1);
    assert_eq!(differ, 0);
}
