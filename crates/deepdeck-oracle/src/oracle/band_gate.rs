//! Threshold bands are typed containers of the logical-ability boundary pass
//! (level symbols CR 711.2, station symbols CR 722.2, Case `Solved` CR
//! 702.169, max speed CR 702.179f). The band introducer is recognized structurally before any body
//! is tokenized; every ability printed inside the band is then compiled by
//! the ordinary per-ability parser (the shared body slot) and carries the
//! band's typed gate. A body is never accepted without its gate:
//!
//! ```text
//! LevelBand    := "LEVEL" N "-" M | "LEVEL" N "+"     (own line, CR 711.2a-b)
//!                 { Ability | P/T }                   (until the next band or face end)
//! StationBand  := N "+" "|" Ability { Ability }       (Spacecraft or Station face)
//! SolvedBand   := "Solved" "—" Ability                (its own line, CR 702.169)
//! MaxSpeedBand := "Max" "speed" "—" Ability           (its own line, CR 702.179f)
//! ```
//!
//! A max speed ability means "As long as your speed is 4, this object has
//! [Ability]" (CR 702.179f). Its gate is a player state, not a counter on
//! the permanent: it is merged into the condition slot the runtime already
//! evaluates for the body's rule kind (a static ability's `condition`, a
//! triggered ability's `eventCondition`, an activated or mana ability's
//! `activationCondition`, an entry replacement's `condition`), always as
//! one more conjunct of what the body states itself.
//!
//! Class levels are not bands here: their bodies already carry the announced
//! `minimumClassLevel` gate.
use serde_json::{Value, json};

use super::model::{AbilitySource, ParserDiagnostic};

/// Which band introducer opened the body an ability belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BandIntroducer {
    /// `LEVEL 1-4` / `LEVEL 5+` on its own line: every following line of the
    /// face, up to the next band header, belongs to the band (CR 711.2).
    LevelUp,
    /// `8+ | Flying`: a station threshold on a Spacecraft face; the band
    /// runs to the next band header or the end of the face.
    Station,
    /// `Solved — ...`: the Case designation prefixes its own line.
    CaseSolved,
    /// `Max speed — ...` (CR 702.179f): the max speed label prefixes its own
    /// line, on any face.
    MaxSpeed,
}

/// The typed threshold of a band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BandGate {
    /// At least `minimum` and, when bounded, at most `maximum` counters of
    /// one kind on the permanent (CR 711.2a-b level, 722.2a charge).
    CounterRange {
        counter: &'static str,
        minimum: u32,
        maximum: Option<u32>,
    },
    /// The Case is solved (CR 702.169b-d).
    Solved,
    /// The controller of the object has max speed (CR 702.179f): a player
    /// state the runtime evaluates in the rule's own condition slot.
    MaxSpeed,
}

impl BandGate {
    /// The rule metadata the runtime reads through its one band-gate reader.
    pub(crate) fn lower(self) -> Value {
        match self {
            Self::CounterRange {
                counter,
                minimum,
                maximum,
            } => {
                let mut gate = json!({
                    "kind": "counterRange",
                    "counter": counter,
                    "minimum": minimum,
                });
                if let Some(maximum) = maximum {
                    gate["maximum"] = json!(maximum);
                }
                gate
            }
            Self::Solved => json!({ "kind": "designation", "designation": "solved" }),
            Self::MaxSpeed => {
                unreachable!("a max speed gate is a condition conjunct, not band metadata")
            }
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::CounterRange {
                counter: LEVEL_COUNTER,
                ..
            } => "a level-counter threshold (CR 711.2)",
            Self::CounterRange { .. } => "a charge-counter threshold (CR 722.2)",
            Self::Solved => "the solved designation (CR 702.169)",
            Self::MaxSpeed => "max speed (CR 702.179f)",
        }
    }
}

const LEVEL_COUNTER: &str = "level";
const CHARGE_COUNTER: &str = "charge";

/// One band body line: its introducer, gate, and the byte offset at which
/// the ability text starts (after `N+ |` or `Solved —`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BandBody {
    pub introducer: BandIntroducer,
    pub gate: BandGate,
    pub body_start: usize,
}

/// The role of one logical line with respect to bands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BandSlot {
    Outside,
    /// A level header line: the band's introducer, not an ability.
    Header,
    Body(BandBody),
}

fn parse_count(raw: &str) -> Option<u32> {
    (!raw.is_empty() && raw.chars().all(|character| character.is_ascii_digit()))
        .then(|| raw.parse().ok())
        .flatten()
}

/// `LEVEL N-M` or `LEVEL N+`, printed in capitals as a whole line.
fn level_band_header(text: &str) -> Option<BandGate> {
    let range = text.trim().strip_prefix("LEVEL ")?;
    let (minimum, maximum) = if let Some(minimum) = range.strip_suffix('+') {
        (parse_count(minimum)?, None)
    } else {
        let (low, high) = range.split_once('-')?;
        let (low, high) = (parse_count(low)?, parse_count(high)?);
        if high < low {
            return None;
        }
        (low, Some(high))
    };
    Some(BandGate::CounterRange {
        counter: LEVEL_COUNTER,
        minimum,
        maximum,
    })
}

/// `8+ | Flying`: a station threshold opening a band; returns the threshold
/// and the byte offset after the `|` separator.
fn station_band_header(text: &str) -> Option<(u32, usize)> {
    let leading = text.len() - text.trim_start().len();
    let (threshold, rest) = text[leading..].split_once('+')?;
    let minimum = parse_count(threshold)?;
    let after_plus = leading + threshold.len() + 1;
    let separator = rest.trim_start();
    if !separator.starts_with('|') {
        return None;
    }
    let separator_offset = after_plus + (rest.len() - separator.len());
    Some((minimum, separator_offset + 1))
}

/// `Solved — ...`: returns the byte offset after the dash.
fn case_solved_line(text: &str) -> Option<usize> {
    let leading = text.len() - text.trim_start().len();
    let rest = text[leading..].strip_prefix("Solved")?;
    let dash = rest.trim_start();
    let dash_width = if dash.starts_with('\u{2014}') {
        '\u{2014}'.len_utf8()
    } else if dash.starts_with('-') {
        1
    } else {
        return None;
    };
    Some(text.len() - dash.len() + dash_width)
}

/// `Max speed — ...`: returns the byte offset after the dash. The label is
/// the catalog mechanic's name (CR 702.179f); its second word is printed in
/// either case.
fn max_speed_line(text: &str) -> Option<usize> {
    let leading = text.len() - text.trim_start().len();
    let rest = text[leading..].strip_prefix("Max ")?;
    let rest = rest
        .strip_prefix("speed")
        .or_else(|| rest.strip_prefix("Speed"))?;
    let dash = rest.trim_start();
    let dash_width = if dash.starts_with('\u{2014}') {
        '\u{2014}'.len_utf8()
    } else if dash.starts_with('-') {
        1
    } else {
        return None;
    };
    Some(text.len() - dash.len() + dash_width)
}

/// A face whose `N+ |` lines are station thresholds: a Spacecraft, or a face
/// with a Station keyword line. Elsewhere `15+ | Scry` is a die-roll result
/// row, not a band.
fn station_face(type_line: &str, sources: &[AbilitySource]) -> bool {
    type_line
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("Spacecraft"))
        || sources.iter().any(|source| {
            source
                .text
                .trim_start()
                .strip_prefix("Station")
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '(']))
        })
}

/// A Case face (CR 702.169a): only its `Solved —` line is a band; the
/// solved designation exists on no other permanent, so elsewhere the word
/// opens no gated body.
fn case_face(type_line: &str) -> bool {
    type_line.split('\u{2014}').nth(1).is_some_and(|subtypes| {
        subtypes
            .split(|character: char| !character.is_alphanumeric())
            .any(|word| word == "Case")
    })
}

/// The band slot of each logical line of one face, in order. A level or
/// station band runs from its header to the next band header or the end of
/// the face; a `Solved` line is its own band.
pub(crate) fn plan_band_slots(face_type_line: &str, sources: &[AbilitySource]) -> Vec<BandSlot> {
    let station = station_face(face_type_line, sources);
    let case = case_face(face_type_line);
    let mut open: Option<(BandIntroducer, BandGate)> = None;
    sources
        .iter()
        .map(|source| {
            let text = source.text.as_str();
            if let Some(gate) = level_band_header(text) {
                open = Some((BandIntroducer::LevelUp, gate));
                return BandSlot::Header;
            }
            if station && let Some((minimum, body_start)) = station_band_header(text) {
                let gate = BandGate::CounterRange {
                    counter: CHARGE_COUNTER,
                    minimum,
                    maximum: None,
                };
                open = Some((BandIntroducer::Station, gate));
                return BandSlot::Body(BandBody {
                    introducer: BandIntroducer::Station,
                    gate,
                    body_start,
                });
            }
            if case && let Some(body_start) = case_solved_line(text) {
                return BandSlot::Body(BandBody {
                    introducer: BandIntroducer::CaseSolved,
                    gate: BandGate::Solved,
                    body_start,
                });
            }
            // A max speed line is its own band: it neither opens nor closes
            // a level or station band around it.
            if let Some(body_start) = max_speed_line(text) {
                return BandSlot::Body(BandBody {
                    introducer: BandIntroducer::MaxSpeed,
                    gate: BandGate::MaxSpeed,
                    body_start,
                });
            }
            match open {
                Some((introducer, gate)) => BandSlot::Body(BandBody {
                    introducer,
                    gate,
                    body_start: 0,
                }),
                None => BandSlot::Outside,
            }
        })
        .collect()
}

/// The ability text printed inside a band, without its introducer. Line
/// numbers are kept; only the introducer prefix is removed.
pub(crate) fn band_body_source(source: AbilitySource, body: &BandBody) -> AbilitySource {
    if body.body_start == 0 {
        return source;
    }
    AbilitySource {
        text: source.text[body.body_start..].trim().to_string(),
        ..source
    }
}

/// Attaches the band's gate to a rule compiled from its body.
pub(crate) fn apply_band_gate(rule: &mut Value, body: &BandBody) -> Result<(), ParserDiagnostic> {
    if body.gate == BandGate::MaxSpeed {
        return apply_max_speed_gate(rule, body);
    }
    // The runtime consults a source's band for battlefield statics,
    // keywords, triggers, battlefield activations and mana abilities (the
    // mana planner admits a mana ability only while its source's rule
    // metadata is active); any other rule kind would run ungated, so it is
    // an engine gap.
    let reads_gate = match rule["kind"].as_str() {
        Some(
            "staticAbility"
            | "keywordAbility"
            | "keywordAbilityGroup"
            | "triggeredAbility"
            | "manaAbility",
        ) => true,
        Some("activatedAbility") => rule
            .get("activationZone")
            .is_none_or(|zone| zone.as_str() == Some("battlefield")),
        _ => false,
    };
    if !reads_gate {
        return Err(ungated_rule_kind_diagnostic(rule, body));
    }
    rule["bandGate"] = body.gate.lower();
    Ok(())
}

fn ungated_rule_kind_diagnostic(rule: &Value, body: &BandBody) -> ParserDiagnostic {
    band_diagnostic(
        "oracle_machine_failure",
        format!(
            "This {} is gated by {}, but the runtime does not gate that rule kind.",
            rule["kind"].as_str().unwrap_or("rule"),
            body.gate.description()
        ),
        "engine.gap.band-gated-rule",
        "a rule kind whose band gate the runtime consults",
    )
}

/// The condition slot the runtime evaluates for a rule kind, in the sense
/// of "this object has the ability as long as" (CR 702.179f): a static
/// ability applies while its `condition` holds (CR 611.3a); a triggered
/// ability triggers only if its `eventCondition` holds as the event occurs,
/// and is not checked again on resolution (CR 603.2, unlike an
/// intervening `if`); an activated or mana ability can be activated only
/// while its `activationCondition` holds (CR 602.5b); an entry replacement
/// applies only while its `condition` holds (CR 614.1). Other kinds have no
/// such slot and are refused.
fn ability_condition_slot(rule: &Value) -> Option<&'static str> {
    match rule["kind"].as_str()? {
        "staticAbility" | "replacementEffect" => Some("condition"),
        "triggeredAbility" => Some("eventCondition"),
        "activatedAbility" | "manaAbility" => Some("activationCondition"),
        _ => None,
    }
}

/// `you have max speed` for the controller of the object that has the
/// ability (CR 702.179f: "As long as your speed is 4, this object has
/// [Ability]"). An activation condition is evaluated for the activating
/// player (CR 602.2); when a player other than the object's controller may
/// activate the ability, `your` still names the object's controller.
fn max_speed_condition(rule: &Value) -> Value {
    let other_activators = rule["anyPlayerMayActivate"].as_bool() == Some(true);
    let player = if other_activators {
        json!({ "kind": "controllerOfObject", "object": { "kind": "self" } })
    } else {
        json!({ "kind": "controllerOf", "object": { "kind": "self" } })
    };
    // The same shared player measure `you have max speed` reads: the
    // player's speed record compared with 4.
    json!({
        "kind": "compare",
        "left": { "kind": "countPlayerCounters", "counter": "speed", "player": player },
        "operator": ">=",
        "right": { "kind": "integer", "value": 4 },
    })
}

/// Conjoins the max speed gate with the condition the body states itself.
fn apply_max_speed_gate(rule: &mut Value, body: &BandBody) -> Result<(), ParserDiagnostic> {
    let Some(slot) = ability_condition_slot(rule) else {
        return Err(ungated_rule_kind_diagnostic(rule, body));
    };
    let gate = max_speed_condition(rule);
    rule[slot] = match rule.get(slot).cloned() {
        Some(existing) if !existing.is_null() => {
            json!({ "kind": "and", "operands": [gate, existing] })
        }
        _ => gate,
    };
    Ok(())
}

/// CR 722.2b: `{N+}[abilities][P/T]` means that as long as the permanent
/// has N or more charge counters on it, it is a creature with base power
/// and toughness [P/T] in addition to its other types. Oracle text omits a
/// station card's power/toughness box; the station reminder names its
/// striation (`It's an artifact creature at N+`), and the box is the card's
/// printed power and toughness. One gated static ability adds the creature
/// type to the source while the band is open; the printed power and
/// toughness apply once it is a creature.
pub(crate) fn station_creature_band_rule(minimum: u32) -> Value {
    let gate = BandGate::CounterRange {
        counter: CHARGE_COUNTER,
        minimum,
        maximum: None,
    };
    let mut rule = json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "modifiers": [{
            "kind": "addCardType",
            "objects": { "kind": "self" },
            "cardType": "Creature",
        }],
    });
    rule["bandGate"] = gate.lower();
    rule
}

/// The outcome of reading a band body line as a printed power/toughness box.
pub(crate) enum BandPowerToughness {
    /// The line is an ordinary ability.
    NotPowerToughness,
    /// CR 711.2a-b: the leveler has that base power and toughness while the
    /// band is open, as one gated static ability.
    Rule(Value),
    /// A P/T box whose band meaning is not lowered (a station P/T also makes
    /// the permanent a creature, CR 722.2b).
    Unsupported(ParserDiagnostic),
}

fn power_toughness_box(text: &str) -> Option<(u32, u32)> {
    let (power, toughness) = text.trim().split_once('/')?;
    Some((parse_count(power)?, parse_count(toughness)?))
}

pub(crate) fn band_power_toughness(text: &str, body: &BandBody) -> BandPowerToughness {
    let Some((power, toughness)) = power_toughness_box(text) else {
        return BandPowerToughness::NotPowerToughness;
    };
    match body.introducer {
        BandIntroducer::LevelUp => {
            let mut rule = json!({
                "kind": "staticAbility",
                "source": { "kind": "self" },
                "activeWhile": {
                    "kind": "inZone",
                    "object": { "kind": "self" },
                    "zone": { "kind": "battlefield" },
                },
                "modifiers": [{
                    "kind": "setBasePowerToughness",
                    "objects": { "kind": "self" },
                    "power": { "kind": "integer", "value": power },
                    "toughness": { "kind": "integer", "value": toughness },
                }],
            });
            apply_band_gate(&mut rule, body)
                .expect("a printed P/T box is a static ability its band gates");
            BandPowerToughness::Rule(rule)
        }
        // CR 702.179f: a max speed label introduces an ability, never a
        // power/toughness box.
        BandIntroducer::MaxSpeed => BandPowerToughness::Unsupported(band_diagnostic(
            "band_power_toughness_unsupported",
            "A max speed label introduces an ability (CR 702.179f), not a power/toughness box."
                .to_string(),
            "card-structure.band.power-toughness",
            "an ability after the max speed label",
        )),
        BandIntroducer::Station | BandIntroducer::CaseSolved => {
            BandPowerToughness::Unsupported(band_diagnostic(
                "band_power_toughness_unsupported",
                format!(
                    "This power/toughness box is printed inside a band gated by {}; it also makes the permanent a creature (CR 722.2b), which is not lowered yet.",
                    body.gate.description()
                ),
                "card-structure.band.power-toughness",
                "a band power/toughness box with a lowered type change",
            ))
        }
    }
}

/// A band whose introducer carries no ability text (`8+ |` alone).
pub(crate) fn empty_band_body_diagnostic(body: &BandBody) -> ParserDiagnostic {
    band_diagnostic(
        "empty_band_body",
        format!(
            "This band introducer is gated by {} but carries no ability text.",
            body.gate.description()
        ),
        "card-structure.band.empty-body",
        "an ability after the band introducer",
    )
}

fn band_diagnostic(code: &str, message: String, state: &str, expected: &str) -> ParserDiagnostic {
    ParserDiagnostic {
        code: code.to_string(),
        message,
        severity: "unsupported".to_string(),
        automaton: Some("card-face-factory".to_string()),
        state: Some(state.to_string()),
        token_index: None,
        span_start: None,
        span_end: None,
        expected: Some(expected.to_string()),
        found: None,
        trace: Vec::new(),
        owner: None,
    }
}

#[cfg(test)]
#[path = "band_gate_tests.rs"]
mod tests;
