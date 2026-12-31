//! Port of `game_pieces.py`: the Engine's predefined tokens, and a card's rules rewritten before they are read.

use crate::cards::card_fields::is_digits;
use crate::cards::own_subtypes::with_own_subtypes;
use crate::{Ir, Map, Set, Sym, ir, sym};
use std::sync::LazyLock;

static DEFINITIONS: LazyLock<Map<Sym, Ir>> = LazyLock::new(|| {
    let data = Ir::parse(include_str!("game_pieces.json")).expect("the predefined tokens");
    data.get("definitions")
        .entries()
        .iter()
        .map(|(key, value)| (key.to_lowercase().into(), value.clone()))
        .collect()
});

/// `int(x)` of an IR amount given as a number or as `{"kind": "integer", "value": n}`.
fn whole(value: &Ir, default: i64) -> i64 {
    if value.is_map() {
        value
            .find("value")
            .and_then(Ir::num)
            .map_or(default, |n| n as i64)
    } else {
        value.num().map_or(default, |n| n as i64)
    }
}

pub fn separate_modes(definition: &Ir) -> Ir {
    fn repeats(rule: &Ir) -> Map<Sym, i64> {
        rule.get("declaration")
            .get("decisions")
            .items()
            .iter()
            .filter(|d| d.kind() == "chooseModes" && d.get("allowRepeated").truthy())
            .map(|d| (d.get("id").py_str().into(), whole(d.get("maximum"), 0)))
            .collect()
    }
    fn read(node: &Ir, most: &Map<Sym, i64>) -> Ir {
        if let Ir::List(items) = node {
            return Ir::list(items.iter().map(|item| read(item, most)));
        }
        if !node.is_map() {
            return node.clone();
        }
        let known = |id: &Ir| id.sym().is_some_and(|s| most.contains_key(&s));
        if node.kind() == "selectionCountAtLeast" && known(node.get("selection").get("decisionId"))
        {
            let nth = node.get("minimum");
            let nth = if nth.is_map() || nth.truthy() {
                whole(nth, 1)
            } else {
                1
            };
            return ir!({"kind": "selectionContains", "selection": node.get("selection"), "value": nth_mode(node.get("value"), nth)});
        }
        if node.kind() == "chooseModes"
            && let Some(count) = most.get(&Sym::from(node.get("id").py_str()))
        {
            let options: Vec<Sym> = node
                .get("options")
                .items()
                .iter()
                .flat_map(|o| (0..*count).map(move |n| nth_mode(o, n + 1)))
                .collect();
            return node.with("options", options);
        }
        Ir::map(
            node.entries()
                .iter()
                .map(|(key, value)| (*key, read(value, most))),
        )
    }
    let rules = definition.get("rules").items();
    if rules.iter().all(|rule| repeats(rule).is_empty()) {
        return definition.clone();
    }
    definition.with(
        "rules",
        Ir::list(rules.iter().map(|rule| {
            let most = repeats(rule);
            if most.is_empty() {
                rule.clone()
            } else {
                read(rule, &most)
            }
        })),
    )
}

/// A paragraph of a spell that does something to a target an earlier paragraph chose ("Revolt — Destroy that creature if
/// ..."), read as the end of that paragraph: a target is known where it is declared, and a spell does all it says in order
/// (CR 608.2c). The paragraph stays, empty, so that every other one keeps its rank.
pub fn one_spell_ability(definition: &Ir) -> Ir {
    let declares = |rule: &Ir| -> Set<Sym> {
        let decisions = rule.get("declaration").get("decisions").items();
        decisions.iter().filter_map(|d| d.get("id").sym()).collect()
    };
    let mut rules: Vec<Ir> = definition.get("rules").items().to_vec();
    let mut changed = false;
    for at in 1..rules.len() {
        // (a paragraph with choices or costs of its own is left as it is)
        if rules[at].kind() != "spellAbility" || rules[at].get("declaration").truthy() {
            continue;
        }
        let named: Set<Sym> = rules[at]
            .get("effects")
            .walk()
            .into_iter()
            .filter(|node| matches!(node.kind(), "chosenTarget" | "chosenTargets"))
            .filter_map(|node| node.get("id").sym())
            .collect();
        let first = (0..at).find(|before| {
            let there = declares(&rules[*before]);
            rules[*before].kind() == "spellAbility"
                && !named.is_empty()
                && named.iter().all(|id| there.contains(id))
        });
        let Some(first) = first else {
            continue;
        };
        let does = |rule: &Ir| rule.get("effects").items().to_vec();
        let all = [does(&rules[first]), does(&rules[at])].concat();
        rules[first] = rules[first].with("effects", Ir::list(all));
        rules[at] = rules[at].with("effects", Ir::list(Vec::<Ir>::new()));
        changed = true;
    }
    if changed {
        definition.with("rules", Ir::list(rules))
    } else {
        definition.clone()
    }
}

/// A card's definition as both the graph and the builder read it: one path names the same effect in the two.
pub fn as_read(definition: &Ir) -> Ir {
    let own = one_spell_ability(&with_own_subtypes(definition));
    let modes = separate_modes(&milled_one_by_one(&exiled_as_moved(&own)));
    reflexes_apart(&with_chapter_abilities(&paid_as_it_resolves(&modes)))
}

/// "Exile target card from a graveyard" is a card moved to exile, as the other cards an effect moves.
fn exiled_as_moved(definition: &Ir) -> Ir {
    const EXILES: &str = "exileTargetCards";
    fn read(node: &Ir) -> Ir {
        if let Ir::List(items) = node {
            return Ir::list(items.iter().map(read));
        }
        if !node.is_map() {
            return node.clone();
        }
        let node = Ir::map(node.entries().iter().map(|(key, held)| (*key, read(held))));
        if node.kind() != EXILES || node.get("cards").kind() != "chosenTargets" {
            return node;
        }
        node.with("kind", "moveCards")
            .with("to", ir!({"kind": "exile"}))
    }
    let rules = definition.get("rules");
    if !rules.walk().iter().any(|node| node.kind() == EXILES) {
        return definition.clone();
    }
    definition.with("rules", read(rules))
}

/// The effect left where a trigger made its reflexive one: `rule` is the number of the latter (`reflexes_apart`).
const MAKES_TRIGGER: &str = "makesTrigger";
/// On a rule moved out of the trigger that makes it: the number of that trigger.
const MADE_BY: &str = "madeBy";

/// "You may pay {E}{E}{E}. When you do, ... target attacking creature": the target is chosen once the cost is paid, by a
/// second trigger that uses the stack (CR 603.12). That one is read as an ability of its own, after the printed ones so that
/// they keep their numbers; the first asks for the cost and makes it trigger.
fn reflexes_apart(definition: &Ir) -> Ir {
    let mut rules = definition.get("rules").items().to_vec();
    let printed = rules.len();
    for at in 0..printed {
        let Some((cost, ability)) = paid_then_triggers(&rules[at]) else {
            continue;
        };
        let makes = ir!({"kind": MAKES_TRIGGER, "rule": rules.len() as i64});
        let pays = ir!({"kind": "optionalPayCostPerformEffects", "cost": cost, "effects": Ir::list([makes])});
        rules[at] = rules[at].with("effects", Ir::list([pays]));
        rules.push(ability.with(MADE_BY, at as i64));
    }
    if rules.len() == printed {
        definition.clone()
    } else {
        definition.with("rules", Ir::list(rules))
    }
}

/// What a trigger may be paid, and the trigger that makes, when it does nothing else.
pub fn paid_then_triggers(rule: &Ir) -> Option<(Ir, Ir)> {
    let [first] = rule.get("effects").items() else {
        return None;
    };
    let (cost, then) = match first.kind() {
        "optionalPayCostPerformEffects" if !first.get("declineEffects").truthy() => {
            (first.get("cost"), first.get("effects"))
        }
        "optionalAction" if !first.get("onDeclined").truthy() => {
            (first.get("action"), first.get("onPerformed"))
        }
        _ => return None,
    };
    let [then] = then.items() else {
        return None;
    };
    let ability = then.get("ability");
    // (what names the object paid or the first event is read with the first trigger, which knows them)
    let said = ability.repr();
    let apart = ["bindPaidObject", "bind"]
        .iter()
        .flat_map(|key| [first.get(key), cost.get(key)])
        .filter(|bound| bound.truthy())
        .all(|bound| !said.contains(&format!("'{}'", bound.py_str())))
        && !["'triggering", "'observedEvent"]
            .iter()
            .any(|word| said.contains(word));
    (rule.kind() == "triggeredAbility"
        && then.kind() == "createReflexiveTrigger"
        && ability.kind() == "triggeredAbility"
        && apart
        && crate::build::tolls::is_price(cost))
    .then(|| (cost.clone(), ability.clone()))
}

/// The cost a trigger asks for and the number of the ability that triggers once it is paid (`reflexes_apart`).
pub fn price_of_trigger(rule: &Ir) -> Option<(Ir, i64)> {
    let [first] = rule.get("effects").items() else {
        return None;
    };
    let [makes] = first.get("effects").items() else {
        return None;
    };
    let number = makes
        .get("rule")
        .num()
        .filter(|_| makes.kind() == MAKES_TRIGGER)?;
    Some((first.get("cost").clone(), number as i64))
}

/// The number the net gives an ability of this card: that of its printed rule, or of the trigger one of them makes.
pub fn number_as_read(definition: &Ir, rule: &Ir) -> Option<usize> {
    let printed = definition.get("rules").items().iter();
    printed.clone().position(|r| r == rule).or_else(|| {
        let makes = |r: &Ir| r.repr().contains("'createReflexiveTrigger'");
        if !printed.clone().any(makes) {
            return None;
        }
        let read = as_read(definition);
        let mut read = read.get("rules").items().iter();
        read.position(|r| r.has(MADE_BY) && r.without(&[MADE_BY]) == *rule)
    })
}

/// "Reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard":
/// the top card milled, again for as long as it is not a land. The same cards reach the graveyard, and what a process that
/// starts over is read with (`repeated_process`) reads it.
pub fn milled_one_by_one(definition: &Ir) -> Ir {
    fn process(rule: &Ir) -> Option<Ir> {
        let [reveal, moved] = rule.get("effects").items() else {
            return None;
        };
        let bound = ir!({"kind": "boundObjects", "binding": reveal.get("bind")});
        let one = ir!({"kind": "integer", "value": 1_i64});
        if reveal.kind() != "revealFromTopUntilCount"
            || *reveal.get("count") != one
            || !reveal.get("where").truthy()
            || !reveal.get("bind").truthy()
            || reveal.get("stopCardBind").truthy()
            || reveal.get("zone").kind() != "library"
            || moved.kind() != "moveCards"
            || moved.get("to").kind() != "graveyard"
            || *moved.get("cards") != bound
        {
            return None;
        }
        let player = reveal.get("performer").or(reveal.get("zone").get("player"));
        let bind = Sym::new("milledUntil");
        let mill = ir!({"kind": "mill", "count": one.clone(), "player": player, "bind": bind});
        let other = ir!({"kind": "not", "operand": reveal.get("where")});
        let milled = ir!({"kind": "boundObjects", "binding": bind});
        let left = ir!({"kind": "countObjects",
            "objects": ir!({"kind": "filterObjects", "objects": milled, "where": other})});
        let test = ir!({"kind": "compare", "left": left, "operator": ">=", "right": one});
        let again = ir!({"kind": "conditional", "condition": test,
            "then": Ir::list([ir!({"kind": "repeatProcess"})]), "else": Ir::list(Vec::<Ir>::new())});
        Some(ir!({"kind": "repeatableProcess", "effects": Ir::list([mill, again])}))
    }
    let rules = definition.get("rules").items();
    if !rules.iter().any(|rule| process(rule).is_some()) {
        return definition.clone();
    }
    let read = rules.iter().map(|rule| match process(rule) {
        Some(process) => rule.with("effects", Ir::list([process])),
        None => rule.clone(),
    });
    definition.with("rules", Ir::list(read.collect::<Vec<Ir>>()))
}

pub fn paid_as_it_resolves(definition: &Ir) -> Ir {
    let rules = definition.get("rules").items();
    let read: Vec<Ir> = rules
        .iter()
        .map(|rule| {
            if rule.kind() == "activatedAbility" {
                sacrifice_first(rule)
            } else {
                rule.clone()
            }
        })
        .collect();
    let changed = |i: usize| read[i].ident() != rules[i].ident();
    if (0..rules.len()).all(|i| !changed(i)) {
        return definition.clone();
    }
    let again: Vec<(String, Ir)> = (0..rules.len())
        .filter(|i| changed(*i))
        .filter_map(|i| {
            let first = rules[i].get("effects").items().first()?;
            (first.kind() == "repeatableProcess").then(|| (i.to_string(), first.clone()))
        })
        .collect();
    let out = definition.with("rules", Ir::list(read.iter().cloned()));
    if again.is_empty() {
        out
    } else {
        out.with("processes", Ir::map(again))
    }
}

/// The rule itself (the same `ident`) when nothing is paid as it resolves.
pub fn sacrifice_first(rule: &Ir) -> Ir {
    let effects = rule.get("effects").items();
    let empty = Ir::empty();
    let first = if effects.len() == 1 && effects[0].is_map() {
        &effects[0]
    } else {
        &empty
    };
    if first.kind() == "repeatableProcess" {
        let once: Vec<Ir> = first
            .get("effects")
            .items()
            .iter()
            .filter(|e| !e.repr().contains("'repeatProcess'"))
            .cloned()
            .collect();
        return if once.iter().any(|e| e.kind() == "createTokens") {
            rule.with("effects", once)
        } else {
            rule.clone()
        };
    }
    let (given, then) = if first.kind() == "optionalPayCostPerformEffects"
        && !first.get("declineEffects").truthy()
    {
        (first.get("cost"), first.get("effects").items())
    } else if first.kind() == "performAction" {
        (first.get("action"), first.get("onPerformed").items())
    } else {
        return rule.clone();
    };
    let one = ir!({"kind": "integer", "value": 1_i64});
    let count = given.get("count").or(&one);
    if !matches!(given.kind(), "sacrificePermanent" | "sacrificePermanents")
        || then.len() != 1
        || *count != one
        || then[0].kind() != "createReflexiveTrigger"
    {
        return rule.clone();
    }
    let follows = then[0].get("ability");
    let bind = given.get("bind");
    let bound = if bind.truthy() {
        bind.py_str()
    } else {
        String::new()
    };
    let mut chosen: Map<Sym, Ir> = Map::default();
    let mut done = Vec::new();
    for effect in follows.get("effects").items() {
        if effect.kind() == "bind" {
            chosen.insert(
                effect.get("id").py_str().into(),
                effect.get("value").clone(),
            );
        } else {
            done.push(effect.clone());
        }
    }

    fn given_up(node: &Ir, where_: &Ir, chosen: &Map<Sym, Ir>, bound: &str) -> Ir {
        if let Ir::List(items) = node {
            return Ir::list(
                items
                    .iter()
                    .flat_map(|item| flat(&given_up(item, where_, chosen, bound))),
            );
        }
        if !node.is_map() {
            return node.clone();
        }
        if node.kind() == "boundValue"
            && let Some(value) = chosen.get(&Sym::from(node.get("id").py_str()))
        {
            return given_up(value, where_, chosen, bound);
        }
        let obj = node.get("object");
        if matches!(node.kind(), "powerOf" | "toughnessOf")
            && (obj.is_map() || !obj.truthy())
            && !bound.is_empty()
            && obj.get("binding").py_str() == bound
        {
            let out = ir!({"kind": node.kind(), "object": ir!({"kind": "sacrificed"})});
            return if where_.truthy() {
                out.with("where", where_)
            } else {
                out
            };
        }
        let test = node.get("condition");
        if node.kind() == "conditional"
            && !node.get("else").truthy()
            && !bound.is_empty()
            && where_.is_null()
            && test.kind() == "objectMatchesFilter"
            && test.get("object").get("binding").py_str() == bound
        {
            // "if it was a Hamster, draw X"
            return given_up(
                &Ir::list(node.get("then").items().iter().cloned()),
                test.get("where"),
                chosen,
                bound,
            );
        }
        Ir::map(
            node.entries()
                .iter()
                .map(|(key, value)| (*key, given_up(value, where_, chosen, bound))),
        )
    }

    let casting = ir!({"kind": "castingDeclaration"});
    let declared = rule.get("declaration").or(&casting);
    let choice = ir!({
        "id": GIVEN_UP, "kind": "chooseObjects", "quantity": ir!({"kind": "exactly", "value": count}),
        "candidates": ir!({"kind": "permanents", "where": given.get("where"), "excludeSource": given.get("excludeSource").truthy()})
    });
    // "you may sacrifice"
    let choice = if first.kind() == "performAction" {
        choice
    } else {
        choice.with("optional", true)
    };
    let paid = ir!({"kind": "sacrificePermanent", "permanent": ir!({"kind": "chosenObject", "id": GIVEN_UP})});
    let costs = Ir::list(rule.get("costs").items().iter().cloned().chain([paid]));
    let decisions = Ir::list(
        declared
            .get("decisions")
            .items()
            .iter()
            .cloned()
            .chain([choice])
            .chain(
                follows
                    .get("declaration")
                    .get("decisions")
                    .items()
                    .iter()
                    .cloned(),
            ),
    );
    rule.with(
        "effects",
        given_up(&Ir::list(done), &Ir::Null, &chosen, &bound),
    )
    .with("costs", costs)
    .with("declaration", declared.with("decisions", decisions))
}

/// The choice of the permanent sacrificed as an ability resolves (`paid_as_it_resolves`).
pub const GIVEN_UP: &str = "givenUpAsItResolves";

pub fn flat(value: &Ir) -> Vec<Ir> {
    if let Ir::List(items) = value {
        items.to_vec()
    } else {
        vec![value.clone()]
    }
}

pub fn nth_mode(mode: &Ir, nth: i64) -> Sym {
    if nth > 1 {
        sym!("{}*{nth}", mode.py_str())
    } else {
        mode.py_str().into()
    }
}

/// Whether a set of `separate_modes` names a choice once: the second time a mode is chosen comes with the first.
pub fn in_order(modes: &[Sym]) -> bool {
    let chosen: Set<Sym> = modes.iter().copied().collect();
    chosen.iter().all(|m| match m.as_str().split_once('*') {
        Some((mode, nth)) if !nth.is_empty() => {
            nth == "2" && chosen.contains(&Sym::from(mode))
                || is_digits(nth)
                    && chosen.contains(&sym!("{mode}*{}", nth.parse::<i64>().unwrap_or(0) - 1))
        }
        _ => true,
    })
}

pub fn game_piece(name: Sym) -> Option<Ir> {
    DEFINITIONS
        .get(&Sym::from(name.to_lowercase()))
        .map(|piece| piece.with("name", name))
}

/// The mappings of `rules` in the order of `stack = [rules]; pop(); extend(values)`.
pub fn popped(rules: &Ir) -> Vec<&Ir> {
    let (mut out, mut stack) = (Vec::new(), vec![rules]);
    while let Some(node) = stack.pop() {
        match node {
            Ir::Map(entries) => {
                out.push(node);
                stack.extend(entries.iter().map(|(_, value)| value));
            }
            Ir::List(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    out
}

pub fn named_tokens(rules: &Ir) -> Vec<(Sym, Ir)> {
    popped(rules)
        .into_iter()
        .filter_map(|node| {
            let token = node.get("token");
            let name = token.get("name");
            let name: Sym = if name.truthy() {
                name.py_str().into()
            } else {
                "".into()
            };
            (node.kind() == "createTokens"
                && token.kind() == "namedToken"
                && game_piece(name).is_some())
            .then(|| (name, node.get("controller").clone()))
        })
        .collect()
}

pub fn with_chapter_abilities(definition: &Ir) -> Ir {
    let (mut rules, mut gained) = (Vec::new(), Vec::new());
    for rule in definition.get("rules").items() {
        let event = rule.get("event");
        if event.kind() != "sagaChapterReached" {
            rules.push(rule.clone());
            continue;
        }
        let mut kept = Vec::new();
        for effect in rule.get("effects").items() {
            let ability = effect.get("ability");
            if effect.kind() == "grantAbility"
                && effect.get("object").kind() == "self"
                && effect.get("duration").kind() == "permanent"
                && matches!(ability.kind(), "manaAbility" | "activatedAbility")
            {
                gained.extend(event.get("chapters").items().iter().map(|chapter| {
                    ability.with(
                        "fromChapter",
                        chapter.get("value").num().unwrap_or(0.0) as i64,
                    )
                }));
            } else {
                kept.push(effect.clone());
            }
        }
        rules.push(rule.with("effects", kept));
    }
    if gained.is_empty() {
        return definition.clone();
    }
    rules.extend(gained);
    definition.with("rules", rules)
}

pub fn is_rule_kind(kind: &str) -> bool {
    matches!(
        kind,
        "keywordAbility"
            | "triggeredAbility"
            | "activatedAbility"
            | "staticAbility"
            | "manaAbility"
    )
}

fn joined(items: &Ir) -> String {
    items
        .items()
        .iter()
        .map(Ir::py_str)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn token_name(token: &Ir) -> Option<Sym> {
    if !token.is_map() || token.kind() == "namedToken" || !token.has("types") {
        return None;
    }
    let name = token.get("name");
    let name = if name.truthy() {
        name.py_str()
    } else {
        joined(token.get("subtypes"))
    };
    (!name.is_empty()).then(|| name.into())
}

pub fn inline_token(token: &Ir) -> Option<Ir> {
    let name = token_name(token)?;
    let mut stats: Vec<Option<String>> = Vec::new();
    for key in ["power", "toughness"] {
        let value = token.get(key);
        if value.is_null() && !token.get("types").items().iter().any(|t| *t == "Creature") {
            stats.push(None);
        } else if let Ir::Int(n) = value {
            stats.push(Some(n.to_string()));
        } else if value.kind() == "integer"
            && matches!(value.get("value"), Ir::Int(_) | Ir::Bool(_))
        {
            stats.push(Some(value.get("value").py_str()));
        } else {
            return None; // an X/X token: its size is the effect's, not the token's
        }
    }
    let rules: Vec<Ir> = token
        .get("abilities")
        .items()
        .iter()
        .filter(|a| a.is_map())
        .map(|ability| {
            if is_rule_kind(ability.kind()) {
                ability.clone()
            } else {
                ir!({"kind": "keywordAbility", "ability": ability, "source": ir!({"kind": "self"})})
            }
        })
        .collect();
    let types = std::iter::once("Token".to_owned())
        .chain(token.get("supertypes").items().iter().map(Ir::py_str))
        .chain(token.get("types").items().iter().map(Ir::py_str))
        .collect::<Vec<_>>()
        .join(" ");
    let subtypes = joined(token.get("subtypes"));
    let line = if subtypes.is_empty() {
        types
    } else {
        format!("{types} — {subtypes}")
    };
    let mut definition =
        ir!({"name": name, "typeLine": line, "manaCost": "", "rules": rules, "isToken": true});
    if stats[0].is_some() {
        definition = definition
            .with("power", stats[0].clone())
            .with("toughness", stats[1].clone());
    }
    Some(definition)
}

pub fn inline_tokens(rules: &Ir) -> Vec<(Ir, Ir, Ir)> {
    popped(rules)
        .into_iter()
        .filter(|node| node.kind() == "createTokens")
        .filter_map(|node| {
            inline_token(node.get("token"))
                .map(|d| (d, node.get("controller").clone(), node.get("token").clone()))
        })
        .collect()
}
