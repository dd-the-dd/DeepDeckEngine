//! "Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt by that creature this
//! turn": the creature stays in the combat, blocked or not, untapped (CR 506.4), and until end of turn no combat damage
//! passes through it (CR 615.1a). It is then of a kind of its own (`STILLED`), which strikes nothing, is struck by nothing
//! and goes home untapped (`combat_moves`); the cleanup step gives it back the kind it was.

use super::core::Builder;
use super::counters::decisions_of;
use super::targets::{combat_zones, without_combat};
use super::tools::{one, tag, text_of, variant};
use crate::cards::graph::other;
use crate::cards::readers::controller_of_self;
use crate::kinds::{STILLED, UNKNOWN_KINDS};
use crate::{Ir, Kind, Sym, Transition, sym};
use std::sync::Arc;

/// Whose attackers may be the target, and which ones.
pub struct Stops {
    owners: Vec<Sym>,
    accepted: Ir,
}

/// What an ability of `side` stops, when it untaps one attacking creature and prevents the combat damage dealt to it and by
/// it. None for one that does only a part of it, or that prevents another damage.
pub fn stops(side: Sym, rule: &Ir) -> Option<Stops> {
    let effects = rule.get("effects").items();
    let mut untaps = effects.iter().filter(|e| e.kind() == "untapPermanent");
    let (Some(untap), None) = (untaps.next(), untaps.next()) else {
        return None;
    };
    let aimed = untap.get("permanent");
    if aimed.kind() != "chosenTarget" || untap.get("condition").truthy() {
        return None;
    }
    let shields = |e: &Ir| {
        e.kind() == "preventDamage"
            && e.get("amount").kind() == "all"
            && e.get("combatOnly").truthy()
            && e.get("recipientAlsoSource").truthy()
            && e.get("recipient").kind() == "chosenTarget"
            && e.get("recipient").get("id") == aimed.get("id")
            && e.get("duration").kind() == "untilEndOfCurrentTurn"
            && !["condition", "nextTimeOnly", "redirectTo", "rider"]
                .iter()
                .any(|key| e.get(key).truthy())
    };
    if !effects.iter().any(shields) {
        return None;
    }
    let decisions = decisions_of(rule);
    if decisions.len() != 1 {
        return None; // (it chooses something else too)
    }
    let candidates = decisions.get(&text_of(aimed.get("id")))?.get("candidates");
    let where_ = candidates.get("where");
    let zones = combat_zones(where_)?;
    if zones.len() != 1 || !zones.contains(&Sym::new("atk")) {
        return None;
    }
    let whose = candidates.get("controller");
    let owners = match whose.kind() {
        _ if !whose.truthy() => vec![side, other(side)],
        "opponent" | "opponentsOf" => vec![other(side)],
        _ if controller_of_self(whose) => vec![side],
        _ => return None,
    };
    Some(Stops {
        owners,
        accepted: without_combat(where_),
    })
}

impl Builder {
    /// One move per kind that may be attacking and per place an unblocked attacker is in (a blocked one: `blocked_grants`).
    /// None when no creature of the game may be the target (CR 602.2b).
    pub fn stopped_attackers(
        &mut self,
        base: &Transition,
        side: Sym,
        stops: &Stops,
    ) -> Vec<Transition> {
        let origin = Arc::new(base.clone());
        let mut out = vec![];
        for ((q, kind), info) in self.sorted_kinds() {
            if !stops.owners.contains(&q)
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || info.keywords.has(STILLED) // (stopped already: nothing more would happen)
                || info.keywords.has("cantAttack")
                || info.blank && !info.may_attack.unwrap_or(true)
                || !self.kind_accepts(
                    Some(&self.definition_of(q, kind, &info)),
                    &info,
                    &stops.accepted,
                )
            {
                continue;
            }
            let stilled = self.stilled_kind(q, kind, &info);
            let mine = if q == side { ":mine" } else { "" };
            for zone in ["atk", "struck", "done"] {
                let mut t = variant(
                    base,
                    sym!("{}@{kind}{}{mine}", base.id, tag(zone)),
                    sym!("{} -> {kind} (stopped)", base.label),
                );
                t.inputs.push((sym!("{zone}:{q}:{kind}"), one()));
                t.outputs.push((sym!("{zone}:{q}:{stilled}"), one()));
                t.tell("target", kind);
                t.tell("effect", "untapPermanent");
                t.tell("targetSide", q);
                t.tell("stopped", stilled);
                self.target_bases.insert(t.id, origin.clone());
                self.own_bases.shift_remove(&t.id);
                self.fresh_bases.push(t.id);
                out.push(t);
            }
        }
        out
    }

    /// The kind an attacker is until end of turn once stopped; one with no abilities still has none.
    fn stilled_kind(&mut self, q: Sym, kind: Sym, info: &Kind) -> Sym {
        let stilled = self.keyword_derived(q, kind, info, STILLED.into());
        if info.blank && stilled == sym!("{kind}+{STILLED}") {
            let held = &mut self.net.kinds_mut()[&(q, stilled)];
            (held.blank, held.may_attack, held.turn_of) = (true, info.may_attack, info.turn_of);
        }
        stilled
    }
}
