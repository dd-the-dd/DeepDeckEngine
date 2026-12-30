//! An Equipment on a creature that gains protection from its quality becomes unattached and stays (CR 702.16c, 704.5n), and
//! the creature is itself again once the turn is over.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::{Transition, sym};

const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const PLAIN: Printed = (
    "Plain Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1.\nEquip {5}",
);
const FLYING: Printed = (
    "Flying Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1 and has flying.\nEquip {5}",
);

/// The kinds of my creatures and what carries them, in a marking.
fn creatures(marking: &Marking) -> Vec<String> {
    let mut held: Vec<String> = marking
        .iter()
        .filter(|(p, v)| {
            let zones = [
                "bf:me:Grizzly",
                "tapped:me:Grizzly",
                "new:me:Grizzly",
                "creatures:me",
            ];
            *v != 0.0
                && (zones.iter().any(|z| p.starts_with(z))
                    || p.starts_with("loose:me")
                    || p.starts_with("carry:me"))
        })
        .map(|(p, v)| format!("{p}={v}"))
        .collect();
    held.sort();
    held
}

fn told(gear: Printed, bears: usize) {
    let mut mine = vec![GIVER, BEARS, BEARS, gear];
    mine.extend([SWAMP; 24]);
    let table = Table::new(&mine, &[SWAMP; 24]);
    let mut field = vec![
        at("Giver of Runes", json!({})),
        at("Swamp", json!({})), // (its mana: the Engine asks me in every step)
        at(gear.0, json!({"attachedTo": "bear 0"})),
    ];
    field.extend((0..bears).map(|n| at("Grizzly Bears", json!({"localId": format!("bear {n}")}))));
    let library = vec![json!({"definitionId": "Swamp"}); 15];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": field, "library": library},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let attached = |state: &GameState| {
        let mut all = state.players[0].battlefield.iter();
        let gear = all.find(|c| c.definition.name == gear.0).expect("in play");
        gear.attached_to.clone()
    };
    let (before, _) = table.play(&position, |_, _| None);
    let wearer = attached(&before).expect("worn");
    let quiet = [
        ActionKind::PassPriority,
        ActionKind::FinishAttackers,
        ActionKind::FinishBlockers,
    ];
    let mut given = false;
    let mut shown: Vec<(GameState, String)> = vec![];
    let _ = table.play_turns(&position, 2, |state, request| {
        if !given {
            given = true;
            return request.options.iter().position(|o| {
                o.kind == ActionKind::ActivateAbility
                    && o.targets.values().any(|t| matches!(t, TargetRef::Permanent { instance_id } if *instance_id == wearer))
            });
        }
        if request.kind == DecisionKind::Priority && request.player_id == "me" && state.stack.is_empty() {
            shown.push((state.clone(), format!("{:?}", state.step)));
        }
        let colourless = request.options.iter().position(|o| {
            serde_json::to_string(o).expect("an option").contains("\"colorless\"")
        });
        colourless.or_else(|| request.options.iter().position(|o| quiet.contains(&o.kind))).or(Some(0))
    });
    assert_eq!(attached(&shown[0].0), None, "the Engine takes it off");
    let start = table.marking(&before, "me");
    let moves = table.net.enabled_transitions(&start);
    let colourless = moves.iter().filter(|t| {
        t.is("activate")
            && t.card == Some("Giver of Runes".into())
            && t.told("grant") == "protection:C"
    });
    let mut tried = 0;
    for t in colourless {
        let after = table.net.settle(&table.net.fire(&start, t));
        let fell = after.at(sym!("loose:me:{}", gear.0)) > 0.0;
        if fell {
            assert_eq!(
                creatures(&after),
                creatures(&table.marking(&shown[0].0, "me")),
                "{}",
                t.id
            );
            tried += 1;
        }
    }
    assert!(tried > 0, "it falls in no move of the net");
    // the turn is over: the creature is what it was, without its Equipment
    let mine: Vec<_> = shown
        .iter()
        .filter(|(state, _)| state.turn_number == 3)
        .collect();
    let (last, _) = mine.last().expect("my turn");
    let theirs = shown
        .iter()
        .find(|(state, _)| state.turn_number == 4)
        .expect("their turn");
    let mut marking = table.marking(last, "me");
    for _ in 0..4 {
        if marking
            .iter()
            .any(|(p, v)| v > 0.0 && p.starts_with("phase:opponent:upkeep"))
        {
            break;
        }
        let on = table.net.enabled_transitions(&marking);
        let pass = on.iter().find(|t| t.is("pass")).expect("a pass");
        marking = table.net.settle(&table.net.fire(&marking, pass));
    }
    assert_eq!(
        creatures(&marking),
        creatures(&table.marking(&theirs.0, "me")),
        "{} after the turn",
        gear.0
    );
}

#[test]
fn an_equipment_that_gives_a_keyword_falls() {
    told(FLYING, 1);
}
#[test]
fn an_equipment_that_gives_none_falls_from_a_lone_creature() {
    told(PLAIN, 1);
}
#[test]
fn it_falls_from_the_one_of_two_that_wears_it() {
    told(PLAIN, 2);
}

/// The power of each of my creatures in play, by its card.
fn powers(net: &Live, marking: &Marking) -> Vec<String> {
    powers_of("me", net, marking)
}
fn powers_of(player: &str, net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let places = deepdeck_net::kinds::in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        if *side == *player && there > 0.0 {
            let power = deepdeck_net::kinds::power_of(*side, *kind, info).value(marking);
            held.push(format!("{} x{there}: {power}", info.card.unwrap_or(*kind)));
        }
    }
    held.sort();
    held
}
/// An Equipment that gives a keyword is moved, from a position read with it on a creature: each creature has the power the
/// Engine gives it.
#[test]
fn its_bonus_goes_with_it() {
    const BLADE: Printed = (
        "Flying Blade",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature gets +2/+1 and has flying.\nEquip {1}",
    );
    const ELF: Printed = ("Quiet Elf", "Creature — Elf", "{G}", "1/1", "");
    let mut deck = vec![BEARS, ELF, BLADE];
    deck.extend([SWAMP; 12]);
    let table = Table::new(&deck, &[SWAMP; 12]);
    let field = [
        at(BEARS.0, json!({})),
        at(ELF.0, json!({})),
        at(SWAMP.0, json!({})),
        at(BLADE.0, json!({"attachedTo": BEARS.0})),
    ];
    let library = vec![json!({"definitionId": "Swamp"}); 8];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": field, "library": library},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let mut shown: Vec<GameState> = vec![];
    let _ = table.play(&position, |state, request| {
        if request.player_id != "me" || !state.stack.is_empty() {
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            return request.options.iter().position(pass);
        }
        shown.push(state.clone());
        if shown.len() > 1 {
            return None;
        }
        request.options.iter().position(|o| {
            o.kind == ActionKind::ActivateAbility
                && targeted(state, o).iter().any(|name| name == ELF.0)
        })
    });
    let [before, after] = &shown[..] else {
        panic!("the Engine equips once: {}", shown.len())
    };
    let start = with_mana(&table.marking(before, "me"));
    let expected = powers(&table.net, &table.marking(after, "me"));
    assert_eq!(expected, ["Grizzly Bears x1: 2", "Quiet Elf x1: 3"]);
    let mut made = vec![];
    for t in table.net.enabled_transitions(&start) {
        if !t.is("activate") || t.card != Some(Sym::from(BLADE.0)) {
            continue;
        }
        let asked = table.net.settle(&table.net.fire(&start, &t));
        for to in table.net.enabled_transitions(&asked) {
            if to.is("attach") {
                made.push(powers(
                    &table.net,
                    &table.net.settle(&table.net.fire(&asked, &to)),
                ));
            }
        }
    }
    assert!(made.contains(&expected), "{made:?}");
}

/// I cast this spell at that card, a gear on the first of these Bears, both their controller's: what the Engine has once it
/// has resolved, and what each cast of the net's gives. `read` is what is compared.
fn cast_at(
    spell: Printed,
    target: &str,
    gear: Printed,
    (owner, bears): (&str, usize),
    read: impl Fn(&Live, &Marking) -> Vec<String>,
) -> (Table, Vec<String>, Vec<String>, Vec<Vec<String>>) {
    let mut worn = vec![gear];
    worn.extend(vec![BEARS; bears]);
    let mut field = vec![at(gear.0, json!({"attachedTo": "bear 0"}))];
    field.extend((0..bears).map(|n| at(BEARS.0, json!({"localId": format!("bear {n}")}))));
    let (mut mine, mut theirs) = (vec![spell], vec![SWAMP; 12]);
    mine.extend([SWAMP; 12]);
    let (mut my_field, mut their_field) = (vec![], vec![]);
    if owner == "me" {
        mine.extend(worn);
        my_field = field;
    } else {
        theirs.extend(worn);
        their_field = field;
    }
    let table = Table::new(&mine, &theirs);
    let library = vec![json!({"definitionId": "Swamp"}); 8];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [{"definitionId": spell.0}], "battlefield": my_field, "library": library},
        {"playerId": "opponent", "life": 20, "battlefield": their_field, "library": library},
    ]});
    let mut shown: Vec<GameState> = vec![];
    let _ = table.play(&position, |state, request| {
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine || !state.stack.is_empty() {
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            return request.options.iter().position(pass).or(Some(0));
        }
        shown.push(state.clone());
        if shown.len() > 1 {
            return None;
        }
        // the Bears that wear it, or the gear
        let mut all = state.players.iter().flat_map(|p| &p.battlefield);
        let gear = all.find(|c| c.definition.name == gear.0).expect("in play");
        let aimed = if target == BEARS.0 {
            gear.attached_to.clone().expect("it is worn")
        } else {
            gear.instance_id.clone()
        };
        request.options.iter().position(|o| {
            let at_it = |t: &TargetRef| matches!(t, TargetRef::Permanent { instance_id } if *instance_id == aimed);
            o.kind == ActionKind::CastSpell && o.targets.values().any(at_it)
        })
    });
    let [before, after] = &shown[..] else {
        panic!("{} is cast once: {}", spell.0, shown.len())
    };
    let start = table.marking(before, "me");
    let moves = table.net.enabled_transitions(&start);
    let casts = moves
        .iter()
        .filter(|t| t.is("cast") && t.card == Some(Sym::from(spell.0)));
    let made: Vec<_> = casts
        .map(|t| read(&table.net, &table.net.settle(&table.net.fire(&start, t))))
        .collect();
    let (was, is) = (
        read(&table.net, &start),
        read(&table.net, &table.marking(after, "me")),
    );
    (table, was, is, made)
}
/// The powers of my creatures, and what each is and wears.
fn all_of_mine(net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = powers(net, marking);
    held.extend(creatures(marking));
    held
}
const BREAK: Printed = (
    "Plain Break",
    "Instant",
    "{0}",
    "",
    "Destroy target artifact.",
);
const KILL: Printed = (
    "Plain Kill",
    "Instant",
    "{0}",
    "",
    "Destroy target creature.",
);
const TAKE: Printed = (
    "Plain Theft",
    "Sorcery",
    "{0}",
    "",
    "Gain control of target creature.",
);

#[test]
fn its_bonus_leaves_with_it() {
    for gear in [PLAIN, FLYING] {
        for bears in [1, 2] {
            let (_, was, is, made) = cast_at(BREAK, gear.0, gear, ("me", bears), all_of_mine);
            assert_ne!(was, is, "{}: the Engine takes the bonus off", gear.0);
            assert!(
                is.iter()
                    .any(|held| *held == format!("{} x{bears}: 2", BEARS.0)),
                "{is:?}"
            );
            assert!(made.contains(&is), "{}, {bears}: {is:?}\n{made:?}", gear.0);
        }
    }
}
#[test]
fn it_is_on_nothing_once_its_creature_has_died() {
    for (gear, bears) in [(PLAIN, 1), (PLAIN, 2), (FLYING, 1), (FLYING, 2)] {
        let (_, was, is, made) = cast_at(KILL, BEARS.0, gear, ("me", bears), all_of_mine);
        assert_ne!(was, is, "{}", gear.0);
        assert!(made.contains(&is), "{}, {bears}: {is:?}\n{made:?}", gear.0);
    }
}
/// A creature another player takes keeps the Equipment (CR 301.5d), so its bonus.
#[test]
fn a_creature_taken_keeps_its_bonus() {
    for gear in [PLAIN, FLYING] {
        let (_, _, is, made) = cast_at(TAKE, BEARS.0, gear, ("opponent", 1), |net, marking| {
            let mut held = powers_of("me", net, marking);
            held.extend(powers_of("opponent", net, marking));
            held
        });
        assert_eq!(is, [format!("{} x1: 3", BEARS.0)], "the Engine");
        assert!(made.contains(&is), "{}: {made:?}", gear.0);
    }
}

/// Every creature in play, of both players: its card, its power, what is on it.
fn dressed(net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let places = deepdeck_net::kinds::in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        let power = deepdeck_net::kinds::power_of(*side, *kind, info).value(marking);
        let on: Vec<String> = info
            .worn
            .iter()
            .map(|(q, c)| format!("{q}'s {c}"))
            .collect();
        let shown = format!("{side} {} {power} {on:?}", info.card.unwrap_or(*kind));
        held.extend(vec![shown; there as usize]);
    }
    held.sort();
    held
}
/// The same, as the Engine has it.
fn dressed_there(state: &GameState) -> Vec<String> {
    let stats = serde_json::to_value(GameEngine::calculated_permanent_stats(state)).expect("stats");
    let all: Vec<_> = state.players.iter().zip(["me", "opponent"]).collect();
    let mut held = vec![];
    for (player, side) in &all {
        let bears = player.battlefield.iter();
        for card in bears.filter(|c| c.definition.name == BEARS.0) {
            let mut on = vec![];
            for (other, q) in &all {
                let theirs = other.battlefield.iter();
                on.extend(
                    theirs
                        .filter(|c| c.attached_to.as_ref() == Some(&card.instance_id))
                        .map(|c| format!("{q}'s {}", c.definition.name)),
                );
            }
            on.sort();
            let power = &stats[card.instance_id.as_str()]["currentPower"];
            let power = power.as_f64().expect("a power");
            held.push(format!("{side} {} {power} {on:?}", BEARS.0));
        }
    }
    held.sort();
    held
}
/// I equip once in each way the Engine offers: the net has the same ways, each with the same creatures after it, and nothing
/// may be done between an Equipment leaving a creature and its being on the next. `gears`: each, and the Bears it is on;
/// `taken`: the Bears the opponent has. How many moves of the net put an Equipment on a creature.
fn equips(gears: &[(Printed, Option<usize>)], bears: usize, taken: Option<usize>) -> usize {
    let swamps = vec![json!({"definitionId": "Swamp"}); 8];
    let mut mine: Vec<Printed> = gears.iter().map(|(gear, _)| *gear).collect();
    mine.extend(vec![BEARS; bears]);
    mine.extend([SWAMP; 12]);
    let mut yours = vec![SWAMP; 12];
    yours.push(if taken.is_some() { TAKE } else { SWAMP });
    let table = Table::new(&mine, &yours);
    let (mut field, mut theirs) = (vec![at(SWAMP.0, json!({}))], vec![]);
    for n in 0..bears {
        let id = format!("bear {n}");
        if taken == Some(n) {
            theirs.push(at(BEARS.0, json!({"localId": id, "ownerId": "me"})));
        } else {
            field.push(at(BEARS.0, json!({"localId": id})));
        }
    }
    for (n, (gear, on)) in gears.iter().enumerate() {
        let mut fields = json!({"localId": format!("gear {n}")});
        if let Some(on) = on {
            fields["attachedTo"] = json!(format!("bear {on}"));
        }
        field.push(at(gear.0, fields));
    }
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": field, "library": swamps, "manaPool": ["C"]},
        {"playerId": "opponent", "life": 20, "battlefield": theirs, "library": swamps},
    ]});
    let mut expected = BTreeSet::new();
    let mut start = None;
    let (mut way, mut ways) = (0, 1);
    while way < ways {
        let mut asked = 0;
        let mut after = None;
        let _ = table.play(&position, |state, request| {
            let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
            if !mine || !state.stack.is_empty() {
                let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
                return request.options.iter().position(pass).or(Some(0));
            }
            asked += 1;
            if asked > 1 {
                after = Some(dressed_there(state));
                return None;
            }
            let offers = request.options.iter().enumerate();
            let equips: Vec<usize> = offers
                .filter(|(_, o)| {
                    o.kind == ActionKind::ActivateAbility && !targeted(state, o).is_empty()
                })
                .map(|(at, _)| at)
                .collect();
            assert!(!equips.is_empty(), "the Engine offers no way");
            ways = equips.len();
            let read = table.marking(state, "me");
            assert_eq!(dressed(&table.net, &read), dressed_there(state), "as read");
            start = Some(read);
            Some(equips[way])
        });
        expected.insert(after.expect("it resolves"));
        way += 1;
    }
    let start = with_mana(&start.expect("read"));
    let mut made = BTreeSet::new();
    let mut moves = 0;
    for t in table.net.enabled_transitions(&start) {
        if !t.is("activate") {
            continue;
        }
        // of several copies, the one that moves comes off first: then it goes on, and nothing else may be done
        let mut open = vec![table.net.settle(&table.net.fire(&start, &t))];
        let mut choices = vec![];
        while let Some(asked) = open.pop() {
            for to in table.net.enabled_transitions(&asked) {
                assert!(to.is("attach"), "{} while an Equipment moves", to.id);
                if to.told("leaves").is_null() {
                    choices.push((asked.clone(), to));
                } else {
                    open.push(table.net.settle(&table.net.fire(&asked, &to)));
                }
            }
        }
        assert!(!choices.is_empty(), "nowhere to go");
        for (asked, to) in choices {
            moves += usize::from(goes(&to));
            let mut now = table.net.fire(&asked, &to);
            made.insert(dressed(&table.net, &table.net.settle(&now)));
            // each step until it is on is an urgent one: no decision and no trigger comes in between
            for _ in 0..4 {
                let moving = |p: &Sym| p.starts_with("unequip:") || p.starts_with("puton:");
                if !now.iter().any(|(p, v)| v > 0.0 && moving(&p)) {
                    break;
                }
                let next = table.net.enabled_transitions(&now);
                assert!(!next.is_empty(), "{}: it is stuck", to.id);
                let quiet = next.iter().all(|t| t.urgent && t.is("fall"));
                assert!(quiet, "{}: something comes in between", to.id);
                now = table.net.fire(&now, &next[0]);
            }
        }
    }
    // it stays where it is, or two creatures alike change places
    let same = dressed(&table.net, &start);
    made.remove(&same);
    expected.remove(&same);
    assert_eq!(made, expected);
    moves
}
fn goes(t: &Transition) -> bool {
    t.told("attach").text() != "stays"
}
const LONG: Printed = (
    "Long Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +3/+0.\nEquip {1}",
);
const SHORT: Printed = (
    "Short Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1.\nEquip {1}",
);
#[test]
fn it_moves_from_one_bear_to_the_other() {
    assert!(equips(&[(SHORT, Some(0))], 2, None) > 0);
}
#[test]
fn two_of_them_go_on_one_creature_or_on_two() {
    equips(&[(SHORT, None), (LONG, Some(0))], 2, None);
}
#[test]
fn both_on_one_creature_come_off_apart() {
    equips(&[(SHORT, Some(0)), (LONG, Some(0))], 2, None);
}
#[test]
fn two_copies_of_one_are_each_on_their_creature() {
    equips(&[(SHORT, Some(0)), (SHORT, None)], 3, None);
    equips(&[(SHORT, Some(0)), (SHORT, Some(1))], 3, None);
    equips(&[(SHORT, Some(0)), (SHORT, Some(0))], 2, None);
}
#[test]
fn it_leaves_a_creature_the_opponent_took_without_its_bonus() {
    equips(&[(SHORT, Some(0))], 2, Some(0));
}
