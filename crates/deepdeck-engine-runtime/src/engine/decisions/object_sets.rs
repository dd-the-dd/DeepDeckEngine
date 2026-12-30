//! The sets of objects a player may choose. Few of them: each is an option.
//! Too many to list: the question is a card selection, which any legal set
//! answers, and the answer is validated.

use super::super::*;

/// The sets given as options beside a card selection, for a player that can
/// only pick an option. They limit that list, never the answer.
const LISTED_BESIDE_A_SELECTION: usize = 64;

/// What a player may choose from, and what the chosen set satisfies.
#[derive(Clone)]
pub(in crate::engine) struct ObjectChoice {
    pub decision_id: String,
    pub candidates: Vec<String>,
    pub minimum: usize,
    pub maximum: usize,
    pub constraints: Vec<SelectionConstraint>,
    pub prompt: String,
}

/// The order the sets are listed in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum SetOrder {
    FewestFirst,
    MostFirst,
}

/// The sets a player may choose.
pub(in crate::engine) enum ObjectSets {
    /// Every one of them; none when no set is legal.
    Listed(Vec<Vec<String>>),
    /// Too many to be listed.
    Asked,
}

impl ObjectChoice {
    /// The candidates in an order whose first ones make the best total of
    /// their number, when one total is all the set must reach or not exceed.
    fn by_total(&self) -> Option<Vec<String>> {
        let [constraint] = self.constraints.as_slice() else {
            return None;
        };
        let (values, sign) = match constraint {
            SelectionConstraint::TotalAtLeast { values, .. } => (values, -1),
            SelectionConstraint::TotalAtMost { values, .. } => (values, 1),
            _ => return None,
        };
        let mut candidates = self
            .candidates
            .iter()
            .filter(|id| values.contains_key(*id))
            .cloned()
            .collect::<Vec<_>>();
        candidates.sort_by_key(|id| sign * i64::from(values[id]));
        Some(candidates)
    }

    fn admits(&self, selected: &[String]) -> bool {
        self.constraints
            .iter()
            .all(|constraint| constraint.admits(selected))
    }

    /// The question any legal set answers.
    pub(in crate::engine) fn selection(&self) -> DecisionChoice {
        DecisionChoice::CardSelection {
            decision_id: self.decision_id.clone(),
            candidate_card_instance_ids: self.candidates.clone(),
            minimum: self.minimum,
            maximum: self.maximum,
            prompt: self.prompt.clone(),
            set_constraints: self.constraints.clone(),
        }
    }

    pub(in crate::engine) fn from_selection(choice: DecisionChoice) -> Option<Self> {
        let DecisionChoice::CardSelection {
            decision_id,
            candidate_card_instance_ids: candidates,
            minimum,
            maximum,
            prompt,
            set_constraints: constraints,
        } = choice
        else {
            return None;
        };
        Some(Self {
            decision_id,
            candidates,
            minimum,
            maximum,
            constraints,
            prompt,
        })
    }

    /// The numbers of objects a set may have, and the candidates in the order
    /// a legal set is found first.
    fn sizes(&self, order: SetOrder) -> (Vec<usize>, Vec<String>) {
        let mut least = self.minimum;
        let mut candidates = self.candidates.clone();
        let maximum = self.maximum.min(candidates.len());
        if let Some(best) = self.by_total() {
            // The first `size` of them reach the total if any `size` do.
            let reached =
                (self.minimum..=maximum.min(best.len())).find(|size| self.admits(&best[..*size]));
            let Some(reached) = reached else {
                return (Vec::new(), best);
            };
            least = reached;
            candidates = best;
        }
        let mut sizes = (least..=maximum).collect::<Vec<_>>();
        if order == SetOrder::MostFirst {
            sizes.reverse();
        }
        (sizes, candidates)
    }

    /// A few legal sets.
    fn examples(&self, order: SetOrder) -> Vec<Vec<String>> {
        let (sizes, candidates) = self.sizes(order);
        let mut some = Vec::new();
        for size in sizes {
            let room = LISTED_BESIDE_A_SELECTION - some.len();
            if room == 0 {
                break;
            }
            some.extend(GameEngine::legal_selections(
                &candidates,
                size,
                room,
                &self.constraints,
            ));
        }
        // Taking nothing stays an option of a player that only picks one.
        if order == SetOrder::MostFirst && self.minimum == 0 && self.admits(&[]) {
            some.retain(|set| !set.is_empty());
            some.truncate(LISTED_BESIDE_A_SELECTION - 1);
            some.push(Vec::new());
        }
        some
    }

    /// The sets of this choice: listed when there are at most
    /// `MAX_DECLARATION_OPTIONS`, asked otherwise.
    pub(in crate::engine) fn sets(&self, order: SetOrder) -> ObjectSets {
        let mut every = Vec::new();
        for size in self.sizes(order).0 {
            let room = MAX_DECLARATION_OPTIONS - every.len();
            let (more, complete) = GameEngine::legal_selections_within(
                &self.candidates,
                size,
                room + 1,
                &self.constraints,
            );
            if !complete || more.len() > room {
                return if self.examples(order).is_empty() {
                    ObjectSets::Listed(Vec::new())
                } else {
                    ObjectSets::Asked
                };
            }
            every.extend(more);
        }
        ObjectSets::Listed(every)
    }
}

impl GameEngine {
    /// Asks for a set of objects, with a few of them as options. `request`
    /// comes without its choice and options; the answer is validated.
    pub(in crate::engine) fn ask_object_set(
        &self,
        mut request: EngineDecisionRequest,
        choice: &ObjectChoice,
        order: SetOrder,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<String>, EngineError> {
        request.options = choice
            .examples(order)
            .into_iter()
            .enumerate()
            .map(|(index, ids)| LegalAction {
                id: format!("{}:{index}", request.id),
                kind: ActionKind::ChooseResolution,
                player_id: request.player_id.clone(),
                label: if ids.is_empty() {
                    "Choose no cards".to_string()
                } else {
                    let names = ids.iter().map(|id| self.card_name_for_instance(id));
                    format!("Choose {}", names.collect::<Vec<_>>().join(", "))
                },
                card_instance_id: request.source_card_instance_id.clone(),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(choice.decision_id.clone(), json!(ids))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect();
        request.choice = Some(choice.selection());
        self.branching_decision_sequence
            .set(self.branching_decision_sequence.get().saturating_add(1));
        self.check_quantity_failure()?;
        let selected = provider
            .choose_card_instance_ids(&self.state, &self.state.addressed_request(&request))?;
        validate_decision_card_instance_ids(&request, &selected)?;
        Ok(selected)
    }
}
