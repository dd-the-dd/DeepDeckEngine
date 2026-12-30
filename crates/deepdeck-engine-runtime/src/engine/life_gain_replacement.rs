//! Static life-gain replacements (CR 614.1a): `replaceLifeGain` gives the
//! affected player's life-gain event a new amount computed from the event's
//! quantity. Each program applies once to one event (CR 614.5). When their
//! order changes the result, the player who gains the life chooses which one
//! applies next (CR 616.1); without a chooser that is an explicit error, never
//! an arbitrary order. An order that changes nothing is not asked.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::quantity_replacement::{OptionalQuantityProvider, QuantityExpression};
use super::replacement_pipeline::ReplacementChoiceOption;
use super::{CardInstance, EngineError, GameEngine, integer_value, value_kind};

/// Beyond this many positions the amounts each answer leads to are not told
/// with the question. The question itself, and its answers, are the same.
const MOST_POSITIONS_TOLD: usize = 4096;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LifeGainPattern {
    player: Value,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LifeGainProgram {
    kind: String,
    event: LifeGainPattern,
    quantity: QuantityExpression,
}

fn player_relation_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("eachPlayer") => true,
        Some("controllerOf") => value_kind(&reference["object"]) == Some("self"),
        Some("opponentsOf") => player_relation_supported(&reference["player"]),
        _ => false,
    }
}

fn parse_program(modifier: &Value) -> Option<LifeGainProgram> {
    let program: LifeGainProgram = serde_json::from_value(modifier.clone()).ok()?;
    (program.kind == "replaceLifeGain" && player_relation_supported(&program.event.player))
        .then_some(program)
}

/// Engine coverage of one `replaceLifeGain` modifier.
pub(super) fn life_gain_replacement_modifier_supported(modifier: &Value) -> bool {
    parse_program(modifier).is_some()
}

fn relation_matches(reference: &Value, source: &CardInstance, player_id: &str) -> bool {
    match value_kind(reference) {
        Some("eachPlayer") => true,
        Some("controllerOf") => source.controller == player_id,
        Some("opponentsOf") => !relation_matches(&reference["player"], source, player_id),
        _ => false,
    }
}

/// One replacement in force for the player who gains life.
struct ActiveProgram {
    id: String,
    source_id: String,
    source_name: String,
    quantity: QuantityExpression,
}

/// The final amounts the programs left can come to, in every order. Equal
/// programs are interchangeable, and what is left to apply to an amount is
/// read once: any number of doublers is one path, not a factorial of them.
#[derive(Default)]
struct Reach {
    seen: BTreeSet<(Vec<bool>, i32)>,
    amounts: BTreeSet<i32>,
}

impl Reach {
    /// `goes_on` is asked before each new position.
    fn visit(
        &mut self,
        programs: &[ActiveProgram],
        used: &mut Vec<bool>,
        amount: i32,
        goes_on: &dyn Fn(&Self) -> bool,
    ) -> Result<(), EngineError> {
        if !goes_on(self) || !self.seen.insert((used.clone(), amount)) {
            return Ok(());
        }
        let left = (0..programs.len())
            .filter(|index| !used[*index])
            .collect::<Vec<_>>();
        if left.is_empty() || amount <= 0 {
            self.amounts.insert(amount);
            return Ok(());
        }
        for (rank, index) in left.iter().enumerate() {
            let quantity = &programs[*index].quantity;
            if left[..rank]
                .iter()
                .any(|other| programs[*other].quantity == *quantity)
            {
                continue;
            }
            used[*index] = true;
            let next = quantity.evaluate(amount)?.max(0);
            self.visit(programs, used, next, goes_on)?;
            used[*index] = false;
        }
        Ok(())
    }
}

impl GameEngine {
    fn active_life_gain_programs(
        &self,
        player_id: &str,
    ) -> Result<Vec<ActiveProgram>, EngineError> {
        let mut programs = Vec::new();
        for (ordinal, (source, modifier)) in
            self.battlefield_static_modifiers().into_iter().enumerate()
        {
            let quantity = match value_kind(&modifier) {
                Some("replaceLifeGain") => parse_program(&modifier)
                    .filter(|program| relation_matches(&program.event.player, &source, player_id))
                    .map(|program| program.quantity),
                Some("multiplyLifeGain") if source.controller == player_id => {
                    let factor = integer_value(&modifier["factor"])
                        .filter(|factor| *factor >= 1)
                        .ok_or_else(|| {
                            EngineError::new("life-gain multiplier has an invalid factor")
                        })?;
                    Some(QuantityExpression::Multiply {
                        left: Box::new(QuantityExpression::EventQuantity),
                        right: Box::new(QuantityExpression::Integer { value: factor }),
                    })
                }
                _ => None,
            };
            if let Some(quantity) = quantity {
                programs.push(ActiveProgram {
                    id: format!("{}:lifeGain:{ordinal}", source.instance_id),
                    source_id: source.instance_id,
                    source_name: source.definition.name.to_string(),
                    quantity,
                });
            }
        }
        Ok(programs)
    }

    /// The life-gain amount once every replacement has applied to it.
    pub(super) fn apply_life_gain_replacements(
        &self,
        player_id: &str,
        mut amount: i32,
        provider: &mut OptionalQuantityProvider<'_>,
    ) -> Result<i32, EngineError> {
        if amount <= 0 {
            return Ok(amount);
        }
        let programs = self.active_life_gain_programs(player_id)?;
        let mut used = vec![false; programs.len()];
        for step in 0..programs.len() {
            let mut reach = Reach::default();
            // (two amounts are enough to need an answer)
            reach.visit(&programs, &mut used, amount, &|reach| {
                reach.amounts.len() < 2
            })?;
            if reach.amounts.len() == 1 {
                return Ok(reach.amounts.pop_first().unwrap_or(amount));
            }
            let index = self.choose_life_gain_replacement(
                player_id, &programs, &mut used, amount, step, provider,
            )?;
            amount = programs[index].quantity.evaluate(amount)?.max(0);
            used[index] = true;
        }
        Ok(amount)
    }

    /// CR 616.1: the player who gains the life chooses what applies next.
    fn choose_life_gain_replacement(
        &self,
        player_id: &str,
        programs: &[ActiveProgram],
        used: &mut Vec<bool>,
        amount: i32,
        step: usize,
        provider: &mut OptionalQuantityProvider<'_>,
    ) -> Result<usize, EngineError> {
        if provider.0.is_none() {
            return Err(EngineError::new(
                "life-gain replacements whose order changes the result require the affected player's choice",
            ));
        }
        let left = (0..programs.len())
            .filter(|index| !used[*index])
            .collect::<Vec<_>>();
        let mut options = Vec::with_capacity(left.len());
        for index in &left {
            let program = &programs[*index];
            let mut reach = Reach::default();
            used[*index] = true;
            reach.visit(
                programs,
                used,
                program.quantity.evaluate(amount)?.max(0),
                &|reach| reach.seen.len() <= MOST_POSITIONS_TOLD,
            )?;
            used[*index] = false;
            options.push(ReplacementChoiceOption {
                id: &program.id,
                source_id: &program.source_id,
                source_name: &program.source_name,
                outcomes: (reach.seen.len() <= MOST_POSITIONS_TOLD).then(|| {
                    json!({
                        "event": "lifeGain",
                        "playerId": player_id,
                        "results": reach
                            .amounts
                            .iter()
                            .map(|amount| json!({ "amount": amount }))
                            .collect::<Vec<_>>(),
                    })
                }),
            });
        }
        let chosen = self.choose_replacement(
            player_id,
            "life-gain-replacement",
            "lifeGainReplacementId",
            step,
            &options,
            provider,
        )?;
        left.into_iter()
            .find(|index| programs[*index].id == chosen)
            .ok_or_else(|| EngineError::new("life-gain replacement choice has no matching program"))
    }
}
