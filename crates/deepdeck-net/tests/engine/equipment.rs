//! An Equipment on a creature that gains protection from its quality becomes unattached and stays (CR 702.16c, 704.5n), and
//! the creature is itself again once the turn is over.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::sym;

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
        if gear.0 == PLAIN.0 && bears > 1 {
            // which of the two wears it is not known: nothing falls, and the net says so
            assert!(!fell, "{}", t.id);
            assert!(
                table
                    .net
                    .unclassified
                    .contains_key(&Sym::from("protection:equipmentOnOneOfSeveral"))
            );
        } else if fell {
            assert_eq!(
                creatures(&after),
                creatures(&table.marking(&shown[0].0, "me")),
                "{}",
                t.id
            );
            tried += 1;
        }
    }
    assert!(
        tried > 0 || gear.0 == PLAIN.0 && bears > 1,
        "it falls in no move of the net"
    );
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
fn it_is_not_known_which_of_two_wears_one_that_gives_none() {
    told(PLAIN, 2);
}

/// The power of each of my creatures in play, by its card.
fn powers(net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let places = deepdeck_net::kinds::in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        if *side == *"me" && there > 0.0 {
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
    let table = Table::new(&[BEARS, ELF, BLADE, SWAMP], &[SWAMP]);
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
