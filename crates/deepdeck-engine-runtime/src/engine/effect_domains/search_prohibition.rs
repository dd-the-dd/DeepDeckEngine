//! `Players can't search libraries` (CR 701.23, 101.2): a static or
//! temporary `prohibitPlayerAction searchLibraries` forbids the search
//! itself. A search is one ordinary selection whose result the program
//! records with `recordLibrarySearch` (CR 701.23a); a prohibited searcher
//! finds nothing in a library, so a library-only selection is empty, a
//! selection that also reads other zones chooses among those zones only,
//! and no search is recorded.
//! The program's other instructions still happen: a `then shuffle` still
//! shuffles the library, a cost already paid stays paid (CR 101.2).
//!
//! `prohibitCausedAction searchOwnLibrary` (`Spells and abilities your
//! opponents control can't cause their controller to search their library`)
//! forbids the same search when the spell or ability performing it is
//! controlled by one of the named players, the searcher is that controller
//! and the library is their own. Its other searches are ordinary.
use super::super::*;

/// The player action a search prohibition names.
pub(in crate::engine) const SEARCH_LIBRARIES: &str = "searchLibraries";

impl GameEngine {
    /// The decision ids of the library searches of `effects` whose
    /// searcher is prohibited from searching now: each `recordLibrarySearch`
    /// names its searcher and the selection that found the cards.
    pub(in crate::engine) fn prohibited_library_search_choices(
        &self,
        effects: &[Value],
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> BTreeSet<String> {
        effects
            .iter()
            .filter(|effect| value_kind(effect) == Some("recordLibrarySearch"))
            .filter(|record| {
                self.resolve_player(&record["player"], stack_object, bindings)
                    .is_some_and(|player_id| {
                        self.player_action_prohibited(&player_id, SEARCH_LIBRARIES)
                            || (player_id == stack_object.controller
                                && self.caused_own_library_search_prohibited(&player_id)
                                && self.searches_library_of(
                                    &player_id,
                                    record,
                                    effects,
                                    stack_object,
                                    bindings,
                                ))
                    })
            })
            .flat_map(|record| searched_choice_ids(&record["cards"]))
            .map(ToOwned::to_owned)
            .collect()
    }

    /// Whether a static `prohibitCausedAction` forbids the spells and
    /// abilities `controller_id` controls to make them search their library.
    fn caused_own_library_search_prohibited(&self, controller_id: &str) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("prohibitCausedAction")
                    && modifier["action"].as_str() == Some("searchOwnLibrary")
                    && self.event_player_reference_matches(
                        &modifier["controllers"],
                        source,
                        controller_id,
                    )
            })
    }

    /// Whether a selection of the recorded search looks in the library of
    /// `player_id`.
    fn searches_library_of(
        &self,
        player_id: &str,
        record: &Value,
        effects: &[Value],
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> bool {
        let searched = searched_choice_ids(&record["cards"]);
        effects
            .iter()
            .filter(|effect| {
                value_kind(effect) == Some("chooseCards")
                    && effect["id"]
                        .as_str()
                        .is_some_and(|id| searched.contains(&id))
            })
            .flat_map(|choice| {
                let mut owners = Vec::new();
                library_owners(&choice["candidates"], &mut owners);
                library_owners(&choice["from"], &mut owners);
                owners
            })
            .any(|owner| {
                self.resolve_player(owner, stack_object, bindings)
                    .as_deref()
                    == Some(player_id)
            })
    }

    /// Executes one instruction of a program under its prohibited searches.
    /// A selection among the library alone finds no card; a selection among
    /// the library and other zones (`your graveyard and/or library`) still
    /// chooses among the other zones, since only the library search is
    /// forbidden (CR 701.23). The search's record is not made.
    pub(in crate::engine) fn prohibited_search_instruction(
        &mut self,
        effect: &Value,
        prohibited: &BTreeSet<String>,
        decisions: &mut BTreeMap<String, Value>,
    ) -> ProhibitedSearchInstruction {
        if prohibited.is_empty() {
            return ProhibitedSearchInstruction::Ordinary;
        }
        match value_kind(effect) {
            Some("chooseCards") => {
                let Some(id) = effect["id"].as_str().filter(|id| prohibited.contains(*id)) else {
                    return ProhibitedSearchInstruction::Ordinary;
                };
                let id = id.to_string();
                let narrowed = choice_without_library(effect);
                // A public-zone selection of the same search reads no library.
                if narrowed.as_ref() == Some(effect) {
                    return ProhibitedSearchInstruction::Ordinary;
                }
                self.record_event(
                    "librarySearchProhibited",
                    None,
                    None,
                    json!({ "decisionId": id }),
                );
                match narrowed {
                    Some(choice) => ProhibitedSearchInstruction::Replaced(choice),
                    None => {
                        decisions.insert(id, Value::Array(Vec::new()));
                        ProhibitedSearchInstruction::Skipped
                    }
                }
            }
            Some("recordLibrarySearch")
                if searched_choice_ids(&effect["cards"])
                    .iter()
                    .any(|id| prohibited.contains(*id)) =>
            {
                ProhibitedSearchInstruction::Skipped
            }
            _ => ProhibitedSearchInstruction::Ordinary,
        }
    }
}

/// How a program instruction runs under a search prohibition.
pub(in crate::engine) enum ProhibitedSearchInstruction {
    /// The ordinary executor runs the instruction unchanged.
    Ordinary,
    /// The instruction is done: an empty selection or an unmade record.
    Skipped,
    /// The selection runs among its zones other than the library.
    Replaced(Value),
}

/// The search selection restricted to its searched zones other than a
/// library, or `None` when the library is its only zone.
fn choice_without_library(choice: &Value) -> Option<Value> {
    if choice.get("candidates").is_some() || choice.get("from").is_none() {
        // The library-only candidate form (`cards` of one library).
        return None;
    }
    let mut choice = choice.clone();
    choice["from"] = cards_without_library(&choice["from"])?;
    for bound in ["minimum", "maximum"] {
        if value_kind(&choice[bound]) == Some("countObjects") {
            choice[bound]["objects"] = cards_without_library(&choice[bound]["objects"])
                .unwrap_or_else(|| json!({ "kind": "union", "sets": [] }));
        }
    }
    Some(choice)
}

/// A searched card set without its library members: a library zone's cards
/// are removed from a union, and the left side of a difference is narrowed.
/// `None` when nothing but a library remains.
fn cards_without_library(cards: &Value) -> Option<Value> {
    match value_kind(cards) {
        Some("cardsInZone") if value_kind(&cards["zone"]) == Some("library") => None,
        Some("union") => {
            let sets = cards["sets"]
                .as_array()?
                .iter()
                .filter_map(cards_without_library)
                .collect::<Vec<_>>();
            match sets.len() {
                0 => None,
                1 => sets.into_iter().next(),
                _ => Some(json!({ "kind": "union", "sets": sets })),
            }
        }
        Some("setDifference") => {
            let mut difference = cards.clone();
            difference["left"] = cards_without_library(&cards["left"])?;
            Some(difference)
        }
        _ => Some(cards.clone()),
    }
}

/// The player references of the library zones a searched card set names.
fn library_owners<'a>(cards: &'a Value, owners: &mut Vec<&'a Value>) {
    match cards {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("library")
                && let Some(player) = map.get("player")
            {
                owners.push(player);
                return;
            }
            for child in map.values() {
                library_owners(child, owners);
            }
        }
        Value::Array(items) => {
            for item in items {
                library_owners(item, owners);
            }
        }
        _ => {}
    }
}

/// The selections a search record reads: the found cards of one choice,
/// or the union of its slot choices and public-zone choice.
fn searched_choice_ids(cards: &Value) -> Vec<&str> {
    match value_kind(cards) {
        Some("decisionResult") => cards["decisionId"].as_str().into_iter().collect(),
        Some("union") => cards["sets"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(searched_choice_ids)
            .collect(),
        _ => Vec::new(),
    }
}
