//! Amounts read of the players: the colors of a commander's identity (CR 903.4), how many players did what an effect asked
//! of each ("for each opponent who drew a card this way", CR 608.2c), and an X paid with counters a player has (CR 107.3a).

use super::core::Builder;
use super::tools::tok;
use crate::cards::card_fields::symbols;
use crate::cards::graph::other;
use crate::cards::readers::{X_DECISION, controller_of_self, number, walk_effects};
use crate::{Expr, Ir, Set, Sym, constant, least, sym};

const COLORS: [&str; 5] = ["W", "U", "B", "R", "G"];

/// Whether an ability is activated by paying X of the counters its player has ("Pay X {E}").
pub fn pays_x_counters(rule: &Ir) -> bool {
    rule.kind() == "activatedAbility"
        && rule.get("costs").items().iter().any(|cost| {
            cost.kind() == "payPlayerCounters"
                && cost.get("count").kind() == "decisionResult"
                && cost.get("count").get("decisionId").text() == X_DECISION
        })
}
pub fn has_x_counters(definition: &Ir) -> bool {
    definition.get("rules").items().iter().any(pays_x_counters)
}

/// The colors the Engine counts of a commander: those of its mana cost, its color indicator and its marked identity.
fn identity(definition: &Ir) -> Set<Sym> {
    let cost = definition.get("manaCost").py_str();
    let mut found: Set<Sym> = symbols(&cost)
        .into_iter()
        .flat_map(|symbol| symbol.split('/'))
        .filter(|part| COLORS.contains(part))
        .map(Sym::from)
        .collect();
    for rule in definition.get("rules").items() {
        let marked = (rule.kind() == "rulesMarker").then(|| rule.get("colorIdentity"));
        let told = std::iter::once(rule.get("colorIndicator")).chain(marked);
        found.extend(
            told.flat_map(|colors| colors.items())
                .map(|color| Sym::from(color.py_str()))
                .filter(|color| COLORS.contains(&color.as_str())),
        );
    }
    found
}
fn is_commander(definition: &Ir) -> bool {
    definition.get("isCommander").truthy()
        || definition
            .get("rules")
            .items()
            .iter()
            .any(|rule| rule.kind() == "rulesMarker" && rule.get("text").text() == "Commander")
}

impl Builder {
    /// `quantity`, of those this file reads.
    pub fn player_amount(&mut self, quantity: &Ir, side: Sym) -> Option<Expr> {
        match quantity.kind() {
            "commanderColorIdentityCount" => {
                let q = if controller_of_self(quantity.get("player")) {
                    side
                } else {
                    return None;
                };
                let mut commanders = self.cards_of(q);
                commanders.retain(|(_, definition)| is_commander(definition));
                if commanders.is_empty() {
                    return None; // no list says who the commander is: told as not read (a colorless one counts 0)
                }
                let colors: Set<Sym> = commanders.iter().flat_map(|(_, d)| identity(d)).collect();
                Some(constant(colors.len() as f64))
            }
            "totalRecordedMemberValue" => self.opponent_draws(quantity.get("record"), side),
            _ => None,
        }
    }

    /// The opponents that drew a card as the ability asked each to: the other player, if a card is left to draw. None when
    /// something else may keep them from drawing, or replace the draw (CR 614.11, 702.52).
    fn opponent_draws(&self, record: &Ir, side: Sym) -> Option<Expr> {
        let (owner, name) = self.scope?;
        let card = self.card_def(owner, name);
        let nodes = walk_effects(card.get("rules"));
        let records = |each: &Ir| {
            let held = each.get("recordMemberValues").items().iter();
            held.filter(|r| r.get("as") == record).cloned().next()
        };
        let mut loops = nodes.iter().filter(|each| each.kind() == "forEachPlayer");
        let (each, value) = loops.find_map(|each| Some((each, records(each)?)))?;
        let players = each.get("players");
        let [draw] = each.get("effects").items() else {
            return None;
        };
        let count = |n: &Ir| (n.kind() == "integer").then(|| number(n.get("value")));
        let drawer = draw.get("player");
        let [most, drawn] = value.get("value").get("operands").items() else {
            return None;
        };
        if players.kind() != "opponentsOf"
            || !controller_of_self(players.get("player"))
            || draw.kind() != "drawCards"
            || drawer.kind() != "boundValue"
            || drawer.get("id") != each.get("bind")
            || value.get("value").kind() != "minimum"
            || drawn.kind() != "countObjects"
            || drawn.get("objects").get("binding") != draw.get("bind")
            || draw.get("bind").is_null()
        {
            return None;
        }
        let asked = count(most)?.min(count(draw.get("count"))?);
        let changes = |rule: &Ir| {
            let of_draws = |node: &Ir| {
                matches!(
                    node.kind(),
                    "replaceDraw"
                        | "drawLimitPerTurn"
                        | "prohibitDraw"
                        | "increaseDrawReplacementCount"
                        | "dredge"
                )
            };
            let replaced = rule.kind() == "replacementEffect"
                && rule.get("event").repr().to_lowercase().contains("draw");
            replaced || walk_effects(rule).iter().any(of_draws)
        };
        let kept = self.net.players.iter().any(|q| {
            let cards = self.cards_of(*q);
            let mut rules = cards.iter().flat_map(|(_, d)| d.get("rules").items());
            rules.any(changes)
        });
        (!kept).then(|| least(constant(asked), tok(sym!("lib:{}", other(side)))))
    }
}
