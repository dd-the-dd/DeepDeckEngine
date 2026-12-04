//! Bounded semantic domain projection of a shared ObjectQuery predicate.
//! Characteristic predicates never establish a domain through negation.
//!
//! A declared player target may also carry a relative predicate of the
//! shared player-set grammar (CR 115.1, 601.2c):
//!
//! ```text
//! PlayerTarget := "target" ("player" | "opponent") Restriction?
//! Restriction  := ("who" | "with") MEMBER-PREDICATE DeclarationTime?
//! DeclarationTime := "as" "you" ("activate" "this" "ability" | "cast" "this" "spell")
//! ```
//!
//! MEMBER-PREDICATE is the predicate of a player population about one
//! member (`player_set.rs`): a state (`with exactly ten poison counters`), a
//! history of this turn (`who was dealt combat damage this turn`) or a
//! comparison with you (`who has more life than you do`). A superlative, a
//! performance or an exclusion names other players and is refused. The
//! restriction is target legality: it is checked when the target is
//! declared and again on resolution (CR 608.2b). `as you activate this
//! ability` restates the declaration time and adds nothing else.
use super::super::{MachineResult, OracleTokenCursor};
use super::{ObjectKind, ObjectPredicate, PlayerPredicate, TargetSelector};

/// The relative predicate every player a player target slot declares must
/// satisfy (`target opponent who has more life than you`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerTargetRestriction {
    pub predicate: super::PlayerRelativePredicate,
}

/// `who` or `with` right after a player target head. Lexical lookahead only.
pub(in crate::oracle::canonical) fn player_target_restriction_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("who") || raw.eq_ignore_ascii_case("with"))
}

/// Reads the restriction of a player target slot whose role is `role`
/// (`player`: every player, `opponent`: the controller's opponents). The
/// predicate is the shared population grammar read about one member;
/// `who` without a predicate the grammar types fails at its own state.
pub(in crate::oracle::canonical) fn recognize_player_target_restriction(
    cursor: &mut OracleTokenCursor<'_>,
    role: PlayerPredicate,
) -> MachineResult<PlayerTargetRestriction> {
    cursor.enter("target-list.player-restriction");
    let players = match role {
        PlayerPredicate::Any => super::PlayerSetReferenceNode::EachPlayer,
        PlayerPredicate::Opponent => super::PlayerSetReferenceNode::OpponentsOfAbilityController,
    };
    let query = super::recognize_player_population_restriction(
        cursor,
        players,
        false,
        &super::PlayerRelativeContext::default(),
    )?;
    cursor.enter("target-list.player-restriction.member-predicate");
    cursor.require(
        query.except.is_none() && !query.unique,
        "a predicate of the declared player alone, without an excluded player",
    )?;
    let predicate = cursor.require_value(
        query
            .predicate
            .filter(super::PlayerRelativePredicate::is_member_predicate),
        "a state, a history or a comparison with you of the declared player (no superlative or performance)",
    )?;
    if declaration_time_starts(cursor) {
        cursor.enter("target-list.player-restriction.declaration-time");
        cursor.consume_phrase(&["as", "you"])?;
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("activate"))
        {
            cursor.consume_phrase(&["activate", "this", "ability"])?;
        } else {
            cursor.consume_phrase(&["cast", "this", "spell"])?;
        }
    }
    Ok(PlayerTargetRestriction { predicate })
}

/// `as you activate this ability` / `as you cast this spell`. Lexical
/// lookahead only.
fn declaration_time_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "as")
        && word(1, "you")
        && ((word(2, "activate") && word(3, "this") && word(4, "ability"))
            || (word(2, "cast") && word(3, "this") && word(4, "spell")))
}

const MAX_DOMAIN_ALTERNATIVES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TargetDomainProjectionError {
    EmptyBoolean,
    TooManyAlternatives,
    UnsupportedDomain,
    MissingPositiveNominal,
    ConflictingDomains,
    UnprovedNumericStackFilter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ObjectDomainProjection {
    pub domain: ObjectKind,
    pub predicate: ObjectPredicate,
}

/// Distribute positive conjunctions/disjunctions without throwing away a branch.
/// Every complete alternative must establish one of the caller's domains.
pub(in crate::oracle::canonical) fn project_object_query_domains(
    predicate: &ObjectPredicate,
    allowed: &[ObjectKind],
) -> Result<Vec<ObjectDomainProjection>, TargetDomainProjectionError> {
    validate_domain_atoms(predicate, allowed)?;
    // Preserve same-domain Boolean characteristics as one AST. In particular,
    // an ordinary spell with many color/type alternatives needs no DNF work.
    for domain in allowed {
        if predicate.supports_domain(*domain) && predicate.has_positive_domain(*domain) {
            return Ok(vec![ObjectDomainProjection {
                domain: *domain,
                predicate: predicate.clone(),
            }]);
        }
    }
    let branches = predicate_branches(predicate)?;
    let mut groups: Vec<(ObjectKind, Vec<ObjectPredicate>)> = Vec::new();
    for branch in branches {
        let mut explicit = None;
        let mut permanent_nominal = false;
        for atom in &branch {
            match atom {
                ObjectPredicate::ObjectKind(domain) => {
                    if !allowed.contains(domain) {
                        return Err(TargetDomainProjectionError::UnsupportedDomain);
                    }
                    if explicit.is_some_and(|previous| previous != *domain) {
                        return Err(TargetDomainProjectionError::ConflictingDomains);
                    }
                    explicit = Some(*domain);
                }
                // CR 109.2, 205.3d: a permanent card type or a subtype only
                // permanents carry names a permanent unless the branch also
                // names `card` or `spell` (checked by `explicit` above).
                atom if atom.denotes_permanent_head(true) => permanent_nominal = true,
                ObjectPredicate::Not(child) if child.names_object_kind() => {
                    return Err(TargetDomainProjectionError::UnsupportedDomain);
                }
                _ => {}
            }
        }
        let domain = explicit
            .or(permanent_nominal.then_some(ObjectKind::Permanent))
            .ok_or(TargetDomainProjectionError::MissingPositiveNominal)?;
        if !allowed.contains(&domain) {
            return Err(TargetDomainProjectionError::UnsupportedDomain);
        }
        if domain == ObjectKind::Permanent
            && branch.iter().any(
                |atom| matches!(atom, ObjectPredicate::CardType(kind) if !kind.is_permanent_type()),
            )
        {
            return Err(TargetDomainProjectionError::UnsupportedDomain);
        }
        let predicate = if branch.len() == 1 {
            branch.into_iter().next().unwrap()
        } else {
            ObjectPredicate::Intersection(branch)
        };
        if let Some((_, predicates)) = groups
            .iter_mut()
            .find(|(candidate, _)| *candidate == domain)
        {
            predicates.push(predicate);
        } else {
            groups.push((domain, vec![predicate]));
        }
    }
    Ok(groups
        .into_iter()
        .map(|(domain, mut predicates)| ObjectDomainProjection {
            domain,
            predicate: if predicates.len() == 1 {
                predicates.pop().unwrap()
            } else {
                ObjectPredicate::Union(predicates)
            },
        })
        .collect())
}

fn validate_domain_atoms(
    predicate: &ObjectPredicate,
    allowed: &[ObjectKind],
) -> Result<(), TargetDomainProjectionError> {
    match predicate {
        ObjectPredicate::ObjectKind(domain) if !allowed.contains(domain) => {
            Err(TargetDomainProjectionError::UnsupportedDomain)
        }
        ObjectPredicate::Not(child) if child.names_object_kind() => {
            Err(TargetDomainProjectionError::UnsupportedDomain)
        }
        ObjectPredicate::Not(child) => validate_domain_atoms(child, allowed),
        ObjectPredicate::Union(children) | ObjectPredicate::Intersection(children) => {
            if children.is_empty() {
                return Err(TargetDomainProjectionError::EmptyBoolean);
            }
            for child in children {
                validate_domain_atoms(child, allowed)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn predicate_branches(
    predicate: &ObjectPredicate,
) -> Result<Vec<Vec<ObjectPredicate>>, TargetDomainProjectionError> {
    match predicate {
        ObjectPredicate::Union(operands) => {
            if operands.is_empty() {
                return Err(TargetDomainProjectionError::EmptyBoolean);
            }
            let mut result = Vec::new();
            for operand in operands {
                result.extend(predicate_branches(operand)?);
                if result.len() > MAX_DOMAIN_ALTERNATIVES {
                    return Err(TargetDomainProjectionError::TooManyAlternatives);
                }
            }
            Ok(result)
        }
        ObjectPredicate::Intersection(operands) => {
            if operands.is_empty() {
                return Err(TargetDomainProjectionError::EmptyBoolean);
            }
            let mut result = vec![Vec::new()];
            for operand in operands {
                let child = predicate_branches(operand)?;
                if result.len().saturating_mul(child.len()) > MAX_DOMAIN_ALTERNATIVES {
                    return Err(TargetDomainProjectionError::TooManyAlternatives);
                }
                result = result
                    .into_iter()
                    .flat_map(|prefix| {
                        child.iter().map(move |suffix| {
                            let mut branch = prefix.clone();
                            branch.extend(suffix.iter().cloned());
                            branch
                        })
                    })
                    .collect();
            }
            Ok(result)
        }
        atom => Ok(vec![vec![atom.clone()]]),
    }
}

impl TargetSelector {
    /// One battlefield-permanent target slot (CR 115.1, 601.2c): a single
    /// object selector declarable in the permanent domain. The domain test is
    /// the shared ObjectPredicate authority; there is no separate whitelist.
    /// The spell/permanent union keeps its own projection below.
    pub(in crate::oracle::canonical) fn is_permanent_target(&self) -> bool {
        match self {
            TargetSelector::Object(predicate) => {
                predicate.is_declarable_target_in(ObjectKind::Permanent)
            }
            // `target token an opponent controls`, `target commander an
            // opponent controls`: a nominal head the permanent domain admits,
            // related by control, names a permanent (CR 108.4, 110.2) through
            // the shared controlled-domain authority.
            TargetSelector::ControlledObject { predicate, .. } => {
                predicate.is_declarable_target_in(ObjectKind::Permanent)
                    || (predicate.is_in_domain_when_controlled(ObjectKind::Permanent, true)
                        && !predicate.reads_resolution_choice()
                        && !predicate.negates_object_kind())
            }
            TargetSelector::Union(_)
            | TargetSelector::Any
            | TargetSelector::Player(_)
            | TargetSelector::StackItem(_) => false,
        }
    }
}

pub(in crate::oracle::canonical) fn validate_spell_or_permanent_target(
    selector: &TargetSelector,
) -> Result<(), TargetDomainProjectionError> {
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            for projection in project_object_query_domains(
                predicate,
                &[ObjectKind::Spell, ObjectKind::Permanent],
            )? {
                if projection.domain == ObjectKind::Spell
                    && projection.predicate.contains_numeric_comparison()
                {
                    return Err(TargetDomainProjectionError::UnprovedNumericStackFilter);
                }
            }
            Ok(())
        }
        TargetSelector::Union(branches) => {
            if branches.is_empty() {
                return Err(TargetDomainProjectionError::EmptyBoolean);
            }
            for branch in branches {
                validate_spell_or_permanent_target(branch)?;
            }
            Ok(())
        }
        TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => {
            Err(TargetDomainProjectionError::UnsupportedDomain)
        }
    }
}

#[cfg(test)]
#[path = "target_domain_tests.rs"]
mod tests;
