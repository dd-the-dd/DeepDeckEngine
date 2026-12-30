//! One card I play at my first priority, and what there is once it has resolved: in the Engine, and by each way the net has
//! to play it.

use super::lasting::{Scene, idle};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

/// It gives me something to do: the Engine asks nothing of a player who can do nothing.
pub const RELIC: Printed = (
    "Quiet Relic",
    "Artifact",
    "{0}",
    "",
    "{T}, Sacrifice this artifact: You gain 1 life.",
);

/// What the net does not say of these families: none of its `unclassified` starts so.
pub fn reads(table: &Table, families: &[&str]) {
    let said: Vec<String> = table
        .net
        .unclassified
        .iter()
        .filter(|(key, n)| **n > 0 && families.iter().any(|family| key.starts_with(family)))
        .map(|(key, _)| key.to_string())
        .collect();
    assert!(said.is_empty(), "{said:?}");
}
/// The name, power and toughness of each creature in play, by the marking.
pub fn sizes(net: &Live, marking: &Marking) -> Vec<String> {
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let places = deepdeck_net::kinds::in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        if there > 0.0 {
            let power = deepdeck_net::kinds::power_of(*side, *kind, info).value(marking);
            let toughness = deepdeck_net::kinds::toughness_of(*side, *kind, info).value(marking);
            let name = info.card.unwrap_or(*kind);
            held.push(format!("{side} {name} x{there}: {power}/{toughness}"));
        }
    }
    held.sort();
    held
}
fn plays(option: &LegalAction) -> bool {
    matches!(
        option.kind,
        ActionKind::CastSpell | ActionKind::ActivateAbility
    )
}
/// The Engine at my first priority of a scene.
fn first(table: &Table, scene: &Scene) -> (GameState, EngineDecisionRequest) {
    table.play(&scene.position(), |_, request| {
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        (!mine).then(|| idle(request))
    })
}

/// The net once what it has begun is over: what waits on the stack, then the triggers.
fn calm(net: &Live, marking: &Marking) -> Marking {
    let mut now = net.settle(&net.resolve_held(marking));
    for _ in 0..50 {
        let moves = net.enabled_transitions(&now);
        let Some(next) = moves.iter().find(|t| t.is("trigger")) else {
            break;
        };
        now = net.settle(&net.resolve_held(&net.fire(&now, next)));
    }
    now
}
/// Each way the net has to play this card, with what it is aimed at ("" for nothing) and what there is after it.
fn ways(net: &Live, start: &Marking, card: &str) -> Vec<(String, Marking)> {
    let mut found = vec![];
    for t in net.enabled_transitions(start) {
        let mine = t.side == Some("me".into()) && t.card.is_some_and(|c| *c == *card);
        if !mine || !(t.is("cast") || t.is("activate")) {
            continue;
        }
        let after = calm(net, &net.fire(start, &t));
        let moves = net.enabled_transitions(&after);
        let attached: Vec<_> = moves.iter().filter(|to| to.is("attach")).collect();
        if attached.is_empty() {
            let on = t.told("enchants").sym();
            found.push((on.map_or(String::new(), |k| k.to_string()), after));
            continue;
        }
        for to in attached {
            let on = to.told("attach").text().to_string();
            if on != "stays" {
                found.push((on, calm(net, &net.fire(&after, to))));
            }
        }
    }
    found
}

/// Which of these cards I may play and at which creature, the same in the Engine and in the net.
pub fn aims(table: &Table, scene: &Scene, cards: &[&str]) -> BTreeSet<String> {
    let (state, request) = first(table, scene);
    let mut engine = BTreeSet::new();
    for option in request.options.iter().filter(|o| plays(o)) {
        let Some(id) = option.card_instance_id.as_ref() else {
            continue;
        };
        let name = name_of(&state, id);
        if cards.contains(&name.as_str()) {
            let at_it = targeted(&state, option);
            engine.insert(format!("{name} > {}", at_it.join(", ")));
        }
    }
    let marking = table.marking(&state, "me");
    let mut net = BTreeSet::new();
    for card in cards {
        for (on, _) in ways(table.net, &marking, card) {
            net.insert(format!("{card} > {on}"));
        }
    }
    assert_eq!(net, engine);
    engine
}

/// I play these cards in turn, each once the one before has resolved, at this creature ("" for no target): after each, one of
/// the net's ways leads to what the Engine shows, and the next card is played from there. What `read` says at the end.
pub fn after(
    table: &Table,
    scene: &Scene,
    cards: &[(&str, &str)],
    read: impl Fn(&Live, &Marking) -> Vec<String>,
) -> Vec<String> {
    let mut shown: Vec<Marking> = vec![];
    let _ = table.play(&scene.position(), |state, request| {
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        if !mine || !state.stack.is_empty() {
            return Some(idle(request));
        }
        let next = cards.get(shown.len());
        shown.push(table.marking(state, "me"));
        let (card, target) = next?;
        let found = request.options.iter().position(|o| {
            let id = o.card_instance_id.as_ref();
            plays(o)
                && id.is_some_and(|id| name_of(state, id) == *card)
                && (target.is_empty() || targeted(state, o).iter().any(|name| name == target))
        });
        Some(found.unwrap_or_else(|| panic!("the Engine plays {card}")))
    });
    assert_eq!(shown.len(), cards.len() + 1, "each is played");
    let mut now = shown[0].clone();
    for ((card, target), there) in cards.iter().zip(&shown[1..]) {
        let expected = read(table.net, there);
        let made: Vec<(String, Marking)> = ways(table.net, &now, card)
            .into_iter()
            .filter(|(on, _)| on == target)
            .collect();
        let said: Vec<Vec<String>> = made.iter().map(|(_, m)| read(table.net, m)).collect();
        assert!(!made.is_empty(), "the net does not play {card}");
        // (every way: a creature that is new and one that is not are not both there)
        assert!(
            said.iter().all(|m| *m == expected),
            "{expected:?}\n{said:?}"
        );
        now = made[0].1.clone();
    }
    read(table.net, &now)
}
