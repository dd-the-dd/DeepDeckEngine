//! The three readers v5 takes from Playbook v2.

use crate::agent::decision::{Action, Card, Decision, text};
use deepdeck_net::{Ir, Set, Sym};

fn targeted(value: &Ir, out: &mut Set<Sym>) {
    for (key, item) in value.entries() {
        match item.get("playerId").sym().filter(|_| *key == "player") {
            Some(id) => {
                out.insert(id);
            }
            None if *key != "manaPayment" => targeted(item, out),
            None => {}
        }
    }
    if value.is_list() {
        value.items().iter().for_each(|item| targeted(item, out));
    }
}

/// The player ids an action's decisions target (`{"player": {"playerId": ...}}`).
pub fn target_players(value: &Ir) -> Set<Sym> {
    let mut out = Set::default();
    targeted(value, &mut out);
    out
}

/// Instance ids in a chosen-object value: "id", {"instanceId"}, or that under "card" or "permanent".
fn chosen_instance_ids(value: &Ir) -> Vec<Sym> {
    let items = if value.is_list() {
        value.items()
    } else {
        std::slice::from_ref(value)
    };
    items
        .iter()
        .filter_map(|item| match item {
            Ir::Str(id) => Some(*id),
            _ if item.is_map() => item
                .find("card")
                .or_else(|| item.find("permanent"))
                .unwrap_or(item)
                .get("instanceId")
                .sym(),
            _ => None,
        })
        .collect()
}

/// The cards the action's decisions bind to its source's costs of `kind` (its `paid` object).
fn cost_cards(decision: &Decision, action: &Action, kind: &str, paid: &str) -> Vec<Card> {
    let Some(source) = decision.card_for(action) else {
        return vec![];
    };
    let choices = action.raw().get("decisions");
    if !choices.is_map() {
        return vec![];
    }
    let all = source.rules();
    let mut rules: Vec<&Ir> = all.iter().filter(|r| r.is_map()).collect();
    if let Ir::Int(index) = choices.get("abilityRuleIndex") {
        if let Some(rule) = usize::try_from(*index).ok().and_then(|i| all.get(i)) {
            rules = Some(rule).filter(|r| r.is_map()).into_iter().collect();
        }
    }
    let mut cards = vec![];
    for rule in rules {
        for cost in rule
            .get("costs")
            .items()
            .iter()
            .chain(rule.get("declaration").get("additionalCosts").items())
        {
            let chosen = cost.get(paid);
            if cost.kind() != kind || chosen.kind() != "chosenObject" {
                continue;
            }
            for id in chosen_instance_ids(choices.get(&chosen.get("id").py_str())) {
                cards.extend(decision.game.card(Some(id)));
            }
        }
    }
    cards
}

/// Permanents an activation or a cast sacrifices as its cost, read from the source's IR.
pub fn sacrificed_as_cost(decision: &Decision, action: &Action) -> Vec<Card> {
    cost_cards(decision, action, "sacrificePermanent", "permanent")
}

/// `_ir_dicts`: every mapping under `value`, the last one first.
pub fn ir_dicts(value: &Ir) -> Vec<&Ir> {
    let (mut found, mut stack) = (vec![], vec![value]);
    while let Some(item) = stack.pop() {
        if item.is_map() {
            found.push(item);
            stack.extend(item.entries().iter().map(|(_, v)| v));
        } else if item.is_list() {
            stack.extend(item.items());
        }
    }
    found
}

/// True when the resolving selection takes cards from our hand and puts them on top of our library (Brainstorm).
pub fn puts_hand_on_library_top(decision: &Decision, choice: &Ir) -> bool {
    let asked = text(choice.get("decisionId"));
    let asked = if asked.is_empty() {
        decision.request_id
    } else {
        asked
    };
    let asked = asked.rsplit(':').next().unwrap_or("");
    if asked.is_empty() {
        return false;
    }
    let raw = decision.raw();
    // the resolving spell has left the stack: the decision names it as its source card
    let mut sources: Vec<Card> = Some(raw.get("sourceCard"))
        .filter(|c| c.is_map())
        .map(|c| Card(c.clone()))
        .into_iter()
        .collect();
    sources.extend(
        decision
            .game
            .stack()
            .into_iter()
            .map(|item| item.get("card"))
            .filter(|c| c.is_map())
            .map(|c| Card(c.clone())),
    );
    sources.extend(decision.game.my_zone("battlefield"));
    sources.extend(decision.game.my_zone("hand"));
    for source in &sources {
        for rule in source.rules() {
            let nodes = ir_dicts(rule);
            let Some(chooser) = nodes
                .iter()
                .find(|n| n.kind() == "chooseCards" && *n.get("id") == *asked)
            else {
                continue;
            };
            if chooser.get("from").get("zone").kind() != "hand" {
                return false;
            }
            let mut fed: Vec<Ir> = vec![asked.into()];
            fed.extend(
                nodes
                    .iter()
                    .filter(|n| {
                        n.kind() == "chooseOrder" && *n.get("objects").get("decisionId") == *asked
                    })
                    .map(|n| n.get("id").py_str().into()),
            );
            return nodes.iter().any(|n| {
                n.kind() == "moveCards"
                    && fed.contains(n.get("cards").get("decisionId"))
                    && n.get("to").kind() == "library"
                    && *n.get("to").get("position") == "top"
            });
        }
    }
    false
}

// The rest of that Python module is not used by v5 and is not ported.
