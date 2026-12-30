use serde_json::Value;

use crate::oracle::model::{
    OracleCardParseRequest, ParsedOracleAbility, ParserDiagnostic, RecognizerProvenance,
};

const X_VALUE: &str = "xValue";

/// Decision id of the number a cost's payer chooses while paying
/// (`quantity_slot.rs`, CR 601.2h via 602.2b).
const COST_CHOSEN_AMOUNT: &str = "costChosenAmount";

/// Prefix of the `bind` ids that carry a postposed `where X is EXPR` value
/// (CR 107.3). The sentence that defines X is lowered without knowing its
/// face; this validator rejects a face that also supplies X by another
/// producer, so the two definitions are never merged or borrowed.
pub(crate) const WHERE_X_BINDING_ID: &str = "whereX";

/// Decision id of a creature type chosen while an effect program resolves
/// (CR 608.2d). Distinct from the `As ... enters, choose` replacement choice
/// stored on a permanent: only a `chooseCreatureType` action of the same rule
/// produces it, and the validator below rejects a rule without that producer.
pub(crate) const RESOLUTION_CREATURE_TYPE_DECISION: &str = "resolutionCreatureType";

/// Decision id of a color chosen while an effect program resolves (CR
/// 608.2d). Only a `chooseColor` step of the same rule produces it; the
/// engine reads it through the `chosenColor` object predicate.
pub(crate) const RESOLUTION_COLOR_DECISION: &str = "resolutionColor";

/// Decision id of a card name chosen while an effect program resolves (CR
/// 608.2d). Only a `chooseCardName` step of the same rule produces it; the
/// engine reads it through the `chosenCardName` object predicate. Distinct
/// from a name stored on a permanent by an `As ... enters` choice.
pub(crate) const RESOLUTION_CARD_NAME_DECISION: &str = "resolutionCardName";

/// The unbound references to a player or a number a permanent stores as it
/// enters (CR 614.12). No resolving instruction produces them: card
/// composition binds each to the entry choice of its face or refuses the
/// ability (`entry_choice_binding.rs`).
pub(crate) const ENTRY_PLAYER_REFERENCE: &str = "entryChosenPlayer";
pub(crate) const ENTRY_NUMBER_REFERENCE: &str = "entryChosenNumber";

/// Decision ids of a card type and a land type chosen while an effect
/// program resolves (CR 608.2d, 205.2a, 205.3i). Only a choice step of the
/// same rule produces each; `chosenCardType` / `chosenLandType` (and a
/// `becomes that type` subtype change) read it.
pub(crate) const RESOLUTION_CARD_TYPE_DECISION: &str = "resolutionCardType";
pub(crate) const RESOLUTION_LAND_TYPE_DECISION: &str = "resolutionLandType";

/// Decision ids of the second of two coordinated type choices (`choose a
/// land type and a basic land type`, CR 608.2d), read by `the second chosen
/// type`. The first choice keeps the class's own id above.
pub(crate) const RESOLUTION_SECOND_CARD_TYPE_DECISION: &str = "resolutionCardType2";
pub(crate) const RESOLUTION_SECOND_LAND_TYPE_DECISION: &str = "resolutionLandType2";

/// The cost that records a cost-paid object binding when it is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CostObjectProducer {
    /// A `sacrificePermanent` cost (CR 601.2h, 602.2b).
    Sacrifice,
    /// A `tap` cost of a chosen permanent (`Tap another untapped creature
    /// you control`, CR 702.184a); the source's own `{T}` taps no other
    /// object.
    TapChosen,
    /// One discarded card: a chosen `discardCard` cost, or a random
    /// `discardCards` cost of exactly one card (CR 701.9).
    DiscardOne,
    /// One card a cost chose and discarded (`Discard a creature card`, CR
    /// 701.9): its characteristics are recorded when it is paid
    /// (`cost_paid_card_properties.rs`); a random discard selects its card
    /// only while paying and records no characteristic.
    DiscardChosen,
    /// One object a cost chose and exiled (CR 406.2): a card from a hand or
    /// graveyard (`exile a creature card from your graveyard`), or one
    /// permanent (`exile a creature you control`).
    ExileChosenCard,
    /// One card a cost chose and revealed from its hand (`reveal a creature
    /// card from your hand`, CR 701.16a).
    RevealChosenCard,
}

impl CostObjectProducer {
    fn produces(self, cost: &Value) -> bool {
        match self {
            Self::Sacrifice => cost["kind"].as_str() == Some("sacrificePermanent"),
            Self::TapChosen => {
                cost["kind"].as_str() == Some("tap")
                    && cost["object"]["kind"].as_str() == Some("chosenTarget")
            }
            Self::DiscardOne => match cost["kind"].as_str() {
                Some("discardCard") => matches!(
                    cost["card"]["kind"].as_str(),
                    Some("chosenObject" | "chosenTarget")
                ),
                Some("discardCards") => {
                    cost["selection"]["kind"].as_str() == Some("random")
                        && cost["count"]["kind"].as_str() == Some("integer")
                        && cost["count"]["value"].as_i64() == Some(1)
                }
                _ => false,
            },
            Self::DiscardChosen => {
                cost["kind"].as_str() == Some("discardCard") && chosen_card(&cost["card"])
            }
            Self::ExileChosenCard => {
                (cost["kind"].as_str() == Some("exileObject") && chosen_card(&cost["object"]))
                    || (cost["kind"].as_str() == Some("chosenObjectsCost")
                        && cost["action"].as_str() == Some("exile")
                        && cost.get("from").is_none()
                        && cost["count"]["value"].as_i64() == Some(1))
            }
            Self::RevealChosenCard => {
                cost["kind"].as_str() == Some("revealCard") && chosen_card(&cost["card"])
            }
        }
    }

    /// Whether a spell's own additional cost of another rule of the same
    /// face may produce the read (CR 601.2b): a cost paid while casting,
    /// whose object the spell's resolution reads. A tap cost of a chosen
    /// permanent and the one-card discard object keep their own rule.
    fn spell_additional_cost(self) -> bool {
        matches!(
            self,
            Self::Sacrifice | Self::DiscardChosen | Self::ExileChosenCard | Self::RevealChosenCard
        )
    }
}

/// A card a cost chose (never the ability's own source).
fn chosen_card(operand: &Value) -> bool {
    matches!(
        operand["kind"].as_str(),
        Some("chosenObject" | "chosenTarget")
    )
}

/// Stack values bound when a cost is paid, keyed by the cost field that asks
/// the engine to record them (CR 608.2h last known information). A tapped
/// cost object records only its power: the runtime tap cost has no
/// toughness or mana-value binding, so the reader refuses those reads.
const COST_OBJECT_BINDINGS: [(&str, &str, CostObjectProducer); 15] = [
    (
        "sacrificedPermanentPower",
        "bindPowerAs",
        CostObjectProducer::Sacrifice,
    ),
    (
        "sacrificedPermanentToughness",
        "bindToughnessAs",
        CostObjectProducer::Sacrifice,
    ),
    (
        "sacrificedPermanentManaValue",
        "bindManaValueAs",
        CostObjectProducer::Sacrifice,
    ),
    (
        "tappedPermanentPower",
        "bindPowerAs",
        CostObjectProducer::TapChosen,
    ),
    // The object itself, read by an object condition (`If the sacrificed
    // creature was legendary`, `If the discarded card was multicolored`).
    (
        "sacrificedPermanentObject",
        "bindObjectAs",
        CostObjectProducer::Sacrifice,
    ),
    (
        "discardedCardObject",
        "bindObjectAs",
        CostObjectProducer::DiscardOne,
    ),
    // The printed characteristics of a card a cost chose (`the discarded
    // card's mana value`, `the exiled card's power`, `the revealed card's
    // mana value`), recorded when the cost is paid (CR 608.2h).
    (
        "discardedCardPower",
        "bindPowerAs",
        CostObjectProducer::DiscardChosen,
    ),
    (
        "discardedCardToughness",
        "bindToughnessAs",
        CostObjectProducer::DiscardChosen,
    ),
    (
        "discardedCardManaValue",
        "bindManaValueAs",
        CostObjectProducer::DiscardChosen,
    ),
    (
        "exiledCostCardPower",
        "bindPowerAs",
        CostObjectProducer::ExileChosenCard,
    ),
    (
        "exiledCostCardToughness",
        "bindToughnessAs",
        CostObjectProducer::ExileChosenCard,
    ),
    (
        "exiledCostCardManaValue",
        "bindManaValueAs",
        CostObjectProducer::ExileChosenCard,
    ),
    (
        "revealedCostCardPower",
        "bindPowerAs",
        CostObjectProducer::RevealChosenCard,
    ),
    (
        "revealedCostCardToughness",
        "bindToughnessAs",
        CostObjectProducer::RevealChosenCard,
    ),
    (
        "revealedCostCardManaValue",
        "bindManaValueAs",
        CostObjectProducer::RevealChosenCard,
    ),
];

pub(crate) fn validate_native_contextual_bindings(
    request: &OracleCardParseRequest,
    abilities: &mut [ParsedOracleAbility],
) {
    crate::oracle::entry_choice_binding::bind_entry_choices(abilities);
    if bind_cost_paid_objects(abilities) {
        // A read rewritten to the card a linked exile of the face exiled is
        // a new linked reader: card composition pairs it with exactly one
        // exiling ability of its face, or rejects it (CR 607.2a).
        crate::oracle::canonical::relink_linked_exile_readers(abilities);
    }
    bind_additional_cost_paid_reads(abilities);
    // CR 601.2h, 608.2h: a spell's effect restating the objects one of its
    // additional costs paid with (`cost_paid_set_binding.rs`).
    crate::oracle::cost_paid_set_binding::bind_cost_paid_set_reads(abilities);
    // CR 601.2b: an X a spell's casting declaration announces (an
    // additional cost's `exile X cards`) is the X of that whole spell face;
    // its other spell abilities read the same announcement.
    let faces_announcing_x = abilities
        .iter()
        .filter(|ability| {
            ability.status == "canonical"
                && ability.rule.as_ref().is_some_and(|rule| {
                    rule["kind"].as_str() == Some("spellAbility") && declares_number(rule, X_VALUE)
                })
        })
        .map(|ability| ability.source.face_id.clone())
        .collect::<Vec<_>>();
    for ability in abilities {
        if ability.status != "canonical" || ability.recognizer != RecognizerProvenance::Native {
            continue;
        }
        let Some(rule) = ability.rule.as_ref() else {
            continue;
        };
        // CR 601.2h: the colors of mana spent to cast a spell are recorded
        // with that spell's own payment. Another ability of the card (an
        // enters trigger reading `this spell`) resolves without it.
        // The source's own entry replacement applies while its spell
        // resolves (CR 614.12), with that cast's payment.
        let own_entry_replacement = rule["kind"].as_str() == Some("replacementEffect")
            && rule["event"]["kind"].as_str() == Some("wouldEnterBattlefield")
            && rule["event"]["object"]["kind"].as_str() == Some("self");
        if rule["kind"].as_str() != Some("spellAbility")
            && !own_entry_replacement
            && references_kind(rule, "colorsOfManaSpentToCastSource")
        {
            let found = rule["kind"].as_str().unwrap_or("unknown rule").to_string();
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "The colors of mana spent to cast a spell are read only by that spell's own resolution.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some("binding.mana-spent-colors.source".to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some("a spell ability whose own cast payment records the colors".to_string()),
                found: Some(found),
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        // CR 107.3, 601.2b: the {X} of a casting keyword's cost (`Flashback
        // {X}{U}`) is the X the spell announces while it is cast. Only a
        // face whose own mana cost has {X} announces it on every route; any
        // other face has no producer of that X, which is never read as zero.
        if keyword_cost_pays_variable_x(rule) {
            let face_mana_cost = mana_cost_for_source(request, ability.source.face_id.as_deref());
            if !face_mana_cost.is_some_and(|mana_cost| mana_cost.contains("{X}")) {
                let found = face_mana_cost.unwrap_or("no mana cost").to_string();
                reject_binding(
                    ability,
                    "binding.keyword-cost.x-value.source",
                    "{X} in this spell face's mana cost, the X a casting keyword's cost pays",
                    "A casting keyword's cost pays {X}, but this spell face announces no X: its mana cost has no {X}.",
                );
                if let Some(diagnostic) = ability.diagnostics.last_mut() {
                    diagnostic.found = Some(found);
                }
                continue;
            }
        }
        // CR 608.2c: a restated performance (`If you search your library
        // this way`) or an optional instruction's outcome (`If you do`) is
        // bound to its producer by the program lowering. One left pending,
        // whatever lowering path produced the rule, names no producer and is
        // never read as true or false.
        if references_kind(rule, "pendingPerformedAction")
            || references_kind(rule, "pendingOptionalOutcome")
        {
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "A restated performance or optional outcome is not bound to an earlier instruction of its program.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some("binding.performed-action.pending".to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some("an earlier instruction of this program that performs the restated action".to_string()),
                found: None,
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        // CR 608.2c: a restated action result (`revealed this way`) is
        // bound to its producer by the program lowering. Only a deferred
        // `where X` definition (`bind` of the whole pending reader) is left
        // for the engine's instruction-list binder; any other pending
        // reader names no producer and is never read as zero.
        if contains_unbound_pending_reader(rule) {
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "A restated action result (`VERBed this way`) is not bound to an earlier action of its program.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some("binding.action-result.pending-reader".to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some("an earlier action of this program that records the restated result".to_string()),
                found: None,
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        if binds_where_x(rule) {
            let face_mana_cost = mana_cost_for_source(request, ability.source.face_id.as_deref());
            let mana_x = face_mana_cost.is_some_and(|mana_cost| mana_cost.contains("{X}"));
            if mana_x || declares_number(rule, X_VALUE) {
                let source_span_end = ability.source.text.len();
                ability.status = "unsupported".to_string();
                ability.rule = None;
                ability.iterations.clear();
                ability.diagnostics.push(ParserDiagnostic {
                    code: "oracle_context_binding_failure".to_string(),
                    message: "A `where X is` definition binds X, but this face also supplies X through {X} in its mana cost or an explicit `xValue` declaration; the two producers are not merged.".to_string(),
                    severity: "unsupported".to_string(),
                    automaton: Some("card-context-binding".to_string()),
                    state: Some("binding.x-value.definition-conflict".to_string()),
                    token_index: None,
                    span_start: Some(0),
                    span_end: Some(source_span_end),
                    expected: Some(
                        "a face whose only producer of X is the `where X is` definition"
                            .to_string(),
                    ),
                    found: Some(if mana_x {
                        face_mana_cost.unwrap_or_default().to_string()
                    } else {
                        "an explicit xValue declaration".to_string()
                    }),
                    trace: Vec::new(),
                    owner: None,
                });
                continue;
            }
        }
        if let Some((state, expected)) = resolution_creature_type_binding_failure(rule) {
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "The canonical rule reads a creature type chosen on resolution without a proven producer or executable consumer.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some(state.to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some(expected.to_string()),
                found: Some("a chosen creature type reference".to_string()),
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        if let Some((state, expected)) = resolution_type_binding_failure(rule) {
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "A card type or land type chosen on resolution needs exactly one producing choice step and a consumer of the same rule.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some(state.to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some(expected.to_string()),
                found: Some("a chosen card or land type".to_string()),
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        if let Some((state, expected)) = resolution_color_binding_failure(rule) {
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "A color chosen on resolution needs exactly one producing `choose a color` step and a consumer of the same rule.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some(state.to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some(expected.to_string()),
                found: Some("a chosen color reference".to_string()),
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        if let Some((state, expected)) = resolution_card_name_binding_failure(rule) {
            let source_span_end = ability.source.text.len();
            ability.status = "unsupported".to_string();
            ability.rule = None;
            ability.iterations.clear();
            ability.diagnostics.push(ParserDiagnostic {
                code: "oracle_context_binding_failure".to_string(),
                message: "A card name chosen on resolution needs exactly one producing `choose a card name` step and a consumer of the same rule.".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-context-binding".to_string()),
                state: Some(state.to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(source_span_end),
                expected: Some(expected.to_string()),
                found: Some("a chosen card name reference".to_string()),
                trace: Vec::new(),
                owner: None,
            });
            continue;
        }
        // `repeat this process` names the program read before it in the
        // same rule (CR 608.2c); a rule without one (a quoted ability whose
        // only instruction is the repetition) has no process to repeat.
        if references_kind(rule, "unresolvedRepeatedProcess") {
            reject_binding(
                ability,
                "binding.repeated-process.source",
                "an earlier step of the same rule as the repeated process",
                "The canonical rule repeats a process, but no earlier step of this rule states one.",
            );
            continue;
        }
        // The number a cost's payer chose (`remove any number of storage
        // counters`, CR 601.2h) is declared by that cost's own activation;
        // no other rule borrows it.
        if references_decision(rule, COST_CHOSEN_AMOUNT)
            && !declares_number(rule, COST_CHOSEN_AMOUNT)
        {
            reject_binding(
                ability,
                "binding.cost-chosen-amount.source",
                "a cost of this rule whose number the payer chooses while paying",
                "The canonical rule reads the number a cost's payer chose, but no cost of this rule declares it.",
            );
            continue;
        }
        // An activated ability whose `X is NUMERIC.` sentence defines X
        // determines it on activation (CR 107.3, 602.2b).
        if !references_decision(rule, X_VALUE)
            || declares_number(rule, X_VALUE)
            || rule.get("activationXValue").is_some()
            || loyalty_cost_announces_x(rule)
            || resolution_payment_declares_x(rule)
        {
            continue;
        }
        if rule["kind"].as_str() == Some("spellAbility")
            && faces_announcing_x.contains(&ability.source.face_id)
        {
            continue;
        }

        let face_mana_cost = mana_cost_for_source(request, ability.source.face_id.as_deref());
        if face_mana_cost.is_some_and(|mana_cost| mana_cost.contains("{X}"))
            && reads_own_cast_x(rule)
        {
            continue;
        }

        let found = face_mana_cost
            .map(ToOwned::to_owned)
            .or_else(|| {
                ability
                    .source
                    .face_id
                    .as_ref()
                    .map(|face_id| format!("missing face `{face_id}`"))
            })
            .unwrap_or_else(|| "no mana cost".to_string());
        let source_span_end = ability.source.text.len();
        ability.status = "unsupported".to_string();
        ability.rule = None;
        ability.iterations.clear();
        ability.diagnostics.push(ParserDiagnostic {
            code: "oracle_context_binding_failure".to_string(),
            message: "The canonical rule consumes `xValue`, but this spell face has neither an explicit `xValue` declaration nor {X} in its mana cost.".to_string(),
            severity: "unsupported".to_string(),
            automaton: Some("card-context-binding".to_string()),
            state: Some("binding.x-value.source".to_string()),
            token_index: None,
            span_start: Some(0),
            span_end: Some(source_span_end),
            expected: Some(
                "an explicit xValue declaration or {X} in this spell face mana cost"
                    .to_string(),
            ),
            found: Some(found),
            trace: Vec::new(),
            owner: None,
        });
    }
}

/// The X chosen while casting a face whose mana cost has {X} (CR 107.3,
/// 601.2b) is read by that spell's own resolution and, once it became a
/// permanent, by that permanent's own entry replacement and its own
/// enters-the-battlefield trigger (CR 107.3m; the runtime records the value
/// on entry and reads 0 for an object that was not cast). Every other rule
/// of the face (an activated ability, an attack trigger, another object's
/// entry) has no producer of that X. A keyword expansion carries its
/// compiled parts; each part reading X must be such a reader.
fn reads_own_cast_x(rule: &Value) -> bool {
    match rule["kind"].as_str() {
        Some("spellAbility") => true,
        Some("replacementEffect") => {
            rule["event"]["kind"].as_str() == Some("wouldEnterBattlefield")
                && rule["event"]["object"]["kind"].as_str() == Some("self")
        }
        Some("triggeredAbility") => {
            rule["event"]["kind"].as_str() == Some("enterBattlefield")
                && rule["event"]["object"]["kind"].as_str() == Some("self")
        }
        // A static ability of the spell functioning while it is cast (CR
        // 601.2f-g): it reads the X of that same cast.
        Some("staticAbility") => {
            rule["activeWhile"]["zone"]["kind"].as_str() == Some("stackOrCast")
                && rule["activeWhile"]["object"]["kind"].as_str() == Some("self")
        }
        // A casting keyword's cost is paid while this face is cast (CR
        // 601.2f-h, 702.34a): `Flashback—{R}{R}, Discard X cards.` reads the
        // X of that same cast.
        Some("keywordAbility") => keyword_cost_pays_variable_x(rule),
        Some("keywordExpansion") => rule["rules"].as_array().is_some_and(|parts| {
            parts
                .iter()
                .filter(|part| references_decision(part, X_VALUE))
                .all(|part| {
                    part["kind"].as_str() != Some("keywordExpansion") && reads_own_cast_x(part)
                })
        }),
        _ => false,
    }
}

fn mana_cost_for_source<'a>(
    request: &'a OracleCardParseRequest,
    face_id: Option<&str>,
) -> Option<&'a str> {
    match face_id {
        Some(face_id) => request
            .faces
            .iter()
            .find(|face| face.id == face_id)
            .and_then(|face| face.mana_cost.as_deref()),
        None => request.mana_cost.as_deref(),
    }
}

/// Whether `rule` is a casting keyword (`Flashback`) whose cost pays {X}:
/// its `payMana` cost, alone or a part of a composite cost.
fn keyword_cost_pays_variable_x(rule: &Value) -> bool {
    fn pays_x(cost: &Value) -> bool {
        match cost["kind"].as_str() {
            Some("payMana") => cost["manaCost"]
                .as_str()
                .is_some_and(|mana_cost| mana_cost.to_ascii_uppercase().contains("{X}")),
            Some("compositeCost") => cost["costs"]
                .as_array()
                .is_some_and(|costs| costs.iter().any(pays_x)),
            // `Discard X cards` (CR 107.3, 601.2h): exactly the announced X.
            Some("discardChosenCards") => references_decision(&cost["count"], X_VALUE),
            _ => false,
        }
    }
    rule["kind"].as_str() == Some("keywordAbility")
        && rule["ability"]["kind"].as_str() == Some("flashback")
        && pays_x(&rule["ability"]["cost"])
}

fn binds_where_x(value: &Value) -> bool {
    if value["kind"].as_str() == Some("bind")
        && value["id"]
            .as_str()
            .is_some_and(|id| id.starts_with(WHERE_X_BINDING_ID))
    {
        return true;
    }
    match value {
        Value::Array(values) => values.iter().any(binds_where_x),
        Value::Object(values) => values.values().any(binds_where_x),
        _ => false,
    }
}

/// A resolution payment of {X} chooses X while it is paid (CR 107.3): its
/// `chooseNumber` step is a top-level step of this rule's own program. X is
/// unknown before that step, so neither a declaration made when the ability
/// is put on the stack (its targets) nor an earlier step may read it. A
/// reflexive ability created by a later step (`When you do`, CR 603.12)
/// reads the X that was paid: the runtime freezes the parent's decisions
/// into the reflexive ability as it is created, before its targets.
fn resolution_payment_declares_x(rule: &Value) -> bool {
    let Some(effects) = rule["effects"].as_array() else {
        return false;
    };
    let Some(choice) = effects.iter().position(|effect| {
        effect["kind"].as_str() == Some("chooseNumber") && effect["id"].as_str() == Some(X_VALUE)
    }) else {
        return false;
    };
    !references_decision(&rule["declaration"], X_VALUE)
        && !references_decision(&Value::from(effects[..choice].to_vec()), X_VALUE)
}

fn references_decision(value: &Value, decision_id: &str) -> bool {
    if value["kind"].as_str() == Some("decisionResult")
        && value["decisionId"].as_str() == Some(decision_id)
    {
        return true;
    }
    match value {
        Value::Array(values) => values
            .iter()
            .any(|value| references_decision(value, decision_id)),
        Value::Object(values) => values
            .values()
            .any(|value| references_decision(value, decision_id)),
        _ => false,
    }
}

fn is_resolution_creature_type(value: &Value) -> bool {
    value["kind"].as_str() == Some("chosenCreatureType")
        && value["decisionId"].as_str() == Some(RESOLUTION_CREATURE_TYPE_DECISION)
}

/// Counts references to the resolution creature-type choice, and those read
/// by a battlefield query the engine evaluates against resolution choices: a
/// permanent count, or the collection a one-shot battlefield action reads
/// once as it resolves (`destroy all creatures that aren't of the chosen
/// type`), or the collection of an action with a duration, whose query the
/// engine materializes with the chosen type as the action resolves.
fn resolution_creature_type_references(value: &Value, inside_count: bool) -> (usize, usize) {
    fn visit(value: &Value, inside_count: bool, durable: bool) -> (usize, usize) {
        // A continuous effect's collection keeps the type chosen as it
        // resolves (the engine materializes it), so it reads the choice too.
        if is_resolution_creature_type(value) {
            return (1, usize::from(inside_count || durable));
        }
        let durable = durable || value.get("duration").is_some();
        let counted = match value["kind"].as_str() {
            Some("countPermanents") => true,
            // Cards read once from a zone or a bound collection (`any number
            // of cards of the chosen type from among them`): the engine
            // materializes the chosen type as the action begins.
            Some("cardsInZone" | "chooseCards" | "filterObjects" | "revealFromTopUntilCount") => {
                true
            }
            Some("eachPermanent") => !durable,
            _ => false,
        };
        let children: Box<dyn Iterator<Item = (&String, &Value)>> = match value {
            Value::Object(values) => Box::new(values.iter()),
            Value::Array(values) => {
                return values.iter().fold((0, 0), |(total, read), value| {
                    let (more, more_read) = visit(value, inside_count, durable);
                    (total + more, read + more_read)
                });
            }
            _ => return (0, 0),
        };
        children.fold((0, 0), |(total, read), (key, value)| {
            let (more, more_read) =
                visit(value, inside_count || (counted && key == "where"), durable);
            (total + more, read + more_read)
        })
    }
    visit(value, inside_count, false)
}

/// Whether a lowered value reads the color chosen on resolution.
pub(crate) fn references_resolution_color(value: &Value) -> bool {
    if value["kind"].as_str() == Some("chosenColor")
        && value["decisionId"].as_str() == Some(RESOLUTION_COLOR_DECISION)
    {
        return true;
    }
    match value {
        Value::Object(values) => values.values().any(references_resolution_color),
        Value::Array(values) => values.iter().any(references_resolution_color),
        _ => false,
    }
}

/// CR 608.2d: a color chosen while the rule resolves is produced once and
/// read by the same rule. A reference without its producer, or a choice no
/// instruction reads, is refused rather than executed as a no-op.
fn resolution_color_binding_failure(rule: &Value) -> Option<(&'static str, &'static str)> {
    let produced = produces_resolution_color(rule);
    if references_resolution_color(rule) {
        (produced != 1).then_some((
            "binding.chosen-color.source",
            "exactly one `choose a color` action of the same rule",
        ))
    } else {
        (produced > 0).then_some((
            "binding.chosen-color.consumer",
            "an instruction of the same rule that reads the chosen color",
        ))
    }
}

fn produces_resolution_color(value: &Value) -> usize {
    let own = usize::from(
        value["kind"].as_str() == Some("chooseColor")
            && value["id"].as_str() == Some(RESOLUTION_COLOR_DECISION),
    );
    own + match value {
        Value::Object(values) => values.values().map(produces_resolution_color).sum(),
        Value::Array(values) => values.iter().map(produces_resolution_color).sum(),
        _ => 0,
    }
}

/// Counts the `kind` values carrying `decision_id` under `field`.
fn count_decision_kind(value: &Value, kind: &str, field: &str, decision_id: &str) -> usize {
    let own = usize::from(
        value["kind"].as_str() == Some(kind) && value[field].as_str() == Some(decision_id),
    );
    own + match value {
        Value::Object(values) => values
            .values()
            .map(|value| count_decision_kind(value, kind, field, decision_id))
            .sum(),
        Value::Array(values) => values
            .iter()
            .map(|value| count_decision_kind(value, kind, field, decision_id))
            .sum(),
        _ => 0,
    }
}

/// CR 608.2d: a card name chosen while the rule resolves is produced once
/// and read by the same rule. A reference without its producer, or a choice
/// no instruction reads, is refused rather than executed as a no-op.
fn resolution_card_name_binding_failure(rule: &Value) -> Option<(&'static str, &'static str)> {
    let produced = count_decision_kind(rule, "chooseCardName", "id", RESOLUTION_CARD_NAME_DECISION);
    let read = count_decision_kind(
        rule,
        "chosenCardName",
        "decisionId",
        RESOLUTION_CARD_NAME_DECISION,
    );
    if read > 0 {
        (produced != 1).then_some((
            "binding.chosen-card-name.source",
            "exactly one `choose a card name` action of the same rule",
        ))
    } else {
        (produced > 0).then_some((
            "binding.chosen-card-name.consumer",
            "an executable binding consumer of the same rule that reads the chosen card name",
        ))
    }
}

/// CR 608.2d: a card type or land type chosen while the rule resolves is
/// produced once and read by the same rule. A reference without its
/// producer, or a choice no instruction reads, is refused.
fn resolution_type_binding_failure(rule: &Value) -> Option<(&'static str, &'static str)> {
    for (decision, reader) in [
        (RESOLUTION_CARD_TYPE_DECISION, "chosenCardType"),
        (RESOLUTION_LAND_TYPE_DECISION, "chosenLandType"),
        (RESOLUTION_SECOND_CARD_TYPE_DECISION, "chosenCardType"),
        (RESOLUTION_SECOND_LAND_TYPE_DECISION, "chosenLandType"),
    ] {
        let produced = count_decision_kind(rule, "chooseOption", "id", decision)
            + count_decision_kind(rule, "chooseBasicLandType", "id", decision);
        let read = count_decision_kind(rule, reader, "decisionId", decision)
            + count_decision_kind(rule, "decisionResult", "decisionId", decision);
        if read > 0 && produced != 1 {
            return Some((
                "binding.chosen-type.source",
                "exactly one `choose a card type` / `choose a land type` step of the same rule",
            ));
        }
        if read == 0 && produced > 0 {
            return Some((
                "binding.chosen-type.consumer",
                "an instruction of the same rule that reads the chosen card or land type",
            ));
        }
    }
    None
}

pub(crate) fn references_resolution_creature_type(value: &Value) -> bool {
    resolution_creature_type_references(value, false).0 > 0
}

fn produces_resolution_creature_type(value: &Value) -> usize {
    let own = usize::from(
        value["kind"].as_str() == Some("chooseCreatureType")
            && value["id"].as_str() == Some(RESOLUTION_CREATURE_TYPE_DECISION),
    );
    own + match value {
        Value::Object(values) => values.values().map(produces_resolution_creature_type).sum(),
        Value::Array(values) => values.iter().map(produces_resolution_creature_type).sum(),
        _ => 0,
    }
}

/// CR 608.2d: a creature type chosen while the rule resolves is read only by
/// the same rule, after its one producing choice, through a consumer that the
/// engine evaluates against resolution choices.
fn resolution_creature_type_binding_failure(rule: &Value) -> Option<(&'static str, &'static str)> {
    let (references, counted) = resolution_creature_type_references(rule, false);
    if references == 0 {
        return None;
    }
    if produces_resolution_creature_type(rule) != 1 {
        return Some((
            "binding.chosen-creature-type.source",
            "exactly one `choose a creature type` action of the same rule",
        ));
    }
    (counted != references).then_some((
        "binding.chosen-creature-type.consumer",
        "a battlefield count or one-shot collection reading the chosen creature type",
    ))
}

/// Whether an IR node of `kind` occurs anywhere under `value`.
fn references_kind(value: &Value, kind: &str) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some(kind)
                || map.values().any(|child| references_kind(child, kind))
        }
        Value::Array(items) => items.iter().any(|child| references_kind(child, kind)),
        _ => false,
    }
}

/// A `-X` loyalty cost (CR 107.3a, 606.4) is the producer of the X its
/// ability reads: the engine announces X with the activation, from zero to
/// the source's loyalty, without a separate number declaration.
fn loyalty_cost_announces_x(rule: &Value) -> bool {
    rule["kind"].as_str() == Some("activatedAbility")
        && rule["costs"].as_array().into_iter().flatten().any(|cost| {
            cost["kind"].as_str() == Some("payLoyalty")
                && cost["amount"]["kind"].as_str() == Some("subtract")
                && cost["amount"]["left"]["kind"].as_str() == Some("integer")
                && cost["amount"]["left"]["value"].as_i64() == Some(0)
                && cost["amount"]["right"]["kind"].as_str() == Some("decisionResult")
                && cost["amount"]["right"]["decisionId"].as_str() == Some(X_VALUE)
        })
}

fn declares_number(rule: &Value, decision_id: &str) -> bool {
    rule["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|decision| {
            decision["kind"].as_str() == Some("chooseNumber")
                && decision["id"].as_str() == Some(decision_id)
        })
}

fn reject_binding(ability: &mut ParsedOracleAbility, state: &str, expected: &str, message: &str) {
    let source_span_end = ability.source.text.len();
    ability.status = "unsupported".to_string();
    ability.rule = None;
    ability.iterations.clear();
    ability.diagnostics.push(ParserDiagnostic {
        code: "oracle_context_binding_failure".to_string(),
        message: message.to_string(),
        severity: "unsupported".to_string(),
        automaton: Some("card-context-binding".to_string()),
        state: Some(state.to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(source_span_end),
        expected: Some(expected.to_string()),
        found: Some("a cost-paid object reference".to_string()),
        trace: Vec::new(),
        owner: None,
    });
}

/// The `costs` of an activated rule and a spell declaration's
/// `additionalCosts`: the costs a rule pays itself.
fn own_costs_mut(rule: &mut Value) -> Vec<&mut Value> {
    let mut costs = Vec::new();
    let Some(fields) = rule.as_object_mut() else {
        return costs;
    };
    let mut declaration_costs = None;
    let mut activation_costs = None;
    for (key, value) in fields.iter_mut() {
        match key.as_str() {
            "costs" => activation_costs = Some(value),
            "declaration" => declaration_costs = value.get_mut("additionalCosts"),
            _ => {}
        }
    }
    for list in [activation_costs, declaration_costs].into_iter().flatten() {
        if let Some(list) = list.as_array_mut() {
            costs.extend(list.iter_mut());
        }
    }
    costs
}

/// The number of own costs of `rule` that `producer` names.
fn producing_cost_count(rule: &Value, producer: CostObjectProducer) -> usize {
    let count = |costs: &Value| {
        costs
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| producer.produces(cost))
            .count()
    };
    count(&rule["costs"]) + count(&rule["declaration"]["additionalCosts"])
}

fn install_cost_object_bindings(
    rule: &mut Value,
    producer: CostObjectProducer,
    fields: &[(&str, &str)],
) {
    for cost in own_costs_mut(rule) {
        if producer.produces(cost) {
            for (binding, field) in fields {
                cost[*field] = Value::String((*binding).to_string());
            }
        }
    }
}

/// The cost-object bindings a rule reads, grouped by producing cost kind.
type CostObjectReads = Vec<(CostObjectProducer, Vec<(&'static str, &'static str)>)>;

fn read_cost_object_bindings(rule: &Value) -> CostObjectReads {
    let mut groups: CostObjectReads = Vec::new();
    for (binding, field, producer) in COST_OBJECT_BINDINGS {
        if !references_own_decision(rule, binding) {
            continue;
        }
        match groups.iter_mut().find(|(kind, _)| *kind == producer) {
            Some((_, fields)) => fields.push((binding, field)),
            None => groups.push((producer, vec![(binding, field)])),
        }
    }
    groups
}

/// Keys whose values are other rules a rule carries (CR 113.1): the quoted
/// abilities of an emblem, a token or a grant (`You get an emblem with
/// "{1}{B}, Sacrifice a creature: ..."`, `Enchanted land has "{T},
/// Sacrifice a creature: ..."`).
const NESTED_RULE_KEYS: [&str; 4] = ["abilities", "ability", "rule", "rules"];

/// A nested rule that pays its own costs (an activated ability, CR 602.1):
/// the only producer of the cost-paid objects its own effect reads.
fn is_costed_rule(value: &Value) -> bool {
    value["kind"].is_string() && value["costs"].is_array()
}

/// Whether `rule` reads `decision_id` outside the costed rules it carries:
/// a read inside such a nested rule names that rule's own cost
/// (`bind_nested_rule_cost_objects`), never one of the carrier.
fn references_own_decision(rule: &Value, decision_id: &str) -> bool {
    fn visit(value: &Value, decision_id: &str) -> bool {
        if value["kind"].as_str() == Some("decisionResult")
            && value["decisionId"].as_str() == Some(decision_id)
        {
            return true;
        }
        match value {
            Value::Array(values) => values.iter().any(|value| visit(value, decision_id)),
            Value::Object(values) => values.iter().any(|(key, child)| {
                if NESTED_RULE_KEYS.contains(&key.as_str()) {
                    let nested = match child {
                        Value::Array(items) => items.iter().collect::<Vec<_>>(),
                        other => vec![other],
                    };
                    nested
                        .into_iter()
                        .any(|rule| !is_costed_rule(rule) && visit(rule, decision_id))
                } else {
                    visit(child, decision_id)
                }
            }),
            _ => false,
        }
    }
    visit(rule, decision_id)
}

/// Binds the cost-object reads of every costed rule nested in `value` (not
/// `value` itself) to that rule's own costs, innermost rules first (CR
/// 602.2b, 608.2h): `You get an emblem with "{1}{B}, Sacrifice a creature:
/// You gain X life ..., where X is the sacrificed creature's power."`.
/// Returns false when a nested rule reads a cost-paid object no unique cost
/// of its own produces; it never borrows the carrier's costs.
fn bind_nested_rule_cost_objects(value: &mut Value) -> bool {
    match value {
        Value::Object(values) => {
            for (key, child) in values.iter_mut() {
                if !NESTED_RULE_KEYS.contains(&key.as_str()) {
                    if !bind_nested_rule_cost_objects(child) {
                        return false;
                    }
                    continue;
                }
                let nested = match child {
                    Value::Array(items) => items.iter_mut().collect::<Vec<_>>(),
                    other => vec![other],
                };
                for rule in nested {
                    let bound = if is_costed_rule(rule) {
                        bind_own_cost_object_reads(rule)
                    } else {
                        bind_nested_rule_cost_objects(rule)
                    };
                    if !bound {
                        return false;
                    }
                }
            }
            true
        }
        Value::Array(values) => values.iter_mut().all(bind_nested_rule_cost_objects),
        _ => true,
    }
}

/// Binds a costed rule's own cost-object reads (after those of the rules it
/// carries) to exactly one producing cost of its own.
fn bind_own_cost_object_reads(rule: &mut Value) -> bool {
    if !bind_nested_rule_cost_objects(rule) {
        return false;
    }
    for (producer, fields) in read_cost_object_bindings(rule) {
        match producing_cost_count(rule, producer) {
            1 => install_cost_object_bindings(rule, producer, &fields),
            0 if bind_without_own_producing_cost(rule, producer, &fields) => {}
            _ => return false,
        }
    }
    true
}

/// A rule none of whose own costs produce the read object: its one
/// `discard this card` cost (the source card) or the one earlier step of
/// its own program that moved the object (`contextual_binding_effect_step`,
/// CR 608.2c, 608.2h). Returns whether every read was bound.
fn bind_without_own_producing_cost(
    rule: &mut Value,
    producer: CostObjectProducer,
    fields: &[(&'static str, &'static str)],
) -> bool {
    effect_step::bind_source_discard_reads(rule, producer, fields)
        || effect_step::bind_effect_step_reads(rule, producer, fields)
}

/// `the power of the card you exiled` (CR 702.97a) reads the source card an
/// own `exileSource` cost exiled: once exactly one such cost is proven, the
/// symbolic read becomes the source's characteristic (the exiled card keeps
/// its printed characteristics). Returns false when a read has no unique
/// producing cost.
fn resolve_exiled_source_card_reads(rule: &mut Value) -> bool {
    const READS: [(&str, &str); 2] = [
        ("exiledSourceCardPower", "powerOf"),
        ("exiledSourceCardToughness", "toughnessOf"),
    ];
    fn rewrite(value: &mut Value, decision: &str, kind: &str) {
        if value["kind"].as_str() == Some("decisionResult")
            && value["decisionId"].as_str() == Some(decision)
        {
            *value = serde_json::json!({ "kind": kind, "object": { "kind": "self" } });
            return;
        }
        match value {
            Value::Array(values) => values
                .iter_mut()
                .for_each(|value| rewrite(value, decision, kind)),
            Value::Object(values) => values
                .values_mut()
                .for_each(|value| rewrite(value, decision, kind)),
            _ => {}
        }
    }
    let read = READS
        .iter()
        .any(|(decision, _)| references_decision(rule, decision));
    if !read {
        return true;
    }
    let exiles_source = rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|cost| {
            cost["kind"].as_str() == Some("exileSource")
                && cost["object"]["kind"].as_str() == Some("self")
        })
        .count()
        == 1;
    if !exiles_source {
        return false;
    }
    for (decision, kind) in READS {
        rewrite(rule, decision, kind);
    }
    true
}

/// A keyword expansion (CR 702) carries its compiled rules: each one reads
/// only its own costs, like a printed activated ability. Returns whether
/// every read binding found its unique own producer.
fn bind_keyword_expansion_cost_objects(rule: &mut Value) -> bool {
    let Some(parts) = rule.get_mut("rules").and_then(Value::as_array_mut) else {
        return true;
    };
    for part in parts {
        if !resolve_exiled_source_card_reads(part) {
            return false;
        }
        for (producer, fields) in read_cost_object_bindings(part) {
            match producing_cost_count(part, producer) {
                1 => install_cost_object_bindings(part, producer, &fields),
                0 if bind_without_own_producing_cost(part, producer, &fields) => {}
                _ => return false,
            }
        }
    }
    true
}

/// The unique other spell rule of the same face whose additional costs
/// produce the sacrificed object a spell ability reads.
fn same_face_spell_producer(
    abilities: &[ParsedOracleAbility],
    index: usize,
    producer: CostObjectProducer,
) -> Option<usize> {
    let face = &abilities[index].source.face_id;
    let producers = abilities
        .iter()
        .enumerate()
        .filter(|(other, candidate)| {
            *other != index
                && &candidate.source.face_id == face
                && candidate.status == "canonical"
                && candidate.rule.as_ref().is_some_and(|rule| {
                    rule["kind"].as_str() == Some("spellAbility")
                        && producing_cost_count(rule, producer) > 0
                })
        })
        .map(|(other, candidate)| {
            (
                other,
                candidate
                    .rule
                    .as_ref()
                    .map_or(0, |rule| producing_cost_count(rule, producer)),
            )
        })
        .collect::<Vec<_>>();
    match producers.as_slice() {
        [(other, 1)] => Some(*other),
        _ => None,
    }
}

/// The unique other spell rule of the same face whose additional costs
/// discard exactly one card the caster chose (`As an additional cost to
/// cast this spell, discard a card`, CR 601.2b, 601.2h): `the discarded
/// card` of the spell's resolution is that card, recorded when the cost is
/// paid (`bindObjectAs`). A random discard selects its card only while it
/// is paid and is not recorded for a spell; it is no producer here.
fn same_face_chosen_discard_producer(
    abilities: &[ParsedOracleAbility],
    index: usize,
) -> Option<usize> {
    let other = same_face_spell_producer(abilities, index, CostObjectProducer::DiscardChosen)?;
    abilities[other]
        .rule
        .as_ref()
        .is_some_and(|rule| producing_cost_count(rule, CostObjectProducer::DiscardOne) == 1)
        .then_some(other)
}

/// A rule reading `the sacrificed NOUN's power|toughness` or `the tapped
/// NOUN's power` (CR 601.2h, 602.2b) needs exactly one producing cost: its
/// own activation cost, or for a sacrifice the additional cost of the same
/// spell face (a separate spell rule). The producing cost records the value
/// when it is paid; a missing or ambiguous producer is a binding failure,
/// never a zero.
/// Binds every cost-object read of the card's rules to its producer. Returns
/// whether a read was rewritten to a linked exile of the face, which card
/// composition must then pair (`relink_linked_exile_readers`).
fn bind_cost_paid_objects(abilities: &mut [ParsedOracleAbility]) -> bool {
    let mut relinked = false;
    for index in 0..abilities.len() {
        let ability = &abilities[index];
        if ability.status != "canonical" || ability.recognizer != RecognizerProvenance::Native {
            continue;
        }
        let Some(rule) = ability.rule.as_ref() else {
            continue;
        };
        if rule["kind"].as_str() == Some("keywordExpansion") {
            let bound = abilities[index]
                .rule
                .as_mut()
                .is_some_and(bind_keyword_expansion_cost_objects);
            if !bound {
                reject_binding(
                    &mut abilities[index],
                    "binding.cost-object.source",
                    "exactly one producing cost of the same expanded ability",
                    "The keyword definition reads a cost-paid object, but no unique cost of the same expanded ability produces it.",
                );
            }
            continue;
        }
        // A quoted ability the rule carries (an emblem's, a token's, a
        // granted one) reads only its own costs.
        let nested_bound = abilities[index]
            .rule
            .as_mut()
            .is_some_and(bind_nested_rule_cost_objects);
        if !nested_bound {
            reject_binding(
                &mut abilities[index],
                "binding.cost-object.nested-source",
                "exactly one producing cost of the same quoted ability",
                "A quoted ability reads a cost-paid object, but no unique cost of that quoted ability produces it.",
            );
            continue;
        }
        let Some(rule) = abilities[index].rule.as_ref() else {
            continue;
        };
        let spell = rule["kind"].as_str() == Some("spellAbility");
        let exiled_reads_resolved = abilities[index]
            .rule
            .as_mut()
            .is_some_and(resolve_exiled_source_card_reads);
        if !exiled_reads_resolved {
            reject_binding(
                &mut abilities[index],
                "binding.exiled-source-card.source",
                "exactly one cost of this ability exiling its source card",
                "The canonical rule reads the card a cost exiled, but no unique exile-this-card cost of the same ability produces it.",
            );
            continue;
        }
        let Some(rule) = abilities[index].rule.as_ref() else {
            continue;
        };
        for (producer, fields) in read_cost_object_bindings(rule) {
            let own = abilities[index]
                .rule
                .as_ref()
                .map_or(0, |rule| producing_cost_count(rule, producer));
            let target = if own > 0 {
                (own == 1).then_some(index)
            } else if spell && producer.spell_additional_cost() {
                same_face_spell_producer(abilities, index, producer)
            } else if spell && producer == CostObjectProducer::DiscardOne {
                same_face_chosen_discard_producer(abilities, index)
            } else {
                None
            };
            // No cost produces the object: the rule's own `discard this
            // card` cost or one earlier step of its own program did.
            if target.is_none()
                && own == 0
                && abilities[index]
                    .rule
                    .as_mut()
                    .is_some_and(|rule| bind_without_own_producing_cost(rule, producer, &fields))
            {
                continue;
            }
            // `the mana value of the exiled card`, `the power of the exiled
            // card` in an ability with no exiling cost of its own (a
            // trigger, an activation, a static ability): the card a linked
            // exile of the face exiled (CR 607.2a). The read becomes the
            // linked card's characteristic; card composition then pairs it
            // with exactly one exiling ability of the face or rejects it
            // (`relink_linked_exile_readers`). A spell has no linked
            // ability of another rule here.
            if target.is_none()
                && own == 0
                && producer == CostObjectProducer::ExileChosenCard
                && !spell
                && fields.iter().all(|(binding, _)| {
                    LINKED_EXILE_READS
                        .iter()
                        .any(|(decision, _)| decision == binding)
                })
            {
                if let Some(rule) = abilities[index].rule.as_mut() {
                    for (decision, kind) in LINKED_EXILE_READS {
                        rewrite_own_decision_read(
                            rule,
                            decision,
                            &serde_json::json!({
                                "kind": kind,
                                "object": {"kind": "cardExiledWithSource", "link": "pair"},
                            }),
                        );
                    }
                }
                relinked = true;
                continue;
            }
            let Some(target) = target else {
                reject_binding(
                    &mut abilities[index],
                    "binding.sacrificed-cost-object.source",
                    "exactly one producing cost of this ability or, for a sacrifice, of the same spell face",
                    "The canonical rule reads a cost-paid permanent, but no unique same-face cost produces it.",
                );
                break;
            };
            if let Some(rule) = abilities[target].rule.as_mut() {
                install_cost_object_bindings(rule, producer, &fields);
            }
        }
    }
    relinked
}

/// The reads of the card a cost exiled, by the characteristic each one
/// becomes when the card is instead the one a linked exile of the face
/// exiled (CR 607.2a): the card keeps its printed characteristics in exile.
const LINKED_EXILE_READS: [(&str, &str); 3] = [
    ("exiledCostCardPower", "powerOf"),
    ("exiledCostCardToughness", "toughnessOf"),
    ("exiledCostCardManaValue", "manaValueOf"),
];

/// Replaces every read of `decision` outside the costed rules `target`
/// carries (their reads name their own costs) with `value`.
fn rewrite_own_decision_read(target: &mut Value, decision: &str, value: &Value) {
    if target["kind"].as_str() == Some("decisionResult")
        && target["decisionId"].as_str() == Some(decision)
    {
        *target = value.clone();
        return;
    }
    match target {
        Value::Array(values) => values
            .iter_mut()
            .for_each(|child| rewrite_own_decision_read(child, decision, value)),
        Value::Object(values) => {
            for (key, child) in values.iter_mut() {
                if NESTED_RULE_KEYS.contains(&key.as_str()) {
                    let nested = match child {
                        Value::Array(items) => items.iter_mut().collect::<Vec<_>>(),
                        other => vec![other],
                    };
                    for rule in nested {
                        if !is_costed_rule(rule) {
                            rewrite_own_decision_read(rule, decision, value);
                        }
                    }
                } else {
                    rewrite_own_decision_read(child, decision, value);
                }
            }
        }
        _ => {}
    }
}

#[path = "contextual_binding_effect_step.rs"]
mod effect_step;

#[cfg(test)]
#[path = "equal_amount_card_tests.rs"]
mod equal_amount_card_tests;

#[cfg(test)]
#[path = "control_copy_players_card_tests.rs"]
mod control_copy_players_card_tests;

/// The pending reader of `this spell's additional cost was paid` / `a
/// QUALITY was beheld` (`CastChoice::AdditionalCostPaid`): the announcement
/// of an optional additional cost, a decision of another rule of the face.
pub(crate) const ADDITIONAL_COST_PAID_READER: &str = "pendingAdditionalCostPaid";

/// The announcement decision of a spell's optional or alternative
/// additional cost (`additional_cost_native.rs`).
const ADDITIONAL_COST_MODE: &str = "additionalCostMode";

/// Whether `rule` is a spell declaration announcing one optional additional
/// cost as `decline` / `pay` (CR 601.2b).
fn declares_optional_additional_cost(rule: &Value) -> bool {
    rule["kind"].as_str() == Some("spellAbility")
        && rule["declaration"]["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|decision| {
                decision["id"].as_str() == Some(ADDITIONAL_COST_MODE)
                    && decision["kind"].as_str() == Some("chooseModes")
                    && decision["options"] == serde_json::json!(["decline", "pay"])
            })
}

/// Whether `rule` is a spell's one optional waterbend cost (CR 701.67a),
/// announced by the waterbend keyword cost's own decision.
fn declares_optional_waterbend_cost(rule: &Value) -> bool {
    rule["kind"].as_str() == Some("keywordAbility")
        && rule["ability"]["kind"].as_str() == Some("waterbend")
        && rule["ability"]["optional"].as_bool() == Some(true)
}

/// Whether the optional cost of `producer` beholds objects of exactly the
/// card quality `quality` (CR 701.4a): its card choice from hand, declared
/// only when the cost is announced.
fn beholds_quality(producer: &Value, quality: &Value) -> bool {
    producer["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|decision| {
            decision["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("additionalCostBeholdCard"))
                && decision["kind"].as_str() == Some("chooseObjects")
                && decision["candidates"]["where"] == *quality
                && references_decision(&decision["condition"], ADDITIONAL_COST_MODE)
        })
}

/// Replaces every pending additional-cost reader under `target` with the
/// producer's announcement (`selectionContains(additionalCostMode, pay)`).
/// False when a `beheld` quality differs from the producer's behold cost.
///
/// The resolving spell reads the announcement decision; the permanent the
/// spell became (`recorded`), and a cost announced by its own decision, read
/// the cast record (`castChoiceMade { choice: additionalCost }`).
fn rewrite_additional_cost_paid(target: &mut Value, producer: &Value, recorded: bool) -> bool {
    if target["kind"].as_str() == Some(ADDITIONAL_COST_PAID_READER) {
        if let Some(quality) = target.get("beheld")
            && !beholds_quality(producer, quality)
        {
            return false;
        }
        *target = if recorded || declares_optional_waterbend_cost(producer) {
            serde_json::json!({
                "kind": "castChoiceMade",
                "spell": { "kind": "self" },
                "choice": "additionalCost",
            })
        } else {
            serde_json::json!({
                "kind": "selectionContains",
                "selection": { "kind": "decisionResult", "decisionId": ADDITIONAL_COST_MODE },
                "value": "pay",
            })
        };
        return true;
    }
    match target {
        Value::Array(values) => values
            .iter_mut()
            .all(|child| rewrite_additional_cost_paid(child, producer, recorded)),
        Value::Object(values) => values
            .values_mut()
            .all(|child| rewrite_additional_cost_paid(child, producer, recorded)),
        _ => true,
    }
}

/// Binds `this spell's additional cost was paid` / `a Dragon was beheld` in
/// a spell's effects (CR 601.2b, 608.2) or in an ability of the permanent it
/// became (its cast record, CR 400.7d) to the announcement of the unique
/// optional additional cost of the same face. A reader in a casting
/// declaration (not ordered after the announcement), a face with no or
/// several such costs, and a beheld quality the cost does not behold are
/// binding failures.
fn bind_additional_cost_paid_reads(abilities: &mut [ParsedOracleAbility]) {
    for index in 0..abilities.len() {
        let ability = &abilities[index];
        let Some(rule) = ability.rule.as_ref() else {
            continue;
        };
        if ability.status != "canonical" || !references_kind(rule, ADDITIONAL_COST_PAID_READER) {
            continue;
        }
        // Read by the spell's effects as it resolves (CR 608.2), never by
        // its own casting declaration (a mode-count upgrade), whose order
        // against the cost announcement is not established.
        let readable = !references_kind(&rule["declaration"], ADDITIONAL_COST_PAID_READER);
        let recorded = rule["kind"].as_str() != Some("spellAbility");
        let face = &ability.source.face_id;
        let producers = abilities
            .iter()
            .enumerate()
            .filter(|(other, candidate)| {
                *other != index
                    && &candidate.source.face_id == face
                    && candidate.status == "canonical"
                    && candidate.rule.as_ref().is_some_and(|rule| {
                        declares_optional_additional_cost(rule)
                            || declares_optional_waterbend_cost(rule)
                    })
            })
            .filter_map(|(_, candidate)| candidate.rule.clone())
            .collect::<Vec<_>>();
        let bound = match (readable, producers.as_slice()) {
            (true, [producer]) => abilities[index]
                .rule
                .as_mut()
                .is_some_and(|rule| rewrite_additional_cost_paid(rule, producer, recorded)),
            _ => false,
        };
        if !bound {
            reject_binding(
                &mut abilities[index],
                "binding.additional-cost-paid.source",
                "an ability of a face with exactly one optional additional cost (beholding the restated quality)",
                "The spell reads whether its additional cost was paid, but no unique optional additional cost of the same face announces it.",
            );
        }
    }
}

/// Whether a pending action-result reader is left anywhere other than as
/// the whole value of a `bind` (the deferred `where X` form the engine's
/// instruction-list binder resolves).
fn contains_unbound_pending_reader(value: &Value) -> bool {
    const PENDING: [&str; 2] = ["pendingActionResultObjects", "pendingActionResultQuantity"];
    match value {
        Value::Object(map) => {
            if map
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|kind| PENDING.contains(&kind))
            {
                return true;
            }
            let deferred_bind = map.get("kind").and_then(Value::as_str) == Some("bind");
            map.iter().any(|(key, child)| {
                if deferred_bind
                    && key == "value"
                    && child
                        .get("kind")
                        .and_then(Value::as_str)
                        .is_some_and(|kind| PENDING.contains(&kind))
                {
                    // The reader's own fields hold no further reader.
                    return false;
                }
                contains_unbound_pending_reader(child)
            })
        }
        Value::Array(items) => items.iter().any(contains_unbound_pending_reader),
        _ => false,
    }
}
