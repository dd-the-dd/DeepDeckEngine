use serde_json::{Value, json};

use crate::oracle::model::{OracleCardParseRequest, ParsedOracleAbility, ParserDiagnostic};
use crate::oracle::{CommandZoneFace, command_zone_face, emblem_face};

use super::automata::{
    ObjectTypeHead, lowered_candidate_domains, lowered_candidate_type_heads, type_heads_name,
    type_heads_overlap, type_line_type_heads,
};

const OVERLOAD_MODE: &str = "overload";

/// The `link` value of `cards exiled with this NOUN`: every exile of the
/// object (CR 607.2a links each exiling ability with the reader).
const FACE_LINK: &str = "face";
/// The `link` value of `the exiled card(s)`: the one exile it is paired with.
const PAIR_LINK: &str = "pair";

/// The static abilities of an emblem's face function from the command zone
/// (CR 114.4), where the emblem is; the shared static frame reads them with
/// the default battlefield zone.
fn give_emblem_zone_of_function(ability: &mut ParsedOracleAbility) {
    if let Some(rule) = ability.rule.as_mut()
        && rule["kind"] == "staticAbility"
        && rule["activeWhile"] == super::active_while_battlefield()
    {
        rule["activeWhile"] = json!({
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "command" },
        });
    }
}

/// How one lowered primitive exiles objects, for the linked-ability pass
/// (CR 607.2a). A permanent exile records the link unless its duration
/// already does (`until` the source leaves). A card exile from another zone
/// (`moveCards`/`moveCard` into exile, `exileTargetCards`) records it the
/// same way. Any other primitive naming the exile zone records no link.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExileLink {
    None,
    Linkable,
    /// A permanent exile lasting until the source leaves: its duration
    /// records the link itself, so it is a producer left unmarked.
    LinkedByDuration,
    Unlinkable,
}

fn exile_link(map: &serde_json::Map<String, Value>) -> ExileLink {
    let kind = map.get("kind").and_then(Value::as_str);
    let to_exile = map
        .get("to")
        .and_then(|to| to.get("kind"))
        .and_then(Value::as_str)
        == Some("exile");
    match kind {
        Some("exilePermanent") if map.contains_key("until") => ExileLink::LinkedByDuration,
        Some("exilePermanent") => ExileLink::Linkable,
        Some("exileTargetCards") => ExileLink::Linkable,
        // `unless you exile another QUERY you control` (CR 702.72a): the
        // permanent a resolution cost exiles is linked like an effect's.
        Some("exileControlledPermanent") => ExileLink::Linkable,
        Some("moveCards" | "moveCard") if to_exile => ExileLink::Linkable,
        // A static replacement that exiles instead (`exile it instead`)
        // exiles with its source (CR 607.2a, 614.1a).
        Some("replaceGraveyardDestination") if to_exile => ExileLink::Linkable,
        // The exile zone named by any other primitive.
        Some("exile") => ExileLink::Unlinkable,
        _ => ExileLink::None,
    }
}

/// Marks every linkable exile (`linkToSource`) and returns how many.
fn link_source_exiles(value: &mut Value) -> usize {
    match value {
        Value::Object(map) => {
            let own = usize::from(exile_link(map) == ExileLink::Linkable);
            if own == 1 {
                map.insert("linkToSource".to_string(), Value::Bool(true));
            }
            own + map.values_mut().map(link_source_exiles).sum::<usize>()
        }
        Value::Array(items) => items.iter_mut().map(link_source_exiles).sum(),
        _ => 0,
    }
}

/// Whether some primitive of `value` exiles with the given link kind. The
/// exile destination of a linkable card move is that move's own, not
/// another exile.
fn has_exile(value: &Value, link: ExileLink) -> bool {
    match value {
        Value::Object(map) => {
            let own = exile_link(map);
            own == link
                || map.iter().any(|(key, child)| {
                    !(own == ExileLink::Linkable && key == "to") && has_exile(child, link)
                })
        }
        Value::Array(items) => items.iter().any(|item| has_exile(item, link)),
        _ => false,
    }
}

fn reject(ability: &mut ParsedOracleAbility, state: &str, message: &str, expected: &str) {
    ability.status = "unsupported".to_string();
    ability.rule = None;
    ability.diagnostics.push(ParserDiagnostic {
        code: "oracle_card_composition_failure".to_string(),
        message: message.to_string(),
        severity: "unsupported".to_string(),
        automaton: Some("linked-exile-composition".to_string()),
        state: Some(state.to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(ability.source.text.len()),
        expected: Some(expected.to_string()),
        found: None,
        trace: Vec::new(),
        owner: None,
    });
}

/// Whether a lowered rule anywhere holds a primitive of `kind`.
fn holds_kind(value: &Value, kind: &str) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some(kind)
                || map.values().any(|item| holds_kind(item, kind))
        }
        Value::Array(items) => items.iter().any(|item| holds_kind(item, kind)),
        _ => false,
    }
}

/// The zone of function of a plane, phenomenon, scheme, vanguard or
/// conspiracy (CR 311.4, 312.4, 314.4, 902.6, 905.5) is the command zone:
/// each of its rules is a triggered ability observed there (`triggerZone:
/// command`) or a static ability active while the card is there. The static
/// frames read the same grammar on every face that has static abilities;
/// the face class decides the zone of function, so a static rule read with
/// the default battlefield zone is given the command zone here, once, from
/// the face. A static that affects the source itself (`this creature`) has
/// no object on a command-zone face and fails. A scheme action (`abandon
/// this scheme`, `that scheme`) is about a scheme source only (CR 701.32,
/// 701.33), and an ability of any other face that names one fails here.
/// A vanguard's or conspiracy's activated ability is activated from the
/// command zone by its owner (CR 902.6).
fn validate_command_zone_function(
    ability: &mut ParsedOracleAbility,
    face: Option<CommandZoneFace>,
) {
    if face.is_some()
        && let Some(rule) = ability.rule.as_mut()
        && rule["kind"] == "staticAbility"
        && rule["activeWhile"] == super::active_while_battlefield()
    {
        if modifies_the_source_itself(rule) {
            reject_command_zone(
                ability,
                "composition.command-zone.source-object",
                "A static ability of a command-zone card affects other objects or players (CR 113.6); the card itself is no object a continuous effect modifies on the battlefield.",
                "a static ability of a command-zone card that affects other objects or players",
            );
            return;
        }
        rule["activeWhile"] = json!({
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "command" },
        });
    }
    // CR 902.6: the owner of a vanguard (or a conspiracy) controls it and
    // activates its activated abilities from the command zone, where the
    // card is; a plane, phenomenon or scheme has no such permission.
    if face.is_some_and(CommandZoneFace::is_owned_for_the_game)
        && let Some(rule) = ability.rule.as_mut()
        && rule["kind"] == "activatedAbility"
        && rule.get("activationZone").is_none()
    {
        rule["activationZone"] = json!("command");
    }
    let Some(rule) = ability.rule.as_ref() else {
        return;
    };
    if let Some(face) = face {
        let functions_there = match rule["kind"].as_str() {
            Some("triggeredAbility") => rule["triggerZone"].as_str() == Some("command"),
            Some("activatedAbility") => rule["activationZone"].as_str() == Some("command"),
            Some("staticAbility") => {
                rule["activeWhile"]["kind"] == "inZone"
                    && rule["activeWhile"]["object"]["kind"] == "self"
                    && rule["activeWhile"]["zone"]["kind"] == "command"
            }
            _ => false,
        };
        if !functions_there {
            reject_command_zone(
                ability,
                "composition.command-zone.zone-of-function",
                "A plane, phenomenon, scheme, vanguard or conspiracy functions only from the command zone (CR 311.4, 312.4, 314.4, 902.6); this rule declares no command-zone function.",
                "a triggered, static or (for a vanguard or conspiracy) activated ability functioning from the command zone",
            );
            return;
        }
        if face.is_scheme() {
            return;
        }
    }
    if holds_kind(rule, "abandonScheme") || holds_kind(rule, "triggeringScheme") {
        reject_command_zone(
            ability,
            "composition.command-zone.scheme-source",
            "Abandoning a scheme or setting it in motion again is an ability of a scheme (CR 701.32, 701.33).",
            "a scheme face for a scheme action",
        );
    }
}

/// Whether a static ability's modifiers name the rule's own source: the
/// shared command-zone self-reference test (`names_own_object`), over the
/// modifiers only, since the rule's `source` and zone of function name the
/// card by construction.
fn modifies_the_source_itself(rule: &Value) -> bool {
    super::automata::names_own_object(&rule["modifiers"])
}

fn reject_command_zone(
    ability: &mut ParsedOracleAbility,
    state: &str,
    message: &str,
    expected: &str,
) {
    reject(ability, state, message, expected);
    if let Some(diagnostic) = ability.diagnostics.last_mut() {
        diagnostic.automaton = Some("command-zone-composition".to_string());
    }
}

/// Linked abilities (CR 607.2a): an ability that exiles and an ability of the
/// same object that refers to `the exiled card(s)` / cards `exiled with` it.
/// The reader is paired with the exile of its own ability, else with the one
/// other ability of its face that exiles permanents; only that exile records
/// the link (`linkToSource`). Two candidate abilities make the pairing
/// ambiguous and the reader fails explicitly; a reader lowered from `the
/// exiled card(s)` without any producer fails too. An exile of another kind
/// on a reader's face records no source relation and is rejected.
/// The same pairing, run again after contextual binding rewrote a
/// cost-object read into a linked-exile read (`the exiled card's power` in
/// an ability without an exiling cost, CR 607.2a). Pairing is idempotent:
/// an exile already linked stays linked.
pub(crate) fn relink_linked_exile_readers(abilities: &mut [ParsedOracleAbility]) {
    link_exiles_to_linked_readers(abilities);
}

fn link_exiles_to_linked_readers(abilities: &mut [ParsedOracleAbility]) {
    let mentions = |rule: &Value, needle: &str| rule.to_string().contains(needle);
    // The linked set, or the one linked card a singular reader names
    // (`copy the exiled card`).
    let reads_linked = |rule: &Value| {
        mentions(rule, "\"cardsExiledWithSource\"")
            || mentions(rule, "\"cardExiledWithSource\"")
            // `all activated abilities of all creature cards exiled with
            // SOURCE`: a static grant reading the same linked set.
            || mentions(rule, "\"linkedSource\"")
    };
    let reads_face_link =
        |rule: &Value| reads_linked(rule) && mentions(rule, &format!("\"link\":\"{FACE_LINK}\""));
    let reads_pair_link =
        |rule: &Value| reads_linked(rule) && mentions(rule, &format!("\"link\":\"{PAIR_LINK}\""));
    // A permanent exile without a returning duration, or a card exile from
    // another zone: both record the link (CR 607.2a).
    let exiles_permanents = |rule: &Value| {
        has_exile(rule, ExileLink::Linkable) || has_exile(rule, ExileLink::LinkedByDuration)
    };
    let other_exiles = |rule: &Value| has_exile(rule, ExileLink::Unlinkable);
    let faces_with_readers = abilities
        .iter()
        .filter(|ability| ability.rule.as_ref().is_some_and(reads_linked))
        .map(|ability| ability.source.face_id.clone())
        .collect::<Vec<_>>();
    for ability in abilities.iter_mut() {
        let Some(rule) = ability.rule.as_ref() else {
            continue;
        };
        if faces_with_readers.contains(&ability.source.face_id)
            && !reads_linked(rule)
            && other_exiles(rule)
        {
            reject(
                ability,
                "composition.linked-exile.relation",
                "A same-face ability reads cards exiled with this object (CR 607), but this exile records no source relation.",
                "an exile that records its source relation for the linked reader",
            );
        }
    }
    let readers = (0..abilities.len())
        .filter(|index| abilities[*index].rule.as_ref().is_some_and(reads_linked))
        .collect::<Vec<_>>();
    for reader in readers {
        // The reader's own exile is its pair.
        if abilities[reader]
            .rule
            .as_ref()
            .is_some_and(exiles_permanents)
        {
            if let Some(rule) = abilities[reader].rule.as_mut() {
                link_source_exiles(rule);
            }
            continue;
        }
        let face = abilities[reader].source.face_id.clone();
        let candidates = (0..abilities.len())
            .filter(|other| {
                *other != reader
                    && abilities[*other].source.face_id == face
                    && abilities[*other]
                        .rule
                        .as_ref()
                        .is_some_and(|rule| exiles_permanents(rule) && !reads_linked(rule))
            })
            .collect::<Vec<_>>();
        let pair = abilities[reader].rule.as_ref().is_some_and(reads_pair_link);
        match candidates.as_slice() {
            // `cards exiled with this` reads every exile of the object.
            producers if !producers.is_empty() && !pair => {
                for producer in producers {
                    if let Some(rule) = abilities[*producer].rule.as_mut() {
                        link_source_exiles(rule);
                    }
                }
            }
            [producer] => {
                if let Some(rule) = abilities[*producer].rule.as_mut() {
                    link_source_exiles(rule);
                }
            }
            [] if abilities[reader]
                .rule
                .as_ref()
                .is_some_and(|rule| reads_face_link(rule) || pair) =>
            {
                reject(
                    &mut abilities[reader],
                    "binding.linked-exile.producer",
                    "The ability refers to cards exiled with this object, but no ability of this face exiles permanents with it (CR 607.2a).",
                    "an ability of this face that exiles permanents with this object",
                )
            }
            [] => {}
            _ => reject(
                &mut abilities[reader],
                "binding.linked-exile.ambiguous",
                "The ability refers to cards exiled with this object, but several abilities of this face exile permanents; the linked pair is ambiguous (CR 607.2a).",
                "exactly one ability of this face that exiles permanents with this object",
            ),
        }
    }
}

/// What `another` can contrast with besides earlier target slots: the
/// source object, described by its type heads when its type line is known.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OtherSource {
    /// A spell (or another nonpermanent source): never a permanent target.
    Spell,
    /// A permanent whose printed type heads are known.
    Permanent(Vec<ObjectTypeHead>),
    /// A permanent source whose type line was not supplied: it may be
    /// named by any permanent slot.
    UnknownPermanent,
}

impl OtherSource {
    /// Whether a slot naming `heads` could name this source, so `another`
    /// may contrast with it.
    fn nameable_by(&self, heads: &[ObjectTypeHead]) -> bool {
        match self {
            Self::Spell => false,
            Self::UnknownPermanent => true,
            Self::Permanent(source) => type_heads_name(source, heads),
        }
    }
}

/// Resolves the target-list child's typed `otherThanEarlierTargets` relation
/// (`another target X`, `each of two other target X`) in one declaration.
/// An earlier target slot counts when it is unconditional or declared under
/// the same condition (a modal mode's `another` relates to its own mode's
/// slots; a kicked slot to every slot the spell always declares) and
/// its domain can overlap the later slot's (a player slot never does). With
/// such slots the relation records `distinctFrom` (compared by owning slot
/// in the engine, whatever the slot sizes) and `another` names them, not
/// the source (Wayta: `Target creature you control fights another target
/// creature` may name Wayta).
///
/// When the later slot could also name the source, `another` contrasts
/// with an earlier slot only when their type heads overlap in the shared
/// object-query hierarchy (`type_heads_overlap`): `target Dinosaur ...
/// another target creature` (a Dinosaur is a creature head, Itzquinth),
/// `target Aura ... another target enchantment`, `target Equipment ...
/// another target artifact`, and a bare earlier `permanent`, which every
/// permanent type is a kind of. After `target artifact or enchantment` or
/// `Equipment`, `other target creatures` contrasts with the source (Rhino,
/// Jaheira, Kinetic Ooze, Amy Rose). A source the later slot cannot name
/// (a Saga for `another target creature`, The Curse of Fenric; a spell)
/// leaves only the earlier slots to contrast with. Without such a slot the
/// later one keeps its source exclusion (`another target creature you
/// control`; Stiltzkin after a player slot; a mode-2 `another` when only
/// mode 2 is chosen).
fn resolve_other_target_relation(decisions: &mut [Value], source: &OtherSource) {
    for index in 0..decisions.len() {
        let later = &decisions[index];
        if later["kind"].as_str() != Some("chooseTargets")
            || later["candidates"]["otherThanEarlierTargets"].as_bool() != Some(true)
        {
            continue;
        }
        let later_domains = lowered_candidate_domains(&later["candidates"]);
        let later_heads = lowered_candidate_type_heads(&later["candidates"]);
        let source_nameable = source.nameable_by(&later_heads);
        let condition = later.get("condition").cloned();
        let earlier = decisions[..index]
            .iter()
            .filter(|earlier| earlier["kind"].as_str() == Some("chooseTargets"))
            // An unconditional earlier slot is declared whenever the later
            // one is (`If this spell was kicked, it deals 2 damage to another
            // target creature`, CR 115.3, 601.2c); a conditional one counts
            // only under the same condition (its own modal mode).
            .filter(|earlier| {
                earlier.get("condition").is_none_or(Value::is_null)
                    || earlier.get("condition").cloned() == condition
            })
            .filter(|earlier| {
                lowered_candidate_domains(&earlier["candidates"])
                    .iter()
                    .any(|domain| later_domains.contains(domain))
                    && (!source_nameable
                        || type_heads_overlap(
                            &later_heads,
                            &lowered_candidate_type_heads(&earlier["candidates"]),
                        ))
            })
            .filter_map(|earlier| earlier["id"].as_str().map(str::to_string))
            .collect::<Vec<_>>();
        if earlier.is_empty() {
            continue;
        }
        let later = &mut decisions[index];
        later["distinctFrom"] = json!(earlier);
        if let Some(candidates) = later["candidates"].as_object_mut() {
            candidates.remove("excludeSource");
        }
    }
}

/// Resolves the relation in every declaration of the rule, nested ones
/// (reflexive triggers, granted abilities) included, then consumes the
/// marker. `get_mut`, not indexing: a rule without a declaration stays
/// without one. A spell ability's source is the spell; any other rule's
/// source is the permanent described by `source_heads` when known.
fn mark_distinct_other_targets(rule: &mut Value, source_heads: Option<&[ObjectTypeHead]>) {
    match rule {
        Value::Object(map) => {
            let source = if map.get("kind").and_then(Value::as_str) == Some("spellAbility") {
                OtherSource::Spell
            } else {
                match source_heads {
                    Some(heads) if !heads.iter().any(|head| *head == ObjectTypeHead::Permanent) => {
                        // An instant or sorcery face's non-spell rule (a
                        // granted or reflexive ability) still has a spell
                        // or card source, never a permanent target.
                        OtherSource::Spell
                    }
                    Some(heads) => OtherSource::Permanent(heads.to_vec()),
                    None => OtherSource::UnknownPermanent,
                }
            };
            if let Some(decisions) = map
                .get_mut("declaration")
                .and_then(|declaration| declaration.get_mut("decisions"))
                .and_then(Value::as_array_mut)
            {
                resolve_other_target_relation(decisions, &source);
            }
            for (key, child) in map.iter_mut() {
                if key != "declaration" {
                    mark_distinct_other_targets(child, source_heads);
                }
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| mark_distinct_other_targets(item, source_heads)),
        _ => {}
    }
}

/// The payment records one face can produce (CR 702.33d-f, 702.157a): its
/// kicker costs and whether it has a repeatable additional cost.
#[derive(Default)]
struct CastPaymentProducers {
    kicker: bool,
    kicker_costs: Vec<String>,
    repeated_additional_cost: bool,
    /// The bargain keyword (CR 702.166a-b).
    bargain: bool,
    /// The foretell keyword (CR 702.143a, 702.143d).
    foretell: bool,
    /// A reveal-a-card additional cost (CR 601.2b, 601.2h).
    reveal_cost: bool,
    /// The escape keyword (CR 702.138a, 702.138c).
    escape: bool,
}

/// Collects the payment producers a rule (or a keyword expansion's rules)
/// declares: a `kicker` keyword ability and its mana costs, and a `repeat`
/// additional cost.
fn collect_cast_payment_producers(value: &Value, producers: &mut CastPaymentProducers) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("keywordAbility")
                && map
                    .get("ability")
                    .and_then(|ability| ability["kind"].as_str())
                    == Some("kicker")
            {
                producers.kicker = true;
                let ability = &map["ability"];
                let costs = ability["costs"]
                    .as_array()
                    .map(|costs| costs.iter().collect::<Vec<_>>())
                    .unwrap_or_else(|| vec![&ability["cost"]]);
                producers.kicker_costs.extend(
                    costs
                        .into_iter()
                        .filter_map(|cost| cost["manaCost"].as_str().map(ToOwned::to_owned)),
                );
            }
            if map.get("kind").and_then(Value::as_str) == Some("repeat") {
                producers.repeated_additional_cost = true;
            }
            let template_keyword = match map.get("kind").and_then(Value::as_str) {
                Some("keywordExpansion") => map.get("keyword").and_then(Value::as_str),
                _ => map
                    .get("keywordProvenance")
                    .and_then(|provenance| provenance["keyword"].as_str()),
            };
            if template_keyword == Some("bargain") {
                producers.bargain = true;
            }
            if map.get("kind").and_then(Value::as_str) == Some("foretell") {
                producers.foretell = true;
            }
            if map.get("kind").and_then(Value::as_str) == Some("revealCard") {
                producers.reveal_cost = true;
            }
            if map.get("kind").and_then(Value::as_str) == Some("escape") {
                producers.escape = true;
            }
            for child in map.values() {
                collect_cast_payment_producers(child, producers);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_cast_payment_producers(item, producers);
            }
        }
        _ => {}
    }
}

/// The first payment-record reader of `value` its face cannot produce, as
/// `(state, expected)`.
fn unproduced_cast_payment_reader(
    value: &Value,
    producers: &CastPaymentProducers,
) -> Option<(&'static str, &'static str)> {
    match value {
        Value::Object(map) => {
            match map.get("kind").and_then(Value::as_str) {
                Some("kickCount") => {
                    let cost = map.get("cost").and_then(Value::as_str);
                    if !producers.kicker {
                        return Some((
                            "composition.kick-record.producer",
                            "a kicker or multikicker ability on the same face (CR 702.33)",
                        ));
                    }
                    if cost
                        .is_some_and(|cost| !producers.kicker_costs.iter().any(|paid| paid == cost))
                    {
                        return Some((
                            "composition.kick-record.cost",
                            "the named kicker cost among the face's printed kicker costs (CR 702.33f)",
                        ));
                    }
                }
                Some("additionalCostPaymentCount") if !producers.repeated_additional_cost => {
                    return Some((
                        "composition.additional-cost-record.producer",
                        "a repeatable additional cost on the same face (CR 702.157a)",
                    ));
                }
                // `this spell was bargained|foretold`: a cast record only the
                // face's own bargain or foretell keyword produces.
                Some("castChoiceMade") => match map.get("choice").and_then(Value::as_str) {
                    Some("bargain") if !producers.bargain => {
                        return Some((
                            "composition.bargain-record.producer",
                            "a bargain keyword on the same face (CR 702.166b)",
                        ));
                    }
                    Some("foretell") if !producers.foretell => {
                        return Some((
                            "composition.foretell-record.producer",
                            "a foretell keyword on the same face (CR 702.143d)",
                        ));
                    }
                    // `you revealed a Dragon card as you cast this spell`:
                    // only the face's own reveal additional cost reveals.
                    Some("revealedCard") if !producers.reveal_cost => {
                        return Some((
                            "composition.revealed-card-record.producer",
                            "a reveal-a-card additional cost on the same face (CR 601.2b)",
                        ));
                    }
                    // `escaped`, `escapes with` (CR 702.138c): only the
                    // face's own escape keyword casts it with escape.
                    Some("escape") if !producers.escape => {
                        return Some((
                            "composition.escape-record.producer",
                            "an escape keyword on the same face (CR 702.138c)",
                        ));
                    }
                    _ => {}
                },
                _ => {}
            }
            map.values()
                .find_map(|child| unproduced_cast_payment_reader(child, producers))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| unproduced_cast_payment_reader(item, producers)),
        _ => None,
    }
}

/// Linked abilities (CR 607.2, 702.33g): a reader of the source's kick or
/// repeated-payment record (`for each time it was kicked`, `kicked with its
/// {R} kicker`, `its squad cost was paid`) needs a producer printed on the
/// same face. Without one the count would read zero for a record nothing
/// keeps, so the reader fails explicitly instead.
fn validate_cast_payment_readers(abilities: &mut [ParsedOracleAbility]) {
    let mut producers = std::collections::BTreeMap::<Option<String>, CastPaymentProducers>::new();
    for ability in abilities.iter() {
        if let Some(rule) = ability.rule.as_ref() {
            collect_cast_payment_producers(
                rule,
                producers.entry(ability.source.face_id.clone()).or_default(),
            );
        }
    }
    let empty = CastPaymentProducers::default();
    for ability in abilities.iter_mut() {
        let face = producers.get(&ability.source.face_id).unwrap_or(&empty);
        let Some((state, expected)) = ability
            .rule
            .as_ref()
            .and_then(|rule| unproduced_cast_payment_reader(rule, face))
        else {
            continue;
        };
        reject(
            ability,
            state,
            "A reader of the source's kick or repeated-payment record has no producing kicker or repeatable additional cost on the same face (CR 607.2, 702.33g).",
            expected,
        );
    }
}

/// The definite binding (`randomOutcome:dieRoll`, `randomOutcome:coinFlip`,
/// `randomOutcome:clash`) a random-outcome reader or producer names; the
/// derived readers (`randomOutcome:coinFlip:lost`) share their producer's.
fn random_outcome_root(binding: &str) -> Option<&str> {
    let rest = binding.strip_prefix("randomOutcome:")?;
    let kind = rest.split(':').next()?;
    Some(&binding[.."randomOutcome:".len() + kind.len()])
}

/// The first reader of `value`, in program order, whose random outcome no
/// earlier action of the same rule produced. A producer (`rollDice`,
/// `flipCoins`, `clash`) declares its definite binding before its own
/// nested consequences are read.
fn unproduced_random_outcome_reader<'a>(
    value: &'a Value,
    produced: &mut Vec<&'a str>,
) -> Option<&'a str> {
    match value {
        Value::Object(map) => {
            if let Some(root) = map
                .get("bind")
                .and_then(Value::as_str)
                .and_then(random_outcome_root)
            {
                produced.push(root);
            }
            if matches!(
                map.get("kind").and_then(Value::as_str),
                Some("randomOutcomeValue" | "countDieResults")
            ) && let Some(root) = map
                .get("binding")
                .and_then(Value::as_str)
                .and_then(random_outcome_root)
                && !produced.contains(&root)
            {
                return Some(root);
            }
            map.values()
                .find_map(|child| unproduced_random_outcome_reader(child, produced))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| unproduced_random_outcome_reader(item, produced)),
        _ => None,
    }
}

/// `the result`, `for each odd result`, `for each flip you win` (CR 705.2,
/// 706.2) read the latest outcome of a random action of the same program.
/// Without such an action the reader would count zero for a roll or flip
/// that never happened, so it fails explicitly instead.
fn validate_random_outcome_readers(abilities: &mut [ParsedOracleAbility]) {
    for ability in abilities.iter_mut() {
        let Some(root) = ability
            .rule
            .as_ref()
            .and_then(|rule| unproduced_random_outcome_reader(rule, &mut Vec::new()))
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        reject(
            ability,
            "composition.random-outcome.producer",
            &format!(
                "A reader of `{root}` has no earlier die roll, coin flip or clash of the same program that produces it (CR 705.2, 706.2)."
            ),
            "an earlier random action of the same program that produces the outcome",
        );
    }
}

/// A source move whose origin is presupposed (`return this card to your
/// hand`) is proved by its parent, which strips the transient mark. A mark
/// that reaches composition belongs to a parent that proves no zone, so the
/// ability is refused instead of moving a card from a zone it may not be in.
fn validate_presupposed_source_origins(abilities: &mut [ParsedOracleAbility]) {
    for ability in abilities.iter_mut() {
        if !ability
            .rule
            .as_ref()
            .is_some_and(super::effects::holds_presupposed_source_origin)
        {
            continue;
        }
        reject(
            ability,
            "composition.source-origin.unproved",
            "This card is moved from a zone its text does not write, and no cost, condition or event of the ability proves the card is there (CR 113.6k).",
            "a written origin, or a cost, condition or event proving the card's zone",
        );
    }
}

/// Composition entry without a known source type line: a non-spell source
/// is a permanent any permanent slot may name.
#[cfg(test)]
fn compose_other_target_relation(rule: &mut Value) {
    compose_other_target_relation_for_source(rule, None);
}

fn compose_other_target_relation_for_source(
    rule: &mut Value,
    source_heads: Option<&[ObjectTypeHead]>,
) {
    mark_distinct_other_targets(rule, source_heads);
    strip_other_target_relation(rule);
}

fn strip_other_target_relation(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("otherThanEarlierTargets");
            for child in map.values_mut() {
                strip_other_target_relation(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_other_target_relation),
        _ => {}
    }
}

/// Composes the card's rules with each ability's source described by the
/// type line of the face it is printed on.
pub(crate) fn compose_card_rules_for_request(
    request: &OracleCardParseRequest,
    abilities: &mut [ParsedOracleAbility],
) {
    let face_type_line = |face_id: Option<&str>| match face_id {
        Some(face_id) => request
            .faces
            .iter()
            .find(|face| face.id == face_id)
            .map(|face| face.type_line.clone()),
        None => Some(request.type_line.clone()),
    };
    compose_card_rules_with_sources(abilities, &face_type_line);
}

pub(crate) fn compose_card_rules_native(abilities: &mut [ParsedOracleAbility]) {
    compose_card_rules_with_sources(abilities, &|_| None);
}

fn compose_card_rules_with_sources(
    abilities: &mut [ParsedOracleAbility],
    face_type_line: &dyn Fn(Option<&str>) -> Option<String>,
) {
    for ability in abilities.iter_mut() {
        let type_line = face_type_line(ability.source.face_id.as_deref());
        let source_heads = type_line.as_deref().map(type_line_type_heads);
        if let Some(type_line) = type_line.as_deref() {
            validate_command_zone_function(ability, command_zone_face(type_line));
            if emblem_face(type_line) {
                give_emblem_zone_of_function(ability);
            }
        }
        if let Some(rule) = ability.rule.as_mut() {
            compose_other_target_relation_for_source(rule, source_heads.as_deref());
            super::effects::lift_target_set_constraints(rule);
        }
        if ability
            .rule
            .as_ref()
            .is_some_and(super::effects::holds_unlifted_set_constraint)
        {
            let length = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_card_composition_failure".to_string(),
                message: "A set constraint (`that share ...`, `with different ...`, `with total ...`) applies only to a declared target set or a resolution choice; a collection filter has no chosen set to check (CR 601.2c, 608.2c).".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-set-constraint-composition".to_string()),
                state: Some("composition.set-constraint.chosen-set".to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(length),
                expected: Some(
                    "a set constraint on a declared target set or a resolution choice"
                        .to_string(),
                ),
                found: None,
                trace: Vec::new(),
                owner: None,
            });
        }
    }
    // CR 702.165a: a grant of the abilities printed below the granting one
    // reads the card's compiled abilities.
    super::printed_ability_grants::resolve_printed_ability_grants(abilities);
    link_exiles_to_linked_readers(abilities);
    validate_cast_payment_readers(abilities);
    validate_random_outcome_readers(abilities);
    super::effects::validate_vote_tally_readers(abilities);
    validate_presupposed_source_origins(abilities);
    super::effects::validate_bestow_attachment_subjects(abilities);
    let directives = abilities
        .iter()
        .enumerate()
        .filter_map(|(index, ability)| {
            let rule = ability.rule.as_ref()?;
            (rule["kind"].as_str() == Some("keywordAbility")
                && rule["ability"]["kind"].as_str() == Some("alternativeCost")
                && rule["ability"]["mode"].as_str() == Some(OVERLOAD_MODE)
                && rule["ability"]["compileDirective"]["kind"].as_str()
                    == Some("replaceTargetWithEach"))
            .then_some(index)
        })
        .collect::<Vec<_>>();

    for directive_index in directives {
        let mut composed = abilities.to_vec();
        match compile_target_to_each(&mut composed) {
            Ok(()) => {
                if let Some(rule) = composed[directive_index].rule.as_mut()
                    && let Some(ability) = rule["ability"].as_object_mut()
                {
                    ability.remove("compileDirective");
                }
                abilities.clone_from_slice(&composed);
            }
            Err(failure) => {
                // A diagnostic's recognizer is not proof that its spell body
                // was compiled. Preserve the independently recognized keyword
                // while a same-face sibling remains unsupported, whether no
                // child claimed it or a native child reports its exact limit.
                // The card itself remains unsupported in either case.
                let missing_unsupported_sibling =
                    abilities.iter().enumerate().any(|(index, ability)| {
                        index != directive_index
                            && ability.source.face_id == abilities[directive_index].source.face_id
                            && ability.status == "unsupported"
                            && ability.rule.is_none()
                    });
                if failure.state == "composition.target-rule" && missing_unsupported_sibling {
                    if let Some(rule) = abilities[directive_index].rule.as_mut()
                        && let Some(ability) = rule["ability"].as_object_mut()
                    {
                        ability.remove("compileDirective");
                    }
                    continue;
                }
                let source = &abilities[directive_index].source;
                abilities[directive_index].status = "unsupported".to_string();
                abilities[directive_index].rule = None;
                abilities[directive_index]
                    .diagnostics
                    .push(ParserDiagnostic {
                        code: "oracle_card_composition_failure".to_string(),
                        message: failure.message.clone(),
                        severity: "unsupported".to_string(),
                        automaton: Some("card-target-to-each-composition".to_string()),
                        state: Some(failure.state.to_string()),
                        token_index: None,
                        span_start: Some(0),
                        span_end: Some(source.text.len()),
                        expected: Some(failure.expected.to_string()),
                        found: failure.found,
                        trace: Vec::new(),
                        owner: None,
                    });
            }
        }
    }
    contrast_other_collections_with_spell_targets(abilities);
}

/// `other` in a spell's `each other QUERY` contrasts with the object the
/// spell already referred to, not with the spell itself: a spell is never
/// on the battlefield (CR 110.1, 608.2c reads the text as a whole), so
/// `Put a +1/+1 counter on target creature you control. ... put a +1/+1
/// counter on each other creature you control` (Moment of Glory) excludes
/// the target. The query child records `excludeSource` for `other`; once
/// the card is composed, a spell ability's battlefield collection with that
/// marker instead `exclude`s the unconditional permanent targets
/// referred to by an earlier or the same spell ability of its face. A
/// permanent's ability keeps its source exclusion, and a spell without such
/// a target keeps the marker (where it excludes nothing).
fn contrast_other_collections_with_spell_targets(abilities: &mut [ParsedOracleAbility]) {
    let mut referred: Vec<(Option<String>, Value)> = Vec::new();
    for ability in abilities.iter_mut() {
        let face = ability.source.face_id.clone();
        let Some(rule) = ability.rule.as_mut() else {
            continue;
        };
        if rule["kind"].as_str() != Some("spellAbility") {
            continue;
        }
        let declared = rule
            .get("declaration")
            .and_then(|declaration| declaration.get("decisions"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|decision| {
                decision["kind"].as_str() == Some("chooseTargets")
                    && decision.get("condition").is_none_or(Value::is_null)
                    && lowered_candidate_domains(&decision["candidates"]) == ["permanent"]
            })
            .filter_map(|decision| decision["id"].as_str().map(str::to_string))
            .collect::<Vec<_>>();
        // The declaration's chosen set (CR 115.1): every object chosen for
        // the slot, read by the shared runtime collection.
        referred.extend(
            declared
                .into_iter()
                .map(|id| (face.clone(), json!({"kind": "chosenTargets", "id": id}))),
        );
        let targets = referred
            .iter()
            .filter(|(target_face, _)| *target_face == face)
            .map(|(_, reference)| reference.clone())
            .collect::<Vec<_>>();
        let excluded = match targets.as_slice() {
            [] => continue,
            [single] => single.clone(),
            _ => json!({"kind": "union", "sets": targets}),
        };
        if let Some(map) = rule.as_object_mut() {
            for (key, child) in map.iter_mut() {
                if key != "declaration" {
                    exclude_targets_from_other_collections(child, &excluded);
                }
            }
        }
    }
}

fn exclude_targets_from_other_collections(value: &mut Value, excluded: &Value) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("eachPermanent")
                && map.get("excludeSource").and_then(Value::as_bool) == Some(true)
                && !map.contains_key("exclude")
            {
                map.remove("excludeSource");
                map.insert("exclude".to_owned(), excluded.clone());
                return;
            }
            map.values_mut()
                .for_each(|child| exclude_targets_from_other_collections(child, excluded));
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| exclude_targets_from_other_collections(item, excluded)),
        _ => {}
    }
}

struct CompositionFailure {
    state: &'static str,
    expected: &'static str,
    found: Option<String>,
    message: String,
}

fn compile_target_to_each(abilities: &mut [ParsedOracleAbility]) -> Result<(), CompositionFailure> {
    let overload_paid = json!({
        "kind": "wasCastWithAlternativeCost",
        "mode": OVERLOAD_MODE,
    });
    let normal_cast = json!({
        "kind": "not",
        "operand": overload_paid.clone(),
    });
    let mut transformed_rules = 0_usize;

    for ability in abilities {
        let Some(rule) = ability.rule.as_mut() else {
            continue;
        };
        if rule["kind"].as_str() != Some("spellAbility") {
            continue;
        }
        let Some(decisions) = rule["declaration"]["decisions"].as_array_mut() else {
            continue;
        };
        let mut substitutions = Vec::new();
        for decision in decisions
            .iter_mut()
            .filter(|decision| decision["kind"].as_str() == Some("chooseTargets"))
        {
            let decision_id = decision["id"].as_str().ok_or_else(|| CompositionFailure {
                state: "composition.target-decision.id",
                expected: "a stable target decision id",
                found: None,
                message: "Overload found a target decision without a stable id.".to_string(),
            })?;
            let collection = target_candidates_to_collection(&decision["candidates"])?;
            substitutions.push((decision_id.to_string(), collection));
            let previous = decision.get("condition").cloned();
            decision["condition"] = previous.map_or_else(
                || normal_cast.clone(),
                |condition| {
                    json!({
                        "kind": "and",
                        "operands": [condition, normal_cast.clone()],
                    })
                },
            );
        }
        if substitutions.is_empty() {
            continue;
        }

        let normal_effects = rule["effects"].clone();
        let mut overloaded_effects = normal_effects.clone();
        for (decision_id, collection) in &substitutions {
            if replace_target_references(&mut overloaded_effects, decision_id, collection) == 0 {
                return Err(CompositionFailure {
                    state: "composition.target-reference",
                    expected: "an effect reference to every transformed target decision",
                    found: Some(decision_id.clone()),
                    message: format!(
                        "Overload could not link target decision `{decision_id}` to a structured effect reference."
                    ),
                });
            }
        }
        rule["effects"] = json!([{
            "kind": "conditionalEffect",
            "condition": overload_paid.clone(),
            "then": overloaded_effects,
            "else": normal_effects,
        }]);
        transformed_rules += 1;
    }

    if transformed_rules == 0 {
        return Err(CompositionFailure {
            state: "composition.target-rule",
            expected: "at least one structured targeted spell rule",
            found: None,
            message: "Overload requires a structured targeted spell rule on the same card."
                .to_string(),
        });
    }
    Ok(())
}

fn target_candidates_to_collection(candidates: &Value) -> Result<Value, CompositionFailure> {
    if candidates["kind"].as_str() != Some("permanents") {
        return Err(CompositionFailure {
            state: "composition.selector-domain",
            expected: "a permanent target selector with a reusable set representation",
            found: candidates["kind"].as_str().map(ToOwned::to_owned),
            message: "This target domain does not yet have a target-to-each collection lowering."
                .to_string(),
        });
    }

    let mut collection = json!({ "kind": "eachPermanent" });
    if let Some(where_filter) = candidates.get("where").filter(|filter| !filter.is_null()) {
        collection["where"] = where_filter.clone();
    }
    if let Some(controller_scope) = candidates.get("controller") {
        match controller_scope["kind"].as_str() {
            Some("controllerOf") => collection["player"] = controller_scope.clone(),
            Some("playersExcept")
                if controller_scope["player"]["kind"].as_str() == Some("controllerOf") =>
            {
                collection["excludeSourceController"] = Value::Bool(true);
            }
            other => {
                return Err(CompositionFailure {
                    state: "composition.selector-controller",
                    expected: "controllerOf(self) or playersExcept(controllerOf(self))",
                    found: other.map(ToOwned::to_owned),
                    message:
                        "This controller relation does not yet have an exact target-to-each lowering."
                            .to_string(),
                });
            }
        }
    }
    Ok(collection)
}

fn replace_target_references(value: &mut Value, decision_id: &str, replacement: &Value) -> usize {
    if matches!(
        value["kind"].as_str(),
        Some("chosenTarget" | "chosenTargets")
    ) && value["id"].as_str() == Some(decision_id)
    {
        *value = replacement.clone();
        return 1;
    }

    match value {
        Value::Array(values) => values
            .iter_mut()
            .map(|value| replace_target_references(value, decision_id, replacement))
            .sum(),
        Value::Object(values) => values
            .values_mut()
            .map(|value| replace_target_references(value, decision_id, replacement))
            .sum(),
        _ => 0,
    }
}

pub(crate) fn compose_card_rules(abilities: &mut [ParsedOracleAbility]) {
    compose_card_rules_native(abilities);
}

#[cfg(test)]
#[path = "card_composition_tests.rs"]
mod card_composition_tests;
