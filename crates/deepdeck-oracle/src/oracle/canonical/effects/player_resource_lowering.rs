//! Lowering of the player resource cells (`player_resource_action.rs`). Each
//! cell is one primitive of the runtime's player-choice domain
//! (`effect_domains/player_choices.rs`); the acting player is the lowered
//! player subject and a performer is put on the primitive by the sequence.
use super::super::*;

/// One resource cell of `player`, or the expected grammar when the cell
/// needs a player form the subject does not provide.
pub(in crate::oracle::canonical) fn lower_player_resource_action(
    action: &PlayerResourceAction,
    player: Value,
) -> Result<Value, &'static str> {
    Ok(match action {
        // CR 106.4: the player's mana pool empties now.
        PlayerResourceAction::LoseUnspentMana => {
            json!({ "kind": "loseUnspentMana", "player": player })
        }
        // CR 122.1: every counter of the kind leaves the player.
        PlayerResourceAction::LoseAllCounters(counter) => json!({
            "kind": "removeAllPlayerCounters",
            "player": player,
            "counter": counter.as_str(),
        }),
        // CR 701.12c: the other party is the instruction's controller, whom
        // a performer replaces at runtime.
        PlayerResourceAction::ExchangeLifeTotalsWithController => json!({
            "kind": "exchangeLifeTotals",
            "player": player,
            "partner": controller(),
        }),
        // CR 701.12c: the two members of the subject's declared pair; a
        // slot of several selections names each member `{id}:{index}`.
        PlayerResourceAction::ExchangeLifeTotalsWithinDeclaredPair => {
            let id = (player["kind"].as_str() == Some("chosenTarget"))
                .then(|| player["id"].as_str())
                .flatten()
                .filter(|id| !id.is_empty())
                .ok_or("the declared target pair of a reciprocal exchange")?;
            json!({
                "kind": "exchangeLifeTotals",
                "player": chosen_target(&format!("{id}:0")),
                "partner": chosen_target(&format!("{id}:1")),
            })
        }
        // CR 701.12g: the source's characteristic and the player's life.
        PlayerResourceAction::ExchangeLifeTotalWithSourceStat(stat) => json!({
            "kind": "exchangeLifeTotalWithStat",
            "player": player,
            "object": { "kind": "self" },
            "stat": stat.ir_name(),
        }),
    })
}
