//! What a player is choosing when an offered action declares targets, in
//! words a table can show: `Enchant: choose a creature` for an Aura spell,
//! `Tap: choose a creature an opponent controls` for Glaring Aegis's
//! trigger. Read from the compiled rule that declares each target: its
//! `enchant` keyword or `chooseTargets` decision (the candidates and how
//! many), and the effect that uses the chosen target (the verb). A target
//! whose rule cannot be found gets no prompt; the candidates themselves
//! always come from the action, never from this text.
use super::*;

impl GameEngine {
    /// The prompt of each target the decision's actions declare, keyed by
    /// action id, then by target key (`targetOrder`), and of the creatures
    /// that crew, keyed by their decision. Actions without
    /// targets, or whose declaring rule is not found, are left out.
    pub fn offered_target_prompts(
        state: &GameState,
        decision: &EngineDecisionRequest,
    ) -> BTreeMap<String, BTreeMap<String, String>> {
        decision
            .options
            .iter()
            .filter_map(|action| {
                let keys = action
                    .target_order
                    .iter()
                    .chain(action.targets.keys())
                    // Crew names its creatures in the decision alone.
                    .chain(action.decisions.iter().filter_map(|(key, value)| {
                        value
                            .as_array()
                            .is_some_and(|ids| ids.first().is_some_and(Value::is_string))
                            .then_some(key)
                    }))
                    .collect::<BTreeSet<_>>();
                if keys.is_empty() {
                    return None;
                }
                let rules = declaring_rules(state, action);
                let prompts = keys
                    .into_iter()
                    .filter_map(|key| Some((key.clone(), target_prompt(&rules, key)?)))
                    .collect::<BTreeMap<_, _>>();
                (!prompts.is_empty()).then(|| (action.id.clone(), prompts))
            })
            .collect()
    }
}

/// The rules that may declare the action's targets, the likeliest first: a
/// triggered ability's own rule on the stack, otherwise the source card's
/// rules with those of the action's kind first.
fn declaring_rules(state: &GameState, action: &LegalAction) -> Vec<Value> {
    if action.kind == ActionKind::ChooseResolution
        && let Some(rule) = state.stack.iter().find_map(|object| {
            action
                .id
                .strip_prefix("triggerTargets:")
                .is_some_and(|rest| {
                    rest.strip_prefix(object.id.as_str())
                        .is_some_and(|tail| tail.is_empty() || tail.starts_with(':'))
                })
                .then_some(object.ability_rule.as_ref())
                .flatten()
        })
    {
        return vec![rule.clone()];
    }
    // A granted activated ability carries its own rule.
    if let Some(rule) = action.decisions.get("grantedAbilityRule") {
        return vec![rule.clone()];
    }
    let Some(card_id) = action.card_instance_id.as_deref() else {
        return Vec::new();
    };
    let Some(card) = state
        .players
        .iter()
        .flat_map(|player| {
            player
                .hand
                .iter()
                .chain(&player.battlefield)
                .chain(&player.graveyard)
                .chain(&player.exile)
                .chain(&player.command_zone)
                .chain(&player.library)
        })
        .chain(state.stack.iter().map(|object| &object.card))
        .find(|card| card.instance_id == card_id)
    else {
        return Vec::new();
    };
    let preferred = match action.kind {
        ActionKind::ActivateAbility => Some("activatedAbility"),
        ActionKind::ChooseResolution => Some("triggeredAbility"),
        _ => None,
    };
    // An activation names its printed rule.
    if action.kind == ActionKind::ActivateAbility
        && let Some(rule) = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|index| card.definition.printed_rules().get(index as usize))
    {
        return vec![rule.clone()];
    }
    let mut rules = card.definition.rules.clone();
    rules.sort_by_key(|rule| {
        let kind = value_kind(rule);
        match preferred {
            Some(preferred) => kind != Some(preferred),
            // A spell's own targets: anything but an activated or
            // triggered ability first.
            None => matches!(kind, Some("activatedAbility" | "triggeredAbility")),
        }
    });
    rules
}

fn target_prompt(rules: &[Value], key: &str) -> Option<String> {
    if key == "enchantTarget" {
        let enchant = rules.iter().find(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("enchant")
        })?;
        let candidates = enchant_candidates_shape(&enchant["ability"]);
        return Some(format!(
            "Enchant: choose {}",
            quantity_phrase(&candidates_phrase(&candidates), 1, 1)
        ));
    }
    if let Some(cost) = rules.iter().find_map(|rule| chosen_cost(rule, key)) {
        return Some(format!("To pay the cost: {}", cost.phrase(true)));
    }
    if let Some(cost) = rules.iter().find_map(|rule| {
        find_node(rule, &|node| {
            value_kind(node) == Some("tapPermanentsWithTotalPower")
                && node["decisionId"].as_str() == Some(key)
        })
    }) {
        let noun = plural(&type_noun(&cost["where"]).unwrap_or_else(|| "permanent".to_string()));
        return Some(match cost["minimumPower"]["value"].as_u64() {
            Some(power) => {
                format!("To pay the cost: tap {noun} you control with total power {power} or more")
            }
            None => format!("To pay the cost: tap {noun} you control"),
        });
    }
    rules.iter().find_map(|rule| {
        let decision = target_decision(rule, key)?;
        let minimum = decision["minimum"].as_u64().unwrap_or(1);
        let maximum = decision["maximum"].as_u64().unwrap_or(minimum);
        let noun = candidates_phrase(&decision["candidates"]);
        Some(format!(
            "{}: choose {}",
            target_verb(rule, key),
            quantity_phrase(&noun, minimum, maximum)
        ))
    })
}

/// A cost paid with objects its payer chooses: `tap 3 Elves`.
struct ChosenCost<'a> {
    /// What the cost does to them, and what follows their name.
    action: (&'static str, &'static str),
    decision: &'a Value,
}

impl ChosenCost<'_> {
    /// `tap 3 Elves`, with `where_from` `tap 3 Elves you control`.
    fn phrase(&self, where_from: bool) -> String {
        let candidates = &self.decision["candidates"];
        let noun = if where_from {
            candidates_phrase(candidates)
        } else {
            let noun = type_noun(&candidates["where"]);
            match value_kind(candidates) {
                Some("cards") => noun.map_or_else(|| "card".into(), |noun| format!("{noun} card")),
                _ => noun.unwrap_or_else(|| "permanent".into()),
            }
        };
        let quantity = &self.decision["quantity"]["value"];
        let count = quantity["value"].as_u64().or_else(|| quantity.as_u64());
        let objects = match count {
            Some(count) => quantity_phrase(&noun, count, count),
            None => format!("X {}", plural(&noun)),
        };
        let (verb, after) = self.action;
        format!("{verb} {objects}{after}")
    }
}

/// What each cost of `rule` paid with chosen objects does to them, in cost
/// order, each choice once: `tap 3 Elves`, `sacrifice a creature`.
pub(super) fn chosen_cost_phrases(rule: &Value) -> Vec<String> {
    let mut named = BTreeSet::new();
    rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cost| {
            let id = choice_id(chosen_cost_object(cost)?.0);
            named
                .insert(id)
                .then(|| chosen_cost(rule, id))?
                .map(|cost| cost.phrase(false))
        })
        .collect()
}

/// `choice` for each of the slots `choice:0`, `choice:1` of one choice.
fn choice_id(key: &str) -> &str {
    match key.rsplit_once(':') {
        Some((id, slot)) if slot.bytes().all(|byte| byte.is_ascii_digit()) => id,
        _ => key,
    }
}

/// The cost of `rule` paid with the objects of the choice `key` names.
fn chosen_cost<'a>(rule: &'a Value, key: &str) -> Option<ChosenCost<'a>> {
    let id = choice_id(key);
    let decision = find_node(rule, &|node| {
        value_kind(node) == Some("chooseObjects") && node["id"].as_str() == Some(id)
    })?;
    let cost = find_node(rule, &|node| {
        chosen_cost_object(node).is_some_and(|(object, _)| choice_id(object) == id)
    })?;
    let (_, action) = chosen_cost_object(cost)?;
    Some(ChosenCost { action, decision })
}

/// The choice whose objects `cost` takes, and what it does to them.
fn chosen_cost_object(cost: &Value) -> Option<(&str, (&'static str, &'static str))> {
    let kind = value_kind(cost)?;
    let action = match kind {
        "chosenObjectsCost" => cost["action"].as_str()?,
        "move" => value_kind(&cost["to"])?,
        kind => kind,
    };
    let action = match action {
        "tap" => ("tap", ""),
        "sacrifice" | "sacrificePermanent" => ("sacrifice", ""),
        "discard" | "discardCard" => ("discard", ""),
        "exile" | "exileObject" => ("exile", ""),
        "reveal" | "revealCard" => ("reveal", ""),
        "hand" | "returnToOwnersHand" | "returnPermanentToOwnersHand" => ("return", " to hand"),
        "putOnLibraryTop" => ("put", " on top of the library"),
        "library" | "putOnLibraryBottom" => ("put", " on the bottom of the library"),
        "putCounters" => ("put counters on", ""),
        _ => return None,
    };
    let object = match kind {
        "chosenObjectsCost" => return Some((cost["choice"].as_str()?, action)),
        "move" => &cost["objects"],
        "discardCard" | "revealCard" => &cost["card"],
        _ => cost.get("permanent").unwrap_or(&cost["object"]),
    };
    matches!(
        value_kind(object),
        Some("chosenObject" | "chosenObjects" | "chosenTarget")
    )
    .then(|| object["id"].as_str())
    .flatten()
    .map(|id| (id, action))
}

/// The first node of `value`, itself included, that `accepts` takes.
fn find_node<'a>(value: &'a Value, accepts: &dyn Fn(&Value) -> bool) -> Option<&'a Value> {
    if value.is_object() && accepts(value) {
        return Some(value);
    }
    match value {
        Value::Object(fields) => fields.values().find_map(|child| find_node(child, accepts)),
        Value::Array(items) => items.iter().find_map(|child| find_node(child, accepts)),
        _ => None,
    }
}

/// The `chooseTargets` decision of `rule` whose id is `key`.
fn target_decision<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(object) => {
            if value_kind(value) == Some("chooseTargets")
                && object.get("id").and_then(Value::as_str) == Some(key)
            {
                return Some(value);
            }
            object
                .values()
                .find_map(|child| target_decision(child, key))
        }
        Value::Array(items) => items.iter().find_map(|child| target_decision(child, key)),
        _ => None,
    }
}

/// Whether `value` reads the chosen target `key`.
fn reads_target(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(object) => {
            (object.get("id").and_then(Value::as_str) == Some(key)
                && value_kind(value) != Some("chooseTargets"))
                || object.values().any(|child| reads_target(child, key))
        }
        Value::Array(items) => items.iter().any(|child| reads_target(child, key)),
        _ => false,
    }
}

/// The verb of the first effect of `rule` that uses the target `key`.
fn target_verb(rule: &Value, key: &str) -> String {
    let effect_kind = rule["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|effect| reads_target(effect, key))
        .and_then(value_kind);
    effect_kind.map_or_else(|| "Target".to_string(), effect_verb)
}

/// What an ability does, read from its first effect: `Deal damage`,
/// `Return to hand`. Tells two abilities of one permanent apart.
pub(super) fn ability_summary(rule: &Value) -> Option<String> {
    rule["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(value_kind)
        .map(effect_verb)
}

fn effect_verb(kind: &str) -> String {
    let known = match kind {
        "tapPermanent" | "tap" => Some("Tap"),
        "untapPermanent" | "untap" => Some("Untap"),
        "destroyPermanent" | "destroy" => Some("Destroy"),
        "dealDamage" => Some("Deal damage"),
        "returnToOwnersHand" => Some("Return to hand"),
        "gainControl" => Some("Gain control"),
        "counterSpell" | "counter" => Some("Counter"),
        "modifyPowerToughness" => Some("Modify power and toughness"),
        "putCounters" => Some("Put counters"),
        "fight" => Some("Fight"),
        _ => None,
    };
    if let Some(verb) = known {
        return verb.to_string();
    }
    // `exilePermanent`, `sacrificePermanent`: the leading camel-case word.
    let first = kind
        .split(|character: char| character.is_ascii_uppercase())
        .next()
        .unwrap_or(kind);
    let mut characters = first.chars();
    match characters.next() {
        Some(initial) => initial.to_ascii_uppercase().to_string() + characters.as_str(),
        None => kind.to_string(),
    }
}

/// `creature an opponent controls`, `artifact or creature you control`,
/// `player`, `spell`, `card in a graveyard`.
pub(super) fn candidates_phrase(candidates: &Value) -> String {
    match value_kind(candidates) {
        Some("permanents") => {
            let noun = type_noun(&candidates["where"])
                .or_else(|| {
                    excluded_type(&candidates["where"])
                        .map(|excluded| format!("non{excluded} permanent"))
                })
                .unwrap_or_else(|| "permanent".into());
            match controller_phrase(&candidates["controller"]) {
                Some(controller) => format!("{noun} {controller}"),
                None => noun,
            }
        }
        Some("players") => {
            if candidates.to_string().contains("\"opponentsOf\"") {
                "opponent".into()
            } else {
                "player".into()
            }
        }
        Some("anyTarget") => "creature, player or planeswalker".into(),
        Some("spells") => "spell".into(),
        Some("stackItems") => "spell or ability".into(),
        Some("cards") => {
            let noun = type_noun(&candidates["where"])
                .map(|noun| format!("{noun} card"))
                .unwrap_or_else(|| "card".into());
            match value_kind(&candidates["zone"]) {
                Some("graveyard" | "anyGraveyard") => format!("{noun} in a graveyard"),
                Some("exile") => format!("{noun} in exile"),
                Some("hand") => format!("{noun} in a hand"),
                _ => noun,
            }
        }
        _ => "target".into(),
    }
}

/// `creature`, `artifact or creature`, `Elf`: the types the filter requires.
fn type_noun(filter: &Value) -> Option<String> {
    match value_kind(filter) {
        Some("cardTypeContains") => filter["value"].as_str().map(str::to_lowercase),
        Some("subtypeContains") => filter["value"].as_str().map(str::to_string),
        // `untapped Island`, `legendary creature`: the one type named, with
        // the qualities the words above cannot say left to the candidates.
        Some("and") => {
            let operands = filter["operands"].as_array()?;
            let mut nouns = operands.iter().filter_map(type_noun);
            let noun = nouns.next().filter(|_| nouns.next().is_none())?;
            let legendary = operands
                .iter()
                .any(|operand| value_kind(operand) == Some("isLegendary"));
            Some(if legendary {
                format!("legendary {noun}")
            } else {
                noun
            })
        }
        Some("anyOf") | Some("or") => {
            let nouns = filter
                .get("filters")
                .or_else(|| filter.get("operands"))
                .or_else(|| filter.get("values"))
                .and_then(Value::as_array)?
                .iter()
                .map(type_noun)
                .collect::<Option<Vec<_>>>()?;
            (!nouns.is_empty()).then(|| nouns.join(" or "))
        }
        _ => None,
    }
}

/// `land` for a filter that only excludes one card type.
fn excluded_type(filter: &Value) -> Option<String> {
    (value_kind(filter) == Some("not"))
        .then(|| type_noun(&filter["operand"]))
        .flatten()
        .filter(|noun| !noun.contains(' '))
}

fn controller_phrase(controller: &Value) -> Option<&'static str> {
    match value_kind(controller) {
        Some("opponentsOf") => Some("an opponent controls"),
        Some("controllerOf") if value_kind(&controller["object"]) == Some("self") => {
            Some("you control")
        }
        Some("you") => Some("you control"),
        _ => None,
    }
}

/// `a creature`, `up to one creature`, `two creatures`, `up to 3 creatures`.
pub(super) fn quantity_phrase(noun: &str, minimum: u64, maximum: u64) -> String {
    let article = if noun.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    };
    match (minimum, maximum) {
        (1, 1) => format!("{article} {noun}"),
        (0, 1) => format!("up to one {noun}"),
        (minimum, maximum) if minimum == maximum => format!("{maximum} {}", plural(noun)),
        (0, maximum) => format!("up to {maximum} {}", plural(noun)),
        (minimum, maximum) => format!("{minimum} to {maximum} {}", plural(noun)),
    }
}

/// `Elves you control`, `artifacts or creatures`, `land cards in a graveyard`.
fn plural(noun: &str) -> String {
    let end = [" you control", " an opponent controls", " in "]
        .iter()
        .filter_map(|tail| noun.find(tail))
        .min()
        .unwrap_or(noun.len());
    let (heads, tail) = noun.split_at(end);
    let heads = heads
        .split(" or ")
        .map(|head| {
            if head.ends_with('s') {
                head.to_string()
            } else if let Some(stem) = ["Elf", "Wolf", "Dwarf", "Werewolf"]
                .contains(&head)
                .then(|| head.strip_suffix('f'))
                .flatten()
            {
                format!("{stem}ves")
            } else {
                format!("{head}s")
            }
        })
        .collect::<Vec<_>>()
        .join(" or ");
    format!("{heads}{tail}")
}
