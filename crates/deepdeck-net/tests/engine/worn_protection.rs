//! The protection an Equipment or an Aura gives lasts as long as it is worn, and is not the one a creature was given until end
//! of turn (CR 702.16, 611.3): the same moves in the Engine and in the net, and what each creature is protected from after them.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::kinds::{in_play_places, protected_colors};
use deepdeck_net::sym;
use std::io::Write;

const GIVER: Printed = (
    "Giver of Runes",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
);
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const ELF: Printed = (
    "Quiet Elf",
    "Creature — Elf",
    "{G}",
    "1/1",
    "{T}: You gain 1 life.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BLADE: Printed = (
    "Warding Blade",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1 and has protection from red and from blue.\nEquip {1}",
);
const VEIL: Printed = (
    "Warding Veil",
    "Enchantment — Aura",
    "{G}",
    "",
    "Enchant creature\nEnchanted creature gets +1/+1 and has protection from red.",
);

/// What I do: a card's ability, on this creature of mine, the colour chosen.
struct Act(&'static str, &'static str, Option<&'static str>);

/// Each of my creatures, and the letters it is protected from.
fn protections(net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let card = info.card.unwrap_or(*kind);
        if *side != *"me" || ![BEARS.0, ELF.0].contains(&card.as_str()) {
            continue;
        }
        let places = in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        let letters: String = protected_colors(info.keywords.iter()).iter().collect();
        held.extend(vec![format!("{card}: {letters}"); there as usize]);
    }
    held.sort();
    held
}
/// Where my creatures and the Blade are, in a marking.
fn stands(marking: &Marking) -> Vec<String> {
    let zones = [
        "bf:me:Grizzly",
        "tapped:me:Grizzly",
        "bf:me:Quiet",
        "tapped:me:Quiet",
        "loose:me",
        "carry:me",
        "enchants:me",
    ];
    let mut held: Vec<String> = marking
        .iter()
        .filter(|(p, v)| *v != 0.0 && zones.iter().any(|z| p.starts_with(z)))
        .map(|(p, v)| format!("{p}={v}"))
        .collect();
    held.sort();
    held
}

/// These attachments on the Bears, then what I do, then the rest of the turn: after each, the creatures of the net's move are
/// those read of the Engine's game, protected as `expected` says; the last is the opponent's turn.
fn follow(worn: &[Printed], acts: &[Act], expected: &[&[&str]]) {
    let mut mine = vec![GIVER, BEARS, ELF, BLADE, VEIL];
    mine.extend([SWAMP; 10]);
    let table = Table::new(&mine, &[SWAMP; 10]);
    let mut field = vec![
        at(GIVER.0, json!({})),
        at(BEARS.0, json!({})),
        at(ELF.0, json!({})),
        at(SWAMP.0, json!({})),
    ];
    field.extend(
        worn.iter()
            .map(|card| at(card.0, json!({"attachedTo": BEARS.0}))),
    );
    let library = vec![json!({"definitionId": "Swamp"}); 8];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": field, "library": library},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let quiet = [
        ActionKind::PassPriority,
        ActionKind::FinishAttackers,
        ActionKind::FinishBlockers,
    ];
    // before each thing I do, after the last, and in the opponent's turn
    let mut shown: Vec<GameState> = vec![];
    let mut colour = None;
    let _ = table.play_turns(&position, 2, |state, request| {
        let passes = request.options.iter().position(|o| quiet.contains(&o.kind));
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine {
            let chosen = colour.and_then(|word| {
                let word = format!("\"{word}\"");
                let mut options = request.options.iter();
                options.position(|o| serde_json::to_string(o).expect("an option").contains(&word))
            });
            return passes.or(chosen).or(Some(0));
        }
        if !state.stack.is_empty() {
            return passes;
        }
        if state.turn_number == 4 {
            shown.push(state.clone());
            return None;
        }
        if shown.len() > acts.len() {
            return passes;
        }
        shown.push(state.clone());
        let Some(Act(card, on, word)) = acts.get(shown.len() - 1) else {
            return passes;
        };
        colour = *word;
        let act = request.options.iter().position(|o| {
            let id = o.card_instance_id.as_ref();
            o.kind == ActionKind::ActivateAbility
                && id.is_some_and(|id| name_of(state, id) == *card)
                && targeted(state, o).iter().any(|t| t == on)
        });
        Some(act.unwrap_or_else(|| panic!("the Engine does not offer {card} on {on}")))
    });
    assert_eq!(shown.len(), acts.len() + 2);
    let read: Vec<Marking> = shown.iter().map(|s| table.marking(s, "me")).collect();
    for (at, (marking, expected)) in read.iter().zip(expected).enumerate() {
        let held = protections(&table.net, marking);
        assert_eq!(held, *expected, "read, {at}: {:?}", stands(marking));
    }
    for (at, Act(card, on, word)) in acts.iter().enumerate() {
        let start = with_mana(&read[at]);
        let after = stands(&read[at + 1]);
        let mut made = vec![];
        for t in table.net.enabled_transitions(&start) {
            let chosen = word.is_none_or(|word| {
                let letter = match word {
                    "white" => "W",
                    "blue" => "U",
                    "red" => "R",
                    _ => "C",
                };
                *t.told("grant") == *format!("protection:{letter}")
            });
            if !t.is("activate") || t.card != Some(Sym::from(*card)) || !chosen {
                continue;
            }
            let there = table.net.settle(&table.net.fire(&start, &t));
            let attaches = table.net.enabled_transitions(&there);
            let attaches: Vec<_> = attaches.iter().filter(|t| t.is("attach")).collect();
            made.extend(
                attaches
                    .iter()
                    .map(|t| stands(&table.net.settle(&table.net.fire(&there, t)))),
            );
            if attaches.is_empty() {
                made.push(stands(&there));
            }
        }
        assert!(
            made.contains(&after),
            "{card} on {on}: none of {made:#?} is {after:#?}"
        );
    }
    // the turn is over
    let mut marking = read[acts.len()].clone();
    for _ in 0..40 {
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
        protections(&table.net, &marking),
        *expected[acts.len() + 1],
        "after the turn: {:?}",
        stands(&marking)
    );
}

#[test]
fn it_lasts_after_the_turn() {
    let both = ["Grizzly Bears: UR", "Quiet Elf: "];
    follow(&[BLADE], &[], &[&both, &both]);
}
#[test]
fn an_aura_gives_it_too() {
    let red = ["Grizzly Bears: R", "Quiet Elf: "];
    follow(&[VEIL], &[], &[&red, &red]);
}
/// Given what it has of the Blade, it has it once more until end of turn, and no longer.
#[test]
fn the_same_colour_given_ends_and_the_worn_one_stays() {
    let both = ["Grizzly Bears: UR", "Quiet Elf: "];
    let give = Act(GIVER.0, BEARS.0, Some("blue"));
    follow(&[BLADE], &[give], &[&both, &both, &both]);
}
#[test]
fn the_same_colour_given_stays_as_the_blade_leaves() {
    follow(
        &[BLADE],
        &[
            Act(GIVER.0, BEARS.0, Some("blue")),
            Act(BLADE.0, ELF.0, None),
        ],
        &[
            &["Grizzly Bears: UR", "Quiet Elf: "],
            &["Grizzly Bears: UR", "Quiet Elf: "],
            &["Grizzly Bears: U", "Quiet Elf: UR"],
            &["Grizzly Bears: ", "Quiet Elf: UR"],
        ],
    );
}
#[test]
fn another_colour_given_stays_as_the_blade_leaves() {
    follow(
        &[BLADE],
        &[
            Act(GIVER.0, BEARS.0, Some("white")),
            Act(BLADE.0, ELF.0, None),
        ],
        &[
            &["Grizzly Bears: UR", "Quiet Elf: "],
            &["Grizzly Bears: WUR", "Quiet Elf: "],
            &["Grizzly Bears: W", "Quiet Elf: UR"],
            &["Grizzly Bears: ", "Quiet Elf: UR"],
        ],
    );
}
/// Protected from colourless it wears the Blade no more, whose colours go with it.
#[test]
fn the_blade_falls_with_its_colours() {
    follow(
        &[BLADE],
        &[Act(GIVER.0, BEARS.0, Some("colorless"))],
        &[
            &["Grizzly Bears: UR", "Quiet Elf: "],
            &["Grizzly Bears: C", "Quiet Elf: "],
            &["Grizzly Bears: ", "Quiet Elf: "],
        ],
    );
}
#[test]
fn of_two_that_give_red_one_leaves() {
    follow(
        &[BLADE, VEIL],
        &[Act(BLADE.0, ELF.0, None)],
        &[
            &["Grizzly Bears: UR", "Quiet Elf: "],
            &["Grizzly Bears: R", "Quiet Elf: UR"],
            &["Grizzly Bears: R", "Quiet Elf: UR"],
        ],
    );
}
/// A creature with the Blade does what it did without: its own ability is still there.
#[test]
fn its_wearer_keeps_its_own_ability() {
    let mut mine = vec![ELF, BLADE];
    mine.extend([SWAMP; 10]);
    let table = Table::new(&mine, &[SWAMP; 10]);
    let field = [
        at(ELF.0, json!({})),
        at(BLADE.0, json!({"attachedTo": ELF.0})),
    ];
    let library = vec![json!({"definitionId": "Swamp"}); 8];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": field, "library": library},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let (state, request) = table.play(&position, |_, _| None);
    let marking = table.marking(&state, "me");
    assert_eq!(
        allowed(&table.net, &marking),
        offered(&state, &request),
        "{:#?}",
        lacking(&table.net, &marking, "activate:me:Quiet Elf")
    );
}
/// A static ability with a colour the net does not read says so; one it reads does not.
#[test]
fn what_is_not_read_is_said() {
    const WALL: Printed = (
        "Creature Charm",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature has protection from creatures.\nEquip {1}",
    );
    for (gear, said) in [(BLADE, false), (VEIL, false), (WALL, true)] {
        let table = Table::new(&[BEARS, gear, SWAMP], &[SWAMP]);
        let key = Sym::from("modifier:grantProtection");
        assert_eq!(
            table.net.unclassified.contains_key(&key),
            said,
            "{}",
            gear.0
        );
    }
}
/// The moves and places these protections cost, against the same cards that give none (read in the log).
#[test]
fn the_size_of_the_net() {
    const PLAIN: Printed = (
        "Plain Blade",
        "Artifact — Equipment",
        "{1}",
        "",
        "Equipped creature gets +1/+1.\nEquip {1}",
    );
    let size = |gear: Printed| {
        let table = Table::new(&[GIVER, BEARS, ELF, gear, SWAMP], &[BEARS, SWAMP]);
        let kinds = table.net.kinds.len();
        let (moves, places) = (table.net.transitions.len(), table.net.places.len());
        (moves, places, kinds, sym!("{}", gear.0))
    };
    let sizes = [PLAIN, BLADE, VEIL].map(size);
    let _ = writeln!(std::io::stderr(), "WORN: moves, places, kinds {sizes:?}");
}
