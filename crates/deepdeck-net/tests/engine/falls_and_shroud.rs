//! An Aura that falls off a creature given protection takes with it what it gave: "can't attack or block", a keyword (CR
//! 702.16c, 704.5m). And no spell or ability targets a creature with shroud, its own player's included (CR 702.18a), where
//! hexproof only stops the other player's (CR 702.11b).

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::kinds::lineage;
use deepdeck_net::{PetriNet, Transition, sym};

const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
const BEAR: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const OGRE: Printed = ("Gray Ogre", "Creature — Ogre", "{2}{R}", "2/2", "");
const SCOUT: Printed = (
    "Gladecover Scout",
    "Creature — Elf Scout",
    "{G}",
    "1/1",
    "Hexproof",
);
const ENCHANTRESS: Printed = (
    "Argothian Enchantress",
    "Creature — Human Druid",
    "{1}{G}",
    "0/1",
    "Shroud\nWhenever you cast an enchantment spell, draw a card.",
);
const PACIFISM: Printed = (
    "Pacifism",
    "Enchantment — Aura",
    "{1}{W}",
    "",
    "Enchant creature\nEnchanted creature can't attack or block.",
);
const FLIGHT: Printed = (
    "Flight",
    "Enchantment — Aura",
    "{U}",
    "",
    "Enchant creature\nEnchanted creature has flying.",
);
const STRENGTH: Printed = (
    "Unholy Strength",
    "Enchantment — Aura",
    "{B}",
    "",
    "Enchant creature\nEnchanted creature gets +2/+1.",
);
const GROWTH: Printed = (
    "Giant Growth",
    "Instant",
    "{G}",
    "",
    "Target creature gets +3/+3 until end of turn.",
);
const GEAR: Printed = (
    "Plain Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1.\nEquip {0}",
);

const PINGER: Printed = (
    "Prodigal Sorcerer",
    "Creature — Human Wizard",
    "{2}{U}",
    "1/1",
    "{T}: This creature deals 1 damage to any target.",
);
// (one damage does not kill it: the move that marks it takes no place of the creature)
const SWALLOWER: Printed = (
    "Simic Sky Swallower",
    "Creature — Leviathan",
    "{5}{G}{U}",
    "6/6",
    "Flying, trample\nShroud",
);
const GREAVES: Printed = (
    "Lightning Greaves",
    "Artifact — Equipment",
    "{2}",
    "",
    "Equipped creature has haste and shroud.\nEquip {0}",
);
const SAFEKEEPER: Printed = (
    "Sylvan Safekeeper",
    "Creature — Human Wizard",
    "{G}",
    "1/1",
    "Sacrifice a land: Target creature you control gains shroud until end of turn.",
);

fn there(card: Printed) -> Value {
    at(card.0, json!({}))
}
fn on(card: Printed, host: Printed) -> Value {
    at(card.0, json!({"attachedTo": host.0}))
}
fn position(
    active: &str,
    step: &str,
    pool: &[&str],
    hand: &[Printed],
    mine: Vec<Value>,
    theirs: Vec<Value>,
) -> Value {
    let hand: Vec<Value> = hand.iter().map(|c| json!({"definitionId": c.0})).collect();
    json!({"turnNumber": 3, "activePlayerId": active, "step": step, "players": [
        {"playerId": "me", "life": 20, "manaPool": pool, "hand": hand, "battlefield": mine},
        {"playerId": "opponent", "life": 20, "battlefield": theirs}]})
}
fn four(cards: &[Printed]) -> Vec<Printed> {
    cards.iter().flat_map(|card| [*card; 4]).collect()
}
fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}
fn quiet(request: &EngineDecisionRequest) -> Option<usize> {
    let quiet = [
        ActionKind::PassPriority,
        ActionKind::FinishAttackers,
        ActionKind::FinishBlockers,
    ];
    request.options.iter().position(|o| quiet.contains(&o.kind))
}
fn is_mine(state: &GameState, o: &LegalAction, name: &str) -> bool {
    let id = o.card_instance_id.as_ref();
    id.is_some_and(|id| name_of(state, id) == name)
}

/// The Engine once Giver gave the Bear this quality, at the declaration of attackers (my turn) or of blockers: the creatures
/// it lets me declare.
fn engine_declares(
    table: &Table,
    position: &Value,
    word: &str,
    asked: DecisionKind,
) -> Vec<String> {
    let (mut given, mut reached) = (false, false);
    let (state, request) = table.play(position, |state, request| {
        let mine = request.player_id == "me";
        if mine && request.kind == asked {
            assert!(given, "asked before the protection is given");
            reached = true;
            return None;
        }
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if mine && request.kind == DecisionKind::Priority && !given && state.stack.is_empty() {
            given = true;
            let grant = find(&|o| {
                o.kind == ActionKind::ActivateAbility
                    && is_mine(state, o, GIVER.0)
                    && targeted(state, o).iter().any(|t| t == BEAR.0)
            });
            return Some(grant.expect("Giver can give"));
        }
        let chosen = find(&|o| {
            o.label.to_lowercase().contains(word)
                || o.decisions.values().any(|v| v.to_string().contains(word))
        });
        Some(quiet(request).or(chosen).unwrap_or(0))
    });
    assert!(reached, "the Engine never asks");
    let ids = request.options.iter().filter_map(|o| {
        o.attacker_id
            .as_ref()
            .filter(|_| asked == DecisionKind::Attackers)
            .or(o.blocker_id.as_ref())
    });
    sorted(ids.map(|id| name_of(&state, id)).collect())
}

/// The same in the net, every move its own; and where the Bear and its Auras are then.
fn net_declares(
    table: &Table,
    position: &Value,
    letter: char,
    kind: &str,
) -> (Vec<String>, Vec<String>) {
    table.whole(|| {
        let net = table.net();
        let asked = |_: &GameState, request: &EngineDecisionRequest| {
            let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
            (!mine).then(|| quiet(request).unwrap_or(0))
        };
        let (state, _) = table.play(position, asked);
        let start = table.marking(&state, "me");
        let given = format!("+protection:{letter}");
        let moves = net.enabled_transitions(&start);
        let grant = moves.iter().find(|t| {
            t.is("activate")
                && t.card.is_some_and(|c| c == *GIVER.0)
                && t.id.contains(&given)
                && t.id.contains(BEAR.0)
        });
        let mut marking = net.resolve_held(&net.fire(&start, grant.expect("the net can give")));
        let held: Vec<String> = marking
            .iter()
            .filter(|(p, v)| *v != 0.0 && p.contains(BEAR.0))
            .map(|(p, v)| format!("{p}={v}"))
            .collect();
        for _ in 0..6 {
            let moves = net.enabled_transitions(&marking);
            let mine: Vec<&Arc<Transition>> =
                moves.iter().filter(|t| t.is(kind) && t.of("me")).collect();
            if !mine.is_empty() {
                let cards = mine.iter().filter_map(|t| t.card.map(|c| c.to_string()));
                return (sorted(cards.collect()), sorted(held));
            }
            let pass = moves.iter().find(|t| t.is("pass")).expect("a pass");
            marking = net.resolve_held(&net.fire(&marking, pass));
        }
        panic!("the net never asks for {kind}");
    })
}

#[test]
fn an_aura_that_falls_takes_what_it_gave() {
    let mut wrong = vec![];
    for form in [Form::Agent, Form::Compact] {
        // (an Ogre of mine may always attack and block: I am asked)
        let table = Table::formed(
            form,
            &four(&[GIVER, BEAR, OGRE, FLIGHT]),
            &four(&[PACIFISM, OGRE]),
        );
        let (ogre, both) = (vec![OGRE.0], vec![OGRE.0, BEAR.0]);
        let all = table.net().transitions.all();
        let falls = all
            .iter()
            .filter(|t| t.is("fall") && t.id.contains(":protection"));
        println!(
            "SIZE|{form:?}|{} places, {} moves, {} of them falls from protection",
            table.net().places.len(),
            all.len(),
            falls.count()
        );
        for (what, word, letter, flies, attacks) in [
            ("Pacifism, white given", "white", 'W', false, &both),
            ("Pacifism, blue given", "blue", 'U', false, &ogre),
            (
                "Pacifism and Flight, white given",
                "white",
                'W',
                true,
                &both,
            ),
            ("Pacifism and Flight, blue given", "blue", 'U', true, &ogre),
        ] {
            for (kind, asked) in [
                ("attack", DecisionKind::Attackers),
                ("block", DecisionKind::Blockers),
            ] {
                let mut mine = vec![there(GIVER), there(BEAR), there(OGRE)];
                mine.extend(flies.then(|| on(FLIGHT, BEAR)));
                let mut theirs = vec![on(PACIFISM, BEAR)];
                let place = if kind == "attack" {
                    position("me", "precombatMain", &[], &[], mine, theirs)
                } else {
                    let id = json!({"localId": "their Ogre", "attacking": "me", "tapped": true});
                    theirs.push(at(OGRE.0, id));
                    position("opponent", "declareAttackers", &[], &[], mine, theirs)
                };
                let engine = engine_declares(&table, &place, word, asked);
                let (net, held) = net_declares(&table, &place, letter, kind);
                let told = format!(
                    "{form:?}|{what}, {kind}|rule {attacks:?}|engine {engine:?}|net {net:?}|{held:?}"
                );
                println!("FALLS|{told}");
                if engine != *attacks || net != *attacks {
                    wrong.push(told);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The cards with a move of mine that targets this creature, in the Engine.
fn engine_aims(table: &Table, position: &Value, subject: &str) -> Vec<String> {
    let (state, request) = table.play(position, |_, request| {
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        (!mine).then(|| quiet(request).unwrap_or(0))
    });
    let aimed = request.options.iter().filter(|o| {
        matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility)
            && targeted(&state, o).iter().any(|t| t == subject)
    });
    sorted(
        aimed
            .filter_map(|o| Some(name_of(&state, o.card_instance_id.as_ref()?)))
            .collect(),
    )
}
/// The same in the net; an equip chooses its creature as it resolves there.
fn net_aims(table: &Table, position: &Value, subject: &str) -> Vec<String> {
    table.whole(|| {
        let net = table.net();
        let (state, _) = table.play(position, |_, request| {
            let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
            (!mine).then(|| quiet(request).unwrap_or(0))
        });
        let start = table.marking(&state, "me");
        let mut found = vec![];
        for t in net.enabled_transitions(&start) {
            if !(t.is("cast") || t.is("activate")) || !t.of("me") {
                continue;
            }
            let card = t.card.map(|c| c.to_string()).unwrap_or_default();
            let hits = if card == GEAR.0 {
                let after = net.resolve_held(&net.fire(&start, &t));
                let moves = net.enabled_transitions(&after);
                moves
                    .iter()
                    .any(|m| m.is("attach") && *m.told("attach") == *subject)
            } else {
                let aim = t.id.split_once('@').map_or("", |(_, aim)| aim);
                aim.split(['@', '+', ':', '~', '#'])
                    .any(|part| part == subject)
            };
            if hits {
                found.push(card);
            }
        }
        sorted(found)
    })
}

#[test]
fn shroud_stops_its_own_player_and_hexproof_does_not() {
    let all = [GROWTH.0, GIVER.0, GEAR.0, STRENGTH.0, PINGER.0];
    let all = sorted(all.map(String::from).to_vec());
    let mut wrong = vec![];
    for form in [Form::Agent, Form::Compact] {
        let mine = [
            GIVER,
            BEAR,
            SCOUT,
            ENCHANTRESS,
            SWALLOWER,
            PINGER,
            GROWTH,
            STRENGTH,
            GEAR,
        ];
        let table = Table::formed(form, &mine, &[OGRE]);
        let field = [GIVER, BEAR, SCOUT, ENCHANTRESS, SWALLOWER, PINGER, GEAR]
            .map(there)
            .to_vec();
        let pool = ["G", "G", "B", "B"];
        let place = position(
            "me",
            "precombatMain",
            &pool,
            &[GROWTH, STRENGTH],
            field,
            vec![],
        );
        for (subject, rule) in [
            (BEAR.0, all.clone()),
            (SCOUT.0, all.clone()),
            (ENCHANTRESS.0, vec![]),
            (SWALLOWER.0, vec![]),
        ] {
            let engine = engine_aims(&table, &place, subject);
            let net = net_aims(&table, &place, subject);
            let told =
                format!("{form:?}|mine on {subject}|rule {rule:?}|engine {engine:?}|net {net:?}");
            println!("SHROUD|{told}");
            if engine != rule || net != rule {
                wrong.push(told);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_shroud_the_net_does_not_read_is_told() {
    let swamp: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
    for form in [Form::Agent, Form::Compact] {
        for (card, key) in [
            (GREAVES, "attached:shroud"),
            (SAFEKEEPER, "grant:shroud:chosenTarget"),
        ] {
            let table = Table::formed(form, &[card, BEAR, swamp], &[OGRE]);
            let told = &table.net().unclassified;
            assert!(
                told.contains_key(&Sym::from(key)),
                "{form:?} {key}: {told:?}"
            );
        }
    }
}

/// My Bears of a marking, by kind: whether Pacifism holds it, and its power, toughness, damage and counters. (The compact net
/// has one kind for every protection given, `protection:*`, and names the places by the one it has.)
fn bears(net: &PetriNet, marking: &Marking) -> Vec<(bool, f64, Vec<f64>)> {
    let shown = |kind: &str| kind.replace("protection:*", "protection:W");
    let held = |zone: &str, kind: &str| marking.at(sym!("{zone}:me:{}", shown(kind)));
    let there = net.kinds.iter().filter(|((q, kind), _)| {
        *q == *"me" && kind.contains(BEAR.0) && held("bf", kind.as_str()) > 0.0
    });
    let read = there.map(|((_, kind), info)| {
        let bonus = |zones: [&str; 2]| -> f64 {
            let line = lineage(*kind, info).into_iter();
            line.map(|k| held(zones[0], k.as_str()) + held(zones[1], k.as_str()))
                .sum()
        };
        let body = vec![
            info.power + bonus(["boost", "boostEot"]),
            info.toughness + bonus(["tough", "toughEot"]),
            held("dmg", kind.as_str()) + held("dmgEach", kind.as_str()),
            held("ctr", kind.as_str()),
        ];
        let pacified = info.keywords.has("cantAttack");
        (pacified, held("bf", kind.as_str()), body)
    });
    let mut read: Vec<_> = read.collect();
    read.sort_by_key(|(pacified, _, _)| *pacified);
    read
}

/// The lone Bear once Giver gave it protection from white.
fn body(net: &PetriNet, marking: &Marking) -> Vec<f64> {
    let all = bears(net, marking);
    let [(false, _, body)] = &all[..] else {
        panic!("one Bear, without Pacifism: {all:?}");
    };
    body.clone()
}

/// My Givers give protection from white to a Bear, `times` times: to the first Bear, then to the last one.
fn give_white(table: &Table, place: &Value, times: usize) -> GameState {
    let mut given = 0;
    let (after, _) = table.play(place, |state, request| {
        let options = &request.options;
        let free = request.player_id == "me"
            && request.kind == DecisionKind::Priority
            && state.stack.is_empty();
        if free && given == times {
            return None;
        }
        if free {
            given += 1;
            let mut grants = (0..options.len()).filter(|i| {
                let o = &options[*i];
                o.kind == ActionKind::ActivateAbility
                    && is_mine(state, o, GIVER.0)
                    && targeted(state, o).iter().any(|t| t == BEAR.0)
            });
            let grant = if given == 1 {
                grants.next()
            } else {
                grants.next_back()
            };
            return Some(grant.expect("Giver can give"));
        }
        let white = options.iter().position(|o| {
            o.label.to_lowercase().contains("white")
                || o.decisions
                    .values()
                    .any(|v| v.to_string().contains("white"))
        });
        Some(quiet(request).or(white).unwrap_or(0))
    });
    after
}

/// A Bear with a +1/+1 counter that Pacifism is not on changes nothing to the one it is on, before it falls. After, the two
/// are of one kind, which has one power for both: that is told.
#[test]
fn an_aura_that_falls_near_a_like_creature() {
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &four(&[GIVER, BEAR]), &four(&[PACIFISM]));
        let mine = vec![
            at(BEAR.0, json!({"counters": {"+1/+1": 1}})),
            at(GIVER.0, json!({"localId": "Giver 1"})),
            at(GIVER.0, json!({"localId": "Giver 2"})),
            at(BEAR.0, json!({"localId": "Bear 2"})),
        ];
        let theirs = vec![at(PACIFISM.0, json!({"attachedTo": "Bear 2"}))];
        let place = position("me", "precombatMain", &[], &[], mine, theirs);
        let fallen = |s: &GameState| s.players[1].graveyard.len();
        let (before, after) = (give_white(&table, &place, 1), give_white(&table, &place, 2));
        assert_eq!(
            (fallen(&before), fallen(&after)),
            (0, 1),
            "Pacifism, in the Engine"
        );
        let read =
            |state: &GameState| table.whole(|| bears(table.net(), &table.marking(state, "me")));
        let (first, last) = (read(&before), read(&after));
        println!("LIKE|{form:?}|before {first:?}|after {last:?}");
        assert_eq!(
            first,
            [
                (false, 1.0, vec![3.0, 3.0, 0.0, first[0].2[3]]),
                (true, 1.0, vec![2.0, 2.0, 0.0, 0.0]),
            ],
            "{form:?}"
        );
        assert!(!last.iter().any(|(pacified, _, _)| *pacified), "{last:?}");
        let told = &table.net().unclassified;
        assert!(
            told.contains_key(&Sym::from("marks:oneOfSeveral")),
            "{told:?}"
        );
    }
}

/// Its damage, its counters and another Aura's bonus stay on the creature Pacifism falls off: the net plays the fall, and
/// reads the Engine's own state once it played it.
#[test]
fn a_creature_an_aura_falls_off_keeps_its_damage_and_its_counters() {
    let mut wrong = vec![];
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &four(&[GIVER, BEAR, STRENGTH]), &four(&[PACIFISM]));
        for (what, bear, strong, rule) in [
            ("nothing else", json!({}), false, [2.0, 2.0, 0.0]),
            ("1 damage", json!({"damage": 1}), false, [2.0, 2.0, 1.0]),
            (
                "a +1/+1 counter",
                json!({"counters": {"+1/+1": 1}}),
                false,
                [3.0, 3.0, 0.0],
            ),
            (
                "1 damage and a +1/+1 counter",
                json!({"damage": 1, "counters": {"+1/+1": 1}}),
                false,
                [3.0, 3.0, 1.0],
            ),
            ("Unholy Strength", json!({}), true, [4.0, 3.0, 0.0]),
        ] {
            let mut mine = vec![there(GIVER), at(BEAR.0, bear)];
            mine.extend(strong.then(|| on(STRENGTH, BEAR)));
            let theirs = vec![on(PACIFISM, BEAR)];
            let place = position("me", "precombatMain", &[], &[], mine, theirs);
            let after = give_white(&table, &place, 1);
            let left = |p: usize| after.players[p].graveyard.len();
            assert_eq!(left(1), 1, "the Engine puts Pacifism in the graveyard");
            let (read, played) = table.whole(|| {
                let net = table.net();
                let read = body(net, &table.marking(&after, "me"));
                let (before, _) = table.play(&place, |_, request| {
                    let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
                    (!mine).then(|| quiet(request).unwrap_or(0))
                });
                let start = table.marking(&before, "me");
                let moves = net.enabled_transitions(&start);
                let grant = moves.iter().find(|t| {
                    t.is("activate") && t.id.contains("+protection:W") && t.id.contains(BEAR.0)
                });
                let grant = grant.expect("the net can give");
                (read, body(net, &net.resolve_held(&net.fire(&start, grant))))
            });
            let told =
                format!("{form:?}|{what}|rule {rule:?}|Engine, read {read:?}|net {played:?}");
            println!("KEEPS|{told}");
            if read[..3] != rule || played != read {
                wrong.push(told);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A Giver that wears an Aura gives protection from its colour to another Giver: the Aura is not on that one, and stays.
#[test]
fn the_aura_of_the_creature_that_gives_stays_on_it() {
    let on_giver = |aura: Printed, giver: &str| at(aura.0, json!({"attachedTo": giver}));
    let mine = vec![
        at(GIVER.0, json!({"localId": "Giver 1"})),
        at(GIVER.0, json!({"localId": "Giver 2"})),
        on_giver(STRENGTH, "Giver 1"),
        on_giver(FLIGHT, "Giver 2"),
    ];
    let place = position("me", "precombatMain", &[], &[], mine, vec![]);
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &four(&[GIVER, STRENGTH, FLIGHT]), &four(&[OGRE]));
        let mut given = false;
        let (after, _) = table.play(&place, |state, request| {
            let options = &request.options;
            if request.player_id == "me"
                && request.kind == DecisionKind::Priority
                && state.stack.is_empty()
            {
                if given {
                    return None;
                }
                given = true;
                let first = &state.players[0].battlefield[0].instance_id;
                let grant = options.iter().position(|o| {
                    o.kind == ActionKind::ActivateAbility
                        && o.card_instance_id.as_ref() == Some(first)
                });
                return Some(grant.expect("Giver 1 can give"));
            }
            let black = options.iter().position(|o| {
                o.label.to_lowercase().contains("black")
                    || o.decisions
                        .values()
                        .any(|v| v.to_string().contains("black"))
            });
            Some(quiet(request).or(black).unwrap_or(0))
        });
        assert!(after.players[0].battlefield[0].tapped, "Giver 1 gave");
        assert_eq!(after.players[0].graveyard.len(), 0, "the Engine keeps it");
        let kept = table.whole(|| {
            let net = table.net();
            let (before, _) = table.play(&place, |_, request| {
                let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
                (!mine).then(|| quiet(request).unwrap_or(0))
            });
            let start = table.marking(&before, "me");
            let moves = net.enabled_transitions(&start);
            let grants: Vec<_> = moves
                .iter()
                .filter(|t| {
                    // `…@<target>^<source>`
                    let target = t.id.split_once('@').map_or("", |(_, more)| more);
                    let target = target.split('^').next().unwrap_or("");
                    t.is("activate") && t.id.contains("+protection:B") && target.contains("flying")
                })
                .collect();
            assert!(!grants.is_empty(), "{form:?}: the net can give");
            let place = sym!("enchants:me:{}:me:{}", STRENGTH.0, GIVER.0);
            let left = |t: &Transition| net.resolve_held(&net.fire(&start, t)).at(place);
            grants.iter().map(|t| left(t)).collect::<Vec<f64>>()
        });
        assert!(kept.iter().all(|n| *n == 1.0), "{form:?}: {kept:?}");
    }
}

/// KNOWN, and told: two copies of one Aura on one creature. The net knows how many are on the creatures of a kind, not on
/// which: it lets one fall at once, as if its creature had left. The Engine keeps both until white is given, then none.
/// (When this fails since nothing falls any more, the case belongs in `an_aura_that_falls_takes_what_it_gave`.)
#[test]
fn two_copies_of_an_aura_on_one_creature_are_not_read() {
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &four(&[GIVER, BEAR]), &four(&[PACIFISM]));
        let aura = |id: &str| at(PACIFISM.0, json!({"localId": id, "attachedTo": BEAR.0}));
        let mine = vec![there(GIVER), there(BEAR)];
        let theirs = vec![aura("Pacifism 1"), aura("Pacifism 2")];
        let place = position("me", "precombatMain", &[], &[], mine, theirs);
        let fallen = |times: usize| {
            let state = give_white(&table, &place, times);
            (state.players[1].graveyard.len(), state)
        };
        let ((before, state), (after, _)) = (fallen(0), fallen(1));
        assert_eq!((before, after), (0, 2), "Pacifism, in the Engine");
        table.whole(|| {
            let net = table.net();
            let moves = net.enabled_transitions(&table.marking(&state, "me"));
            assert!(
                moves.iter().any(|t| t.is("fall")),
                "{form:?}: none falls any more"
            );
        });
        let told = &table.net().unclassified;
        let key = Sym::from("aura:severalOnOneCreature");
        assert!(told.contains_key(&key), "{told:?}");
    }
}

/// The protection ends with the turn: the creature Pacifism fell off keeps the flying of its other Aura, no more no less.
#[test]
fn what_another_aura_gives_stays_after_the_turn() {
    let read = |cards: &[Printed]| -> Vec<Ir> {
        let cards = cards.iter().map(|card| {
            let json = serde_json::to_string(&compiled(*card)).expect("a definition");
            Ir::parse(&json).expect("a definition")
        });
        cards.collect()
    };
    let (mine, theirs) = (
        read(&four(&[GIVER, BEAR, FLIGHT])),
        read(&four(&[PACIFISM, OGRE])),
    );
    for form in [Form::Agent, Form::Compact] {
        // (the net as it is built: a compact one names its states once a position needs them)
        let build = match form {
            Form::Agent => build_petri_net,
            Form::Compact => build_short_net,
        };
        let net = build(&mine, &theirs, false, 0, None, &Breath::default());
        let kinds = &net.kinds;
        let bears = |k: &Sym| k.contains(BEAR.0);
        let mut seen = 0;
        for ((_, kind), info) in kinds.iter().filter(|((q, k), _)| *q == *"me" && bears(k)) {
            let held = |k: &str| info.keywords.has(k);
            let protected = info.keywords.iter().any(|k| k.starts_with("protection:"));
            if !protected || !held("flying") || held("cantAttack") || info.pumped {
                continue;
            }
            seen += 1;
            let after = info.base.expect("the protection ends");
            let after = &kinds[&(Sym::from("me"), after)];
            assert!(
                after.keywords.has("flying"),
                "{form:?} {kind}: {:?}",
                info.base
            );
        }
        assert!(seen > 0, "{form:?}: no such kind");
    }
}

/// Two Auras of two colours that both give flying: the one that falls leaves it to the other.
#[test]
fn an_aura_that_falls_leaves_what_another_gives() {
    let wings: Printed = (
        "White Wings",
        "Enchantment — Aura",
        "{W}",
        "",
        "Enchant creature\nEnchanted creature has flying.",
    );
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &four(&[GIVER, BEAR, FLIGHT, wings]), &four(&[OGRE]));
        for (auras, flies) in [(vec![FLIGHT, wings], true), (vec![wings], false)] {
            let mut mine = vec![there(GIVER), there(BEAR)];
            mine.extend(auras.iter().map(|aura| on(*aura, BEAR)));
            let place = position("me", "precombatMain", &[], &[], mine, vec![there(OGRE)]);
            let (_, held) = net_declares(&table, &place, 'W', "attack");
            let bear = held.iter().find(|p| p.starts_with("bf:me:"));
            let bear = bear.expect("the creature is there");
            assert_eq!(
                bear.contains("flying"),
                flies,
                "{form:?} {auras:?}: {held:?}"
            );
            assert!(!held.iter().any(|p| p.contains("White Wings")), "{held:?}");
        }
    }
}
