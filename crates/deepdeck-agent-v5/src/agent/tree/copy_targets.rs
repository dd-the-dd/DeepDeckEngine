//! "You may choose new targets for the copy" (storm, replicate, Twincast on a spell of mine): the net has each copy do what the
//! spell copied does, so the copy keeps its target. The Engine asks it as one option among the legal targets.

use super::V5;
use crate::agent::decision::{Decision, text};
use crate::agent::value::TreeAgent;
use deepdeck_net::{Ir, Sym, ir, sym};

const ASKED: &str = "chooseOption:";

/// A target as the Engine names it among the options of a new target (`choose_stack_target`).
fn option_name(target: &Ir) -> Option<Sym> {
    [
        ("player", "playerId"),
        ("permanent", "instanceId"),
        ("card", "instanceId"),
        ("stackObject", "stackId"),
    ]
    .into_iter()
    .find_map(|(kind, id)| {
        let id = target.get(kind).get(id).sym()?;
        let kind = if kind == "stackObject" { "stack" } else { kind };
        Some(sym!("{kind}:{id}"))
    })
}

impl TreeAgent {
    /// The target the copy of a spell of mine has already. None for any other question, when that target is no longer legal, and
    /// when the options do not say which of the copy's targets is asked.
    pub(super) fn copy_target(&self, decision: &Decision) -> Option<Ir> {
        let asked = text(decision.choice().get("decisionId"));
        let (stack_id, _) = asked.as_str().strip_prefix(ASKED)?.rsplit_once(':')?;
        let stack = decision.game.stack();
        let copy = stack
            .into_iter()
            .find(|item| text(item.get("id")) == *stack_id)?;
        let card = copy.get("card");
        // (of the opponent's spell, the target is the one it chose)
        let mine = [copy.get("controller"), card.get("owner")]
            .into_iter()
            .all(|player| text(player) == decision.player_id);
        if !mine || !card.get("flags").get("isSpellCopy").truthy() {
            return None;
        }
        let kept: Vec<Sym> = copy
            .get("targets")
            .entries()
            .iter()
            .filter_map(|(_, target)| option_name(target))
            .collect();
        let actions = decision.actions();
        let mut same = actions.iter().filter(|action| {
            let chosen = action.decisions().get(asked.as_str()).items();
            matches!(chosen, [only] if only.sym().is_some_and(|only| kept.contains(&only)))
        });
        let (keeps, None) = (same.next()?, same.next()) else {
            return None;
        };
        self.count("copyTarget.kept");
        self.say(
            decision,
            keeps.label(),
            "The copy keeps the target of the spell copied, as the plan has it.".into(),
            ir!({"model": V5}),
        );
        Some(decision.choose(keeps))
    }
}
