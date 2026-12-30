//! A spell or an ability of the opponent on the stack is on the target it was given, not on the one that would hurt most.
//! The Engine plays it, and the tree must reach the position the Engine reaches.

use crate::countered::owned;
use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::agent::stack::{read_stack, ways};
use deepdeck_agent_v5::search::turn_tree::TurnTree;
use deepdeck_agent_v5::search::win_share::WinShare;
use deepdeck_engine_runtime::engine::{DecisionKind, GameState, LegalAction};
use deepdeck_net::{Marking, Sym};
use serde_json::{Value, json};
use std::rc::Rc;

const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const WURM: Printed = ("Craw Wurm", "Creature — Wurm", "{4}{G}{G}", "6/4", "");
const SWORDS: Printed = (
    "Swords to Plowshares",
    "Instant",
    "{W}",
    "",
    "Exile target creature. Its controller gains life equal to its power.",
);
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const SIGN: Printed = (
    "Sign in Blood",
    "Sorcery",
    "{B}{B}",
    "",
    "Target player draws two cards and loses 2 life.",
);
const REANIMATE: Printed = (
    "Reanimate",
    "Sorcery",
    "{B}",
    "",
    "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to that card's mana value.",
);
const UNDO: Printed = (
    "Undo",
    "Sorcery",
    "{1}{U}{U}",
    "",
    "Return two target creatures to their owners' hands.",
);
const TWINCAST: Printed = (
    "Twincast",
    "Instant",
    "{U}{U}",
    "",
    "Copy target instant or sorcery spell. You may choose new targets for the copy.",
);
const CHUPACABRA: Printed = (
    "Ravenous Chupacabra",
    "Creature — Beast Horror",
    "{2}{B}{B}",
    "2/2",
    "When Ravenous Chupacabra enters, destroy target creature an opponent controls.",
);

const SHATTER: Printed = (
    "Shatter",
    "Instant",
    "{1}{R}",
    "",
    "Destroy target artifact.",
);
const RAIN: Printed = (
    "Stone Rain",
    "Sorcery",
    "{2}{R}",
    "",
    "Destroy target land.",
);
const RING: Printed = ("Sol Ring", "Artifact", "{1}", "", "{T}: Add {C}{C}.");
const PEARL: Printed = ("Mox Pearl", "Artifact", "{0}", "", "{T}: Add {W}.");

const WAYFINDER: Printed = (
    "Civic Wayfinder",
    "Creature — Elf Warrior Druid",
    "{2}{G}",
    "2/2",
    "When this creature enters, you may search your library for a basic land card, reveal it, put it into your hand, then shuffle.",
);
const SKATEBOARD: Printed = (
    "Skateboard",
    "Artifact — Equipment",
    "{1}",
    "",
    "When this Equipment enters, tap target permanent.\nEquipped creature gets +1/+0 and has haste.\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)",
);
const CUTTER: Printed = (
    "Cori-Steel Cutter",
    "Artifact — Equipment",
    "{1}{R}",
    "",
    "Equipped creature gets +1/+1 and has trample and haste.\nFlurry — Whenever you cast your second spell each turn, create a 1/1 white Monk creature token with prowess. You may attach this Equipment to it. (Whenever you cast a noncreature spell, the token gets +1/+1 until end of turn.)\nEquip {1}{R}",
);
const TEZZERET: Printed = (
    "Tezzeret, Cruel Captain",
    "Legendary Planeswalker — Tezzeret",
    "{3}",
    "4",
    "Whenever an artifact you control enters, put a loyalty counter on Tezzeret.\n0: Untap target artifact or creature. If it's an artifact creature, put a +1/+1 counter on it.\n−3: Search your library for an artifact card with mana value 1 or less, reveal it, put it into your hand, then shuffle.\n−7: You get an emblem with \"At the beginning of combat on your turn, put three +1/+1 counters on target artifact you control. If it's not a creature, it becomes a 0/0 Robot artifact creature.\"",
);
const ORNITHOPTER: Printed = (
    "Ornithopter",
    "Artifact Creature — Thopter",
    "{0}",
    "0/2",
    "Flying",
);
const WELDER: Printed = (
    "Goblin Welder",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);

const CONFLUENCE: Printed = (
    "Eldrazi Confluence",
    "Instant",
    "{2}{C}{C}",
    "",
    "Choose three. You may choose the same mode more than once.\n• Target creature gets +3/-3 until end of turn.\n• Exile target nonland permanent, then return it to the battlefield tapped under its owner's control.\n• Create a 1/1 colorless Eldrazi Scion creature token with \"Sacrifice this token: Add {C}.\"",
);
const WASTES: Printed = ("Wastes", "Basic Land", "", "", "{T}: Add {C}.");
const COUNTERSPELL: Printed = (
    "Counterspell",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell.",
);

/// Mine, never cast: who can do nothing is not asked, and I look at the stack each time.
const REACH: Printed = (
    "Reach Through Mists",
    "Instant — Arcane",
    "{U}",
    "",
    "Draw a card.",
);

/// Who, where, which card, tapped or not: a target as the Engine's state knows it.
#[derive(Clone, Copy)]
enum On {
    Player(&'static str),
    Card(&'static str, &'static str, &'static str, bool),
}

/// Its identity while it is there.
fn identity(state: &GameState, on: On) -> Option<String> {
    let (player, zone, name, tapped) = match on {
        On::Player(id) => return Some(id.into()),
        On::Card(player, zone, name, tapped) => (player, zone, name, tapped),
    };
    let all: Value = serde_json::to_value(state).expect("plain data");
    let players = all["players"].as_array().expect("players");
    let seat = players.iter().find(|p| p["id"] == player).expect("a seat");
    let cards = seat[zone].as_array().expect("a zone");
    let is_it = |c: &&Value| {
        c["definition"]["name"] == name && c["tapped"].as_bool().unwrap_or(false) == tapped
    };
    let card = cards.iter().find(is_it)?;
    card["instanceId"].as_str().map(Into::into)
}

fn zone(of: &Value, name: &str) -> Vec<Value> {
    of[name].as_array().cloned().unwrap_or_default()
}

/// What an option names, its player aside.
fn named_by(option: &LegalAction) -> Value {
    json!([option.decisions, option.targets, option.card_instance_id])
}

fn names_it(value: &Value, id: &str) -> bool {
    match value {
        Value::String(text) => text == id,
        Value::Array(items) => items.iter().any(|v| names_it(v, id)),
        Value::Object(items) => items.values().any(|v| names_it(v, id)),
        _ => false,
    }
}

/// The opponent casts the spells, each on its targets (those of a copy come last), and I let them resolve: what is read of
/// the last stack I see, against what the Engine does.
fn check(case: &str, casts: &[(Printed, &[On])], copy: &[On], mine: Value, theirs: Value) {
    let spells: Vec<Printed> = casts.iter().map(|(card, _)| *card).collect();
    let bodies = [
        BEAR, GIANT, WURM, PLAINS, ISLAND, REACH, RING, PEARL, WAYFINDER,
    ];
    let their: Vec<Printed> = spells
        .iter()
        .copied()
        .chain([
            BEAR,
            GIANT,
            WURM,
            PLAINS,
            ISLAND,
            SWAMP,
            MOUNTAIN,
            RING,
            PEARL,
            WAYFINDER,
            ORNITHOPTER,
        ])
        .collect();
    let cards = Match::new(&bodies, &their);
    let (net, agent) = (cards.net(), cards.agent());
    // (the Mountain in hand: a player who can do nothing is not asked, and the end would not be seen)
    let hand: Vec<Value> = spells
        .iter()
        .chain([&MOUNTAIN])
        .map(|c| at(c.0, json!({})))
        .collect();
    let lands = [
        PLAINS, ISLAND, ISLAND, ISLAND, SWAMP, SWAMP, SWAMP, MOUNTAIN,
    ];
    let mut table: Vec<Value> = lands.iter().map(|c| at(c.0, json!({}))).collect();
    table.extend(zone(&theirs, "battlefield"));
    let mut mine_there = zone(&mine, "battlefield");
    mine_there.push(at(ISLAND.0, json!({})));
    let there = json!({"turnNumber": 5, "activePlayerId": "opponent", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at(REACH.0, json!({}))], "battlefield": mine_there, "graveyard": zone(&mine, "graveyard"),
         "library": vec![at(PLAINS.0, json!({})); 12]},
        {"playerId": "opponent", "life": 20, "hand": hand, "battlefield": table, "graveyard": zone(&theirs, "graveyard"),
         "library": vec![at(PLAINS.0, json!({})); 12]}
    ]});
    let (mut done, mut given) = (0, vec![]);
    let (mut read, mut after) = (vec![], None);
    let mut heard: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        // (as I see it, whoever is asked)
        let decision = {
            let mut request = request.clone();
            request.player_id = "me".into();
            asked(state, &request)
        };
        let marking = || -> Marking { agent.planner.marking(&net, &decision) };
        let copied = done == casts.len() && !copy.is_empty();
        let on = if copied {
            copy
        } else {
            casts[done.max(1) - 1].1
        };
        let wanted: Vec<String> = if done == 0 {
            vec![]
        } else {
            on.iter().filter_map(|on| identity(state, *on)).collect()
        };
        let naming = |wanted: &[String]| -> Vec<usize> {
            let options = request.options.iter();
            options
                .map(|o| {
                    let said = named_by(o);
                    wanted.iter().filter(|id| names_it(&said, id)).count()
                })
                .collect()
        };
        if request.kind != DecisionKind::Priority {
            heard.push(format!(
                "{:?} {:?}: {:?}",
                request.kind,
                request.id,
                request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
            ));
            let left: Vec<String> = wanted
                .iter()
                .filter(|id| !given.contains(*id))
                .cloned()
                .collect();
            let counts = naming(if left.is_empty() { &wanted } else { &left });
            let most = counts.iter().copied().max().unwrap_or(0);
            if most == 0 {
                return Some(nothing(request));
            }
            let taken = counts.iter().position(|n| *n == most).expect("the most");
            let option = &request.options[taken];
            let said = named_by(option);
            given.extend(left.into_iter().filter(|id| names_it(&said, id)));
            return Some(taken);
        }
        if done == casts.len() && state.stack.is_empty() {
            after = Some(marking());
            return None;
        }
        if done == 0 && !state.stack.is_empty() {
            return Some(nothing(request)); // (what the permanents placed there triggered as they entered)
        }
        if request.player_id == "opponent" && done < casts.len() {
            let (card, on) = casts[done];
            done += 1;
            given.clear();
            let wanted: Vec<String> = on.iter().filter_map(|on| identity(state, *on)).collect();
            let counts = naming(&wanted);
            let casting: Vec<usize> = (0..counts.len())
                .filter(|i| request.options[*i].label.contains(card.0))
                .collect();
            let taken = casting.iter().copied().max_by_key(|i| counts[*i]);
            let taken = taken.unwrap_or_else(|| panic!("{case}: {} cannot be cast", card.0));
            let said = named_by(&request.options[taken]);
            given.extend(wanted.into_iter().filter(|id| names_it(&said, id)));
            return Some(taken);
        }
        if !state.stack.is_empty() {
            let raw = &decision.game.raw;
            // (a permanent spell is on nothing, its trigger is; a spell that copies makes its copy first; and what a
            // reanimated creature triggers has no target)
            let early = raw.get("stack").items().iter().any(|item| {
                let card = item.get("card").get("definition");
                let line = card.get("typeLine").text();
                let cast = spells.iter().any(|c| *card.get("name") == *c.0);
                !cast
                    || *card.get("name") == *TWINCAST.0
                    || !item.get("abilityKind").truthy() && line.contains("Creature")
            });
            if early {
                return Some(nothing(request));
            }
            let seat = agent.planner.tables(&net);
            let share = WinShare::new(seat, None, Rc::new(|| 0.0));
            let tree = TurnTree::new(&Rc::new(share), &[], &[]);
            let root = Rc::new(marking());
            let shown: Vec<String> = raw
                .get("stack")
                .items()
                .iter()
                .map(|item| {
                    let said: Vec<String> = ways(&tree, &root, item, Sym::new("opponent"))
                        .moves
                        .iter()
                        .map(|(t, _)| format!("{} {} in {:?}", t.id, t.provenance.repr(), t.inputs))
                        .collect();
                    format!("{}\n  {}", item.get("targets").repr(), said.join("\n  "))
                })
                .collect();
            let objects = read_stack(&tree, &root, raw, decision.player_id, &|_| ());
            let reached = objects.map(|objects| {
                objects
                    .iter()
                    .fold((*root).clone(), |m, pending| tree.resout(&m, &pending.obj))
            });
            read.push((reached, shown));
        }
        Some(nothing(request))
    });
    let after = after.unwrap_or_else(|| panic!("{case}: it did not resolve\n{heard:#?}"));
    assert!(!read.is_empty(), "{case}: I was not asked\n{heard:#?}");
    for (reached, shown) in read {
        let shown = shown.join("\n");
        let Some(reached) = reached else {
            let moves = net.transitions.all();
            let its = moves
                .iter()
                .filter(|t| t.of("opponent") && spells.iter().any(|c| t.card == Some(c.0.into())));
            let its: Vec<String> = its
                .map(|t| format!("{} {} in {:?}", t.id, t.provenance.repr(), t.inputs))
                .collect();
            panic!("{case}: it is not read\n{shown}\n{}", its.join("\n"));
        };
        for player in ["me", "opponent"] {
            let known = |m: &Marking| -> Vec<(Sym, f64)> {
                let mut all = owned(&net, m, player);
                // (the cards to draw are asked for as it resolves, and drawn after)
                let later = ["hand:", "lib:", "drawReq:"];
                all.retain(|(p, _)| !later.iter().any(|z| p.starts_with(z)));
                all
            };
            assert_eq!(
                known(&reached),
                known(&after),
                "{case}: {player}, read against the Engine's\n{shown}\n{heard:#?}"
            );
        }
    }
}

fn creatures(all: &[(Printed, bool)]) -> Value {
    let cards: Vec<Value> = all
        .iter()
        .map(|(card, tapped)| at(card.0, json!({"tapped": tapped})))
        .collect();
    json!({"battlefield": cards})
}

const MY_BEAR: On = On::Card("me", "battlefield", "Grizzly Bears", false);
const MY_GIANT: On = On::Card("me", "battlefield", "Hill Giant", false);

#[test]
fn a_removal_is_on_the_creature_it_targets() {
    let mine = creatures(&[(BEAR, false), (WURM, false)]);
    check(
        "the small one",
        &[(SWORDS, &[MY_BEAR])],
        &[],
        mine,
        json!({}),
    );
}

#[test]
fn a_removal_is_on_the_tapped_one_of_two() {
    let mine = creatures(&[(BEAR, false), (BEAR, true)]);
    let tapped = On::Card("me", "battlefield", "Grizzly Bears", true);
    check(
        "the tapped one",
        &[(SWORDS, &[tapped])],
        &[],
        mine,
        json!({}),
    );
}

#[test]
fn a_removal_may_be_on_its_controller_s_own_creature() {
    let mine = creatures(&[(BEAR, false)]);
    let own = On::Card("opponent", "battlefield", "Grizzly Bears", false);
    let theirs = creatures(&[(BEAR, false)]);
    check("their own", &[(SWORDS, &[own])], &[], mine, theirs);
}

#[test]
fn a_burn_spell_is_on_the_creature_or_the_player_it_targets() {
    let mine = || creatures(&[(BEAR, false), (GIANT, false)]);
    check("a creature", &[(BOLT, &[MY_BEAR])], &[], mine(), json!({}));
    check("me", &[(BOLT, &[On::Player("me")])], &[], mine(), json!({}));
    let own = On::Player("opponent");
    check("themselves", &[(BOLT, &[own])], &[], mine(), json!({}));
}

#[test]
fn a_spell_on_a_player_is_on_the_one_it_targets() {
    for player in ["me", "opponent"] {
        let on = On::Player(player);
        check(player, &[(SIGN, &[on])], &[], json!({}), json!({}));
    }
}

#[test]
fn a_reanimation_is_on_the_card_of_the_graveyard_it_targets() {
    let mine = || json!({"graveyard": [at(BEAR.0, json!({})), at(WURM.0, json!({}))]});
    let theirs = || json!({"graveyard": [at(BEAR.0, json!({})), at(GIANT.0, json!({}))]});
    for (player, name) in [
        ("me", BEAR.0),
        ("me", WURM.0),
        ("opponent", BEAR.0),
        ("opponent", GIANT.0),
    ] {
        let on = On::Card(player, "graveyard", name, false);
        let case = format!("{name} of {player}");
        check(&case, &[(REANIMATE, &[on])], &[], mine(), theirs());
    }
}

#[test]
fn a_spell_with_two_targets_is_on_both() {
    let mine = creatures(&[(BEAR, false), (GIANT, false), (WURM, false)]);
    let on: &[On] = &[MY_BEAR, MY_GIANT];
    check("the two small ones", &[(UNDO, on)], &[], mine, json!({}));
}

#[test]
fn a_copy_is_on_its_own_target() {
    let mine = creatures(&[(BEAR, false), (GIANT, false), (WURM, false)]);
    let casts: &[(Printed, &[On])] = &[(SWORDS, &[MY_GIANT]), (TWINCAST, &[])];
    check(
        "the copy on the small one",
        casts,
        &[MY_BEAR],
        mine,
        json!({}),
    );
}

#[test]
fn a_trigger_is_on_the_creature_it_targets() {
    let mine = creatures(&[(BEAR, false), (WURM, false)]);
    check(
        "the small one",
        &[(CHUPACABRA, &[MY_BEAR])],
        &[],
        mine,
        json!({}),
    );
}

/// A permanent that is no creature: each of two, so that no guess passes for a reading.
#[test]
fn a_spell_on_an_artifact_or_a_land_is_on_the_one_it_targets() {
    for name in [RING.0, PEARL.0] {
        let mine = creatures(&[(RING, false), (PEARL, false)]);
        let on = On::Card("me", "battlefield", name, false);
        check(name, &[(SHATTER, &[on])], &[], mine, json!({}));
    }
    for name in [PLAINS.0, ISLAND.0] {
        let mine = creatures(&[(PLAINS, false)]);
        let on = On::Card("me", "battlefield", name, false);
        check(name, &[(RAIN, &[on])], &[], mine, json!({}));
    }
}

/// The creature is exiled first: the spell under it does nothing, to nobody else.
#[test]
fn a_spell_whose_target_has_left_does_nothing() {
    let mine = creatures(&[(BEAR, false), (GIANT, false)]);
    let casts: &[(Printed, &[On])] = &[(BOLT, &[MY_BEAR]), (SWORDS, &[MY_BEAR])];
    check("the target left", casts, &[], mine, json!({}));
}

/// Three targets at once are more than the net reads: v5 says so, and weighs countering the spell all the same.
#[test]
fn a_spell_whose_target_is_not_read_may_still_be_countered() {
    let cards = Match::new(&[BEAR, COUNTERSPELL, ISLAND], &[CONFLUENCE, WASTES]);
    let agent = cards.agent();
    let many = |card: Printed, n: usize| vec![at(card.0, json!({})); n];
    let mine = [many(BEAR, 3), many(ISLAND, 2)].concat();
    let there = json!({"turnNumber": 5, "activePlayerId": "opponent", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": many(COUNTERSPELL, 1), "battlefield": mine, "library": many(ISLAND, 12)},
        {"playerId": "opponent", "life": 20, "hand": many(CONFLUENCE, 1), "battlefield": many(WASTES, 4), "library": many(WASTES, 12)}
    ]});
    let mut said: Option<(String, String)> = None;
    let mut targets = vec![];
    let mut heard: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        if let Some(top) = state.stack.last().filter(|_| request.player_id == "me") {
            targets.push(serde_json::to_string(&top.targets).expect("plain data"));
            let taken = answer(&agent, state, request);
            let why = agent.last_decision_explanation().json(false);
            said.get_or_insert((request.options[taken].label.clone(), why));
            return None;
        }
        heard.push(format!(
            "{} {:?}: {:?}",
            request.player_id,
            request.kind,
            request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        ));
        if request.player_id == "me" {
            return Some(nothing(request));
        }
        // (the first mode, three times, on a creature of mine that is not chosen yet)
        let options = &request.options;
        let wanted = options.iter().position(|o| {
            o.label.contains(CONFLUENCE.0) && named_by(o).to_string().contains("me:")
        });
        let chosen = wanted.or_else(|| options.iter().position(|o| o.label.contains(CONFLUENCE.0)));
        Some(chosen.unwrap_or_else(|| nothing(request)))
    });
    let (taken, why) = said.unwrap_or_else(|| panic!("it was not cast on me\n{heard:#?}"));
    println!("{targets:?}\n{taken}\n{why}");
    assert!(
        why.contains("Its target is not read"),
        "{targets:?}\n{taken} {why}"
    );
    assert!(taken.contains("Counterspell"), "{targets:?}\n{taken} {why}");
}

/// The card its trigger finds is not the target.
#[test]
fn a_reanimation_is_on_the_creature_that_searches_as_it_enters() {
    let there = || json!({"graveyard": [at(WAYFINDER.0, json!({})), at(BEAR.0, json!({}))]});
    for player in ["me", "opponent"] {
        let on = On::Card(player, "graveyard", WAYFINDER.0, false);
        check(player, &[(REANIMATE, &[on])], &[], there(), there());
    }
}

/// An artifact and the card that enters in its place: two targets, of the same player.
#[test]
fn a_swap_is_on_the_artifact_and_on_the_card() {
    let there = |cards: &[Printed]| {
        let table: Vec<Value> = cards.iter().map(|c| at(c.0, json!({}))).collect();
        json!({"battlefield": table, "graveyard": [at(PEARL.0, json!({})), at(RING.0, json!({}))]})
    };
    for player in ["me", "opponent"] {
        for (leaves, enters) in [(RING, PEARL), (PEARL, RING), (RING, RING)] {
            let on: &[On] = &[
                On::Card(player, "battlefield", leaves.0, false),
                On::Card(player, "graveyard", enters.0, false),
            ];
            let case = format!("{} for {} of {player}", leaves.0, enters.0);
            let theirs = there(&[WELDER, RING, PEARL]);
            check(&case, &[(WELDER, on)], &[], there(&[RING, PEARL]), theirs);
        }
    }
}

/// The Equipment goes to that creature, tapped or not.
#[test]
fn an_equip_is_on_the_creature_it_targets() {
    for gear in [SKATEBOARD, CUTTER] {
        for (name, tapped) in [(BEAR.0, false), (BEAR.0, true), (GIANT.0, false)] {
            let theirs = json!({"battlefield": [
                at(gear.0, json!({})), at(BEAR.0, json!({"tapped": name == BEAR.0 && tapped})), at(GIANT.0, json!({}))
            ]});
            let on = On::Card("opponent", "battlefield", name, tapped);
            let case = format!("{} on {name}, tapped: {tapped}", gear.0);
            // (the one placed there taps a permanent of mine)
            let mine = json!({"battlefield": [at(ISLAND.0, json!({}))]});
            check(&case, &[(gear, &[on])], &[], mine, theirs);
        }
    }
}

/// A creature, a card that is none, and an artifact creature, which gets a counter too.
#[test]
fn an_untap_is_on_the_permanent_it_targets() {
    for name in [BEAR.0, RING.0, ORNITHOPTER.0] {
        let tapped = |c: Printed| at(c.0, json!({"tapped": true}));
        let theirs = json!({"battlefield": [
            at(TEZZERET.0, json!({"counters": {"loyalty": 4}})), tapped(BEAR), tapped(RING), tapped(ORNITHOPTER)
        ]});
        let on = On::Card("opponent", "battlefield", name, true);
        check(name, &[(TEZZERET, &[on])], &[], json!({}), theirs);
    }
}
