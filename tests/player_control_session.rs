//! Whole sessions in which one seat makes the other's decisions (CR 724): a
//! person at the table against an agent connected by its websocket, each one
//! controlling the other in turn.

use mtg_engine::agent_protocol::handle_agent_websocket;
use mtg_engine::engine::CardDefinition;
use mtg_engine::model::{PlayableCardInput, compile_playable_card};
use mtg_engine::oracle::OracleCardParseRequest;
use mtg_engine::session::{
    CreateGameSessionRequest, GameSessionManager, GameSessionView, SubmitGameSessionAction,
};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use tungstenite::Message;

const PERSON: &str = "person";
const AGENT: &str = "agent";
/// The turn of the player who activates the control, and the controlled one.
const ACTIVATED_TURN: u64 = 3;
const CONTROLLED_TURN: u64 = 4;
/// The controlled player's next turn, theirs again.
const FREE_TURN: u64 = 6;

fn compiled(id: &str, name: &str, type_line: &str, text: &str) -> CardDefinition {
    compile_playable_card(PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{0}".to_string()),
            oracle_text: Some(text.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles")
    .card
}

fn deck(player: &str) -> Vec<CardDefinition> {
    let mut cards = vec![compiled(
        &format!("{player}-helm"),
        "Helm",
        "Artifact",
        "{T}, Sacrifice Helm: You control target player during that player's next turn.",
    )];
    for index in 0..2 {
        cards.push(compiled(
            &format!("{player}-spark-{index}"),
            &format!("{player} Spark"),
            "Instant",
            "You gain 1 life.",
        ));
    }
    for index in 0..6 {
        cards.push(compiled(
            &format!("{player}-land-{index}"),
            "Quarry",
            "Land",
            "",
        ));
    }
    cards
}

fn seat(player: &str, owner: &str) -> Value {
    let card = |id: String| json!({ "definitionId": id });
    let mut seat = json!({
        "playerId": player,
        "life": 20,
        "hand": (0..2).map(|index| card(format!("{player}-spark-{index}"))).collect::<Vec<_>>(),
        "library": (0..6).map(|index| card(format!("{player}-land-{index}"))).collect::<Vec<_>>(),
    });
    if player == owner {
        seat["battlefield"] = json!([{ "definitionId": format!("{player}-helm") }]);
    }
    seat
}

/// One decision as its seat received it.
#[derive(Clone, Debug)]
struct Asked {
    seat: String,
    turn: u64,
    made_for: String,
    decided_by: Option<String>,
    /// Whether the seat could read the hand of the player it decides for.
    hand_is_seen: bool,
}

type Record = Arc<Mutex<Vec<Asked>>>;

/// Both seats play alike: control the other player, cast one spell of the
/// player they control, and otherwise pass.
fn answer(seat: &str, decision: &Value, state: &Value, asked: &Record) -> String {
    let made_for = decision["playerId"].as_str().expect("a player");
    let other = if seat == PERSON { AGENT } else { PERSON };
    let spark = format!("{made_for} Spark");
    let entry = Asked {
        seat: seat.to_string(),
        turn: state["turnNumber"].as_u64().expect("a turn"),
        made_for: made_for.to_string(),
        decided_by: decision["decidedByPlayerId"]
            .as_str()
            .map(ToOwned::to_owned),
        hand_is_seen: state["players"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|player| player["id"] == made_for)
            .flat_map(|player| player["hand"].as_array().into_iter().flatten())
            .any(|card| card["definition"]["name"] == spark.as_str()),
    };
    let mut asked = asked.lock().expect("the record");
    let first_controlled = made_for != seat && asked.iter().all(|past| past.made_for == past.seat);
    asked.push(entry);
    drop(asked);

    let options = decision["options"].as_array().expect("options");
    let find = |wanted: &dyn Fn(&Value) -> bool| options.iter().find(|action| wanted(action));
    let aims_at_other = |action: &Value| {
        serde_json::to_string(&action["targets"])
            .expect("targets")
            .contains(&format!("\"{other}\""))
    };
    find(&|action| action["kind"] == "activateAbility" && aims_at_other(action))
        .or_else(|| find(&|action| first_controlled && action["kind"] == "castSpell"))
        .or_else(|| {
            find(&|action| {
                ["passPriority", "finishAttackers", "finishBlockers"]
                    .iter()
                    .any(|kind| action["kind"] == *kind)
            })
        })
        .unwrap_or(&options[0])["id"]
        .as_str()
        .expect("an action id")
        .to_string()
}

/// Connects an agent that records every decision sent to its seat.
fn connect_agent(agent_id: &str, asked: Record) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let address = listener.local_addr().expect("its address");
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("the agent connects");
        // The connection ends with the test.
        let _ = handle_agent_websocket(stream);
    });
    let (mut socket, _) =
        tungstenite::connect(format!("ws://{address}/ai/agents/ws")).expect("a websocket");
    let text = |value: Value| Message::Text(value.to_string().into());
    socket
        .send(text(json!({
            "type": "registerAgent",
            "protocolVersion": "mtg-agent/v1",
            "manifest": {
                "schemaVersion": "agent-manifest/v1",
                "agentId": agent_id,
                "name": "Recorder",
                "version": "1.0.0",
                "description": "",
                "agentType": "other",
                "authors": [{ "name": "Author" }],
                "compatibility": {
                    "gameModes": ["free"],
                    "decks": { "selection": "all" },
                    "timeControls": ["extended"],
                    "observationStreams": ["full-observation-stream"],
                    "gameSharing": ["private"]
                }
            },
            "observationStream": "full-observation-stream",
            "timeoutCategory": "extended",
            "gameSharing": "private"
        })))
        .expect("the registration");
    let accepted: Value =
        serde_json::from_str(&socket.read().expect("a reply").into_text().expect("text"))
            .expect("json");
    assert_eq!(accepted["type"], "registrationAccepted", "{accepted}");
    std::thread::spawn(move || {
        while let Ok(message) = socket.read() {
            let Ok(message) = message.into_text() else {
                continue;
            };
            let Ok(message) = serde_json::from_str::<Value>(&message) else {
                continue;
            };
            let request_id = &message["requestId"];
            let reply = match message["type"].as_str() {
                Some("startingSituationRequested") => {
                    json!({ "type": "startingSituationCompleted", "requestId": request_id })
                }
                Some("decisionRequested") => json!({
                    "type": "decisionSubmitted",
                    "requestId": request_id,
                    "actionId": answer(
                        message["playerId"].as_str().expect("the agent's seat"),
                        &message["decision"],
                        &message["observationUpdate"]["observation"],
                        &asked,
                    ),
                }),
                _ => continue,
            };
            if socket.send(text(reply)).is_err() {
                break;
            }
        }
    });
}

/// Plays until the controlled player's next turn is over; `owner` starts with
/// the Helm.
fn play(owner: &str, agent_id: &str) -> (Vec<Asked>, GameSessionView, Vec<Value>) {
    let asked = Record::default();
    connect_agent(agent_id, Arc::clone(&asked));
    let request: CreateGameSessionRequest = serde_json::from_value(json!({
        "setup": {
            "players": [PERSON, AGENT].map(|player| json!({
                "id": player,
                "name": player,
                "startingLife": 20,
                "cards": deck(player),
            })),
            "openingHandSize": 0,
            "startingPlayer": 0,
        },
        "seed": 5,
        "maxTurns": 12,
        "recordAnalytics": false,
        "humanPlayerIds": [PERSON],
        "aiControllerByPlayerId": { AGENT: format!("agent:{agent_id}") },
        "position": {
            "turnNumber": ACTIVATED_TURN,
            "activePlayerId": owner,
            "step": "precombatMain",
            "players": [seat(PERSON, owner), seat(AGENT, owner)],
        },
    }))
    .expect("a session request");
    let manager = GameSessionManager::new();
    let mut view = manager.create(request).expect("the session starts");
    let mut waits = Vec::new();
    for _ in 0..400 {
        if u64::from(view.state.turn_number) > FREE_TURN {
            let asked = asked.lock().expect("the record").clone();
            return (asked, view, waits);
        }
        let decision = view.decision.as_ref().unwrap_or_else(|| {
            panic!(
                "the game stopped on turn {}: {:?}",
                view.state.turn_number, view.error
            )
        });
        waits.push(
            manager
                .spectator_frames(&view.session_id, None)
                .expect("the spectator stream")["activity"]
                .clone(),
        );
        let action_id = answer(
            PERSON,
            &serde_json::to_value(decision).expect("a decision"),
            &serde_json::to_value(&view.state).expect("a state"),
            &asked,
        );
        view = manager
            .submit(
                &view.session_id,
                SubmitGameSessionAction {
                    action_id,
                    card_instance_ids: None,
                    card_name: None,
                    decision_id: decision.id.clone(),
                    open: None,
                    close: false,
                    number_value: None,
                    revision: view.revision,
                },
            )
            .expect("the answer is accepted");
    }
    panic!("the game does not move on: {:?}", view.decision);
}

fn check(controller: &str, controlled: &str, asked: &[Asked], view: &GameSessionView) {
    let on_turn = |turn: u64| asked.iter().filter(move |entry| entry.turn == turn);
    let made_for_controlled: Vec<_> = on_turn(CONTROLLED_TURN)
        .filter(|entry| entry.made_for == controlled)
        .collect();
    assert!(!made_for_controlled.is_empty(), "{asked:#?}");
    for entry in &made_for_controlled {
        assert_eq!(entry.seat, controller, "{entry:?}");
        assert_eq!(entry.decided_by.as_deref(), Some(controller), "{entry:?}");
    }
    assert!(made_for_controlled[0].hand_is_seen, "{asked:#?}");
    // Every other decision of the game stays with its own player.
    for entry in asked.iter().filter(|entry| entry.turn != CONTROLLED_TURN) {
        assert_eq!(entry.seat, entry.made_for, "{entry:?}");
        assert_eq!(entry.decided_by, None, "{entry:?}");
    }
    assert!(
        on_turn(FREE_TURN).any(|entry| entry.seat == controlled),
        "the controlled player decides again: {asked:#?}"
    );
    // The spell the controller cast belongs to the controlled player.
    for player in &view.state.players {
        let expected = if player.id == controlled { 21 } else { 20 };
        assert_eq!(player.life, expected, "{}", player.id);
    }
}

#[test]
fn a_person_plays_the_turn_of_the_agent_they_control() {
    let (asked, view, waits) = play(PERSON, "org.example.controlled");
    check(PERSON, AGENT, &asked, &view);
    let for_agent: Vec<_> = waits
        .iter()
        .filter(|activity| activity.get("forPlayerId").is_some())
        .collect();
    assert!(!for_agent.is_empty(), "{waits:#?}");
    for activity in for_agent {
        assert_eq!(activity["playerId"], PERSON, "{activity}");
        assert_eq!(activity["forPlayerId"], AGENT, "{activity}");
    }
}

#[test]
fn an_agent_plays_the_turn_of_the_person_it_controls() {
    let (asked, view, waits) = play(AGENT, "org.example.controller");
    check(AGENT, PERSON, &asked, &view);
    // The person is never waited for on behalf of anybody.
    assert!(
        waits
            .iter()
            .all(|activity| activity.get("forPlayerId").is_none()),
        "{waits:#?}"
    );
}
