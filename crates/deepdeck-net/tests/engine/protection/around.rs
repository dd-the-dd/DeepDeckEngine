//! What may change around a protected creature (the cases of `compact`), asked of the Engine and of both nets: an Aura or an
//! Equipment that falls off, damage of a colour that targets nothing, a land that becomes a creature, a creature that changes
//! colour, a colourless one, a creature the grant cannot target. The rule says what must be. Each question is asked of the net
//! twice: "played", every move the net's own, and "read", from the Engine's own state just before.

use super::*;
use crate::compact::{
    BEAR, CHAINWHIRLER, ENCHANTRESS, FLYING, MEMNITE, MUTAVAULT, OGRE, PACIFISM, PYROCLASM, SCOUT,
    STRENGTH, WHITE, WISPS,
};

const GIVING: Printed = crate::compact::GIVER;
const KITE: Printed = ("Kite", "Creature — Bird", "{1}{U}", "1/1", "Flying");

const CONCLAVE: Printed = (
    "Faerie Conclave",
    "Land",
    "",
    "",
    "This land enters tapped.\n{T}: Add {U}.\n{1}{U}: This land becomes a 2/1 blue Faerie creature with flying until end of turn. It's still a land.",
);
const KEYRUNE: Printed = (
    "Rakdos Keyrune",
    "Artifact",
    "{3}",
    "",
    "{T}: Add {B} or {R}.\n{B}{R}: This artifact becomes a 3/1 black and red Devil artifact creature with first strike until end of turn.",
);
const BLADE: Printed = (
    "Doom Blade",
    "Instant",
    "{1}{B}",
    "",
    "Destroy target nonblack creature.",
);

/// A move made at its player's priority, once the move before has resolved.
#[derive(Clone, Copy)]
struct Act {
    who: &'static str,
    /// a spell, or an ability
    casts: bool,
    card: &'static str,
    /// The permanent it targets.
    on: Option<&'static str>,
    /// The quality chosen.
    word: Option<&'static str>,
}
fn give(who: &'static str, on: &'static str, word: &'static str) -> Act {
    Act {
        who,
        casts: false,
        card: GIVER,
        on: Some(on),
        word: Some(word),
    }
}
fn cast(who: &'static str, card: Printed, on: Option<&'static str>) -> Act {
    Act {
        who,
        casts: true,
        card: card.0,
        on,
        word: None,
    }
}
fn animate(who: &'static str) -> Act {
    wake(who, MUTAVAULT)
}
/// It makes itself a creature.
fn wake(who: &'static str, card: Printed) -> Act {
    Act {
        who,
        casts: false,
        card: card.0,
        on: None,
        word: None,
    }
}

/// What is asked once the moves are made.
#[derive(Clone, Copy, PartialEq)]
enum What {
    /// the other player's creatures that may block
    Blockers,
    /// my creatures that may attack
    Attackers,
    /// how many cards are in my graveyard, and in the other player's
    Graves,
    /// my spells that may target this permanent
    Casts(&'static str),
    /// my permanents with an ability that may target this one
    Abilities(&'static str),
}

/// A position of my turn: my battlefield, pool and hand, and the other player's.
struct Scene {
    step: &'static str,
    field: [Vec<Value>; 2],
    pool: [&'static [&'static str]; 2],
    hand: [&'static [&'static str]; 2],
}

struct Pair {
    decks: [&'static [Printed]; 2],
    asks: Vec<(&'static str, Scene, Vec<Act>, What, &'static str)>,
}

fn there(card: Printed) -> Value {
    at(card.0, json!({}))
}
fn attacks(card: Printed) -> Value {
    at(card.0, json!({"attacking": "opponent", "tapped": true}))
}
fn on(card: Printed, host: Printed) -> Value {
    at(card.0, json!({"attachedTo": host.0}))
}

/// My creature attacks, Giver beside it: before blocks.
fn attack(mine: Vec<Value>, theirs: Vec<Value>) -> Scene {
    Scene {
        step: "declareAttackers",
        field: [mine, theirs],
        pool: [&[], &[]],
        hand: [&[], &[]],
    }
}
fn main_phase(mine: Vec<Value>, theirs: Vec<Value>) -> Scene {
    Scene {
        step: "precombatMain",
        ..attack(mine, theirs)
    }
}

fn pairs() -> Vec<Pair> {
    let (bear, memnite) = (BEAR.0, MEMNITE.0);
    let me = |on, word| give("me", on, word);
    // an Aura of mine on my creature
    let strong = || main_phase(vec![there(GIVING), there(BEAR), on(STRENGTH, BEAR)], vec![]);
    // the other player's Aura on my creature, and an Ogre that may always attack
    let pacified = || {
        main_phase(
            vec![there(GIVING), there(BEAR), there(OGRE)],
            vec![on(PACIFISM, BEAR)],
        )
    };
    let swept = || Scene {
        pool: [&["R", "R", "C", "C"], &[]],
        hand: [&["Pyroclasm"], &[]],
        ..main_phase(vec![there(GIVING), there(BEAR)], vec![there(OGRE)])
    };
    let whirled = || Scene {
        pool: [&["R", "R", "R"], &[]],
        hand: [&["Goblin Chainwhirler"], &[]],
        ..main_phase(vec![], vec![there(GIVING), there(MEMNITE)])
    };
    let land = || Scene {
        pool: [&["R", "R", "C", "C"], &[]],
        hand: [&["Pyroclasm"], &[]],
        ..main_phase(vec![there(GIVING), there(MUTAVAULT)], vec![])
    };
    let awake = || Scene {
        pool: [&[], &["C"]],
        ..attack(
            vec![attacks(BEAR), there(GIVING)],
            vec![there(MUTAVAULT), there(OGRE)],
        )
    };
    // a permanent that becomes a creature of a stated colour
    let blue_land = || Scene {
        pool: [&[], &["U", "C"]],
        ..attack(
            vec![attacks(BEAR), there(GIVING)],
            vec![there(CONCLAVE), there(OGRE)],
        )
    };
    // (the Ogre is a target from the start: the Engine passes for a player who can do nothing)
    let blade = || Scene {
        pool: [&["B", "C"], &["U", "C", "B", "R"]],
        hand: [&["Doom Blade"], &[]],
        ..main_phase(vec![], vec![there(CONCLAVE), there(KEYRUNE), there(OGRE)])
    };
    let reddened = || Scene {
        pool: [&["R"], &[]],
        hand: [&["Crimson Wisps"], &[]],
        ..attack(
            vec![attacks(BEAR), there(GIVING)],
            vec![there(OGRE), there(MEMNITE)],
        )
    };
    let red_blocker = || Scene {
        pool: [&[], &["R"]],
        hand: [&[], &["Crimson Wisps"]],
        ..attack(
            vec![attacks(BEAR), there(GIVING)],
            vec![there(MEMNITE), there(SCOUT)],
        )
    };
    let colourless = || {
        attack(
            vec![attacks(MEMNITE), there(GIVING)],
            vec![there(OGRE), there(SCOUT)],
        )
    };
    let untargetable = || {
        main_phase(
            vec![there(GIVING), there(SCOUT), there(ENCHANTRESS)],
            vec![],
        )
    };
    let hexproof = || {
        attack(
            vec![attacks(SCOUT), there(GIVING)],
            vec![there(OGRE), there(MEMNITE)],
        )
    };
    let worn = |gear: Printed| {
        attack(
            vec![attacks(BEAR), there(GIVING), on(gear, BEAR)],
            vec![there(OGRE), there(KITE)],
        )
    };
    use What::*;
    vec![
        Pair {
            decks: [&[GIVING, BEAR, STRENGTH], &[OGRE]],
            asks: vec![
                (
                    "a black Aura, black given",
                    strong(),
                    vec![me(bear, "black")],
                    Graves,
                    "1 0",
                ),
                (
                    "a black Aura, red given",
                    strong(),
                    vec![me(bear, "red")],
                    Graves,
                    "0 0",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR, OGRE], &[PACIFISM]],
            asks: vec![
                (
                    "their white Aura, white given",
                    pacified(),
                    vec![me(bear, "white")],
                    Graves,
                    "0 1",
                ),
                (
                    "their white Aura, white given, attackers",
                    pacified(),
                    vec![me(bear, "white")],
                    Attackers,
                    "[\"Gray Ogre\", \"Grizzly Bears\"]",
                ),
                (
                    "their white Aura, red given, attackers",
                    pacified(),
                    vec![me(bear, "red")],
                    Attackers,
                    "[\"Gray Ogre\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR, PYROCLASM], &[OGRE]],
            asks: vec![
                (
                    "red damage to each creature, red given",
                    swept(),
                    vec![me(bear, "red"), cast("me", PYROCLASM, None)],
                    Graves,
                    "2 1",
                ),
                (
                    "red damage to each creature, green given",
                    swept(),
                    vec![me(bear, "green"), cast("me", PYROCLASM, None)],
                    Graves,
                    "3 1",
                ),
            ],
        },
        Pair {
            decks: [&[CHAINWHIRLER], &[GIVING, MEMNITE]],
            asks: vec![
                (
                    "red damage to each of a player's, red given",
                    whirled(),
                    vec![
                        give("opponent", memnite, "red"),
                        cast("me", CHAINWHIRLER, None),
                    ],
                    Graves,
                    "0 0",
                ),
                (
                    "red damage to each of a player's, green given",
                    whirled(),
                    vec![
                        give("opponent", memnite, "green"),
                        cast("me", CHAINWHIRLER, None),
                    ],
                    Graves,
                    "0 1",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, MUTAVAULT, PYROCLASM], &[OGRE]],
            asks: vec![
                (
                    "a land made a creature, red given",
                    land(),
                    vec![
                        animate("me"),
                        me(MUTAVAULT.0, "red"),
                        cast("me", PYROCLASM, None),
                    ],
                    Graves,
                    "2 0",
                ),
                (
                    "a land made a creature, green given",
                    land(),
                    vec![
                        animate("me"),
                        me(MUTAVAULT.0, "green"),
                        cast("me", PYROCLASM, None),
                    ],
                    Graves,
                    "3 0",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR], &[MUTAVAULT, OGRE]],
            asks: vec![
                (
                    "a land made a blocker, colorless given",
                    awake(),
                    vec![me(bear, "colorless"), animate("opponent")],
                    Blockers,
                    "[\"Gray Ogre\"]",
                ),
                (
                    "a land made a blocker, red given",
                    awake(),
                    vec![me(bear, "red"), animate("opponent")],
                    Blockers,
                    "[\"Mutavault\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR], &[CONCLAVE, OGRE]],
            asks: vec![
                (
                    "a land made a blue blocker, blue given",
                    blue_land(),
                    vec![me(bear, "blue"), wake("opponent", CONCLAVE)],
                    Blockers,
                    "[\"Gray Ogre\"]",
                ),
                (
                    "a land made a blue blocker, colorless given",
                    blue_land(),
                    vec![me(bear, "colorless"), wake("opponent", CONCLAVE)],
                    Blockers,
                    "[\"Faerie Conclave\", \"Gray Ogre\"]",
                ),
            ],
        },
        Pair {
            decks: [&[BLADE], &[CONCLAVE, KEYRUNE, OGRE]],
            asks: vec![
                (
                    "a spell on a nonblack creature, a land made blue",
                    blade(),
                    vec![wake("opponent", CONCLAVE)],
                    Casts(CONCLAVE.0),
                    "[\"Doom Blade\"]",
                ),
                (
                    "a spell on a nonblack creature, an artifact made black",
                    blade(),
                    vec![wake("opponent", KEYRUNE)],
                    Casts(KEYRUNE.0),
                    "[]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR, WISPS], &[OGRE, MEMNITE]],
            asks: vec![
                // ("read", this one and the next prove nothing of the colour: who may block does not depend on the
                // attacker's)
                (
                    "made red, then red given",
                    reddened(),
                    vec![cast("me", WISPS, Some(bear)), me(bear, "red")],
                    Blockers,
                    "[\"Memnite\"]",
                ),
                (
                    "colorless given, then made red",
                    reddened(),
                    vec![me(bear, "colorless"), cast("me", WISPS, Some(bear))],
                    Blockers,
                    "[\"Gray Ogre\"]",
                ),
                // (proves nothing while the net never aims this spell: the question after it is the one that counts)
                (
                    "a red spell on it, red given",
                    reddened(),
                    vec![me(bear, "red")],
                    Casts(BEAR.0),
                    "[]",
                ),
                (
                    "a red spell on it, green given",
                    reddened(),
                    vec![me(bear, "green")],
                    Casts(BEAR.0),
                    "[\"Crimson Wisps\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR], &[MEMNITE, WISPS, SCOUT]],
            asks: vec![
                (
                    "a colourless blocker, colorless given",
                    red_blocker(),
                    vec![me(bear, "colorless")],
                    Blockers,
                    "[\"Gladecover Scout\"]",
                ),
                (
                    "a colourless blocker, red given",
                    red_blocker(),
                    vec![me(bear, "red")],
                    Blockers,
                    "[\"Gladecover Scout\", \"Memnite\"]",
                ),
                (
                    "a blocker made red, colorless given",
                    red_blocker(),
                    vec![
                        me(bear, "colorless"),
                        cast("opponent", WISPS, Some(memnite)),
                    ],
                    Blockers,
                    "[\"Gladecover Scout\", \"Memnite\"]",
                ),
                (
                    "a blocker made red, red given",
                    red_blocker(),
                    vec![me(bear, "red"), cast("opponent", WISPS, Some(memnite))],
                    Blockers,
                    "[\"Gladecover Scout\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, MEMNITE], &[OGRE, SCOUT]],
            asks: vec![
                (
                    "a colourless attacker, red given",
                    colourless(),
                    vec![me(memnite, "red")],
                    Blockers,
                    "[\"Gladecover Scout\"]",
                ),
                (
                    "a colourless attacker, green given",
                    colourless(),
                    vec![me(memnite, "green")],
                    Blockers,
                    "[\"Gray Ogre\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, SCOUT, ENCHANTRESS], &[OGRE, MEMNITE]],
            asks: vec![
                (
                    "a grant on my creature with hexproof",
                    untargetable(),
                    vec![],
                    Abilities(SCOUT.0),
                    "[\"Giver of Runes\"]",
                ),
                (
                    "a grant on my creature with shroud",
                    untargetable(),
                    vec![],
                    Abilities(ENCHANTRESS.0),
                    "[]",
                ),
                (
                    "a creature with hexproof, red given",
                    hexproof(),
                    vec![me(SCOUT.0, "red")],
                    Blockers,
                    "[\"Memnite\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR, WHITE], &[OGRE, KITE]],
            asks: vec![
                (
                    "a white Equipment that gives flying, white given",
                    worn(WHITE),
                    vec![me(bear, "white")],
                    Blockers,
                    "[\"Gray Ogre\", \"Kite\"]",
                ),
                (
                    "a white Equipment that gives flying, green given",
                    worn(WHITE),
                    vec![me(bear, "green")],
                    Blockers,
                    "[\"Kite\"]",
                ),
            ],
        },
        Pair {
            decks: [&[GIVING, BEAR, FLYING], &[OGRE, KITE]],
            asks: vec![
                (
                    "a colourless Equipment that gives flying, colorless given",
                    worn(FLYING),
                    vec![me(bear, "colorless")],
                    Blockers,
                    "[\"Gray Ogre\", \"Kite\"]",
                ),
                (
                    "a colourless Equipment that gives flying, green given",
                    worn(FLYING),
                    vec![me(bear, "green")],
                    Blockers,
                    "[\"Kite\"]",
                ),
            ],
        },
    ]
}

impl Scene {
    fn position(&self, decks: [&[Printed]; 2]) -> Value {
        let players: Vec<Value> = ["me", "opponent"]
            .iter()
            .enumerate()
            .map(|(i, player)| {
                let named = |cards: &[&str]| -> Vec<Value> {
                    cards.iter().map(|c| json!({"definitionId": c})).collect()
                };
                // (a card to draw: nobody loses for want of one)
                let library = named(&[decks[i][0].0; 2]);
                json!({"playerId": player, "life": 20, "battlefield": self.field[i], "manaPool": self.pool[i],
                       "hand": named(self.hand[i]), "library": library})
            })
            .collect();
        json!({"turnNumber": 3, "activePlayerId": "me", "step": self.step, "players": players})
    }
}

fn letter(word: &str) -> char {
    let quality = QUALITIES.iter().find(|q| q.0 == word);
    quality.expect("a quality").1
}

/// The Engine once `acts` are made, at the decision `what` is asked of.
fn engine_at(
    case: &Case,
    position: &Value,
    acts: &[Act],
    what: What,
) -> (GameState, EngineDecisionRequest) {
    let (mut made, mut reached) = (0, false);
    let there = case.table.play(position, |state, request| {
        let who = request.player_id.as_str();
        let asked = request.kind == DecisionKind::Priority;
        let free = asked && state.stack.is_empty();
        let done = made == acts.len();
        let found = match what {
            What::Blockers => request.kind == DecisionKind::Blockers,
            What::Attackers => request.kind == DecisionKind::Attackers,
            _ => free && done && who == "me",
        };
        if found {
            assert!(done, "asked before every move is made");
            reached = true;
            return None;
        }
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if free && let Some(act) = acts.get(made).filter(|act| act.who == who) {
            made += 1;
            let kind = if act.casts {
                ActionKind::CastSpell
            } else {
                ActionKind::ActivateAbility
            };
            let at = find(&|o| {
                o.kind == kind
                    && o.decisions.get("manaAbility") != Some(&json!(true))
                    && o.card_instance_id
                        .as_ref()
                        .is_some_and(|id| name_of(state, id) == act.card)
                    && act
                        .on
                        .is_none_or(|on| targeted(state, o).iter().any(|t| t == on))
            });
            let none = || panic!("the Engine offers no {} on {:?}", act.card, act.on);
            return Some(at.unwrap_or_else(none));
        }
        let quiet = [
            ActionKind::PassPriority,
            ActionKind::FinishAttackers,
            ActionKind::FinishBlockers,
        ];
        let word = made.checked_sub(1).and_then(|last| acts[last].word);
        let chosen = word.and_then(|word| {
            find(&|o| {
                o.label.to_lowercase().contains(word)
                    || o.decisions.values().any(|v| v.to_string().contains(word))
            })
        });
        let quiet = find(&|o| quiet.contains(&o.kind));
        Some(quiet.or(chosen).unwrap_or(0))
    });
    // (the turn may end first: its last decision is not an answer)
    assert!(reached, "the Engine never asks");
    there
}

fn engine_says(case: &Case, position: &Value, acts: &[Act], what: What) -> String {
    let (state, request) = engine_at(case, position, acts, what);
    let options = || request.options.iter();
    match what {
        What::Blockers => blockers(&state, &request),
        What::Attackers => sorted(
            options()
                .filter_map(|o| Some(name_of(&state, o.attacker_id.as_ref()?)))
                .collect(),
        ),
        What::Graves => {
            let held = |i: usize| state.players[i].graveyard.len();
            format!("{} {}", held(0), held(1))
        }
        What::Casts(subject) => aimed(&state, &request, subject),
        What::Abilities(subject) => sorted(
            options()
                .filter(|o| {
                    o.kind == ActionKind::ActivateAbility
                        && targeted(&state, o).iter().any(|t| t == subject)
                })
                .filter_map(|o| Some(name_of(&state, o.card_instance_id.as_ref()?)))
                .collect(),
        ),
    }
}

/// The marking once the net made `acts`.
fn net_plays(case: &Case, start: Marking, acts: &[Act]) -> Marking {
    acts.iter().fold(start, |marking, act| {
        let moves = case.table.net().enabled_transitions(&marking);
        let kind = if act.casts { "cast" } else { "activate" };
        let mine: Vec<_> = moves
            .iter()
            .filter(|t| t.is(kind) && t.of(act.who) && t.card.is_some_and(|c| c == *act.card))
            .collect();
        let given = act.word.map(|w| format!("+protection:{}", letter(w)));
        let found = mine.iter().find(|t| {
            act.on.is_none_or(|on| t.id.contains(on))
                && given.as_ref().is_none_or(|given| t.id.contains(given))
        });
        let Some(found) = found else {
            let ids: Vec<Sym> = mine.iter().map(|t| t.id).collect();
            panic!(
                "the net has no {} on {:?} {given:?}, only {ids:?}",
                act.card, act.on
            );
        };
        case.go(&marking, found)
    })
}

fn net_says(case: &Case, marking: Marking, what: What) -> String {
    match what {
        What::Blockers => net_blockers(case, &marking),
        What::Attackers => {
            let moves = case.table.net().enabled_transitions(&marking).into_iter();
            sorted(
                moves
                    .filter(|t| t.is("attack") && t.of("me"))
                    .filter_map(|t| t.card.map(|c| c.to_string()))
                    .collect(),
            )
        }
        What::Graves => format!(
            "{} {}",
            marking.at(sym!("gy:me")),
            marking.at(sym!("gy:opponent"))
        ),
        What::Casts(subject) => net_aimed(case, &marking, "cast", "me", subject),
        What::Abilities(subject) => net_aimed(case, &marking, "activate", "me", subject),
    }
}

/// The marking passed on to the step `what` is asked in.
fn passed(case: &Case, mut marking: Marking, what: What) -> Marking {
    let step = match what {
        What::Blockers => "declareBlockers",
        What::Attackers => "declareAttackers",
        _ => return marking,
    };
    for _ in 0..6 {
        if marking.at(sym!("phase:me:{step}")) > 0.0 {
            return marking;
        }
        marking = case.pass(&marking).expect("the turn goes on");
    }
    panic!("the net does not come to {step}");
}

/// What both nets still get wrong where the Engine is right: the question by parts of its name, and what the net answers
/// today. Another wrong answer is not known, and a mark no question needs fails. All are one gap: a spell
/// that sets the colour of its target is not read (the net tells the card in `unread`, asked below), and "becomes red" is
/// cast there with no target.
const KNOWN: [(&str, &str); 6] = [
    (
        "made red, then red given, played",
        "stopped: the net has no Crimson Wisps on",
    ),
    (
        "colorless given, then made red, played",
        "stopped: the net has no Crimson Wisps on",
    ),
    (
        "a blocker made red, *, played",
        "stopped: the net has no Crimson Wisps on",
    ),
    (
        "a blocker made red, colorless given, read",
        "[\"Gladecover Scout\"]",
    ),
    (
        "a blocker made red, red given, read",
        "[\"Gladecover Scout\", \"Memnite\"]",
    ),
    ("a red spell on it, green given", "[]"),
];
fn is_known((parts, says): &(&str, &str), Row(name, rule, engine, net): &Row) -> bool {
    engine == rule
        && net != rule
        && net.starts_with(says)
        && parts.split('*').all(|part| name.contains(part))
}

#[test]
fn a_colour_change_the_net_does_not_read_is_told() {
    for form in [Form::Agent, Form::Compact] {
        let table = Table::formed(form, &[BEAR, WISPS], &[OGRE]);
        let told = table.net().unread.get(&Sym::from(WISPS.0)).cloned();
        let told = told.unwrap_or_default();
        assert!(
            told.iter().any(|part| part.starts_with("setColors@")),
            "{form:?}: {told:?}"
        );
        assert!(!table.net().unread.contains_key(&Sym::from(OGRE.0)));
        // (what a permanent makes of itself is read)
        let table = Table::formed(form, &[CONCLAVE, KEYRUNE], &[OGRE]);
        for card in [CONCLAVE, KEYRUNE] {
            let told = table.net().unread.get(&Sym::from(card.0));
            let colour = |part: &Sym| part.starts_with("setColors@");
            assert!(
                !told.is_some_and(|parts| parts.iter().any(colour)),
                "{told:?}"
            );
        }
    }
}

fn ask_around(form: Form) {
    let mut rows = vec![];
    for pair in pairs() {
        let four = |cards: &[Printed]| -> Vec<Printed> {
            cards.iter().flat_map(|card| [*card; 4]).collect()
        };
        let case = Case {
            word: "",
            letter: ' ',
            other: ' ',
            printed: false,
            table: Table::formed(form, &four(pair.decks[0]), &four(pair.decks[1])),
        };
        for (name, scene, acts, what, rule) in &pair.asks {
            let (position, what) = (scene.position(pair.decks), *what);
            let engine = || engine_says(&case, &position, acts, what);
            asked(
                &case,
                &mut rows,
                format!("{name}, played"),
                rule,
                engine,
                || {
                    let (state, _) = engine_at(&case, &position, &[], What::Graves);
                    let start = case.table.marking(&state, "me");
                    net_says(
                        &case,
                        passed(&case, net_plays(&case, start, acts), what),
                        what,
                    )
                },
            );
            // what the moves leave is counted: the net makes the last one, or the reading alone would answer
            let last = usize::from(what == What::Graves);
            let (before, after) = acts.split_at(acts.len() - last);
            if before.is_empty() {
                continue;
            }
            asked(
                &case,
                &mut rows,
                format!("{name}, read"),
                rule,
                engine,
                || {
                    let (state, _) = engine_at(&case, &position, before, what);
                    let there = case.table.marking(&state, "me");
                    net_says(&case, net_plays(&case, there, after), what)
                },
            );
        }
    }
    let (mut wrong, mut gaps) = (vec![], 0);
    for row in &rows {
        let Row(name, rule, engine, net) = row;
        let told = format!("{form:?}|{name}|rule {rule}|engine {engine}|net {net}");
        println!("AROUND|{told}");
        if engine != rule || net != rule {
            if KNOWN.iter().any(|mark| is_known(mark, row)) {
                gaps += 1;
            } else {
                wrong.push(told);
            }
        }
    }
    let unneeded = |mark: &&(&str, &str)| !rows.iter().any(|row| is_known(mark, row));
    let stale: Vec<_> = KNOWN.iter().filter(unneeded).collect();
    let _ = writeln!(
        std::io::stderr(),
        "AROUND a protected creature, {form:?} net: {} asked, {gaps} known gaps, {} wrong",
        rows.len(),
        wrong.len()
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(stale.is_empty(), "nothing needs these marks: {stale:#?}");
}

#[test]
fn what_changes_around_a_protected_creature_is_as_the_engine_plays_it() {
    ask_around(Form::Agent);
}
#[test]
fn what_changes_around_a_protected_creature_is_the_same_in_the_compact_net() {
    ask_around(Form::Compact);
}

/// The colour of a permanent that makes itself a creature costs no place and no move: the net of the same decks, without the
/// colour in the text, is as large.
#[test]
fn a_stated_colour_adds_nothing_to_the_net() {
    let plain = |card: Printed, colour: &str| -> Printed {
        let text = card.4.replacen(colour, "", 1);
        assert_ne!(text, card.4);
        (
            card.0,
            card.1,
            card.2,
            card.3,
            Box::leak(text.into_boxed_str()),
        )
    };
    let without = [plain(CONCLAVE, "blue "), plain(KEYRUNE, "black and red ")];
    for form in [Form::Agent, Form::Compact] {
        let [with, without] = [[CONCLAVE, KEYRUNE], without].map(|[land, artifact]| {
            let table = Table::formed(form, &[land, artifact, BEAR, OGRE], &[land, artifact, OGRE]);
            (table.net().places.len(), table.net().transitions.len())
        });
        println!("SIZE|{form:?}|places and moves with the colours {with:?}, without {without:?}");
        assert_eq!(with, without, "{form:?}");
    }
}
