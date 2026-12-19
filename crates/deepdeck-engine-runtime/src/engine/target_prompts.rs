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
    /// action id, then by target key (`targetOrder`). Actions without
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

/// `creature`, `artifact or creature`: card types the filter requires.
fn type_noun(filter: &Value) -> Option<String> {
    match value_kind(filter) {
        Some("cardTypeContains") => filter["value"].as_str().map(str::to_lowercase),
        Some("anyOf") | Some("or") => {
            let nouns = filter
                .get("filters")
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
    let article = if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    let plural = || {
        let (head, tail) = noun.split_once(' ').unwrap_or((noun, ""));
        let head = if head.ends_with('s') {
            head.to_string()
        } else {
            format!("{head}s")
        };
        if tail.is_empty() {
            head
        } else {
            format!("{head} {tail}")
        }
    };
    match (minimum, maximum) {
        (1, 1) => format!("{article} {noun}"),
        (0, 1) => format!("up to one {noun}"),
        (minimum, maximum) if minimum == maximum => format!("{maximum} {}", plural()),
        (0, maximum) => format!("up to {maximum} {}", plural()),
        (minimum, maximum) => format!("{minimum} to {maximum} {}", plural()),
    }
}
