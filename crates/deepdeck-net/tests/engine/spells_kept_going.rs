//! What goes on after a spell: cards exiled with time counters, copies owed to the next spell, permanents untapped, the mana
//! a countered spell leaves. The same position in the Engine and in the net.

use super::lasting::{deck, idle, option_of};
use super::turn_events::{agrees, card, ends, position};
use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const WHISPER: Printed = (
    "Night's Whisper",
    "Sorcery",
    "{1}{B}",
    "",
    "You draw two cards and you lose 2 life.",
);
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SUSPEND: Printed = (
    "Suspend",
    "Instant",
    "{U}",
    "",
    "Exile target creature and put two time counters on it. If it doesn't have suspend, it gains suspend. (At the beginning of its owner's upkeep, they remove a time counter. When the last is removed, they may play it without paying its mana cost. If it's a creature, it has haste.)",
);
const TAIGAM: Printed = (
    "Taigam, Master Opportunist",
    "Legendary Creature — Human Monk",
    "{1}{U}",
    "2/2",
    "Flurry — Whenever you cast your second spell each turn, copy it, then exile the spell you cast with four time counters on it. If it doesn't have suspend, it gains suspend. (At the beginning of its owner's upkeep, they remove a time counter. When the last is removed, they may play it without paying its mana cost. If it's a creature, it has haste.)",
);
const THUNDER: Printed = (
    "Storm King's Thunder",
    "Instant",
    "{X}{R}{R}{R}",
    "",
    "When you next cast an instant or sorcery spell this turn, copy that spell X times. You may choose new targets for the copies.",
);
const REVERSAL: Printed = (
    "Katara's Reversal",
    "Instant",
    "{2}{U}{U}",
    "",
    "Counter up to four target spells and/or abilities.\nUntap up to four target artifacts and/or creatures.",
);
const DRAIN: Printed = (
    "Mana Drain",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell. At the beginning of your next main phase, add an amount of {C} equal to that spell's mana value.",
);

#[test]
fn a_creature_exiled_with_two_time_counters() {
    let table = Table::new(&deck(&[SUSPEND, BEARS]), &deck(&[BEARS]));
    let bears = || json!([at("Grizzly Bears", json!({}))]);
    let hand = json!([card("Suspend")]);
    for (side, zones) in [
        (
            "opponent",
            [json!({"hand": hand}), json!({"battlefield": bears()})],
        ),
        (
            "me",
            [json!({"hand": hand, "battlefield": bears()}), json!({})],
        ),
    ] {
        let place = position("precombatMain", &["U"], zones);
        let places = [
            format!("creatures:{side}"),
            format!("exile:{side}"),
            format!("suspended:{side}:Grizzly Bears:2"),
        ];
        let places: Vec<&str> = places.iter().map(String::as_str).collect();
        let after = agrees(&table, &place, &["Suspend"], Some("Grizzly Bears"), &places);
        let counts: Vec<&str> = after.iter().filter_map(|p| p.rsplit('=').next()).collect();
        assert_eq!(counts, ["0", "1", "1"], "{side}");
    }
}

#[test]
fn the_second_spell_is_copied_and_exiled() {
    let table = Table::new(&deck(&[TAIGAM, WHISPER]), &deck(&[BEARS]));
    let place = position(
        "precombatMain",
        &["B", "B", "B", "B"],
        [
            json!({"hand": [card("Night's Whisper"), card("Night's Whisper")],
                   "battlefield": [at("Taigam, Master Opportunist", json!({}))]}),
            json!({}),
        ],
    );
    let timed = "suspended:me:Night's Whisper:4";
    let places = ["hand:me", "gy:me", "exile:me", timed];
    let after = |names: &[&str]| agrees(&table, &place, names, None, &places);
    // (the first one: a spell like any other)
    assert_eq!(
        after(&["Night's Whisper"]),
        [
            "hand:me=3".to_string(),
            "gy:me=1".into(),
            "exile:me=0".into(),
            format!("{timed}=0")
        ]
    );
    assert_eq!(
        after(&["Night's Whisper", "Night's Whisper"]),
        [
            "hand:me=4".to_string(),
            "gy:me=1".into(),
            "exile:me=1".into(),
            format!("{timed}=1")
        ]
    );
}

#[test]
fn the_next_spell_is_copied_x_times() {
    let table = Table::new(&deck(&[THUNDER, WHISPER]), &deck(&[BEARS]));
    let zones = |hand: Value| [json!({"hand": hand}), json!({})];
    let pool = ["R", "R", "R", "R", "R", "B", "B", "B", "B"];
    let both = json!([card("Storm King's Thunder"), card("Night's Whisper")]);
    let place = position("precombatMain", &pool, zones(both));
    let mut played = 0;
    let mut before = None;
    let (state, _) = table.play(&place, |state, request| {
        let free = request.player_id == "me"
            && request.kind == DecisionKind::Priority
            && state.stack.is_empty();
        if !free {
            return Some(idle(request));
        }
        played += 1;
        match played {
            1 => request.options.iter().position(|o| {
                o.kind == ActionKind::CastSpell && o.decisions.get("xValue") == Some(&json!(2))
            }),
            2 => {
                before = Some(table.marking(state, "me"));
                option_of(state, request, "Night's Whisper")
            }
            _ => None,
        }
    });
    let before = before.expect("the Thunder resolved");
    assert_eq!(before.of("nextCopied:me:Storm King's Thunder"), 2.0);
    let places = ["hand:me", "lifeLost:me"];
    let moves = table.net.enabled_transitions(&before);
    let mut moves = moves.iter();
    let cast = moves.find(|t| t.is("cast") && t.card.is_some_and(|c| c == "Night's Whisper"));
    let cast = cast.expect("the net casts it");
    let after = table.net.fire(&before, cast);
    assert_eq!(after.of("nextCopied:me:Storm King's Thunder"), 0.0);
    let engine = held(&table.marking(&state, "me"), &places);
    assert_eq!(engine[0], "hand:me=6", "the spell and two copies");
    assert_eq!(ends(table.net, &after, &places), BTreeSet::from([engine]));
    // no Thunder: one spell, no copy
    let alone = position(
        "precombatMain",
        &pool,
        zones(json!([card("Night's Whisper")])),
    );
    let once = agrees(&table, &alone, &["Night's Whisper"], None, &["hand:me"]);
    assert_eq!(once, ["hand:me=2"]);
}

#[test]
fn a_target_untaps() {
    let table = Table::new(&deck(&[REVERSAL, BEARS]), &deck(&[BEARS]));
    let places = ["bf:me:Grizzly Bears", "tapped:me:Grizzly Bears"];
    for tapped in [true, false] {
        let bears = at("Grizzly Bears", json!({"tapped": tapped}));
        let place = position(
            "precombatMain",
            &["U", "U", "U", "U"],
            [
                json!({"hand": [card("Katara's Reversal")], "battlefield": [bears]}),
                json!({}),
            ],
        );
        let target = Some("Grizzly Bears");
        let after = agrees(&table, &place, &["Katara's Reversal"], target, &places);
        // (one that is untapped stays so)
        assert_eq!(
            after,
            ["bf:me:Grizzly Bears=1", "tapped:me:Grizzly Bears=0"]
        );
    }
}

#[test]
fn a_countered_spell_leaves_its_mana() {
    let table = Table::new(&deck(&[DRAIN]), &deck(&[BEARS]));
    let mut place = position(
        "precombatMain",
        &["U", "U"],
        [
            json!({"hand": [card("Mana Drain")]}),
            json!({"hand": [card("Grizzly Bears")], "manaPool": ["G", "G"]}),
        ],
    );
    place["activePlayerId"] = json!("opponent");
    for countered in [true, false] {
        let (mut upkeep, mut main) = (None, None);
        let _ = table.try_turns(&place, 2, |state, request| {
            if request.kind != DecisionKind::Priority {
                return Some(idle(request));
            }
            let mine = request.player_id == "me";
            if state.active_player == 1 {
                let name = if mine { "Mana Drain" } else { "Grizzly Bears" };
                let played = (!mine || countered) && state.stack.is_empty() != mine;
                let found = option_of(state, request, name).filter(|_| played);
                return Some(found.unwrap_or_else(|| idle(request)));
            }
            if mine && state.step == GameStep::Upkeep {
                upkeep = Some(table.marking(state, "me"));
            }
            if mine && state.step == GameStep::PrecombatMain && state.stack.is_empty() {
                main.get_or_insert_with(|| table.marking(state, "me").of("mana:me:C"));
            }
            Some(idle(request))
        });
        let mana = if countered { 2.0 } else { 0.0 };
        assert_eq!(main.expect("my main phase"), mana);
        let upkeep = upkeep.expect("my upkeep");
        assert_eq!(upkeep.of("drained:me:Mana Drain"), mana);
        let left = outcomes(table.net, &upkeep, "phase:me:main1", |marking| {
            let after = ends(table.net, marking, &["mana:me:C"]);
            after.into_iter().flatten().collect()
        });
        assert_eq!(left, BTreeSet::from([vec![format!("mana:me:C={mana}")]]));
    }
}
