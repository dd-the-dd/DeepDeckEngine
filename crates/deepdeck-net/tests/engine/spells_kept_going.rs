//! What goes on after a spell: cards exiled with time counters, copies owed to the next spell, permanents untapped, the mana
//! a countered spell leaves. The same position in the Engine and in the net.

use super::lasting::{idle, option_of};
use super::turn_events::{agrees, card, ends, position, shown, tables};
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

const CAPTURE: Printed = (
    "Plasm Capture",
    "Instant",
    "{G}{G}{U}{U}",
    "",
    "Counter target spell. At the beginning of your next first main phase, add X mana in any combination of colors, where X is that spell's mana value.",
);
const ALARM: Printed = (
    "Raise the Alarm",
    "Instant",
    "{1}{W}",
    "",
    "Create two 1/1 white Soldier creature tokens.",
);
const PERPLEX: Printed = (
    "Perplex",
    "Instant",
    "{1}{U}{B}",
    "",
    "Counter target spell unless its controller discards their hand.\nTransmute {1}{U}{B} ({1}{U}{B}, Discard this card: Search your library for a card with the same mana value as this card, reveal it, put it into your hand, then shuffle. Transmute only as a sorcery.)",
);
const RICOCHET: Printed = (
    "Wild Ricochet",
    "Instant",
    "{2}{R}{R}",
    "",
    "You may choose new targets for target instant or sorcery spell. Then copy that spell. You may choose new targets for the copy.",
);

#[test]
fn a_creature_exiled_with_two_time_counters() {
    for table in tables(&[SUSPEND, BEARS], &[BEARS]) {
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
}

/// Exiled by it, my Bears come back two upkeeps later, cast for free, and may attack at once (CR 702.62a).
#[test]
fn the_exiled_creature_comes_back_with_haste() {
    const BACK: &str = "Grizzly Bears";
    let places = ["bf:me:Grizzly Bears", "new:me:Grizzly Bears", "exile:me"];
    for table in tables(&[SUSPEND, BEARS], &[BEARS]) {
        let mine = json!({"hand": [card("Suspend")], "battlefield": [at(BACK, json!({}))]});
        let place = position("precombatMain", &["U"], [mine, json!({})]);
        let (mut exiled, mut last, mut end) = (false, None, None);
        let mut asked = vec![];
        let _ = table.try_turns(&place, 5, |state, request| {
            let mine = request.player_id == "me";
            let named = |word: &str| request.options.iter().position(|o| o.label.starts_with(word));
            if mine && !exiled {
                exiled = true;
                let own = |o: &LegalAction| {
                    o.kind == ActionKind::CastSpell
                        && o.targets.values().any(|target| {
                            matches!(target, TargetRef::Permanent { instance_id } if name_of(state, instance_id) == BACK)
                        })
                };
                return Some(request.options.iter().position(own).expect("Suspend"));
            }
            if state.turn_number == 6 {
                last = Some(state.clone());
            }
            if state.turn_number == 7 && mine {
                asked.push(request.options.iter().map(|o| o.label.clone()).collect::<Vec<_>>());
                if state.step == GameStep::PrecombatMain && state.stack.is_empty() {
                    end.get_or_insert_with(|| state.clone());
                }
                if let Some(cast) = named("Cast Grizzly Bears without") {
                    return Some(cast);
                }
            }
            Some(idle(request))
        });
        let (last, end) = (last.expect("turn 6"), end.expect("my main phase"));
        let back = [
            "bf:me:Grizzly Bears=1",
            "new:me:Grizzly Bears=0",
            "exile:me=0",
        ];
        assert_eq!(
            shown(&table.marking(&end, "me"), &places),
            back,
            "{asked:?}"
        );
        // the net, from the other player's last turn
        let net = table.net();
        let mut marking = net.resolve_held(&table.marking(&last, "me"));
        assert_eq!(marking.of("suspended:me:Grizzly Bears:1"), 1.0);
        let mut cast = false;
        for _ in 0..20 {
            let ready = net.enabled_transitions(&marking);
            let free = ready
                .iter()
                .find(|t| t.id.starts_with("cast:me:Grizzly Bears@given"));
            let pass = || ready.iter().find(|t| t.is("pass"));
            cast = free.is_some();
            marking = net.resolve_held(&net.fire(&marking, free.or_else(pass).expect("a move")));
            if cast {
                break;
            }
        }
        assert!(cast, "it is cast for free");
        assert_eq!(shown(&marking, &places), back);
    }
}

#[test]
fn the_second_spell_is_copied_and_exiled() {
    for table in tables(&[TAIGAM, WHISPER], &[BEARS]) {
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
}

#[test]
fn the_next_spell_is_copied_x_times() {
    for table in tables(&[THUNDER, WHISPER], &[BEARS]) {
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
                    before = Some(state.clone());
                    option_of(state, request, "Night's Whisper")
                }
                _ => None,
            }
        });
        let before = before.expect("the Thunder resolved");
        let owed = "nextCopied:me:Storm King's Thunder";
        let places = ["hand:me", "life:me", owed];
        let (start, net) = table.whole(|| {
            let (net, start) = (table.net(), table.marking(&before, "me"));
            let moves = net.enabled_transitions(&start);
            let mut moves = moves.iter();
            let cast =
                moves.find(|t| t.is("cast") && t.card.is_some_and(|c| c == "Night's Whisper"));
            let cast = cast.expect("the net casts it");
            (start.of(owed), ends(net, &net.fire(&start, cast), &places))
        });
        assert_eq!(start, 2.0);
        let engine = table.whole(|| shown(&table.marking(&state, "me"), &places));
        // (the spell and two copies)
        let done = [
            "hand:me=6".to_string(),
            "life:me=14".into(),
            format!("{owed}=0"),
        ];
        assert_eq!(engine, done);
        assert_eq!(net, BTreeSet::from([engine]));
        // no Thunder: one spell, no copy
        let alone = position(
            "precombatMain",
            &pool,
            zones(json!([card("Night's Whisper")])),
        );
        let once = agrees(&table, &alone, &["Night's Whisper"], None, &["hand:me"]);
        assert_eq!(once, ["hand:me=2"]);
    }
}

#[test]
fn a_target_untaps() {
    for table in tables(&[REVERSAL, BEARS], &[BEARS]) {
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
}

/// The other player casts a spell of mana value 2; I counter it, or not. From the position once the stack is empty in their
/// turn to my next main phase, in the Engine and in the net: the mana there, and nothing owed any more.
fn mana_left(counterspell: Printed, pool: &[&str]) {
    let name = counterspell.0;
    let (owed, waiting) = (
        format!("drained:me:{name}"),
        format!("trig:me:{name}:drained"),
    );
    let places = ["mana:me", owed.as_str(), waiting.as_str()];
    for table in tables(&[counterspell], &[BEARS]) {
        // (the lands in hand: a player with nothing to play is not asked)
        let mut place = position(
            "precombatMain",
            pool,
            [
                json!({"hand": [card(name), card("Swamp")]}),
                json!({"hand": [card("Grizzly Bears"), card("Swamp")], "manaPool": ["G", "G"]}),
            ],
        );
        place["activePlayerId"] = json!("opponent");
        for countered in [true, false] {
            let (mut answered, mut main, mut second) = (None, None, None);
            let _ = table.try_turns(&place, 2, |state, request| {
                if request.kind != DecisionKind::Priority {
                    return Some(idle(request));
                }
                let mine = request.player_id == "me";
                let empty = state.stack.is_empty();
                if state.active_player == 1 {
                    let name = if mine { name } else { "Grizzly Bears" };
                    let played = (!mine || countered) && empty != mine;
                    let found = option_of(state, request, name).filter(|_| played);
                    if found.is_none() && !mine && empty {
                        answered.get_or_insert_with(|| state.clone());
                    }
                    return Some(found.unwrap_or_else(|| idle(request)));
                }
                if mine && empty && state.step == GameStep::PrecombatMain {
                    main.get_or_insert_with(|| state.clone());
                }
                if mine && empty && state.step == GameStep::PostcombatMain {
                    second.get_or_insert_with(|| state.clone());
                }
                Some(idle(request))
            });
            let mana = if countered { 2 } else { 0 };
            let start = answered.expect("their main phase, the stack empty");
            let main = main.expect("my main phase");
            let second = second.expect("my second main phase");
            assert_eq!(main.players[0].mana_pool.len(), mana, "{name}");
            // (given once: my second main phase has none)
            assert_eq!(second.players[0].mana_pool.len(), 0, "{name}");
            let done = vec![
                format!("mana:me={mana}"),
                format!("{owed}=0"),
                format!("{waiting}=0"),
            ];
            let engine = table.whole(|| shown(&table.marking(&main, "me"), &places));
            assert_eq!(engine, done, "{name}");
            let (owes, left) = table.whole(|| {
                let (net, start) = (table.net(), table.marking(&start, "me"));
                let left = outcomes(net, &start, "phase:me:main1", |marking| {
                    let after = ends(net, marking, &places).into_iter();
                    after.map(|held| held.join(", ")).collect()
                });
                (start.of(&owed), left)
            });
            assert_eq!(owes, mana as f64, "{name}");
            assert_eq!(left, BTreeSet::from([vec![done.join(", ")]]), "{name}");
        }
    }
}
#[test]
fn a_countered_spell_leaves_colourless_mana() {
    mana_left(DRAIN, &["U", "U"]);
}
#[test]
fn a_countered_spell_leaves_mana_of_any_colours() {
    mana_left(CAPTURE, &["G", "G", "U", "U"]);
}

/// The moves that give this mana, once every pass of the builder is done. One colour: all of it at once, with nothing to
/// choose, so an urgent move. Several: a mana at a time, each in the colour chosen. No step ends before.
#[test]
fn the_mana_of_a_countered_spell_in_the_finished_net() {
    for (counterspell, colors, taken) in [(DRAIN, &["C"][..], 3.0), (CAPTURE, &["U", "G"][..], 1.0)]
    {
        let name = counterspell.0;
        let waiting = format!("trig:me:{name}:drained");
        for table in tables(&[counterspell], &[BEARS]) {
            let place = position("precombatMain", &[], [json!({}), json!({})]);
            let state = table.placed(&place);
            table.whole(|| {
                let (net, mut start) = (table.net(), table.marking(&state, "me"));
                start.set(Sym::from(waiting.as_str()), 3.0);
                let front = format!("trigger:me:{name}:drained:");
                let all = net.transitions.all();
                let moves: Vec<_> = all.iter().filter(|t| t.id.starts_with(&front)).collect();
                let ids: BTreeSet<String> = moves.iter().map(|t| t.id.to_string()).collect();
                let wanted = colors.iter().map(|c| format!("{front}{c}"));
                assert_eq!(ids, wanted.collect::<BTreeSet<_>>());
                for t in moves {
                    assert!(t.is("trigger"), "{}", t.id);
                    assert_eq!(t.urgent, colors.len() == 1, "{}", t.id);
                    let from = t.inputs.iter().filter(|(p, _)| *p == *waiting.as_str());
                    let takes: Vec<f64> = from.map(|(_, w)| w.value(&start)).collect();
                    assert_eq!(takes, [taken], "{}", t.id);
                    assert!(net.enabled(&start, t), "{}", t.id);
                }
                let passes = net.enabled_transitions(&start);
                assert!(!passes.iter().any(|t| t.is("pass")), "a step ends before");
                let after = ends(net, &start, &["mana:me", waiting.as_str()]);
                let done = vec!["mana:me=3".to_string(), format!("{waiting}=0")];
                assert_eq!(after, BTreeSet::from([done]));
            });
        }
    }
}

/// A token exiled ceases to exist (CR 111.7): it is in no exile, and nothing of it waits with time counters.
#[test]
fn a_token_exiled_with_time_counters_is_gone() {
    for table in tables(&[SUSPEND, ALARM, BEARS], &[BEARS]) {
        let place = position(
            "precombatMain",
            &["W", "W", "U"],
            [
                json!({"hand": [card("Raise the Alarm"), card("Suspend")]}),
                json!({}),
            ],
        );
        let names = ["Raise the Alarm", "Suspend"];
        let places = [
            "creatures:me",
            "exile:me",
            "suspended:me:Grizzly Bears:2",
            "gy:me",
        ];
        let after = agrees(&table, &place, &names, Some("Soldier Token"), &places);
        assert_eq!(
            after,
            [
                "creatures:me=1",
                "exile:me=0",
                "suspended:me:Grizzly Bears:2=0",
                "gy:me=2"
            ]
        );
    }
}

/// What the net does not play of a card is told, with the rule it is in.
#[test]
fn what_is_not_played_is_told() {
    for (card, parts) in [
        (PERPLEX, &["tryPayCost:discardHand@rules[0]"][..]),
        (
            RICOCHET,
            &[
                "changeTargets@rules[0]",
                "copyStackItem:theirSpell@rules[0]",
            ][..],
        ),
        (super::turn_events::SURGE, &["keyword:foretell@"][..]),
    ] {
        for table in tables(&[card], &[BEARS]) {
            let told = table.net.unread.get(&Sym::new(card.0));
            let told: Vec<String> = told.into_iter().flatten().map(|t| t.to_string()).collect();
            for part in parts {
                let said = told.iter().any(|t| t.starts_with(part));
                assert!(said, "{}: {part} in {told:?}", card.0);
            }
        }
    }
}

/// "Unless its controller discards their hand" is asked, and is no number of mana.
#[test]
fn a_cost_that_is_no_mana_is_asked_without_a_number() {
    for table in tables(&[PERPLEX], &[BEARS]) {
        let asked = table.net.asks.get(&Sym::new("cast:me:Perplex"));
        let asked = asked.expect("it asks for something");
        assert_eq!(asked.len(), 1);
        assert!(asked[0].amount.is_none());
    }
}

/// A deck with none of these cards has none of their places nor moves. (That its whole net is the one it had, order
/// included: `net_prints`, run before and after the change.)
#[test]
fn a_deck_without_them_has_nothing_of_theirs() {
    let theirs = [
        "castThisTurn:",
        "castFromHand:",
        "discardedAtTurn:",
        "declaring:",
        "nextCopied:",
        "drained:",
        "setAside",
        "suspended:",
        "suspendDue:",
        "untapChosen:",
    ];
    for table in tables(&[BEARS, WHISPER, ALARM], &[BEARS, WHISPER]) {
        let net = table.net;
        for front in theirs {
            assert!(net.places_from(front).is_empty(), "{front}");
            let moves = net.transitions.ids();
            assert!(!moves.iter().any(|id| id.starts_with(front)), "{front}");
        }
        // (what is said of the two decks, and of no card, is in brackets)
        let mut unread = net.unread.keys();
        assert!(unread.all(|name| name.starts_with('(')), "{:?}", net.unread);
    }
}
