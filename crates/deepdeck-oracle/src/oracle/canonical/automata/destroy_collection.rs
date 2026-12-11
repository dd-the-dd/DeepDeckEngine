use super::super::{MachineResult, OracleTokenCursor};
use super::{
    DestroyPermanentCollectionEffectNode, ObjectQueryContext, recognize_object_collection,
    recognize_object_collection_in_context,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DestroyCollectionState {
    Action,
    Quantifier,
    ObjectCollection,
    PermanentDomain,
    Complete,
}

/// Recognizes a non-targeting collection destruction as one ordinary local
/// action. Punctuation and effect sequencing remain owned by EffectSequence.
pub(in crate::oracle::canonical) fn recognize_destroy_permanent_collection_effect(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DestroyPermanentCollectionEffectNode> {
    recognize_destroy_permanent_collection_effect_with_source(cursor, false)
}

/// The same action where the parent proves its source (or its last-known
/// information) for numeric reads: a single-branch collection may compare a
/// property with the source's counters (`with mana value equal to the number
/// of charge counters on this artifact`).
pub(in crate::oracle::canonical) fn recognize_destroy_permanent_collection_effect_with_source(
    cursor: &mut OracleTokenCursor<'_>,
    source_numeric_reads: bool,
) -> MachineResult<DestroyPermanentCollectionEffectNode> {
    let mut state = DestroyCollectionState::Action;
    let mut objects = None;
    let mut exclude_source = false;
    loop {
        state = match state {
            DestroyCollectionState::Action => {
                cursor.enter("destroy.collection.action");
                cursor.consume("destroy")?;
                DestroyCollectionState::Quantifier
            }
            DestroyCollectionState::Quantifier => {
                cursor.enter("destroy.collection.quantifier");
                if cursor
                    .peek()
                    .is_some_and(|token| token.eq_ignore_ascii_case("all"))
                {
                    cursor.consume("all")?;
                } else {
                    cursor.consume("each")?;
                }
                DestroyCollectionState::ObjectCollection
            }
            DestroyCollectionState::ObjectCollection => {
                cursor.enter("destroy.collection.objects");
                // The destroyed collection is evaluated as the effect
                // resolves (CR 608.2c): a comparison may read any amount the
                // resolving ability binds (`with that spell's mana value`),
                // and the source's own counters only when the parent proves
                // its source or last-known information.
                // The ordinary reading may stop early at a coordinated
                // branch whose shared qualifier only the resolution context
                // reads (`each artifact and creature with mana value equal
                // to the number of fuse counters on this artifact`): the
                // reading that consumes more of the phrase is the collection.
                let mut ordinary_trial = cursor.clone();
                let ordinary = ordinary_trial.attempt(recognize_object_collection);
                let mut longer_resolution = None;
                if ordinary.is_ok() {
                    let mut resolution_trial = cursor.clone();
                    if let Ok(objects) = resolution_trial.attempt(|cursor| {
                        recognize_object_collection_in_context(
                            cursor,
                            ObjectQueryContext::resolution(source_numeric_reads),
                        )
                    }) && resolution_trial.position() > ordinary_trial.position()
                    {
                        ordinary_trial = resolution_trial;
                        longer_resolution = Some(objects);
                    }
                }
                let ordinary = match longer_resolution {
                    Some(objects) => Ok(objects),
                    None => ordinary,
                };
                let collection = match ordinary.map(|objects| {
                    *cursor = ordinary_trial;
                    objects
                }) {
                    Ok(objects) => objects,
                    Err(failure) => {
                        cursor.enter("destroy.collection.resolution-objects");
                        // The same coordinated set (`each artifact and
                        // creature with mana value equal to ...`), read
                        // under the resolution context; `other` before a
                        // relation anchored on another object names that
                        // anchor, as in the ordinary reading.
                        let resolution = cursor.attempt(|cursor| {
                            recognize_object_collection_in_context(
                                cursor,
                                ObjectQueryContext::resolution(source_numeric_reads),
                            )
                        });
                        match resolution {
                            Ok(objects) => objects,
                            // A proved source reports the resolution reading;
                            // otherwise the ordinary reading's diagnostic
                            // stands.
                            Err(resolution) if source_numeric_reads => return Err(resolution),
                            Err(_) => return Err(failure),
                        }
                    }
                };
                exclude_source = collection.exclude_source;
                objects = Some(collection);
                DestroyCollectionState::PermanentDomain
            }
            DestroyCollectionState::PermanentDomain => {
                cursor.enter("destroy.collection.permanent-domain");
                let query = objects
                    .as_ref()
                    .ok_or_else(|| cursor.fail("a populated object collection"))?;
                cursor.require(
                    query.denotes_battlefield_permanents(),
                    "a collection explicitly anchored in the battlefield-permanent domain",
                )?;
                DestroyCollectionState::Complete
            }
            DestroyCollectionState::Complete => {
                cursor.enter("destroy.collection.complete");
                return Ok(DestroyPermanentCollectionEffectNode {
                    objects: cursor.require_value(objects, "a permanent object collection")?,
                    exclude_source,
                    cannot_regenerate: false,
                });
            }
        };
    }
}

#[cfg(test)]
#[path = "destroy_collection_tests.rs"]
mod tests;
