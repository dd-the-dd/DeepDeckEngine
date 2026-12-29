//! Constraints over a whole card selection (CR 608.2d): `with different
//! names`, `with total mana value 6 or less`, `of different colors`. No one
//! candidate breaks them, so a client that only sees the candidates cannot
//! tell which sets are legal. The decision therefore states each constraint
//! with the value it reads for every candidate: a player or an agent can
//! choose a legal set, and an illegal answer is refused as it arrives,
//! before it reaches the resolving effect.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// One constraint of a card selection. `values` maps a candidate to what the
/// constraint reads for it; a candidate without one (a `*` power off the
/// battlefield) cannot be part of a constrained set.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SelectionConstraint {
    /// No two selected cards have the same value.
    DistinctValues {
        property: String,
        values: BTreeMap<String, String>,
    },
    /// Every selected card has the same value.
    EqualValues {
        property: String,
        values: BTreeMap<String, String>,
    },
    TotalAtMost {
        property: String,
        value: i32,
        values: BTreeMap<String, i32>,
    },
    TotalAtLeast {
        property: String,
        value: i32,
        values: BTreeMap<String, i32>,
    },
    /// One value is common to every selected card.
    SharedValue {
        property: String,
        /// A set of zero or one card has nothing to share.
        only_between_cards: bool,
        values: BTreeMap<String, Vec<String>>,
    },
    /// Each selected card can be given a value of its own, all different
    /// (`a card of each color`).
    OneValueEach {
        property: String,
        values: BTreeMap<String, Vec<String>>,
    },
    /// The selected cards have at least this many different values together.
    DistinctValueCountAtLeast {
        property: String,
        value: i32,
        values: BTreeMap<String, Vec<String>>,
    },
}

impl SelectionConstraint {
    /// Whether the selected cards satisfy the constraint as a set.
    #[must_use]
    pub fn admits(&self, selected: &[String]) -> bool {
        match self {
            Self::DistinctValues { values, .. } => read(values, selected).is_some_and(|values| {
                values.iter().collect::<BTreeSet<_>>().len() == selected.len()
            }),
            Self::EqualValues { values, .. } => read(values, selected)
                .is_some_and(|values| values.windows(2).all(|pair| pair[0] == pair[1])),
            Self::TotalAtMost { value, values, .. } => {
                total(values, selected).is_some_and(|total| total <= i64::from(*value))
            }
            Self::TotalAtLeast { value, values, .. } => {
                total(values, selected).is_some_and(|total| total >= i64::from(*value))
            }
            Self::SharedValue {
                only_between_cards,
                values,
                ..
            } => {
                (*only_between_cards && selected.len() < 2)
                    || read(values, selected).is_some_and(|members| {
                        members.split_first().is_some_and(|(first, rest)| {
                            first
                                .iter()
                                .any(|value| rest.iter().all(|other| other.contains(value)))
                        })
                    })
            }
            Self::OneValueEach { values, .. } => read(values, selected)
                .is_some_and(|members| one_value_each(&members, &mut BTreeSet::new())),
            Self::DistinctValueCountAtLeast { value, values, .. } => read(values, selected)
                .is_some_and(|members| {
                    let distinct = members.into_iter().flatten().collect::<BTreeSet<_>>();
                    i32::try_from(distinct.len()).is_ok_and(|count| count >= *value)
                }),
        }
    }

    /// Whether adding cards to `selected` may still give a legal set. An
    /// enumeration of the legal sets stops at the first card that breaks a
    /// constraint no further card can mend.
    #[must_use]
    pub fn may_be_completed(&self, selected: &[String]) -> bool {
        match self {
            Self::TotalAtLeast { .. } | Self::DistinctValueCountAtLeast { .. } => true,
            // A negative power lowers the total.
            Self::TotalAtMost { values, .. } => {
                values.values().any(|value| *value < 0) || self.admits(selected)
            }
            Self::SharedValue { .. } => selected.is_empty() || self.admits(selected),
            Self::DistinctValues { .. } | Self::EqualValues { .. } | Self::OneValueEach { .. } => {
                self.admits(selected)
            }
        }
    }
}

impl std::fmt::Display for SelectionConstraint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DistinctValues { property, .. } => {
                write!(formatter, "the cards must differ in {property}")
            }
            Self::EqualValues { property, .. } => {
                write!(formatter, "the cards must have the same {property}")
            }
            Self::TotalAtMost {
                property, value, ..
            } => write!(formatter, "their total {property} must be at most {value}"),
            Self::TotalAtLeast {
                property, value, ..
            } => write!(formatter, "their total {property} must be at least {value}"),
            Self::SharedValue { property, .. } => {
                write!(formatter, "the cards must share a {property}")
            }
            Self::OneValueEach { property, .. } => {
                write!(formatter, "each card needs a {property} of its own")
            }
            Self::DistinctValueCountAtLeast {
                property, value, ..
            } => write!(
                formatter,
                "the cards must have at least {value} different values of {property}"
            ),
        }
    }
}

fn read<'a, T>(values: &'a BTreeMap<String, T>, selected: &[String]) -> Option<Vec<&'a T>> {
    selected.iter().map(|id| values.get(id)).collect()
}

fn total(values: &BTreeMap<String, i32>, selected: &[String]) -> Option<i64> {
    read(values, selected).map(|values| values.into_iter().copied().map(i64::from).sum())
}

fn one_value_each<'a>(members: &[&'a Vec<String>], used: &mut BTreeSet<&'a String>) -> bool {
    let Some((first, rest)) = members.split_first() else {
        return true;
    };
    first.iter().any(|value| {
        if !used.insert(value) {
            return false;
        }
        let matched = one_value_each(rest, used);
        used.remove(value);
        matched
    })
}

#[cfg(test)]
#[path = "selection_constraint_tests.rs"]
mod tests;
