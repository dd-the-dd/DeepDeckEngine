//! A creature given other colours until end of turn (CR 105.3, 613.7): what may target it, block it and hurt it then, with
//! protections given before and after, in a block, under an Aura, and once the turn is over. The Engine and both nets.

use super::*;

const RUNECLAW: Printed = ("Runeclaw Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const SENTINEL: Printed = (
    "Sentinel",
    "Artifact Creature — Golem",
    "{3}",
    "2/2",
    "Protection from red",
);
const FROG: Printed = (
    "Turn to Frog",
    "Instant",
    "{1}{U}",
    "",
    "Until end of turn, target creature loses all abilities and becomes a blue Frog with base power and toughness 1/1.",
);
const CERULEAN: Printed = (
    "Cerulean Wisps",
    "Instant",
    "{U}",
    "",
    "Target creature becomes blue until end of turn. Untap that creature.\nDraw a card.",
);
const DYE: Printed = (
    "Dye",
    "Instant",
    "{U}",
    "",
    "Target creature becomes blue until end of turn.",
);
const STAIN: Printed = (
    "Stain",
    "Instant",
    "{B}",
    "",
    "Target creature becomes black in addition to its other colors until end of turn.",
);
/// Free spells that tell a colour: what they may target is not of it.
const NOT_BLACK: Printed = (
    "Not Black",
    "Instant",
    "{0}",
    "",
    "Destroy target nonblack creature.",
);
const NOT_BLUE: Printed = (
    "Not Blue",
    "Instant",
    "{0}",
    "",
    "Destroy target nonblue creature.",
);
const NOT_RED: Printed = (
    "Not Red",
    "Instant",
    "{0}",
    "",
    "Destroy target nonred creature.",
);

fn pairs() -> Vec<Pair> {
    let (bear, ogre, runeclaw) = (BEAR.0, OGRE.0, RUNECLAW.0);
    let me = |on, word| give("me", on, word);
    let mine = |card: Printed, on| cast("me", card, Some(on));
    let theirs = |card: Printed, on| cast("opponent", card, Some(on));
    // (the Ogre is another target: the Engine passes for a player who can do nothing)
    let calm = |pool: &'static [&'static str], hand: &'static [&'static str]| Scene {
        pool: [pool, &[]],
        hand: [hand, &[]],
        ..main_phase(vec![there(BEAR)], vec![there(OGRE)])
    };
    // my Bear attacks, Giver beside it; the other player has a red creature and spells that change its colour
    let red_blocker = || Scene {
        pool: [&[], &["U", "B"]],
        hand: [&[], &["Dye", "Stain"]],
        ..attack(vec![attacks(BEAR), there(GIVING)], vec![there(OGRE)])
    };
    let blocked = |by: Printed| Scene {
        step: "declareBlockers",
        pool: [&["R"], &["R"]],
        hand: [&["Crimson Wisps", "Not Black"], &["Crimson Wisps"]],
        ..attack(
            vec![attacks(BEAR), there(GIVING)],
            vec![at(by.0, json!({"blocking": BEAR.0}))],
        )
    };
    let strong = || Scene {
        pool: [&["R"], &[]],
        hand: [&["Crimson Wisps", "Not Black"], &[]],
        ..main_phase(vec![there(GIVING), there(BEAR), on(STRENGTH, BEAR)], vec![])
    };
    let twins = || Scene {
        pool: [&["B"], &[]],
        hand: [&["Stain", "Not Black"], &[]],
        ..main_phase(
            vec![],
            vec![
                there(RUNECLAW),
                at(RUNECLAW.0, json!({"localId": "the other"})),
            ],
        )
    };
    let fresh = || Scene {
        pool: [&["R"], &[]],
        hand: [&["Crimson Wisps", "Not Red"], &[]],
        ..main_phase(
            vec![there(BEAR), at(OGRE.0, json!({"enteredThisTurn": true}))],
            vec![],
        )
    };
    use What::*;
    vec![
        Pair {
            decks: [&[BEAR, DYE, STAIN, NOT_BLACK], &[OGRE]],
            asks: vec![
                (
                    "black besides green",
                    calm(&["B"], &["Stain", "Not Black"]),
                    vec![mine(STAIN, bear)],
                    Casts(bear),
                    "[]",
                ),
                (
                    "black besides green, the turn after",
                    calm(&["B"], &["Stain", "Not Black"]),
                    vec![mine(STAIN, bear)],
                    Later(bear),
                    "[\"Not Black\"]",
                ),
                (
                    "black besides green, then blue: the latest one wins",
                    calm(&["B", "U"], &["Stain", "Dye", "Not Black"]),
                    vec![mine(STAIN, bear), mine(DYE, bear)],
                    Casts(bear),
                    "[\"Not Black\"]",
                ),
                (
                    "blue, then black besides",
                    calm(&["B", "U"], &["Stain", "Dye", "Not Black"]),
                    vec![mine(DYE, bear), mine(STAIN, bear)],
                    Casts(bear),
                    "[]",
                ),
            ],
        },
        Pair {
            decks: [&[BEAR, WISPS, NOT_RED], &[OGRE]],
            asks: vec![
                (
                    "red until end of turn",
                    calm(&["R"], &["Crimson Wisps", "Not Red"]),
                    vec![mine(WISPS, bear)],
                    Casts(bear),
                    "[]",
                ),
                (
                    "red until end of turn, the turn after",
                    calm(&["R"], &["Crimson Wisps", "Not Red"]),
                    vec![mine(WISPS, bear)],
                    Later(bear),
                    "[\"Not Red\"]",
                ),
                (
                    "a red creature made red gains haste",
                    fresh(),
                    vec![mine(WISPS, ogre)],
                    Attackers,
                    "[\"Gray Ogre\", \"Grizzly Bears\"]",
                ),
                (
                    "a red creature made red, the card is drawn",
                    fresh(),
                    vec![mine(WISPS, ogre)],
                    Hand,
                    "2",
                ),
            ],
        },
        Pair {
            decks: [&[BEAR, FROG, NOT_BLUE], &[OGRE]],
            asks: vec![
                (
                    "Turn to Frog makes it blue",
                    calm(&["U", "C"], &["Turn to Frog", "Not Blue"]),
                    vec![mine(FROG, bear)],
                    Casts(bear),
                    "[]",
                ),
                (
                    "Turn to Frog, the turn after",
                    calm(&["U", "C"], &["Turn to Frog", "Not Blue"]),
                    vec![mine(FROG, bear)],
                    Later(bear),
                    "[\"Not Blue\"]",
                ),
            ],
        },
        Pair {
            decks: [&[KITE, FROG], &[OGRE]],
            asks: vec![(
                "Turn to Frog takes flying away",
                Scene {
                    pool: [&["U", "C"], &[]],
                    hand: [&["Turn to Frog"], &[]],
                    ..attack(vec![attacks(KITE)], vec![there(OGRE)])
                },
                vec![mine(FROG, KITE.0)],
                Blockers,
                "[\"Gray Ogre\"]",
            )],
        },
        Pair {
            decks: [&[GIVING, BEAR], &[OGRE, DYE, STAIN]],
            asks: vec![
                (
                    "red given, then the red blocker made blue",
                    red_blocker(),
                    vec![me(bear, "red"), theirs(DYE, ogre)],
                    Blockers,
                    "[\"Gray Ogre\"]",
                ),
                (
                    "the red blocker made blue, then red given",
                    red_blocker(),
                    vec![theirs(DYE, ogre), me(bear, "red")],
                    Blockers,
                    "[\"Gray Ogre\"]",
                ),
                (
                    "red given, then the red blocker made black besides",
                    red_blocker(),
                    vec![me(bear, "red"), theirs(STAIN, ogre)],
                    Blockers,
                    "[]",
                ),
                (
                    "black given, then the red blocker made black besides",
                    red_blocker(),
                    vec![me(bear, "black"), theirs(STAIN, ogre)],
                    Blockers,
                    "[]",
                ),
            ],
        },
        Pair {
            decks: [
                &[GIVING, BEAR, WISPS, NOT_BLACK],
                &[RUNECLAW, SENTINEL, WISPS],
            ],
            asks: vec![
                (
                    "red given, then the creature that blocks it made red",
                    blocked(RUNECLAW),
                    vec![me(bear, "red"), theirs(WISPS, runeclaw)],
                    Fought,
                    "0 2",
                ),
                (
                    "green given, then the creature that blocks it made red",
                    blocked(RUNECLAW),
                    vec![me(bear, "green"), theirs(WISPS, runeclaw)],
                    Fought,
                    "1 2",
                ),
                (
                    "a blocked creature made red, its blocker protected from red",
                    blocked(SENTINEL),
                    vec![mine(WISPS, bear)],
                    Fought,
                    "2 0",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR, STRENGTH, WISPS, NOT_BLACK], &[OGRE]],
            asks: vec![
                (
                    "a creature that wears an Aura made red",
                    strong(),
                    vec![mine(WISPS, bear)],
                    Graves,
                    "1 0",
                ),
                (
                    "a creature that wears a black Aura made red, black given",
                    strong(),
                    vec![mine(WISPS, bear), me(bear, "black")],
                    Graves,
                    "2 0",
                ),
            ],
        },
        Pair {
            decks: [&[STAIN, NOT_BLACK], &[RUNECLAW]],
            asks: vec![(
                "one of two alike made black",
                twins(),
                vec![mine(STAIN, runeclaw)],
                Casts(runeclaw),
                "[\"Not Black\"]",
            )],
        },
    ]
}

#[test]
fn a_creature_given_other_colours_is_as_the_engine_plays_it() {
    ask_around(Form::Agent, pairs());
}
#[test]
fn a_creature_given_other_colours_is_the_same_in_the_compact_net() {
    ask_around(Form::Compact, pairs());
}

fn table(form: Form, mine: &[Printed], theirs: &[Printed]) -> Case {
    Case {
        word: "",
        letter: ' ',
        other: ' ',
        printed: false,
        table: Table::formed(form, mine, theirs),
    }
}
/// The battlefield places of these creatures, and what is in them.
fn seats(case: &Case, marking: &Marking, card: Printed) -> Vec<(Sym, f64)> {
    let net = case.table.net();
    let mut held: Vec<(Sym, f64)> = (net.kinds.iter())
        .filter(|(_, info)| info.card.is_some_and(|name| name == *card.0))
        .flat_map(|((side, kind), _)| in_play_places(net, *side, *kind))
        .map(|place| (place, marking.at(place)))
        .filter(|(_, n)| *n > 0.0)
        .collect();
    held.sort_by_key(|(place, _)| *place);
    held.dedup();
    held
}

/// The creature is in one kind, whichever of the colour and the protection came first, and read from the Engine too.
#[test]
fn a_colour_and_a_protection_make_one_kind_in_any_order() {
    let scene = Scene {
        pool: [&["R"], &[]],
        hand: [&["Crimson Wisps"], &[]],
        ..main_phase(vec![there(GIVING), there(BEAR)], vec![there(OGRE)])
    };
    let decks: [&[Printed]; 2] = [&[GIVING, BEAR, WISPS], &[OGRE]];
    let position = scene.position(decks);
    let (red, green) = (cast("me", WISPS, Some(BEAR.0)), give("me", BEAR.0, "green"));
    for form in [Form::Agent, Form::Compact] {
        let case = table(form, decks[0], decks[1]);
        let one_way = case.table.whole(|| {
            let start = case.table.marking(&case.table.placed(&position), "me");
            let played = |acts: &[Act]| {
                let after = net_plays(&case, start.clone(), acts);
                seats(&case, &after, BEAR)
            };
            let (first, second) = (played(&[red, green]), played(&[green, red]));
            assert_eq!(first, second, "{form:?}");
            first
        });
        assert_eq!(one_way.len(), 1, "{form:?}: {one_way:?}");
        let name = one_way[0].0;
        assert!(
            name.contains("+coloured:R+protection:G"),
            "{form:?}: {name}"
        );
    }
}

#[test]
fn one_of_two_like_creatures_changes() {
    for form in [Form::Agent, Form::Compact] {
        let case = table(form, &[STAIN; 4], &[RUNECLAW; 4]);
        let two = vec![
            there(RUNECLAW),
            at(RUNECLAW.0, json!({"localId": "the other"})),
        ];
        let scene = Scene {
            pool: [&["B"], &[]],
            hand: [&["Stain"], &[]],
            ..main_phase(vec![], two)
        };
        let position = scene.position([&[STAIN], &[RUNECLAW]]);
        let start = case.table.marking(&case.table.placed(&position), "me");
        let stained = net_plays(&case, start, &[cast("me", STAIN, Some(RUNECLAW.0))]);
        let held = seats(&case, &stained, RUNECLAW);
        let counts: Vec<f64> = held.iter().map(|(_, n)| *n).collect();
        assert_eq!(counts, [1.0, 1.0], "{form:?}: {held:?}");
    }
}

/// Protection from red given in response: the red spell has no legal target left and does nothing, no card is drawn (CR
/// 608.2b).
#[test]
fn a_protection_in_response_stops_the_whole_spell() {
    let decks: [&[Printed]; 2] = [&[OGRE, WISPS], &[GIVING, BEAR]];
    let scene = Scene {
        pool: [&["R"], &[]],
        hand: [&["Crimson Wisps"], &[]],
        ..main_phase(vec![], vec![there(GIVING), there(BEAR)])
    };
    let position = scene.position(decks);
    for (word, drawn) in [("red", 0), ("green", 1)] {
        for form in [Form::Agent, Form::Compact] {
            let case = table(form, decks[0], decks[1]);
            let (mut cast_it, mut answered) = (false, false);
            let (state, _) = case.table.play(&position, |state, request| {
                let find =
                    |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
                let at_bear = |o: &LegalAction| targeted(state, o).iter().any(|t| t == BEAR.0);
                if cast_it && answered && state.stack.is_empty() {
                    return None;
                }
                if request.kind == DecisionKind::Priority {
                    let theirs = request.player_id.as_str() == "opponent";
                    if !cast_it && !theirs {
                        cast_it = true;
                        let spell = |o: &LegalAction| o.kind == ActionKind::CastSpell && at_bear(o);
                        return Some(find(&spell).expect("Crimson Wisps on the Bear"));
                    }
                    if cast_it && !answered && theirs {
                        answered = true;
                        let grant =
                            |o: &LegalAction| o.kind == ActionKind::ActivateAbility && at_bear(o);
                        return Some(find(&grant).expect("Giver of Runes on the Bear"));
                    }
                }
                let quality = |o: &LegalAction| {
                    o.label.to_lowercase().contains(word)
                        || o.decisions.values().any(|v| v.to_string().contains(word))
                };
                let pass = find(&|o| o.kind == ActionKind::PassPriority);
                Some(pass.or(find(&quality)).unwrap_or(0))
            });
            assert_eq!(state.players[0].hand.len(), drawn, "the Engine, {word}");
            let hand = case.table.whole(|| {
                let start = case.table.marking(&case.table.placed(&position), "me");
                let net = case.table.net();
                let on = |marking: &Marking, side: &str, part: &str| {
                    let moves = net.enabled_transitions(marking).into_iter();
                    let mut moves = moves
                        .filter(|t| t.of(side) && t.id.contains(BEAR.0) && t.id.contains(part));
                    moves
                        .next()
                        .unwrap_or_else(|| panic!("{form:?}: no {part} of {side}"))
                };
                let waiting = net.fire(&start, &on(&start, "me", "~cast"));
                let given = format!("+protection:{}", letter(word));
                let grant = on(&waiting, "opponent", &given);
                net.resolve_held(&net.fire(&waiting, &grant))
                    .at(sym!("hand:me"))
            });
            assert_eq!(hand, drawn as f64, "{form:?}, {word}");
        }
    }
}

/// What the net tells it does not read: a colour beside another effect on the creature, and the creature types a target gets.
#[test]
fn what_is_not_read_of_a_colour_change_is_told() {
    for form in [Form::Agent, Form::Compact] {
        let net = |card: Printed| table(form, &[BEAR, card], &[OGRE]);
        let told = |card: Printed, front: &str| {
            let case = net(card);
            let told = case.table.net().unread.get(&Sym::from(card.0)).cloned();
            told.unwrap_or_default()
                .iter()
                .any(|part| part.starts_with(front))
        };
        assert!(told(CERULEAN, "setColors@"), "{form:?}");
        assert!(told(FROG, "modifySubtypeSet@"), "{form:?}");
        for card in [WISPS, DYE, STAIN, FROG, CONCLAVE, KEYRUNE] {
            for front in ["setColors@", "addColors@"] {
                assert!(!told(card, front), "{form:?}: {} {front}", card.0);
            }
        }
    }
}

/// What a card that gives a colour costs, and nothing for the decks that play none.
#[test]
fn only_a_deck_that_gives_a_colour_has_more_places() {
    for form in [Form::Agent, Form::Compact] {
        let size = |mine: &[Printed]| {
            let case = table(form, mine, &[OGRE, MEMNITE, KITE]);
            let net = case.table.net();
            let coloured = |p: &Sym| p.contains("+coloured:");
            let places = net.places.keys().filter(|p| coloured(p)).count();
            println!(
                "SIZE|{form:?}|{} cards of mine|{} places, {} of them of a colour given, {} moves",
                mine.len(),
                net.places.len(),
                places,
                net.transitions.len()
            );
            places
        };
        assert_eq!(size(&[GIVING, BEAR, STRENGTH]), 0, "{form:?}");
        assert!(size(&[GIVING, BEAR, STRENGTH, WISPS]) > 0, "{form:?}");
    }
}
