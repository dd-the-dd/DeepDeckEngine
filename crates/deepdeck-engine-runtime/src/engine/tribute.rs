//! Tribute (CR 702.104): a static ability that functions as its creature
//! enters the battlefield.
//!
//! `Tribute N`: the entering creature's controller chooses an opponent, who
//! may put N additional +1/+1 counters on it as it enters. The permanent
//! records whether they did; `if tribute wasn't paid` reads that record
//! (CR 702.104b).
use super::*;

/// The record of a paid tribute on the permanent it was paid for.
const TRIBUTE_PAID_FLAG: &str = "tributePaid";
const TRIBUTE_OPPONENT: &str = "tributeOpponent";
const TRIBUTE_PAID: &str = "tributePaid";

pub(super) fn tribute_ability_supported(value: &Value) -> bool {
    value_kind(value) == Some("tribute")
        && integer_value(&value["count"]).is_some_and(|count| count > 0)
}

impl GameEngine {
    /// Applies each tribute ability of an entering creature.
    pub(super) fn apply_tribute_entry(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        card.flags.remove(TRIBUTE_PAID_FLAG);
        let tributes = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && tribute_ability_supported(&rule["ability"])
            })
            .filter_map(|rule| integer_value(&rule["ability"]["count"]))
            .collect::<Vec<_>>();
        for count in tributes {
            let opponents = self
                .state
                .players
                .iter()
                .filter(|player| player.id != card.controller && !player.has_lost)
                .map(|player| player.id.clone())
                .collect::<Vec<_>>();
            if opponents.is_empty() {
                continue;
            }
            let chosen = self.choose_tribute_option(
                card,
                provider,
                &card.controller.clone(),
                TRIBUTE_OPPONENT,
                opponents
                    .into_iter()
                    .map(|id| (format!("{id} may pay tribute"), Value::String(id)))
                    .collect(),
            )?;
            let opponent = chosen
                .as_str()
                .ok_or_else(|| EngineError::new("the tribute opponent choice is missing"))?
                .to_string();
            let paid = self.choose_tribute_option(
                card,
                provider,
                &opponent,
                TRIBUTE_PAID,
                vec![
                    (
                        format!("Put {count} +1/+1 counters on {}", card.definition.name),
                        Value::Bool(true),
                    ),
                    ("Don't pay tribute".to_string(), Value::Bool(false)),
                ],
            )?;
            if paid.as_bool() == Some(true) {
                *card.counters.entry("+1/+1".to_string()).or_default() += count;
                card.flags.insert(TRIBUTE_PAID_FLAG.to_string(), true);
            }
        }
        Ok(())
    }

    /// One choice of `player_id` made as the creature enters.
    fn choose_tribute_option(
        &mut self,
        card: &CardInstance,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        decision_id: &str,
        options: Vec<(String, Value)>,
    ) -> Result<Value, EngineError> {
        let options = options
            .into_iter()
            .enumerate()
            .map(|(index, (label, value))| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label,
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(decision_id.to_string(), value)]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: player_id.to_string(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("the tribute choice is missing"))
    }
}
