//! Member-scoped results of a player loop (CR 608.2c, 101.4).
//!
//! `Each opponent reveals cards from the top of their library until ...,
//! then puts all cards revealed this way into their graveyard`: every verb
//! of the population is lowered as its own player loop, but the second
//! verb reads a result each member produced in the first loop (`the cards
//! revealed this way` are that member's revealed cards). A member's
//! bindings exist only inside its own iteration, so the continuation joins
//! the producing loop as the same member's next instruction instead of
//! reading a binding that no longer exists after that loop.
use serde_json::Value;

/// The ids a loop body binds for its member: an instruction's `bind`
/// field, or a `bind` instruction's `id`.
fn member_bindings(body: &[Value]) -> Vec<String> {
    body.iter()
        .filter_map(|effect| {
            if effect["kind"] == "bind" {
                effect["id"].as_str()
            } else {
                effect["bind"].as_str()
            }
        })
        .map(str::to_owned)
        .collect()
}

/// Whether `value` reads one of `ids` as a bound object set or value.
fn reads_any(value: &Value, ids: &[String]) -> bool {
    match value {
        Value::Object(map) => {
            let names = |field: &str| {
                map.get(field)
                    .and_then(Value::as_str)
                    .is_some_and(|id| ids.iter().any(|known| known == id))
            };
            let kind = map.get("kind").and_then(Value::as_str);
            (matches!(
                kind,
                Some("boundObjects" | "boundObject" | "singleBoundObject")
            ) && names("binding"))
                || (kind == Some("boundValue") && names("id"))
                || map.values().any(|child| reads_any(child, ids))
        }
        Value::Array(items) => items.iter().any(|child| reads_any(child, ids)),
        _ => false,
    }
}

/// Renames every read of the member binding `from` to `to`.
fn rename_member(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("boundValue")
                && map.get("id").and_then(Value::as_str) == Some(from)
            {
                map.insert("id".to_owned(), Value::String(to.to_owned()));
            }
            map.values_mut()
                .for_each(|child| rename_member(child, from, to));
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| rename_member(child, from, to)),
        _ => {}
    }
}

/// Pushes the player loop `lowered`, joining it to the immediately
/// preceding loop over the same population when its body reads a result
/// that loop bound for each member. A loop that records its performers or
/// member values, or two loops that both republish a collection, stay
/// separate; a separate loop that still reads a member result of the
/// preceding loop would read a binding that no longer exists, so it is
/// refused (`Err`) instead of lowered.
pub(super) fn push_player_loop(
    effects: &mut Vec<Value>,
    lowered: Value,
) -> Result<(), &'static str> {
    let escaped = effects.last().is_some_and(|previous| {
        previous["kind"] == "forEachPlayer" && {
            let collected = previous["collect"]["bind"].as_str();
            let ids = previous["effects"]
                .as_array()
                .map(|body| member_bindings(body))
                .unwrap_or_default()
                .into_iter()
                .filter(|id| Some(id.as_str()) != collected)
                .collect::<Vec<_>>();
            !ids.is_empty() && reads_any(&lowered["effects"], &ids)
        }
    });
    let before = effects.len();
    join_or_push(effects, lowered);
    if escaped && effects.len() > before {
        effects.pop();
        return Err(
            "a later action of the same player population reading each member's own result",
        );
    }
    Ok(())
}

fn join_or_push(effects: &mut Vec<Value>, lowered: Value) {
    let joinable = |effect: &Value| {
        effect["kind"] == "forEachPlayer"
            && effect["bind"].is_string()
            && effect.get("record").is_none()
            && effect.get("recordMemberValues").is_none()
    };
    let Some(previous) = effects.last_mut() else {
        effects.push(lowered);
        return;
    };
    let ids = previous["effects"]
        .as_array()
        .map(|body| member_bindings(body))
        .unwrap_or_default();
    if !(joinable(previous)
        && joinable(&lowered)
        && previous["players"] == lowered["players"]
        && !(previous.get("collect").is_some() && lowered.get("collect").is_some())
        && !ids.is_empty()
        && reads_any(&lowered["effects"], &ids))
    {
        effects.push(lowered);
        return;
    }
    let (Some(member), Some(continued)) = (
        previous["bind"].as_str().map(str::to_owned),
        lowered["bind"].as_str(),
    ) else {
        effects.push(lowered);
        return;
    };
    let mut body = lowered["effects"].clone();
    rename_member(&mut body, continued, &member);
    if let (Some(target), Some(added)) = (previous["effects"].as_array_mut(), body.as_array()) {
        target.extend(added.iter().cloned());
    }
    if let Some(collect) = lowered.get("collect") {
        let mut collect = collect.clone();
        rename_member(&mut collect, continued, &member);
        previous["collect"] = collect;
    }
}

#[cfg(test)]
#[path = "member_scope_tests.rs"]
mod tests;
