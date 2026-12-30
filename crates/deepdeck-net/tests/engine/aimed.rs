//! What an activated ability may target, and what of it (CR 602.2b, 601.2c): the target is chosen before the cost is paid, so
//! no player is ever shown a cost paid with the target still open, and nothing is offered without a legal one. The pairs of a
//! source and its target the Engine offers, and those the net does, in the same positions.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::Transition;

/// Gives a colour's protection to another creature, or to any of its controller's.
const GUIDE: Printed = (
    "Plain Guide",
    "Creature — Kor Cleric",
    "{W}",
    "1/2",
    "{T}: Another target creature you control gains protection from the color of your choice until end of turn.",
);
const WARDEN: Printed = (
    "Plain Warden",
    "Creature — Human Cleric",
    "{W}",
    "1/1",
    "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
);
const ARCHER: Printed = (
    "Plain Archer",
    "Creature — Elf Archer",
    "{G}",
    "1/1",
    "{T}: This creature deals 1 damage to target creature an opponent controls.",
);
const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{1}{G}", "2/2", "");
/// White abilities cannot target it, green ones can.
const SHUNNED: Printed = (
    "Plain Shunned",
    "Creature — Beast",
    "{2}",
    "3/3",
    "Protection from white",
);
const BARKED: Printed = (
    "Plain Barked",
    "Creature — Beast",
    "{2}",
    "3/3",
    "Protection from green",
);
const SHOCK: Printed = (
    "Plain Shock",
    "Instant",
    "{0}",
    "",
    "Plain Shock deals 2 damage to target creature.",
);

fn table() -> Table {
    Table::new(
        &[
            GUIDE, GUIDE, GUIDE, WARDEN, WARDEN, ARCHER, ARCHER, BEAR, BEAR, SHUNNED,
        ],
        &[BEAR, BEAR, BARKED, SHOCK],
    )
}
/// My main phase with these creatures ("name" or "name tapped") on each side.
fn position(mine: &[&str], theirs: &[&str]) -> Value {
    let there = |names: &[&str]| -> Vec<Value> {
        let each = names.iter().enumerate();
        each.map(|(n, name)| {
            let ready = name.trim_end_matches(" tapped");
            let id = format!("{ready} {n}");
            at(ready, json!({"localId": id, "tapped": ready != *name}))
        })
        .collect()
    };
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": there(mine)},
        {"playerId": "opponent", "life": 20, "battlefield": there(theirs), "hand": [{"definitionId": "Plain Shock"}]}]})
}

/// "source -> target", of the abilities the Engine offers.
fn pairs(state: &GameState, request: &EngineDecisionRequest) -> BTreeSet<String> {
    let abilities = request
        .options
        .iter()
        .filter(|o| o.kind == ActionKind::ActivateAbility);
    abilities
        .map(|o| {
            let source = o.card_instance_id.as_ref().expect("a source");
            format!(
                "{} -> {}",
                name_of(state, source),
                targeted(state, o).join(", ")
            )
        })
        .collect()
}
/// The creature a move says it targets.
fn aim(net: &Live, t: &Transition) -> Option<Sym> {
    let kind = t.told("target").sym().or(t.told("kind").sym())?;
    let info = net.kinds.iter().find(|((_, k), _)| *k == kind)?.1;
    Some(info.card.unwrap_or(kind))
}
fn net_pairs(net: &Live, marking: &Marking) -> BTreeSet<String> {
    let moves = net.enabled_transitions(marking);
    let mine = moves.iter().filter(|t| t.of("me") && t.is("activate"));
    mine.map(|t| {
        let target = aim(net, t).map_or("nothing".to_owned(), |k| k.to_string());
        format!("{} -> {target}", t.card.expect("a source"))
    })
    .collect()
}
fn first(state: &GameState, request: &EngineDecisionRequest) -> bool {
    request.kind == DecisionKind::Priority && request.player_id == "me" && state.stack.is_empty()
}

#[test]
fn a_source_aims_at_what_it_may_and_at_nothing_else() {
    let table = table();
    let cases: [(&str, &[&str], &[&str]); 12] = [
        ("alone, another is asked", &["Plain Guide"], &[]),
        ("alone, any is asked", &["Plain Warden"], &[]),
        ("nobody to shoot", &["Plain Archer", "Plain Bear"], &[]),
        ("two alike", &["Plain Guide", "Plain Guide"], &[]),
        (
            "two alike, one tapped",
            &["Plain Guide", "Plain Guide tapped"],
            &[],
        ),
        (
            "three alike, two tapped",
            &["Plain Guide", "Plain Guide tapped", "Plain Guide tapped"],
            &[],
        ),
        (
            "the only one is tapped",
            &["Plain Guide tapped", "Plain Bear"],
            &[],
        ),
        (
            "two sources and one other",
            &["Plain Guide", "Plain Warden", "Plain Bear"],
            &["Plain Bear"],
        ),
        (
            "a tapped target",
            &["Plain Guide", "Plain Bear tapped"],
            &[],
        ),
        (
            "protected from the source",
            &["Plain Guide", "Plain Warden tapped", "Plain Shunned"],
            &[],
        ),
        (
            "only the protected one",
            &["Plain Guide", "Plain Shunned"],
            &[],
        ),
        (
            "theirs is protected",
            &["Plain Archer"],
            &["Plain Barked", "Plain Bear"],
        ),
    ];
    let mut wrong = vec![];
    for (title, mine, theirs) in cases {
        let position = position(mine, theirs);
        let Some((state, request)) = table.try_turns(&position, 1, |state, request| {
            (!first(state, request)).then_some(0)
        }) else {
            wrong.push(format!("{title}: I am asked nothing"));
            continue;
        };
        let engine = pairs(&state, &request);
        let net = net_pairs(table.net, &table.marking(&state, "me"));
        if engine != net {
            wrong.push(format!("{title}: the Engine {engine:?}, the net {net:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Each move of an ability names its target before it is paid, and what it leaves asks for none.
#[test]
fn no_cost_is_paid_with_its_target_open() {
    let table = table();
    let position = position(
        &["Plain Guide", "Plain Guide", "Plain Warden", "Plain Archer"],
        &["Plain Bear"],
    );
    let net = table.net;
    let marking = table.marking(&table.placed(&position), "me");
    let moves = net.enabled_transitions(&marking);
    let mine: Vec<_> = moves
        .iter()
        .filter(|t| t.of("me") && t.is("activate"))
        .collect();
    assert!(!mine.is_empty());
    for t in mine {
        assert!(aim(net, t).is_some(), "{} names no target", t.id);
        // one decision: what it leaves is a position to play, or an ability on the stack with its target named
        let after = net.fire(&marking, t);
        for place in net.waiting(&after) {
            for step in net.resolving(place) {
                assert!(
                    step.told("fizzle").truthy() || aim(net, &step).is_some(),
                    "{} waits with no target: {}",
                    t.id,
                    step.id
                );
            }
        }
    }
}

/// The one who answers sees the source tapped and the target named (CR 601.2c, 601.2h), and may shoot that target.
#[test]
fn the_answer_comes_with_the_target_named() {
    let table = table();
    let position = position(&["Plain Guide", "Plain Bear"], &[]);
    let mut done = false;
    let (state, request) = table.play(&position, |state, request| {
        if request.kind == DecisionKind::Priority && request.player_id == "opponent" && done {
            return None;
        }
        let wanted = request.options.iter().position(|o| {
            o.kind == ActionKind::ActivateAbility && targeted(state, o) == ["Plain Bear"]
        });
        if let Some(wanted) = wanted.filter(|_| !done && request.player_id == "me") {
            done = true;
            return Some(wanted);
        }
        Some(0)
    });
    let mine = &state.players[0].battlefield;
    let guide = mine.iter().find(|c| c.definition.name == "Plain Guide");
    assert!(guide.expect("in play").tapped, "the cost is paid");
    assert_eq!(state.stack.len(), 1);
    let named: Vec<String> = state.stack[0]
        .targets
        .values()
        .filter_map(|target| match target {
            TargetRef::Permanent { instance_id } => Some(name_of(&state, instance_id)),
            _ => None,
        })
        .collect();
    assert_eq!(named, ["Plain Bear"]);
    assert!(offered(&state, &request).contains("cast Plain Shock"));
    // the net of that position: nothing of mine is left to choose
    let marking = table.marking(&state, "me");
    assert_eq!(net_pairs(table.net, &marking), BTreeSet::new());
}

/// One given a protection is another state of the same card: it aims at the ordinary ones as before, and they at it.
#[test]
fn a_changed_source_aims_as_before() {
    let table = table();
    let position = position(&["Plain Guide", "Plain Guide", "Plain Bear"], &[]);
    let mut done = false;
    let (state, request) = table.play(&position, |state, request| {
        if done && first(state, request) {
            return None;
        }
        let wanted = request.options.iter().position(|o| {
            o.kind == ActionKind::ActivateAbility && targeted(state, o) == ["Plain Guide"]
        });
        if let Some(wanted) = wanted.filter(|_| !done && request.player_id == "me") {
            done = true;
            return Some(wanted);
        }
        let pass = request
            .options
            .iter()
            .position(|o| o.kind == ActionKind::PassPriority);
        Some(pass.unwrap_or(0))
    });
    let engine = pairs(&state, &request);
    let net = net_pairs(table.net, &table.marking(&state, "me"));
    assert_eq!(engine, net);
}
