use crate::{ActionSelection, DecisionChoice, EngineDecisionRequest, EngineError, GameState};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// A player's answer to a priority decision whose options were not listed.
#[derive(Clone, Debug, PartialEq)]
pub enum PriorityProposal {
    /// Passes priority.
    Pass,
    /// Asks for the legal actions of one source object.
    Open(String),
    /// Asks for the legal actions of one source object that agree with the
    /// choices stated.
    Narrow(String, Box<ActionSelection>),
    /// Plays one source object with the choices stated. The engine checks
    /// them against the rules and applies the action; what is left open (how
    /// the mana is paid) is completed as in the list.
    Submit(String, Box<ActionSelection>),
    /// Puts back the opened source without playing it. Nothing happened.
    Close,
    /// Takes an action the current round offers, and says how its mana is
    /// paid. Asked back only when the payment matters.
    Pay(PaymentProposal),
    /// Chooses an action the current round offers, by id.
    Choose(String),
    /// Asks for every legal action, as for a player that does not propose.
    All,
    /// An answer that is none of the above; it is refused.
    Malformed,
}

/// How a player pays for an offered action.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentProposal {
    pub action_id: String,
    /// The mana abilities to activate, in order, by the ids of
    /// `OpenPayment::sources` (each read after the ones before it), with
    /// the permanents chosen when one taps others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// Pays now: what the steps leave is paid automatically.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
}

/// A mana ability that can pay part of the opened action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentSource {
    pub action_id: String,
    pub card_instance_id: String,
    pub label: String,
    pub mana: Vec<String>,
    /// The life activating it costs, by a payment or by damage.
    #[serde(skip_serializing_if = "is_zero")]
    pub life: i64,
    /// The permanents it costs.
    #[serde(skip_serializing_if = "is_none")]
    pub sacrificed: usize,
    /// The spell this mana pays cannot be countered.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uncounterable: bool,
    /// How many other permanents its cost taps, for the player to choose
    /// among `tappable` (Heritage Druid's three Elves). The step is then
    /// `action_id=first,second,third`.
    #[serde(skip_serializing_if = "is_none")]
    pub taps: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tappable: Vec<String>,
    /// The permanents tapped for its cost, once chosen.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tapped: Vec<String>,
}

/// Where the payment of an offered action stands. Nothing is activated in the
/// game before it is whole.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPayment {
    pub action_id: String,
    /// The whole mana cost, for a cast.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    /// What is left of that cost once `paid` is spent on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_left: Option<String>,
    /// The mana already there that pays part of it.
    pub paid: Vec<String>,
    /// The mana abilities chosen so far.
    pub steps: Vec<PaymentSource>,
    /// The ones that can pay part of what is left.
    pub sources: Vec<PaymentSource>,
    /// The permanents that would pay what is left automatically.
    pub automatic: Vec<String>,
    /// What each of them would make and tap, when one of them taps others.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub automatic_steps: Vec<PaymentSource>,
    /// The life that would pay Phyrexian mana then.
    #[serde(skip_serializing_if = "is_zero")]
    pub life: i64,
    /// Nothing is left to pay.
    #[serde(skip)]
    pub complete: bool,
    /// Another payment leaves the player something else.
    #[serde(skip)]
    pub matters: bool,
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

fn is_none(count: &usize) -> bool {
    *count == 0
}

/// An object the player can use now, whatever the choices it then takes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayableCard {
    pub card_instance_id: String,
    /// It only makes mana now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mana_only: bool,
    /// What casting it costs, every tax and reduction applied (CR 601.2f);
    /// an X, not announced yet, stays written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_cost: Option<String>,
}

/// A number the player still has to announce for the opened source.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenNumber {
    pub decision_id: String,
    /// The offered actions that ask for it, each shown at one of its values.
    pub action_ids: Vec<String>,
    /// The lowest number the rules allow, when it is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum: Option<i64>,
    /// The highest one, when the card itself bounds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum: Option<i64>,
}

/// The source a player opened, and how far its choices are made.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedCard {
    pub card_instance_id: String,
    #[serde(skip_serializing_if = "ActionSelection::is_empty")]
    pub choices: ActionSelection,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<OpenNumber>,
    /// The payment the player is asked for, once it chose its action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<OpenPayment>,
}

/// Why the engine refused a proposal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProposalRefusal {
    NoLegalAction,
    /// The source can be played, but not with the number announced.
    IllegalNumber,
    /// Not with the modes stated.
    IllegalModes,
    /// Not with the targets stated.
    IllegalTargets,
    /// Not with the other choices stated.
    IllegalChoice,
    ActionNotOffered,
    Malformed,
}

impl ProposalRefusal {
    pub fn name(self) -> &'static str {
        match self {
            Self::NoLegalAction => "noLegalAction",
            Self::IllegalNumber => "illegalNumber",
            Self::IllegalModes => "illegalModes",
            Self::IllegalTargets => "illegalTargets",
            Self::IllegalChoice => "illegalChoice",
            Self::ActionNotOffered => "actionNotOffered",
            Self::Malformed => "malformedProposal",
        }
    }
}

/// One round of a priority decision the player answers by proposing.
#[derive(Debug)]
pub struct PriorityProposalRequest<'a> {
    /// The decision, with only the options opened so far: the pass option and
    /// the legal actions of `opened_card_instance_id`.
    pub decision: &'a EngineDecisionRequest,
    /// 0 for the first round of the decision.
    pub round: usize,
    pub opened_card_instance_id: Option<&'a str>,
    /// For a player told its playable cards: those cards, and the one it
    /// opened (see `DecisionProvider::told_playable_cards`).
    pub playable: &'a [PlayableCard],
    pub opened: Option<&'a OpenedCard>,
    /// Why the previous round's proposal was refused, if it was.
    pub refusal: Option<ProposalRefusal>,
}

pub trait DecisionProvider {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError>;

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let Some((minimum, _)) = decision_number_bounds(request) else {
            return Err(EngineError::new(format!(
                "decision {} is not a number selection",
                request.id
            )));
        };
        Ok(minimum)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let option_index = self.choose(state, request)?;
        let action = request.options.get(option_index).ok_or_else(|| {
            EngineError::new(format!(
                "decision provider selected invalid option {option_index} for {}",
                request.id
            ))
        })?;
        let decision_id = match request.choice.as_ref() {
            Some(DecisionChoice::CardSelection { decision_id, .. })
            | Some(DecisionChoice::CardOrder { decision_id, .. }) => decision_id,
            _ => {
                return Err(EngineError::new(format!(
                    "decision {} is not a card selection",
                    request.id
                )));
            }
        };
        action
            .decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .ok_or_else(|| {
                EngineError::new(format!(
                    "decision option {} has no card selection for {decision_id}",
                    action.id
                ))
            })
    }

    fn choose_card_name(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        let option_index = self.choose(state, request)?;
        let action = request.options.get(option_index).ok_or_else(|| {
            EngineError::new(format!(
                "decision provider selected invalid option {option_index} for {}",
                request.id
            ))
        })?;
        let decision_id = match request.choice.as_ref() {
            Some(DecisionChoice::CardNameSelection { decision_id, .. }) => decision_id,
            _ => {
                return Err(EngineError::new(format!(
                    "decision {} is not a card-name selection",
                    request.id
                )));
            }
        };
        action
            .decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .and_then(|values| values.first())
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| {
                EngineError::new(format!(
                    "decision option {} has no card name for {decision_id}",
                    action.id
                ))
            })
    }

    /// Whether the player answers priority decisions by proposing
    /// (`propose_priority_action`) instead of choosing from every legal
    /// action.
    fn proposes_priority_actions(&self, _player_id: &str) -> bool {
        false
    }

    /// Whether a proposing player states whole actions (`Submit`): the engine
    /// then never lists its actions as a fallback, and passes for it once its
    /// proposals are used up.
    fn submits_priority_actions(&self, _player_id: &str) -> bool {
        false
    }

    /// Whether the player is told which cards it can use, and nothing of how,
    /// until it opens one. Such a player answers by proposing, as often as it
    /// likes, and an opened card asks one thing at a time: a number is
    /// announced before what depends on it is listed.
    fn told_playable_cards(&self, _player_id: &str) -> bool {
        false
    }

    /// One round of a priority decision without a full list. After `Pass`,
    /// `Choose` with an offered action, or a legal `Submit` (whose action is
    /// then the only option besides the pass), the engine calls `choose` with the
    /// same decision id and options for the record: it must return that same
    /// answer. After `All`, or too many refusals, it calls `choose` with every
    /// legal action.
    fn propose_priority_action(
        &mut self,
        _state: &GameState,
        _request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        Ok(PriorityProposal::All)
    }

    fn requests_explicit_priority_pass(&self, _player_id: &str) -> bool {
        false
    }

    fn allows_combat_declaration_revisions(&self, _player_id: &str) -> bool {
        false
    }

    fn observe_turn_completed(&mut self, _state: &GameState) {}

    fn is_cancelled(&self) -> bool {
        false
    }

    /// When true, hidden random outcomes (draws, random selections) are
    /// published as `DecisionKind::Chance` requests instead of being drawn
    /// from the engine's random generator.
    fn imposes_chance(&self) -> bool {
        false
    }

    fn begin_loop_shortcut(
        &mut self,
        _player_id: &str,
        _action_id: &str,
        _additional_iterations: usize,
    ) {
    }

    fn begin_loop_iteration(&mut self, _player_id: &str, _action_id: &str) {}

    /// Whether the player's last answer inside a repeated action is repeated
    /// (option 0) or asked again in every iteration (option 1). A player that
    /// does not say so repeats nothing. A repeated answer still comes back to
    /// the player once the decision offers something new.
    fn choose_loop_shortcut_policy(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(1)
    }
}

/// Lets a borrowed provider (including `&mut dyn DecisionProvider`) be passed
/// where an owned provider is expected. Every method forwards so overridden
/// defaults keep their behaviour.
impl<T: DecisionProvider + ?Sized> DecisionProvider for &mut T {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (**self).choose(state, request)
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        (**self).choose_number(state, request)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        (**self).choose_card_instance_ids(state, request)
    }

    fn choose_card_name(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        (**self).choose_card_name(state, request)
    }

    fn proposes_priority_actions(&self, player_id: &str) -> bool {
        (**self).proposes_priority_actions(player_id)
    }

    fn submits_priority_actions(&self, player_id: &str) -> bool {
        (**self).submits_priority_actions(player_id)
    }

    fn told_playable_cards(&self, player_id: &str) -> bool {
        (**self).told_playable_cards(player_id)
    }

    fn propose_priority_action(
        &mut self,
        state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        (**self).propose_priority_action(state, request)
    }

    fn requests_explicit_priority_pass(&self, player_id: &str) -> bool {
        (**self).requests_explicit_priority_pass(player_id)
    }

    fn allows_combat_declaration_revisions(&self, player_id: &str) -> bool {
        (**self).allows_combat_declaration_revisions(player_id)
    }

    fn observe_turn_completed(&mut self, state: &GameState) {
        (**self).observe_turn_completed(state)
    }

    fn is_cancelled(&self) -> bool {
        (**self).is_cancelled()
    }

    fn imposes_chance(&self) -> bool {
        (**self).imposes_chance()
    }

    fn begin_loop_shortcut(
        &mut self,
        player_id: &str,
        action_id: &str,
        additional_iterations: usize,
    ) {
        (**self).begin_loop_shortcut(player_id, action_id, additional_iterations)
    }

    fn begin_loop_iteration(&mut self, player_id: &str, action_id: &str) {
        (**self).begin_loop_iteration(player_id, action_id)
    }

    fn choose_loop_shortcut_policy(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (**self).choose_loop_shortcut_policy(state, request)
    }
}

pub fn decision_number_bounds(request: &EngineDecisionRequest) -> Option<(i32, i32)> {
    match request.choice.as_ref()? {
        DecisionChoice::NumberSelection {
            minimum, maximum, ..
        } if maximum >= minimum => Some((*minimum, *maximum)),
        _ => None,
    }
}

pub fn validate_decision_card_instance_ids(
    request: &EngineDecisionRequest,
    selected: &[String],
) -> Result<(), EngineError> {
    let (candidates, minimum, maximum, ordered) = match request.choice.as_ref() {
        Some(DecisionChoice::CardSelection {
            candidate_card_instance_ids,
            minimum,
            maximum,
            ..
        }) => (candidate_card_instance_ids, *minimum, *maximum, false),
        Some(DecisionChoice::CardOrder {
            card_instance_ids, ..
        }) => (
            card_instance_ids,
            card_instance_ids.len(),
            card_instance_ids.len(),
            true,
        ),
        _ => {
            return Err(EngineError::new(format!(
                "decision {} is not a card selection",
                request.id
            )));
        }
    };
    if selected.len() < minimum || selected.len() > maximum {
        return Err(EngineError::new(format!(
            "decision {} requires {minimum}..={maximum} cards, received {}",
            request.id,
            selected.len()
        )));
    }
    let unique = selected.iter().collect::<BTreeSet<_>>();
    if unique.len() != selected.len() {
        return Err(EngineError::new(format!(
            "decision {} contains duplicate cards",
            request.id
        )));
    }
    if selected
        .iter()
        .any(|instance_id| !candidates.contains(instance_id))
    {
        return Err(EngineError::new(format!(
            "decision {} contains a card outside its candidates",
            request.id
        )));
    }
    if ordered && selected.len() != candidates.len() {
        return Err(EngineError::new(format!(
            "decision {} must order every candidate card",
            request.id
        )));
    }
    if let Some(DecisionChoice::CardSelection {
        set_constraints, ..
    }) = request.choice.as_ref()
        && let Some(broken) = set_constraints
            .iter()
            .find(|constraint| !constraint.admits(selected))
    {
        return Err(EngineError::new(format!(
            "decision {} refuses this selection: {broken}",
            request.id
        )));
    }
    Ok(())
}
