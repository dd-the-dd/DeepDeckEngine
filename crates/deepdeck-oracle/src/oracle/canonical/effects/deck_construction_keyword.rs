use serde_json::{Value, json};

use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// A partner ability line (CR 702.124a) claims its own frame: once its name
/// is read, a malformed variant, reminder or `partner with` trigger is a
/// committed failure of this frame.
pub(in crate::oracle::canonical) fn claims_deck_construction_keyword_family(
    input: &AbilityInput<'_>,
) -> bool {
    let cursor = OracleTokenCursor::new("deck-construction-keyword-claim", input.tokens);
    deck_construction_keyword_starts(&cursor) || companion_keyword_starts(&cursor)
}

/// CR 702.139a: the companion condition is a pair of starting-deck card
/// filters composed from the shared object query; CR 116.2g: the special
/// action puts the companion into hand for its cost at sorcery timing.
fn parse_companion_keyword(input: &AbilityInput<'_>) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("companion-keyword", input.tokens);
    let node = recognize_companion_keyword(&mut cursor)?;
    cursor.enter("lower.keyword.companion.condition");
    let lower = |cursor: &OracleTokenCursor<'_>, predicate: &ObjectPredicate| {
        let filter = lower_card_object_predicate(predicate);
        if filter.is_null() {
            Err(cursor.fail("a starting-deck card predicate with a typed card filter"))
        } else {
            Ok(filter)
        }
    };
    let deck_condition = match &node.condition {
        CompanionCondition::EveryStartingDeckCard { scope, requirement } => json!({
            "kind": "everyStartingDeckCard",
            "where": match scope {
                Some(scope) => lower(&cursor, scope)?,
                None => Value::Null,
            },
            "satisfies": lower(&cursor, requirement)?,
        }),
        CompanionCondition::DistinctNames { scope } => json!({
            "kind": "distinctCardNames",
            "where": lower(&cursor, scope)?,
        }),
        CompanionCondition::MinimumDeckSizeExtra(count) => json!({
            "kind": "minimumDeckSizeExtra",
            "count": { "kind": "integer", "value": count },
        }),
    };
    let acquisition_cost = match &node.acquisition {
        Some(cost) => lower_resource_mana_payment(cost),
        None => json!({ "kind": "payMana", "manaCost": "{3}" }),
    };
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": {
                "kind": "companion",
                "deckCondition": deck_condition,
                "acquisitionCost": acquisition_cost,
                "timing": { "kind": "sorceryTiming" },
            },
        }),
        &[
            "Recognize the companion keyword and its starting-deck condition (CR 702.139a)",
            "Compose the condition from the shared card query and relative predicate",
            "Type the special action's cost and sorcery timing (CR 116.2g)",
        ],
    ))
}

/// The keyword is a characteristic of the object with no in-game behavior:
/// `rulesScope` states that its rules apply to deck construction only.
fn lower_deck_construction_keyword(keyword: &DeckConstructionKeyword) -> Value {
    let mut ability = match keyword {
        DeckConstructionKeyword::Partner => json!({ "kind": "partner" }),
        DeckConstructionKeyword::PartnerVariant(name) => {
            json!({ "kind": "partner", "variant": name })
        }
        DeckConstructionKeyword::ChooseABackground => json!({ "kind": "chooseABackground" }),
        DeckConstructionKeyword::DoctorsCompanion => json!({ "kind": "doctorsCompanion" }),
        DeckConstructionKeyword::SpellCommander => json!({ "kind": "spellCommander" }),
        DeckConstructionKeyword::PartnerWith { name } => json!({ "kind": "partner", "with": name }),
    };
    ability["rulesScope"] = json!("deckConstruction");
    ability
}

pub(in crate::oracle::canonical) fn parse_deck_construction_keyword(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    if companion_keyword_starts(&OracleTokenCursor::new("companion-keyword", input.tokens)) {
        return parse_companion_keyword(input);
    }
    let mut cursor = OracleTokenCursor::new("deck-construction-keyword", input.tokens);
    let keyword = recognize_deck_construction_keyword(&mut cursor)?;
    if let DeckConstructionKeyword::PartnerWith { name } = &keyword {
        return lower_partner_with(input, name);
    }
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": lower_deck_construction_keyword(&keyword),
        }),
        &[
            "Recognize a partner ability and its canonical reminder (CR 702.124)",
            "Type it as a deck-construction keyword with no in-game behavior",
        ],
    ))
}

/// `partner with NAME` is the keyword that represents two abilities (CR
/// 702.124j): the partner ability naming its pair and the enters trigger
/// "When this permanent enters, target player may search their library for a
/// card named NAME, reveal it, put it into their hand, then shuffle." The
/// trigger is the rule's own text, compiled by the ordinary ability parser
/// in the keyword's face context, so it inherits every grammar and runtime
/// capability of printed text; a part the parser does not compile fails the
/// keyword explicitly and keeps the part's own failure as its inner message.
fn lower_partner_with(input: &AbilityInput<'_>, name: &str) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("deck-construction-keyword", input.tokens);
    cursor.enter("keyword.partner-with.trigger");
    let trigger = format!(
        "When this permanent enters, target player may search their library for a card named {name}, reveal it, put it into their hand, then shuffle."
    );
    let compiled = crate::oracle::parse_oracle_card(crate::oracle::OracleCardParseRequest {
        card_name: input.face_name.to_string(),
        type_line: input.face_type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(trigger),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    let trigger_rule = match compiled.abilities.as_slice() {
        [ability] if ability.status == "canonical" && ability.rule.is_some() => {
            ability.rule.clone().expect("checked canonical rule")
        }
        [ability] => {
            let inner = ability
                .diagnostics
                .first()
                .map(|diagnostic| diagnostic.message.as_str())
                .unwrap_or("not a canonical ability");
            return Err(cursor.fail(&format!(
                "the partner-with enters trigger (CR 702.124j) compiled by the shared ability parser (inner: {inner})"
            )));
        }
        _ => {
            return Err(
                cursor.fail("exactly one enters trigger for `partner with [name]` (CR 702.124j)")
            );
        }
    };
    let document = keyword_template_document();
    let partner = json!({
        "kind": "keywordAbility",
        "source": self_ref(),
        "ability": lower_deck_construction_keyword(&DeckConstructionKeyword::PartnerWith {
            name: name.to_string(),
        }),
    });
    Ok(draft(
        json!({
            "kind": super::super::abilities::keyword_template_expansion::KEYWORD_EXPANSION_KIND,
            "source": self_ref(),
            "keyword": "partner-with",
            "parameters": { "name": name },
            "definition": {
                "rulesSection": "702.124j",
                "rulesClause": "partner-with.cr-702-124j",
                "templateVersion": 1,
                "catalogVersion": document.catalog_version,
                "rulesEffectiveDate": document.rules_effective_date,
            },
            "rules": [partner, trigger_rule],
        }),
        &[
            "Recognize `partner with NAME` and its printed reminder (CR 702.124j)",
            "Type the partner ability naming its pair as a deck-construction keyword",
            "Compile the printed enters trigger with the ordinary ability parser",
        ],
    ))
}

/// A deck-construction rule of the card itself (CR 100.2a, 903.3d) claims
/// its frame from its sentence shape, before the static frame reads the
/// card name as a static subject.
pub(in crate::oracle::canonical) fn claims_deck_construction_rule_family(
    input: &AbilityInput<'_>,
) -> bool {
    deck_construction_rule_starts(
        &OracleTokenCursor::new("deck-construction-rule-claim", input.tokens),
        input.name_links,
        input.name_resolution_failure,
    )
}

/// The rule is a characteristic of the card scoped to deck construction,
/// typed like the partner keywords: the engine accepts it with no in-game
/// behavior.
fn lower_deck_construction_rule(rule: &DeckConstructionRule) -> Value {
    let mut ability = match rule {
        DeckConstructionRule::CommanderEligibility => json!({ "kind": "commanderEligibility" }),
        DeckConstructionRule::CopyLimit { maximum } => json!({
            "kind": "deckCopyLimit",
            "maximum": maximum.map_or(Value::Null, |maximum| json!(maximum)),
        }),
    };
    ability["rulesScope"] = json!("deckConstruction");
    ability
}

pub(in crate::oracle::canonical) fn parse_deck_construction_rule(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("deck-construction-rule", input.tokens);
    let rule = recognize_deck_construction_rule(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    )?;
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": lower_deck_construction_rule(&rule),
        }),
        &[
            "Recognize the card's own deck-construction rule with the shared source reference (CR 100.2a, 903.3d)",
            "Type it as a deck-construction characteristic with no in-game behavior",
        ],
    ))
}

#[cfg(test)]
#[path = "deck_construction_keyword_tests.rs"]
mod tests;
