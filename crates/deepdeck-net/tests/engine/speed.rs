//! Speed (CR 702.179): a "Max speed" ability waits for a speed of 4, which goes up once a turn as an opponent loses life.

use super::*;
use deepdeck_engine_runtime::engine::GameStep;

const SNARE: Printed = (
    "Perilous Snare",
    "Artifact",
    "{2}{W}",
    "",
    "Start your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\nWhen this artifact enters, exile target nonland permanent an opponent controls until this artifact leaves the battlefield.\nMax speed — {T}: Put a +1/+1 counter on target creature or Vehicle you control. Activate only as a sorcery.",
);
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SHOCK: Printed = (
    "Shock",
    "Instant",
    "{R}",
    "",
    "Shock deals 2 damage to any target.",
);
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "");

fn table() -> Table {
    let deck = [SNARE, BEARS, SHOCK, PLAINS].repeat(6);
    Table::new(&deck, &deck)
}

/// My main phase, with this speed (none at 0) and two Shocks to cast.
fn position(speed: i32) -> Value {
    let library = vec![json!({"definitionId": "Plains"}); 5];
    let counters = if speed > 0 {
        json!({"speed": speed})
    } else {
        json!({})
    };
    let shock = json!({"definitionId": "Shock"});
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "counters": counters, "manaPool": ["R", "R"], "hand": [shock, shock],
         "battlefield": [at("Perilous Snare", json!({})), at("Grizzly Bears", json!({}))], "library": library},
        {"playerId": "opponent", "life": 20, "library": library}]})
}

/// The Engine once I cast that many Shocks at the opponent, everything resolved: the decision left to me.
fn shocked(table: &Table, speed: i32, shocks: usize) -> (GameState, EngineDecisionRequest) {
    let mut left = shocks;
    table.play(&position(speed), |state, request| {
        let mine = request.player_id == "me" && state.step == GameStep::PrecombatMain;
        if mine && state.stack.is_empty() {
            if left == 0 {
                return None;
            }
            left -= 1;
            return request.options.iter().position(|o| {
                let face = |t: &TargetRef| matches!(t, TargetRef::Player { player_id } if player_id == "opponent");
                o.kind == ActionKind::CastSpell && o.targets.values().any(face)
            });
        }
        let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
        request.options.iter().position(pass)
    })
}

fn speed_of(state: &GameState) -> f64 {
    let speed = state.players[0].counters.get("speed").copied();
    speed.map_or(0.0, |n| n as f64)
}

const ACTIVATED: &str = "activate Perilous Snare";

/// Whether the Engine and the net let me use the ability; both say the same.
#[track_caller]
fn at_most_speed(table: &Table, (state, request): &(GameState, EngineDecisionRequest)) -> bool {
    let marking = table.net.settle(&table.marking(state, "me"));
    let engine = offered(state, request).contains(ACTIVATED);
    assert_eq!(marking.at("speed:me".into()), speed_of(state));
    assert_eq!(
        allowed(table.net, &marking).contains(ACTIVATED),
        engine,
        "{:?}",
        lacking(table.net, &marking, "activate:me:Perilous Snare")
    );
    engine
}

#[test]
fn the_ability_waits_for_the_speed_of_four() {
    let table = table();
    for speed in 1..=4 {
        let read = at_most_speed(&table, &shocked(&table, speed, 0));
        assert_eq!(read, speed == 4, "speed {speed}");
    }
}

#[test]
fn life_the_opponent_loses_raises_it_once_a_turn() {
    let table = table();
    for (speed, shocks, max) in [(3, 1, true), (2, 1, false), (2, 2, false)] {
        let after = shocked(&table, speed, shocks);
        assert_eq!(
            at_most_speed(&table, &after),
            max,
            "speed {speed}, {shocks} Shocks"
        );
    }
}

/// The net's own Shocks give the speed the Engine's give.
#[test]
fn the_net_raises_it_as_the_engine_does() {
    let table = table();
    for speed in 0..=4 {
        let (state, _) = shocked(&table, speed, 0);
        let mut marking = table.net.settle(&table.marking(&state, "me"));
        for shocks in 1..=2_i32 {
            let before = marking.at("lifeLost:opponent".into());
            let casts = table.net.enabled_transitions(&marking);
            marking = casts
                .iter()
                .filter(|t| t.is("cast") && t.of("me") && t.card == Some("Shock".into()))
                .map(|t| table.net.settle(&table.net.fire(&marking, t)))
                .find(|after| after.at("lifeLost:opponent".into()) == before + 2.0)
                .expect("a Shock at the opponent");
            let engine = shocked(&table, speed, shocks as usize).0;
            assert_eq!(
                marking.at("speed:me".into()),
                speed_of(&engine),
                "speed {speed}, {shocks} Shocks"
            );
        }
    }
}
