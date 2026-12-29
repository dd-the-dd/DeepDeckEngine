//! The four parts of protection (CR 702.16), each apart: what may target the creature, what is attached to it, what may block
//! it, and the damage it is dealt. For a protection printed and one given (Giver of Runes), before blocks and after them, for
//! each colour and colourless. The rule says what must be, the Engine and the net each say what they do.

use super::*;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind, GameStep};
use deepdeck_net::kinds::in_play_places;
use deepdeck_net::{Transition, sym};
use std::panic::{AssertUnwindSafe, catch_unwind};

const GIVER: &str = "Giver of Runes";
const GIVER_TEXT: &str = "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.";
/// A quality, its letter, a source of it, a gold one, another colour's.
const QUALITIES: [(&str, char, char); 6] = [
    ("white", 'W', 'U'),
    ("blue", 'U', 'B'),
    ("black", 'B', 'R'),
    ("red", 'R', 'G'),
    ("green", 'G', 'W'),
    ("colorless", 'C', 'W'),
];

fn text(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

struct Case {
    word: &'static str,
    letter: char,
    other: char,
    printed: bool,
    table: Table,
}

fn case((word, letter, other): (&'static str, char, char)) -> Case {
    let colorless = letter == 'C';
    let cost = |c: char| {
        if c == 'C' {
            "{1}".into()
        } else {
            format!("{{{c}}}")
        }
    };
    let (one, stray) = (text(cost(letter)), text(cost(other)));
    let gold = text(if colorless {
        "{2}".into()
    } else {
        cost(letter) + &cost(other)
    });
    let beast = if colorless {
        "Artifact Creature — Beast"
    } else {
        "Creature — Beast"
    };
    let warded: Printed = (
        "Warden",
        "Artifact Creature — Golem",
        "{3}",
        "3/3",
        text(format!("Protection from {word}")),
    );
    let printed = playable(warded);
    let mine = [
        (GIVER, "Creature — Kor Cleric", "{W}", "1/2", GIVER_TEXT),
        ("Ogre", "Creature — Ogre", "{2}{G}", "3/3", ""),
        (
            "Rhino",
            "Creature — Rhino",
            "{2}{G}",
            "3/3",
            "Trample, lifelink",
        ),
        if printed {
            warded
        } else {
            ("Warden", "Artifact Creature — Golem", "{3}", "3/3", "")
        },
        (
            "Veil",
            "Enchantment — Aura",
            one,
            "",
            "Enchant creature\nEnchanted creature gets +1/+1.",
        ),
        (
            "Gear",
            "Artifact — Equipment",
            one,
            "",
            "Equipped creature gets +1/+1.\nEquip {0}",
        ),
    ];
    let theirs = [
        ("Soldier", beast, one, "5/2", "Lifelink"),
        ("Gold", beast, gold, "5/2", ""),
        ("Stray", "Creature — Beast", stray, "5/2", ""),
        (
            "Shock",
            "Instant",
            one,
            "",
            "Shock deals 2 damage to target creature.",
        ),
        (
            "Stray Shock",
            "Instant",
            stray,
            "",
            "Stray Shock deals 2 damage to target creature.",
        ),
        (
            "Storm",
            "Instant",
            one,
            "",
            "Storm deals 3 damage to each creature.",
        ),
    ];
    Case {
        word,
        letter,
        other,
        printed,
        table: Table::new(&mine, &theirs),
    }
}

/// What is played in the Engine: Giver's ability at a step, a card cast by the opponent, nothing else.
#[derive(Clone, Default)]
struct Plan {
    give: Option<(GameStep, &'static str)>,
    cast: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq)]
enum Until {
    /// my first priority
    Start,
    /// the opponent has priority, with nothing left to do before it
    Theirs,
    Mine,
    Blocks,
    /// combat is over
    After,
}

impl Case {
    fn position(
        &self,
        active: &str,
        step: &str,
        mine: Vec<Value>,
        theirs: Vec<Value>,
        hand: &[&str],
    ) -> Value {
        let pool: Vec<String> = [self.letter, self.other, self.letter, self.other, 'C', 'C']
            .iter()
            .map(|c| c.to_string())
            .collect();
        let hand: Vec<Value> = hand.iter().map(|c| json!({"definitionId": c})).collect();
        json!({"turnNumber": 3, "activePlayerId": active, "step": step, "players": [
            {"playerId": "me", "life": 20, "battlefield": mine},
            {"playerId": "opponent", "life": 20, "manaPool": pool, "hand": hand, "battlefield": theirs}]})
    }

    fn play(
        &self,
        position: &Value,
        plan: Plan,
        until: Until,
    ) -> (GameState, EngineDecisionRequest) {
        let (mut given, mut cast) = (plan.give.is_none(), plan.cast.is_none());
        self.table.play(position, |state, request| {
            let mine = request.player_id == "me";
            let calm = state.stack.is_empty() && given && cast;
            let over = !matches!(
                state.step,
                GameStep::PrecombatMain
                    | GameStep::BeginningOfCombat
                    | GameStep::DeclareAttackers
                    | GameStep::DeclareBlockers
                    | GameStep::CombatDamage
            );
            let there = match until {
                Until::Start => request.kind == DecisionKind::Priority && mine,
                Until::Theirs => request.kind == DecisionKind::Priority && !mine && calm,
                Until::Mine => request.kind == DecisionKind::Priority && mine && calm,
                Until::Blocks => request.kind == DecisionKind::Blockers,
                Until::After => over,
            };
            if there || over {
                assert!(there, "went past it: {:?} {:?}", state.step, request.kind);
                return None;
            }
            let find =
                |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
            let named = |o: &LegalAction, name: &str| {
                o.card_instance_id
                    .as_ref()
                    .is_some_and(|id| name_of(state, id) == name)
            };
            Some(match request.kind {
                DecisionKind::Priority => {
                    if let Some((_, subject)) = plan
                        .give
                        .as_ref()
                        .filter(|(s, _)| !given && mine && *s == state.step)
                    {
                        given = true;
                        find(&|o| {
                            o.kind == ActionKind::ActivateAbility
                                && named(o, GIVER)
                                && targeted(state, o).iter().any(|t| t == subject)
                        })
                        .expect("Giver can give")
                    } else if let Some(card) = plan
                        .cast
                        .filter(|_| !cast && !mine && given && state.stack.is_empty())
                    {
                        cast = true;
                        find(&|o| o.kind == ActionKind::CastSpell && named(o, card))
                            .expect("castable")
                    } else {
                        find(&|o| o.kind == ActionKind::PassPriority).expect("a pass")
                    }
                }
                DecisionKind::Attackers => {
                    find(&|o| o.kind == ActionKind::FinishAttackers).expect("no more")
                }
                DecisionKind::Blockers => {
                    find(&|o| o.kind == ActionKind::FinishBlockers).expect("no more")
                }
                _ => find(&|o| {
                    o.label.to_lowercase().contains(self.word)
                        || o.decisions
                            .values()
                            .any(|v| v.to_string().contains(self.word))
                })
                .unwrap_or(0),
            })
        })
    }

    /// The net's move that gives this protection to `subject`.
    fn grant(&self, marking: &Marking, subject: &str) -> Arc<Transition> {
        let letter = format!("+protection:{}", self.letter);
        self.table
            .net
            .enabled_transitions(marking)
            .into_iter()
            .find(|t| {
                t.is("activate")
                    && t.card.is_some_and(|c| c == *GIVER)
                    && t.id.contains(&letter)
                    && t.id.contains(subject)
            })
            .unwrap_or_else(|| panic!("the net has no such grant on {subject}"))
    }
    fn go(&self, marking: &Marking, t: &Transition) -> Marking {
        let net = &self.table.net;
        net.resolve_held(&net.fire(marking, t))
    }
    fn pass(&self, marking: &Marking) -> Option<Marking> {
        let moves = self.table.net.enabled_transitions(marking);
        let next = moves
            .iter()
            .find(|t| ["strike", "assign", "hit", "die"].contains(&t.kind.as_str()))
            .or_else(|| moves.iter().find(|t| t.is("pass")))?;
        Some(self.go(marking, next))
    }
    /// The marking once combat is over.
    fn fought(&self, marking: &Marking, active: &str) -> Marking {
        let mut at = marking.clone();
        for _ in 0..40 {
            if ["endCombat", "main2"]
                .iter()
                .any(|s| at.at(sym!("phase:{active}:{s}")) > 0.0)
            {
                return at;
            }
            at = self.pass(&at).expect("combat goes on");
        }
        panic!("combat does not end");
    }

    /// The lives and the creatures of each player.
    fn left(&self, marking: &Marking) -> String {
        let net = &self.table.net;
        let life = |p: &str| {
            marking.at(sym!("startLife:{p}")) + marking.at(sym!("lifeGained:{p}"))
                - marking.at(sym!("lifeLost:{p}"))
        };
        let mut names = vec![];
        for ((side, kind), info) in net.kinds.iter() {
            let held: f64 = in_play_places(net, *side, *kind)
                .iter()
                .map(|p| marking.at(*p))
                .sum();
            for _ in 0..held as usize {
                names.push(format!("{side} {}", info.card.unwrap_or(*kind)));
            }
        }
        names.sort();
        format!("{} {} {names:?}", life("me"), life("opponent"))
    }
}

fn left(state: &GameState) -> String {
    let mut names: Vec<String> = state
        .players
        .iter()
        .flat_map(|p| p.battlefield.iter().map(move |c| (p.id.clone(), c)))
        .filter(|(_, c)| c.definition.type_line.contains("Creature"))
        .map(|(side, c)| format!("{side} {}", c.definition.name))
        .collect();
    names.sort();
    format!(
        "{} {} {names:?}",
        state.players[0].life, state.players[1].life
    )
}

fn sorted(mut names: Vec<String>) -> String {
    names.sort();
    names.dedup();
    format!("{names:?}")
}

/// The opponent's spells that may target `subject`.
fn aimed(state: &GameState, request: &EngineDecisionRequest, subject: &str) -> String {
    let options = request.options.iter();
    sorted(
        options
            .filter(|o| {
                o.kind == ActionKind::CastSpell && targeted(state, o).iter().any(|t| t == subject)
            })
            .filter_map(|o| Some(name_of(state, o.card_instance_id.as_ref()?)))
            .collect(),
    )
}
fn net_aimed(case: &Case, marking: &Marking, kind: &str, side: &str, subject: &str) -> String {
    let moves = case.table.net.enabled_transitions(marking).into_iter();
    sorted(
        moves
            .filter(|t| t.is(kind) && t.of(side))
            .filter(|t| {
                let aim = t.id.split_once('@').map_or("", |(_, aim)| aim);
                aim.split(['@', '+', ':', '~', '#'])
                    .any(|part| part == subject)
            })
            .filter_map(|t| t.card.map(|c| c.to_string()))
            .collect(),
    )
}
fn blockers(state: &GameState, request: &EngineDecisionRequest) -> String {
    let options = request.options.iter();
    sorted(
        options
            .filter_map(|o| Some(name_of(state, o.blocker_id.as_ref()?)))
            .collect(),
    )
}
fn net_blockers(case: &Case, marking: &Marking) -> String {
    let moves = case.table.net.enabled_transitions(marking).into_iter();
    sorted(
        moves
            .filter(|t| t.is("block"))
            .filter_map(|t| t.card.map(|c| c.to_string()))
            .collect(),
    )
}

/// One question: what the rule, the Engine and the net say.
struct Row(String, String, String, String);

fn asked(rows: &mut Vec<Row>, name: String, rule: &str, ask: impl FnOnce() -> (String, String)) {
    let (engine, net) = catch_unwind(AssertUnwindSafe(ask)).unwrap_or_else(|error| {
        let said = error
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| error.downcast_ref::<&str>().map(|s| s.to_string()));
        let said = format!("stopped: {}", said.unwrap_or_default());
        (said.clone(), said)
    });
    rows.push(Row(name, rule.into(), engine, net));
}

fn attacking(name: &str, more: &[&str]) -> Vec<Value> {
    let mut mine = vec![
        at(name, json!({"attacking": "opponent", "tapped": true})),
        at(GIVER, json!({})),
    ];
    mine.extend(
        more.iter()
            .map(|gear| at(gear, json!({"attachedTo": name}))),
    );
    mine
}

fn ask_all(case: &Case, rows: &mut Vec<Row>) {
    let quality = case.word;
    let theirs = || {
        vec![
            at("Soldier", json!({})),
            at("Gold", json!({})),
            at("Stray", json!({})),
        ]
    };
    let spells = ["Shock", "Stray Shock", "Storm"];
    let give = |step, subject| Plan {
        give: Some((step, subject)),
        cast: None,
    };
    use GameStep::{DeclareAttackers, DeclareBlockers, PrecombatMain};

    for (how, subject) in [("printed", "Warden"), ("given", "Ogre")] {
        if how == "printed" && !case.printed {
            println!("PROTECTION|{quality}|printed|the Engine does not play that line");
            continue;
        }
        let given = how == "given";
        let plan = |step| {
            if given {
                give(step, subject)
            } else {
                Plan::default()
            }
        };
        let name = |part: &str| format!("{quality}|{how}|{part}");
        let attack = case.position(
            "me",
            "declareAttackers",
            attacking(subject, &[]),
            theirs(),
            &spells,
        );
        // the net's own way there, from before the protection
        let own = |position: &Value| {
            let (state, _) = case.play(position, Plan::default(), Until::Start);
            let start = case.table.marking(&state, "me");
            if given {
                case.go(&start, &case.grant(&start, subject))
            } else {
                start
            }
        };
        let read = |state: &GameState| case.table.marking(state, "me");

        // 1. not targeted
        asked(rows, name("target, read"), "[\"Stray Shock\"]", || {
            let (state, request) = case.play(&attack, plan(DeclareAttackers), Until::Theirs);
            println!("{:?}", state.rule_modifiers);
            (
                aimed(&state, &request, subject),
                net_aimed(case, &read(&state), "cast", "opponent", subject),
            )
        });
        asked(rows, name("target, played"), "[\"Stray Shock\"]", || {
            let (state, request) = case.play(&attack, plan(DeclareAttackers), Until::Theirs);
            (
                aimed(&state, &request, subject),
                net_aimed(case, &own(&attack), "cast", "opponent", subject),
            )
        });
        // 2. not blocked by it, one colour is enough
        asked(rows, name("block, read"), "[\"Stray\"]", || {
            let (state, request) = case.play(&attack, plan(DeclareAttackers), Until::Blocks);
            (
                blockers(&state, &request),
                net_blockers(case, &read(&state)),
            )
        });
        asked(rows, name("block, played"), "[\"Stray\"]", || {
            let (state, request) = case.play(&attack, plan(DeclareAttackers), Until::Blocks);
            let there = case.pass(&own(&attack)).expect("to blocks");
            (blockers(&state, &request), net_blockers(case, &there))
        });
        // 3. what is attached falls off, and an Equipment of the quality is not put on
        let worn = case.position(
            "me",
            "precombatMain",
            vec![at(subject, json!({})), at(GIVER, json!({}))],
            vec![],
            &[],
        );
        let with = |gear: &str| {
            let mut p = worn.clone();
            let mine = p["players"][0]["battlefield"]
                .as_array_mut()
                .expect("cards");
            mine.push(at(
                gear,
                if given {
                    json!({"attachedTo": subject})
                } else {
                    json!({})
                },
            ));
            p
        };
        if given {
            asked(rows, name("an Aura on it"), "in the graveyard", || {
                let (state, _) = case.play(&with("Veil"), plan(PrecombatMain), Until::Mine);
                let there = own(&with("Veil"));
                let said =
                    |fell: bool| String::from(if fell { "in the graveyard" } else { "still on" });
                (
                    said(
                        state.players[0]
                            .graveyard
                            .iter()
                            .any(|c| c.definition.name == "Veil"),
                    ),
                    said(there.at(sym!("gy:me")) > 0.0),
                )
            });
            asked(rows, name("an Equipment on it"), "on nothing", || {
                let (state, _) = case.play(&with("Gear"), plan(PrecombatMain), Until::Mine);
                let there = own(&with("Gear"));
                let said = |fell: bool| String::from(if fell { "on nothing" } else { "still on" });
                let gear = state.players[0]
                    .battlefield
                    .iter()
                    .find(|c| c.definition.name == "Gear");
                (
                    said(gear.expect("in play").attached_to.is_none()),
                    said(there.at(sym!("loose:me:Gear")) > 0.0),
                )
            });
        } else {
            asked(rows, name("equip"), "[]", || {
                let (state, request) = case.play(&with("Gear"), Plan::default(), Until::Mine);
                let options = request.options.iter().filter(|o| {
                    o.kind == ActionKind::ActivateAbility
                        && targeted(&state, o).iter().any(|t| t == subject)
                });
                let engine = options
                    .filter_map(|o| Some(name_of(&state, o.card_instance_id.as_ref()?)))
                    .filter(|n| n == "Gear")
                    .collect();
                (
                    sorted(engine),
                    net_aimed(case, &read(&state), "activate", "me", subject)
                        .replace("\"Giver of Runes\"", ""),
                )
            });
        }
        // 4. the damage, with no target
        asked(
            rows,
            name("damage to each creature"),
            &format!("20 20 [\"me {subject}\"]"),
            || {
                let plan = Plan {
                    cast: Some("Storm"),
                    ..plan(DeclareAttackers)
                };
                let (state, _) = case.play(&attack, plan, Until::Blocks);
                let there = own(&attack);
                let storm = case.table.net.enabled_transitions(&there).into_iter();
                let storm = storm
                    .into_iter()
                    .find(|t| t.is("cast") && t.card.is_some_and(|c| c == *"Storm"))
                    .expect("the net casts it");
                (left(&state), case.left(&case.go(&there, &storm)))
            },
        );
        // 5. the damage in combat, of a creature it blocks
        let duel = |foe: &str| {
            let mine = vec![at(subject, json!({"blocking": foe})), at(GIVER, json!({}))];
            let foe = vec![at(foe, json!({"attacking": "me", "tapped": true}))];
            case.position("opponent", "declareBlockers", mine, foe, &[])
        };
        for (foe, rule) in [
            (
                "Soldier",
                format!("20 20 [\"me Giver of Runes\", \"me {subject}\"]"),
            ),
            (
                "Gold",
                format!("20 20 [\"me Giver of Runes\", \"me {subject}\"]"),
            ),
            ("Stray", "20 20 [\"me Giver of Runes\"]".into()),
        ] {
            asked(
                rows,
                name(&format!("it blocks {foe}, played")),
                &rule,
                || {
                    let (state, _) = case.play(&duel(foe), plan(DeclareBlockers), Until::After);
                    (
                        left(&state),
                        case.left(&case.fought(&own(&duel(foe)), "opponent")),
                    )
                },
            );
            asked(rows, name(&format!("it blocks {foe}, read")), &rule, || {
                let (before, _) = case.play(&duel(foe), plan(DeclareBlockers), Until::Mine);
                let (state, _) = case.play(&duel(foe), plan(DeclareBlockers), Until::After);
                (
                    left(&state),
                    case.left(&case.fought(&read(&before), "opponent")),
                )
            });
        }
    }
    // 6. given once it is blocked: it stays blocked; with trample the rest goes through, and lifelink counts what is dealt
    for (subject, foe, rule) in [
        (
            "Ogre",
            "Soldier",
            "20 20 [\"me Giver of Runes\", \"me Ogre\"]",
        ),
        ("Ogre", "Gold", "20 20 [\"me Giver of Runes\", \"me Ogre\"]"),
        ("Ogre", "Stray", "20 20 [\"me Giver of Runes\"]"),
        (
            "Rhino",
            "Soldier",
            "23 19 [\"me Giver of Runes\", \"me Rhino\"]",
        ),
    ] {
        let position = case.position(
            "me",
            "declareBlockers",
            attacking(subject, &[]),
            vec![at(foe, json!({"blocking": subject}))],
            &[],
        );
        let plan = give(DeclareBlockers, subject);
        asked(
            rows,
            format!("{quality}|after blocks|{subject} blocked by {foe}"),
            rule,
            || {
                let (start, _) = case.play(&position, Plan::default(), Until::Start);
                let start = case.table.marking(&start, "me");
                let there = case.go(&start, &case.grant(&start, subject));
                let (state, _) = case.play(&position, plan.clone(), Until::After);
                (left(&state), case.left(&case.fought(&there, "me")))
            },
        );
        asked(
            rows,
            format!("{quality}|after blocks, read|{subject} blocked by {foe}"),
            rule,
            || {
                let (before, _) = case.play(&position, plan.clone(), Until::Mine);
                let (state, _) = case.play(&position, plan.clone(), Until::After);
                (
                    left(&state),
                    case.left(&case.fought(&case.table.marking(&before, "me"), "me")),
                )
            },
        );
    }
}

/// What still differs, by the start of the question: none may be added without a word of why.
const KNOWN: [&str; 0] = [];

#[test]
fn each_part_of_protection_is_as_the_engine_plays_it() {
    let mut rows = vec![];
    for quality in QUALITIES {
        match catch_unwind(AssertUnwindSafe(|| case(quality))) {
            Ok(case) => ask_all(&case, &mut rows),
            Err(_) => println!("PROTECTION|{}|no table", quality.0),
        }
    }
    let mut wrong = 0;
    for Row(name, rule, engine, net) in &rows {
        let said = match (engine == rule, net == rule) {
            (true, true) => "right",
            (true, false) => "NET WRONG",
            (false, true) => "ENGINE WRONG",
            (false, false) => "BOTH WRONG",
        };
        println!("PROTECTION|{name}|{said}|rule {rule}|engine {engine}|net {net}");
        if said != "right" && !KNOWN.iter().any(|known| name.starts_with(known)) {
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0, "of {}", rows.len());
}
