use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// The single sentence of an atomic stack-object prohibition: the tokens
/// up to its period, when that period ends the ability or only a
/// parenthesized reminder follows it (`(This includes by the ward
/// ability.)`). A second sentence (`Spells you control can't be countered
/// this turn. You and permanents ...`) is a program another parent reads,
/// so the atomic claim yields it (CR 608.2c reads such a spell's text as a
/// sequence of instructions).
fn single_prohibition_sentence<'t>(
    tokens: &'t [crate::oracle::model::RecognizedEntity],
) -> Option<&'t [crate::oracle::model::RecognizedEntity]> {
    let period = tokens.iter().position(|token| token.raw == ".")?;
    let rest = &tokens[period + 1..];
    let reminder_only = rest.is_empty()
        || (rest.first().is_some_and(|token| token.raw == "(")
            && rest.last().is_some_and(|token| token.raw == ")")
            && rest[1..rest.len() - 1]
                .iter()
                .all(|token| token.raw != "(" && token.raw != ")"));
    reminder_only.then_some(&tokens[..=period])
}

pub(in crate::oracle::canonical) fn claims_promoted_counter_prohibition_family(
    input: &AbilityInput<'_>,
) -> bool {
    // The prohibition is the ability's only sentence; a malformed tail of
    // that sentence (`can't be countered twice`) stays this family's
    // explicit failure.
    let Some(tokens) = single_prohibition_sentence(input.tokens) else {
        return false;
    };
    // `SPELLS can't be countered this turn|until ...`: a lifetime makes the
    // prohibition a temporary rule the effect program creates (CR 611.2a),
    // not a static ability.
    let temporary = tokens.windows(2).any(|window| {
        (window[0].raw.eq_ignore_ascii_case("countered")
            || window[0].raw.eq_ignore_ascii_case("copied"))
            && (window[1].raw.eq_ignore_ascii_case("this")
                || window[1].raw.eq_ignore_ascii_case("until"))
    });
    if temporary {
        return false;
    }
    let self_spell = tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("this"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("spell"));
    let controlled_spell_set = tokens.iter().any(|token| {
        token.raw.eq_ignore_ascii_case("spell") || token.raw.eq_ignore_ascii_case("spells")
    }) && tokens.windows(2).any(|window| {
        window[0].raw.eq_ignore_ascii_case("you") && window[1].raw.eq_ignore_ascii_case("control")
    });
    // `SPELLS [you cast] can't be countered.`: one sentence whose spell
    // subject ends at the passive prohibition (CR 701.6).
    let spell_sentence = tokens.len() >= 5
        && tokens[tokens.len() - 1].raw == "."
        && tokens[tokens.len() - 2]
            .raw
            .eq_ignore_ascii_case("countered")
        && tokens[tokens.len() - 3].raw.eq_ignore_ascii_case("be")
        && (tokens[tokens.len() - 4].raw.eq_ignore_ascii_case("can't")
            || tokens[tokens.len() - 4].raw.eq_ignore_ascii_case("cannot"))
        && tokens[..tokens.len() - 4].iter().any(|token| {
            token.raw.eq_ignore_ascii_case("spell") || token.raw.eq_ignore_ascii_case("spells")
        })
        && tokens[..tokens.len() - 4]
            .iter()
            .all(|token| !matches!(token.raw.as_str(), "," | "." | ":" | "(" | "\""));
    let prohibition = |action: &str| {
        tokens.windows(3).any(|window| {
            (window[0].raw.eq_ignore_ascii_case("can't")
                || window[0].raw.eq_ignore_ascii_case("cannot"))
                && window[1].raw.eq_ignore_ascii_case("be")
                && window[2].raw.eq_ignore_ascii_case(action)
        })
    };
    // `This spell can't be copied.` (CR 707.10): the same one-sentence
    // envelope of the source spell's own passive prohibition.
    let self_copy_sentence =
        self_spell && tokens.len() == 6 && tokens[5].raw == "." && prohibition("copied");
    ((self_spell || controlled_spell_set || spell_sentence) && prohibition("countered"))
        || self_copy_sentence
}

pub(in crate::oracle::canonical) fn parse_promoted_counter_prohibition(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("counter-prohibition", input.tokens);
    let prohibition = recognize_counter_prohibition(&mut cursor)?;
    // `This spell can't be copied.`: a static ability of the spell that
    // functions on the stack (CR 113.6); an effect that would copy it
    // creates no copy (CR 707.10).
    if prohibition.action == ProhibitedStackAction::Copied {
        cursor.enter("counter-prohibition.copy.subject");
        cursor.require(
            prohibition.subject
                == CounterProhibitionSubjectNode::SourceSelf(LocalObjectReference::SourceSelf),
            "the source spell itself for a copy prohibition",
        )?;
        return Ok(draft(
            json!({
                "kind": "staticAbility",
                "source": self_ref(),
                "activeWhile": {
                    "kind": "inZone",
                    "object": self_ref(),
                    "zone": { "kind": "stack" },
                },
                "modifiers": [{ "kind": "cantBeCopied", "object": self_ref() }],
            }),
            &[
                "Recognize the source spell from the shared token stream",
                "Recognize the passive copy prohibition",
                "Lower the atomic cantBeCopied modifier functioning on the stack",
            ],
        ));
    }
    let abilities = prohibition.abilities;
    let (active_while, modifier) = match prohibition.subject {
        CounterProhibitionSubjectNode::SourceSelf(LocalObjectReference::SourceSelf) => (
            json!({
                "kind": "inZone",
                "object": self_ref(),
                "zone": { "kind": "stack" },
            }),
            json!({
                "kind": "cantBeCountered",
                "object": self_ref(),
            }),
        ),
        // A granted quote's grantor is a permanent, never a spell.
        CounterProhibitionSubjectNode::SourceSelf(LocalObjectReference::GrantingSource) => {
            return Err(cursor.fail("the spell itself as the uncounterable object"));
        }
        subject @ (CounterProhibitionSubjectNode::ObjectSet(_)
        | CounterProhibitionSubjectNode::CastSpells(_)) => (
            active_while_battlefield(),
            lower_spell_set_counter_prohibition(&cursor, &subject)?,
        ),
    };
    let mut modifiers = vec![modifier];
    if abilities {
        // `Spells and abilities can't be countered`: the coordinated ability
        // set shares the unrestricted scope of a bare `Spells` subject only;
        // a filtered or controlled spell set would leave the ability scope
        // ambiguous (`Creature spells and abilities`).
        cursor.enter("counter-prohibition.abilities.scope");
        cursor.require(
            modifiers[0]["objects"]["controller"] == json!({ "kind": "eachPlayer" })
                && modifiers[0]["objects"].get("where").is_none(),
            "an unrestricted spell set coordinated with abilities",
        )?;
        modifiers.push(json!({
            "kind": "cantBeCountered",
            "objects": { "kind": "stackAbilities", "controller": { "kind": "eachPlayer" } },
        }));
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while,
            "modifiers": modifiers,
        }),
        &[
            "Recognize a source spell or controlled spell set from the shared token stream",
            "Recognize the passive counter prohibition",
            "Preserve the existing atomic cantBeCountered modifier",
            &trace,
        ],
    ))
}

/// The static `cantBeCountered` modifier over a spell set (CR 701.6): the
/// spells of its controller relation and shared spell filter. A printed
/// static ability and a temporary rule a resolving spell creates (CR
/// 611.2a) lower the same set; only their lifetime differs.
pub(in crate::oracle::canonical) fn lower_spell_set_counter_prohibition(
    cursor: &OracleTokenCursor<'_>,
    subject: &CounterProhibitionSubjectNode,
) -> MachineResult<Value> {
    let (controller, predicate) = match subject {
        CounterProhibitionSubjectNode::ObjectSet(subject) => {
            // `Creature spells can't be countered`: every controller.
            let controller = match subject.controller {
                Some(ObjectControllerScope::AbilityController) => controller(),
                None => json!({ "kind": "eachPlayer" }),
                Some(_) => {
                    return Err(cursor.fail(
                        "a spell set controlled by the ability controller or by any player",
                    ));
                }
            };
            cursor.require(
                subject.predicate.is_in_domain(ObjectKind::Spell),
                "a selector in the spell object domain",
            )?;
            (controller, &subject.predicate)
        }
        // The caster of a spell controls it as it is cast (CR 601.2a); a
        // spell's controller is the player the prohibition protects.
        CounterProhibitionSubjectNode::CastSpells(spells) => {
            let controller = match spells.caster {
                None => json!({ "kind": "eachPlayer" }),
                Some(SpellCasterScope::AbilityController) => controller(),
                Some(SpellCasterScope::OpponentOfAbilityController) => {
                    json!({ "kind": "opponentsOf", "player": controller() })
                }
                Some(SpellCasterScope::NotAbilityController | SpellCasterScope::EventPlayer) => {
                    return Err(cursor.fail(
                        "spells cast by every player, the ability controller or its opponents",
                    ));
                }
            };
            cursor.require(
                domain_filter_is_representable(&spells.predicate),
                "a spell filter preserving Boolean domain identities",
            )?;
            (controller, &spells.predicate)
        }
        CounterProhibitionSubjectNode::SourceSelf(_) => {
            return Err(cursor.fail("a spell set rather than the source spell"));
        }
    };
    let mut objects = json!({ "kind": "spells", "controller": controller });
    if let Some(filter) = lower_spell_object_predicate(predicate) {
        objects["where"] = filter;
    }
    Ok(json!({ "kind": "cantBeCountered", "objects": objects }))
}
