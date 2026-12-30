//! What an effect lets happen, forbids or changes for a time: the Engine's list of moves and the net's are the same, while it
//! lasts and once it is over.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const WHISPER: Printed = (
    "Night's Whisper",
    "Sorcery",
    "{1}{B}",
    "",
    "You draw two cards and you lose 2 life.",
);
const RING: Printed = (
    "Tormod's Crypt",
    "Artifact",
    "{0}",
    "",
    "{T}, Sacrifice this artifact: Exile target player's graveyard.",
);
const MOTHER: Printed = (
    "Mother of Runes",
    "Creature — Human Cleric",
    "{W}",
    "1/1",
    "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
);

/// My turn or not, this step, with this pool, hand, graveyard and battlefield; the other player's battlefield.
#[derive(Default)]
pub struct Scene<'a> {
    pub step: &'a str,
    pub theirs: bool,
    pub pool: &'a [&'a str],
    pub hand: &'a [&'a str],
    pub graveyard: &'a [&'a str],
    pub mine: Vec<Value>,
    pub foes: Vec<Value>,
}
impl Scene<'_> {
    pub fn position(&self) -> Value {
        let named = |cards: &[&str]| -> Vec<Value> {
            cards.iter().map(|c| json!({"definitionId": c})).collect()
        };
        let library = vec![json!({"definitionId": "Swamp"}); 15];
        json!({
            "turnNumber": 3,
            "activePlayerId": if self.theirs { "opponent" } else { "me" },
            "step": if self.step.is_empty() { "precombatMain" } else { self.step },
            "players": [
                {"playerId": "me", "life": 20, "manaPool": self.pool, "hand": named(self.hand), "graveyard": named(self.graveyard),
                 "battlefield": self.mine, "library": library},
                {"playerId": "opponent", "life": 20, "battlefield": self.foes, "library": library},
            ]
        })
    }
}

pub fn deck(cards: &[Printed]) -> Vec<Printed> {
    let mut deck: Vec<Printed> = cards.iter().flat_map(|c| [*c; 4]).collect();
    deck.extend([SWAMP; 24]);
    deck
}

/// The option that casts or activates this card.
pub fn option_of(state: &GameState, request: &EngineDecisionRequest, name: &str) -> Option<usize> {
    request.options.iter().position(|o| {
        matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility)
            && o.card_instance_id
                .as_ref()
                .is_some_and(|id| name_of(state, id) == name)
    })
}
pub fn idle(request: &EngineDecisionRequest) -> usize {
    let quiet = [
        ActionKind::PassPriority,
        ActionKind::FinishAttackers,
        ActionKind::FinishBlockers,
    ];
    let found = request.options.iter().position(|o| quiet.contains(&o.kind));
    found.unwrap_or(0)
}

/// The two lists of my moves at my first priority of this scene, the same, and what they are.
pub fn same(table: &Table, scene: &Scene) -> BTreeSet<String> {
    let mine = |request: &EngineDecisionRequest| {
        request.player_id == "me" && request.kind == DecisionKind::Priority
    };
    let asked = table.try_turns(&scene.position(), 1, |_, request| {
        (!mine(request)).then(|| idle(request))
    });
    // the Engine does not ask a player who can do nothing: the list is empty then
    let (state, engine) = match asked.filter(|(_, request)| mine(request)) {
        Some((state, request)) => {
            let engine = offered(&state, &request);
            (state, engine)
        }
        None => (table.placed(&scene.position()), BTreeSet::new()),
    };
    let net = table.whole(|| allowed(table.net(), &table.marking(&state, "me")));
    assert_eq!(net, engine);
    engine
}
/// The same once I played `first` and it resolved.
pub fn same_after(table: &Table, scene: &Scene, first: &str) -> BTreeSet<String> {
    let mut played = false;
    let (state, request) = table.play(&scene.position(), |state, request| {
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        if !mine {
            return Some(idle(request));
        }
        if !played {
            played = true;
            return Some(option_of(state, request, first).expect("it may be played"));
        }
        (!state.stack.is_empty()).then(|| idle(request))
    });
    let engine = offered(&state, &request);
    let net = table.whole(|| allowed(table.net(), &table.marking(&state, "me")));
    assert_eq!(net, engine, "read after {first}");
    engine
}
pub fn has(moves: &BTreeSet<String>, one: &str) -> bool {
    moves.contains(one)
}

#[test]
fn flash_given_for_the_turn() {
    let wind: Printed = (
        "Borne Upon a Wind",
        "Instant",
        "{1}{U}",
        "",
        "You may cast spells this turn as though they had flash.\nDraw a card.",
    );
    let table = Table::new(&deck(&[wind, BEARS]), &[SWAMP; 24]);
    let scene = Scene {
        step: "endStep",
        pool: &["U", "U", "G", "G"],
        hand: &["Borne Upon a Wind", "Grizzly Bears"],
        ..Scene::default()
    };
    assert!(!has(&same(&table, &scene), "cast Grizzly Bears"));
    assert!(has(
        &same_after(&table, &scene, "Borne Upon a Wind"),
        "cast Grizzly Bears"
    ));
}

#[test]
fn flash_given_until_my_next_turn() {
    let teferi: Printed = (
        "Teferi, Time Raveler",
        "Legendary Planeswalker — Teferi",
        "{1}{W}{U}",
        "",
        "Each opponent can cast spells only any time they could cast a sorcery.\n+1: Until your next turn, you may cast sorcery spells as though they had flash.\n−3: Return up to one target artifact, creature, or enchantment to its owner's hand. Draw a card.",
    );
    let table = Table::new(&deck(&[teferi, WHISPER, BEARS]), &[SWAMP; 24]);
    let mut mine: Vec<Value> = (0..4)
        .map(|n| at("Swamp", json!({"localId": format!("swamp {n}")})))
        .collect();
    mine.push(at(
        "Teferi, Time Raveler",
        json!({"counters": {"loyalty": 4}}),
    ));
    let scene = Scene {
        hand: &["Night's Whisper", "Grizzly Bears"],
        mine,
        ..Scene::default()
    };
    let mut used = false;
    let mut seen = vec![];
    let _ = table.play_turns(&scene.position(), 3, |state, request| {
        if request.player_id != "me" || request.kind != DecisionKind::Priority {
            return Some(idle(request));
        }
        if !used {
            used = true;
            let plus = request.options.iter().position(|o| {
                o.kind == ActionKind::ActivateAbility
                    && o.targets.is_empty()
                    && o.card_instance_id
                        .as_ref()
                        .is_some_and(|id| name_of(state, id).starts_with("Teferi"))
            });
            return plus;
        }
        if state.stack.is_empty() {
            let engine = has(&offered(state, request), "cast Night's Whisper");
            let marking = with_mana(&table.marking(state, "me"));
            let net = has(&allowed(&table.net, &marking), "cast Night's Whisper");
            assert_eq!(net, engine, "turn {}, {:?}", state.turn_number, state.step);
            seen.push((state.turn_number, engine));
        }
        Some(idle(request))
    });
    assert!(
        seen.contains(&(4, true)) && seen.contains(&(5, false)),
        "{seen:?}"
    );
}

#[test]
fn a_prohibition_for_the_turn_stops_the_other_player_alone() {
    let silence: Printed = (
        "Silence",
        "Instant",
        "{W}",
        "",
        "Your opponents can't cast spells this turn.",
    );
    let table = Table::new(&deck(&[silence, BEARS]), &deck(&[silence, PLAINS]));
    let scene = Scene {
        pool: &["W", "G", "G"],
        hand: &["Silence", "Grizzly Bears"],
        ..Scene::default()
    };
    assert!(has(
        &same_after(&table, &scene, "Silence"),
        "cast Grizzly Bears"
    ));
}

pub const KARN: Printed = (
    "Karn, the Great Creator",
    "Legendary Planeswalker — Karn",
    "{4}",
    "",
    "Activated abilities of artifacts your opponents control can't be activated.\n+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.\n−2: You may reveal an artifact card you own from outside the game or choose a face-up artifact card you own in exile. Put that card into your hand.",
);

/// The option of my first `Karn` ability that targets this permanent.
fn animating(state: &GameState, request: &EngineDecisionRequest, name: &str) -> Option<usize> {
    request
        .options
        .iter()
        .position(|o| o.kind == ActionKind::ActivateAbility && targeted(state, o) == [name])
}

#[test]
fn an_artifact_made_a_creature_until_my_next_turn() {
    let idol: Printed = (
        "Darksteel Pendant",
        "Artifact",
        "{2}",
        "",
        "Indestructible\n{1}, {T}: Scry 1.",
    );
    let relic: Printed = (
        "Dragon's Claw",
        "Artifact",
        "{2}",
        "",
        "Whenever a player casts a red spell, you may gain 1 life.",
    );
    let table = Table::new(
        &deck(&[KARN, relic, RING, BEARS]),
        &deck(&[relic, RING, BEARS, idol]),
    );
    let scene = Scene {
        mine: vec![
            at(
                "Karn, the Great Creator",
                json!({"counters": {"loyalty": 5}}),
            ),
            at("Dragon's Claw", json!({})),
            at("Swamp", json!({})), // (its mana: the Engine asks me in every step)
            at("Grizzly Bears", json!({})),
        ],
        foes: vec![
            at("Tormod's Crypt", json!({})),
            at("Grizzly Bears", json!({"localId": "bear"})),
        ],
        ..Scene::default()
    };
    // whom it may choose
    let (state, request) = table.play(&scene.position(), |_, _| None);
    let marking = table.marking(&state, "me");
    let engine: BTreeSet<String> = request
        .options
        .iter()
        .filter(|o| o.kind == ActionKind::ActivateAbility)
        .flat_map(|o| targeted(&state, o))
        .collect();
    let moves = table.net.enabled_transitions(&marking);
    let plus = |name: &str| {
        let found = moves
            .iter()
            .find(|t| t.told("animates").truthy() && t.told("target") == name);
        found.or_else(|| {
            moves
                .iter()
                .find(|t| t.is("activate") && t.told("target") == name)
        })
    };
    let net: BTreeSet<String> = moves
        .iter()
        .filter(|t| t.is("activate") && t.told("target").truthy())
        .map(|t| t.told("target").text().to_owned())
        .collect();
    assert_eq!(net, engine);
    // what becomes of it, compared with the same position in the Engine
    for name in ["Dragon's Claw", "Tormod's Crypt"] {
        let mut used = false;
        let (after, _) = table.play(&scene.position(), |state, request| {
            if !used {
                used = true;
                return animating(state, request, name);
            }
            (!state.stack.is_empty()).then(|| idle(request))
        });
        let mine = table
            .net
            .settle(&table.net.fire(&marking, plus(name).expect("a move")));
        let read = table.marking(&after, "me");
        let shown = |m: &Marking| -> Vec<String> {
            let mut held: Vec<String> = m
                .iter()
                .filter(|(p, v)| {
                    *v != 0.0
                        && (p.contains(name) && !p.starts_with("lib")
                            || p.starts_with("creatures:")
                            || p.starts_with("perms:"))
                })
                .map(|(p, v)| format!("{p}={v}"))
                .collect();
            held.sort();
            held
        };
        assert_eq!(shown(&mine), shown(&read), "{name}");
    }
    // when it is a creature: whether it may attack, block, and in whose turns
    let mut used = false;
    let mut seen = vec![];
    let _ = table.play_turns(&scene.position(), 3, |state, request| {
        if !used {
            used = true;
            return animating(state, request, "Dragon's Claw");
        }
        if request.kind == DecisionKind::Priority
            && request.player_id == "me"
            && state.stack.is_empty()
        {
            let id = |c: &&deepdeck_engine_runtime::engine::CardInstance| {
                c.definition.name == "Dragon's Claw"
            };
            let claw = state.players[0]
                .battlefield
                .iter()
                .find(id)
                .expect("in play");
            let stats = GameEngine::calculated_permanent_stats(state);
            let engine = stats[&claw.instance_id].current_power == Some(2);
            let marking = table.marking(state, "me");
            let net = marking
                .iter()
                .any(|(p, v)| v > 0.0 && p.contains("Dragon's Claw+creature"));
            assert_eq!(net, engine, "turn {}, {:?}", state.turn_number, state.step);
            seen.push((state.turn_number, engine));
        }
        Some(idle(request))
    });
    assert!(
        seen.contains(&(4, true)) && seen.contains(&(5, false)),
        "{seen:?}"
    );
}

#[test]
fn an_artifact_made_a_creature_stays_one_when_a_protection_ends() {
    let claw: Printed = (
        "Dragon's Claw",
        "Artifact",
        "{2}",
        "",
        "Whenever a player casts a red spell, you may gain 1 life.",
    );
    let table = Table::new(&deck(&[KARN, claw, MOTHER]), &deck(&[BEARS]));
    let scene = Scene {
        mine: vec![
            at(
                "Karn, the Great Creator",
                json!({"counters": {"loyalty": 5}}),
            ),
            at("Dragon's Claw", json!({})),
            at("Swamp", json!({})), // (its mana: the Engine asks me in every step)
            at("Mother of Runes", json!({})),
        ],
        ..Scene::default()
    };
    // Karn makes it a creature, then Mother of Runes protects it for the turn; Mother of Runes is the other creature
    let mut used = 0;
    let mut seen = BTreeSet::new();
    let _ = table.play_turns(&scene.position(), 3, |state, request| {
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine || !state.stack.is_empty() {
            return Some(idle(request));
        }
        if used == 1 {
            let marking = table.marking(state, "me");
            let moves = table.net.enabled_transitions(&marking);
            let protects: Vec<_> = moves
                .iter()
                .filter(|t| t.is("activate") && t.card == Some("Mother of Runes".into()))
                .filter(|t| t.told("kind").text().starts_with("Dragon's Claw")) // (whom a grant is for)
                .collect();
            assert!(!protects.is_empty(), "the net protects it too");
            for one in protects {
                let after = table.net.settle(&table.net.fire(&marking, one));
                assert_eq!(after.of("creatures:me"), 2.0, "protected");
                let held = after.iter().any(|(p, v)| {
                    v > 0.0 && p.contains("Dragon's Claw+creature") && p.contains("protection:")
                });
                assert!(held, "{}: the protection is on the artifact", one.id);
            }
        }
        if used < 2 {
            used += 1;
            let chosen = animating(state, request, "Dragon's Claw");
            assert!(chosen.is_some(), "ability {used} may target it");
            return chosen;
        }
        let creatures = table.marking(state, "me").of("creatures:me");
        seen.insert((state.turn_number, creatures as u32));
        Some(idle(request))
    });
    let expected = BTreeSet::from([(3, 2), (4, 2), (5, 1)]);
    assert_eq!(seen, expected);
}
