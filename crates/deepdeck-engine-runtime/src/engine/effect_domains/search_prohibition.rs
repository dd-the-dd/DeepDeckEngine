//! `Players can't search libraries` (CR 701.23, 101.2): a static or
//! temporary `prohibitPlayerAction searchLibraries` forbids the search
//! itself. A search is one ordinary selection whose result the program
//! records with `recordLibrarySearch` (CR 701.23a); a prohibited searcher
//! finds nothing, so that selection is empty and no search is recorded.
//! The program's other instructions still happen: a `then shuffle` still
//! shuffles the library, a cost already paid stays paid (CR 101.2).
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
                    })
            })
            .filter_map(|record| searched_choice_id(&record["cards"]))
            .map(ToOwned::to_owned)
            .collect()
    }

    /// Executes one instruction of a program under its prohibited searches:
    /// the search's selection finds no card and its record is not made.
    /// `false` leaves the instruction to the ordinary executor.
    pub(in crate::engine) fn skip_prohibited_search_instruction(
        &mut self,
        effect: &Value,
        prohibited: &BTreeSet<String>,
        decisions: &mut BTreeMap<String, Value>,
    ) -> bool {
        if prohibited.is_empty() {
            return false;
        }
        match value_kind(effect) {
            Some("chooseCards") => {
                let Some(id) = effect["id"].as_str().filter(|id| prohibited.contains(*id)) else {
                    return false;
                };
                decisions.insert(id.to_string(), Value::Array(Vec::new()));
                self.record_event(
                    "librarySearchProhibited",
                    None,
                    None,
                    json!({ "decisionId": id }),
                );
                true
            }
            Some("recordLibrarySearch") => {
                searched_choice_id(&effect["cards"]).is_some_and(|id| prohibited.contains(id))
            }
            _ => false,
        }
    }
}

/// The selection a search record reads: the found cards of one choice.
fn searched_choice_id(cards: &Value) -> Option<&str> {
    (value_kind(cards) == Some("decisionResult"))
        .then(|| cards["decisionId"].as_str())
        .flatten()
}
