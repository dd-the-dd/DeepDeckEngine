use super::super::{MachineResult, OracleTokenCursor};
use super::EffectConnector;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnectorState {
    OptionalPunctuation,
    Kind,
    Complete,
}

/// Recognizes an effect-sequence connector. The lexical layer only identifies
/// punctuation and logic words; this parent-context child decides that `and`
/// or `then`, or a comma at an already completed effect boundary, orders
/// independent effects. Children retain their internal punctuation.
pub(in crate::oracle::canonical) fn recognize_effect_connector(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectConnector> {
    let mut state = ConnectorState::OptionalPunctuation;
    let mut connector = None;
    let mut coordinating_comma = false;
    loop {
        state = match state {
            ConnectorState::OptionalPunctuation => {
                cursor.enter("sequence.connector.optional-punctuation");
                if cursor.peek().is_some_and(|token| token == ",") {
                    cursor.consume(",")?;
                    coordinating_comma = true;
                }
                ConnectorState::Kind
            }
            ConnectorState::Kind => {
                cursor.enter("sequence.connector.kind");
                connector = Some(
                    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                        Some("and") => {
                            cursor.consume("and")?;
                            EffectConnector::And
                        }
                        Some("then") => {
                            cursor.consume("then")?;
                            EffectConnector::Then
                        }
                        // `ACTION or ACTION` (CR 608.2d): the alternatives the
                        // performer chooses between while the effect resolves.
                        // Never sequential conjunction: the sequence frames the
                        // run of `or`-joined actions as one resolution choice.
                        Some("or") => {
                            cursor.consume("or")?;
                            EffectConnector::Or
                        }
                        // Do not consume or guess the next action here. The
                        // sequence parent delegates it transactionally to a child.
                        _ if coordinating_comma => EffectConnector::And,
                        _ => return Err(cursor.fail("`and` or `then`")),
                    },
                );
                ConnectorState::Complete
            }
            ConnectorState::Complete => {
                cursor.enter("sequence.connector.complete");
                return cursor.require_value(connector, "a populated effect connector");
            }
        };
    }
}

/// Gapped coordination (verb ellipsis): `destroy A and all B`, `put N
/// counters on A, M counters on B`. The conjunct after an `and` (or a
/// coordinating comma) is an argument frame of the previous imperative
/// clause's lemma with the verb elided. This view writes the elided verb in
/// the conjunction's slot (`slot`, the token just before the conjunct): the
/// ordinary readers then read the conjunct as a complete clause of the same
/// lemma. Spans and indices stay the original ones, so every diagnostic
/// points at the written text; the conjunction itself was already read as
/// the connector of the two actions.
pub(in crate::oracle::canonical) fn elided_verb_tokens(
    cursor: &OracleTokenCursor<'_>,
    slot: usize,
    lemma: super::VerbLemma,
) -> Vec<crate::oracle::model::RecognizedEntity> {
    elided_verb_tokens_in_form(cursor, slot, lemma, super::VerbForm::Base)
}

/// The same view for a finite antecedent clause (`target player sacrifices
/// an artifact and a land`): the elided verb is written in the form its
/// subject gave the written verb, so the conjunct reads as a subjectless
/// verb of the same performer.
pub(in crate::oracle::canonical) fn elided_verb_tokens_in_form(
    cursor: &OracleTokenCursor<'_>,
    slot: usize,
    lemma: super::VerbLemma,
    form: super::VerbForm,
) -> Vec<crate::oracle::model::RecognizedEntity> {
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    if let Some(token) = tokens.get_mut(slot) {
        let surface = super::verb_entry(lemma).surface(form);
        if let Some(class) = crate::oracle::syntax::recognize_entities(surface)
            .into_iter()
            .next()
        {
            token.category = class.category;
            token.token_type = class.token_type;
        }
        token.raw = surface.to_string();
    }
    tokens
}

/// The imperative lemma of the clause whose first token is `start`: the
/// lemma a gapped conjunct of the same sentence elides.
pub(in crate::oracle::canonical) fn imperative_lemma_at(
    cursor: &OracleTokenCursor<'_>,
    start: usize,
) -> Option<super::VerbLemma> {
    let token = cursor.token_slice(start, start + 1).first()?;
    super::lookup_effect_verb(&token.raw)
        .filter(|(_, forms)| forms.contains(&super::VerbForm::Base))
        .map(|(entry, _)| entry.lemma)
}

/// A gapped conjunct whose library position elides its library (`put that
/// card on top of your library and the rest on the bottom in any order`):
/// the bottom or top of the conjunct is the library its antecedent clause
/// names. Returns the view with the antecedent's `of POSSESSOR library`
/// written after the elided position, the index the phrase starts at and
/// its length. Spans stay the written ones: the inserted words point at the
/// antecedent phrase they restate. `None` when either half is absent.
pub(in crate::oracle::canonical) fn elided_library_tokens(
    tokens: &[crate::oracle::model::RecognizedEntity],
    conjunct_start: usize,
    antecedent: &[crate::oracle::model::RecognizedEntity],
) -> Option<(Vec<crate::oracle::model::RecognizedEntity>, usize, usize)> {
    let is = |token: Option<&crate::oracle::model::RecognizedEntity>, word: &str| {
        token.is_some_and(|token| token.raw.eq_ignore_ascii_case(word))
    };
    let position_word = |token: &crate::oracle::model::RecognizedEntity| {
        token.raw.eq_ignore_ascii_case("top") || token.raw.eq_ignore_ascii_case("bottom")
    };
    // The antecedent's `top|bottom of POSSESSOR... library`.
    let phrase = antecedent.iter().enumerate().find_map(|(index, token)| {
        if !position_word(token) || !is(antecedent.get(index + 1), "of") {
            return None;
        }
        let end = (index + 2..antecedent.len().min(index + 6))
            .find(|end| is(antecedent.get(*end), "library"))?;
        Some(antecedent[index + 1..=end].to_vec())
    })?;
    // The conjunct's `on the bottom|top` / `on top` with no library after it.
    let mut index = conjunct_start;
    while let Some(token) = tokens.get(index) {
        if token.raw == "." || token.raw == ";" {
            return None;
        }
        let on_position = index >= 1
            && (is(tokens.get(index - 1), "on")
                || (index >= 2
                    && is(tokens.get(index - 1), "the")
                    && is(tokens.get(index - 2), "on")));
        if position_word(token) && on_position && !is(tokens.get(index + 1), "of") {
            let insert_at = index + 1;
            let mut view = tokens[..insert_at].to_vec();
            view.extend(phrase.iter().cloned());
            view.extend(tokens[insert_at..].iter().cloned());
            return Some((view, insert_at, phrase.len()));
        }
        index += 1;
    }
    None
}

/// The finite verb of a clause whose explicit subject starts at `start`
/// and whose predicate ends before `end`: the first token in the subject's
/// agreement form that the verb lexicon knows. A gapped conjunct of that
/// clause elides this verb (`deals 1 damage to A and an additional 1 damage
/// to B`, `sacrifices an artifact and a land`). `None` when the clause has
/// no such verb (an imperative clause, or a verb the lexicon lacks).
pub(in crate::oracle::canonical) fn finite_clause_verb(
    cursor: &OracleTokenCursor<'_>,
    start: usize,
    end: usize,
    agreement: super::VerbAgreement,
) -> Option<(super::VerbLemma, super::VerbForm)> {
    let form = agreement.form();
    cursor
        .token_slice(start, end)
        .iter()
        .skip(1)
        .find_map(|token| {
            super::lookup_verb(&token.raw, &super::ALL_LEMMAS)
                .filter(|(_, forms)| forms.contains(&form))
                .map(|(entry, _)| (entry.lemma, form))
        })
}

/// What a continuous change of the previous action can alter in the
/// objects it affects, and so which object-query atoms may stop (or start)
/// matching them once it applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ChangedCharacteristics {
    /// Power and toughness (CR 613.4).
    statistics: bool,
    /// Keywords and abilities (CR 613.1f).
    abilities: bool,
    /// Types, colors, names and every other characteristic (a type change,
    /// a copy, CR 613.1a-e).
    characteristics: bool,
}

/// Whether membership in `predicate` is unaffected by `changed`: a
/// coordinated predicate (`... get -2/-2 and lose flying`) then names the
/// same objects the first action affected when it is evaluated again at the
/// same resolution (CR 611.2c). Any atom whose truth the change could alter
/// (or whose dependency is not stated) makes it unstable.
fn membership_stable(predicate: &super::ObjectPredicate, changed: ChangedCharacteristics) -> bool {
    use super::ObjectPredicate as Atom;
    match predicate {
        Atom::Not(operand) => membership_stable(operand, changed),
        Atom::Intersection(operands) | Atom::Union(operands) => operands
            .iter()
            .all(|operand| membership_stable(operand, changed)),
        // Identity, zone, status, designation, ownership and counters are
        // not characteristics a stat, ability or type change modifies.
        Atom::IsCommander
        | Atom::IsToken
        | Atom::ObjectKind(_)
        | Atom::Status(_)
        | Atom::Designation(_)
        | Atom::OwnedByAbilityController { .. }
        | Atom::HasCounter(_) => true,
        Atom::HasKeyword(_) => !changed.abilities && !changed.characteristics,
        Atom::CardType(_)
        | Atom::Subtype(_)
        | Atom::Color(_)
        | Atom::ColorQuantity(_)
        | Atom::Supertype(_)
        | Atom::ExactManaCost(_)
        | Atom::PermanentCard
        | Atom::ChosenCreatureType
        | Atom::ChosenColor => !changed.characteristics,
        // A numeric property (power, toughness, mana value) is stable only
        // when the action changes no characteristic at all (a damage
        // clause).
        Atom::NumericComparison { .. } => {
            !(changed.statistics || changed.abilities || changed.characteristics)
        }
        // A qualifier (superlatives, parameters), a relation (a name) or a
        // characteristic batch: not proven stable.
        Atom::Qualifier(_) | Atom::Relation(_) | Atom::CharacteristicBatch(_) => false,
    }
}

/// The subject operand of an action whose predicate a coordinated verb
/// phrase may share, with what that action changes.
fn chainable_subject(
    effect: &super::LocalEffectNode,
) -> Option<(&super::PermanentOperandNode, ChangedCharacteristics)> {
    use super::LocalEffectNode as Effect;
    match effect {
        Effect::ModifyStats(node) => Some((
            &node.targets,
            ChangedCharacteristics {
                statistics: true,
                abilities: !node.keywords.is_empty() || !node.abilities.is_empty(),
                characteristics: false,
            },
        )),
        Effect::TemporaryKeywordGrant(node) => Some((
            &node.objects,
            ChangedCharacteristics {
                // A granted quoted ability may itself change power and
                // toughness (CR 613.4c).
                statistics: !node.abilities.is_empty(),
                abilities: true,
                characteristics: false,
            },
        )),
        Effect::BecomeTypes(node) => Some((
            &node.objects,
            ChangedCharacteristics {
                statistics: true,
                abilities: true,
                characteristics: true,
            },
        )),
        // `NAME deals 2 damage to target player and gains indestructible`:
        // the damage source is the clause's subject; damage changes no
        // characteristic of it.
        Effect::DealDamage(node) => Some((&node.source, ChangedCharacteristics::default())),
        _ => None,
    }
}

/// Verb ellipsis of the subject (`SUBJECT VP and VP`): the operand a
/// predicate after `and` shares with the previous action, when that action
/// is a continuous change (or a damage clause) of a typed object subject.
///
/// - one declared target names the same slot; a plural slot names the whole
///   declared set (`Up to two target creatures each get +1/+0 until end of
///   turn and can't be blocked this turn`, CR 115.1, 608.2c);
/// - a source, anaphor or bound object names the same object;
/// - a collection (`Attacking creatures with flying get -2/-2 and lose
///   flying`) is the same query when the previous change cannot alter its
///   membership (`membership_stable`); a controller the query declares
///   (`target player controls`) stays the one player its first action
///   declared.
///
/// The singular proven antecedent stays the sequence's `verb_chain_subject`;
/// this operand covers the subjects that reference cannot name. `None`
/// makes no claim: the coordinated clause is read on its own.
pub(in crate::oracle::canonical) fn verb_chain_operand(
    connector: Option<&EffectConnector>,
    previous: Option<&super::LocalEffectNode>,
    previous_index: usize,
) -> Option<super::PermanentOperandNode> {
    use super::{PermanentEffectReference as Reference, PermanentOperandNode as Operand};
    if connector != Some(&EffectConnector::And) {
        return None;
    }
    let (subject, changed) = chainable_subject(previous?)?;
    match subject {
        Operand::Targets(targets) => {
            let [slot] = targets.slots.as_slice() else {
                return None;
            };
            if !super::selector_guarantees_permanent(&slot.selector) {
                return None;
            }
            let binding = super::TargetBinding {
                effect_index: previous_index,
                slot_index: 0,
            };
            Some(Operand::BoundReference(if slot.cardinality.maximum > 1 {
                Reference::TargetSet(binding)
            } else {
                Reference::Target(binding)
            }))
        }
        // The restated objects of a coordinated predicate stay the same set.
        Operand::BoundReference(_) | Operand::Reference(_) | Operand::RestatedResult { .. } => {
            Some(subject.clone())
        }
        // A controller declared by the shared query (`Creatures target
        // player controls get +0/+1 and gain ...`) keeps its declaring
        // action's binding in the copy: the program lowering resolves both
        // placeholders to that one declared player
        // (`declare_embedded_player_targets`), never to a second target.
        Operand::Collection { objects, .. } => {
            membership_stable(&objects.predicate, changed).then(|| subject.clone())
        }
        Operand::Chosen(_) | Operand::CopiedCardTarget(_) | Operand::CopiedCostPaidObject(_) => {
            None
        }
    }
}

/// The one declared object a coordinated predicate of a spell shares
/// (`Target spell or permanent becomes black and can't be countered this
/// turn`, CR 115.1, 608.2c): the scalar slot of a color change or counter
/// prohibition whose domain reaches the stack. The sequence installs it only
/// when the coordinated predicate is itself one defined for a spell
/// (`sequence::stack_object_predicate_starts`), so no permanent-only
/// predicate ever shares a spell subject.
pub(in crate::oracle::canonical) fn declared_stack_object_chain_operand(
    connector: Option<&EffectConnector>,
    previous: Option<&super::LocalEffectNode>,
    previous_index: usize,
) -> Option<super::PermanentOperandNode> {
    use super::{LocalEffectNode as Effect, PermanentOperandNode as Operand};
    if connector != Some(&EffectConnector::And) {
        return None;
    }
    let objects = match previous? {
        Effect::BecomeTypes(node) => &node.objects,
        Effect::RuleChange(rule @ super::RuleChangeNode::CounterProhibition { .. }) => {
            rule.objects()?
        }
        _ => return None,
    };
    let Operand::Targets(targets) = objects else {
        return None;
    };
    let [slot] = targets.slots.as_slice() else {
        return None;
    };
    (slot.cardinality.maximum == 1
        && slot.count.is_none()
        && !super::selector_guarantees_permanent(&slot.selector)
        && super::validate_spell_or_permanent_target(&slot.selector).is_ok())
    .then(|| {
        Operand::BoundReference(super::PermanentEffectReference::Target(
            super::TargetBinding {
                effect_index: previous_index,
                slot_index: 0,
            },
        ))
    })
}

/// The subject a coordinated predicate shares (`... and gains flying`, `...
/// and can't be blocked this turn`): the sequence's proven singular
/// antecedent, else the previous action's typed operand.
pub(in crate::oracle::canonical) fn chained_subject(
    context: &super::EffectRecognitionContext,
) -> Option<super::PermanentOperandNode> {
    use super::{PermanentEffectReference as Reference, PermanentOperandNode as Operand};
    match context.verb_chain_subject {
        Some(Reference::Source(source)) => Some(Operand::Reference(source)),
        Some(reference) => Some(Operand::BoundReference(reference)),
        None => context.verb_chain_operand.clone(),
    }
}

/// Whether the sequence installed a shared subject for this action.
pub(in crate::oracle::canonical) fn verb_chain_active(
    context: &super::EffectRecognitionContext,
) -> bool {
    context.verb_chain_subject.is_some() || context.verb_chain_operand.is_some()
}

#[cfg(test)]
#[path = "connector_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "coordination_tests.rs"]
mod coordination_tests;
