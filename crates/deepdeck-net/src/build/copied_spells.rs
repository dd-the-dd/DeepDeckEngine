//! "When you next cast an instant or sorcery spell this turn, copy that spell X times" (CR 603.7, 707.10): the copies owed
//! wait in `nextCopied:side:card`, the next spell its filter accepts takes them all, and each does once more what the spell
//! does.
//!
//! Played only where doing it several times in one move comes to the same position: life and cards drawn, by numbers known as
//! the spell is cast, with nothing chosen but X. Said unread for any other spell: a copy may have other targets.

use super::core::Builder;
use super::tools::{text_of, tok};
use crate::cards::graph::other;
use crate::cards::readers::{X_DECISION, controller_of_self, keyword_abilities, number};
use crate::{Arcs, Ir, Marking, PetriNet, Sym, lin, sym};

/// The copies owed to the next spell. (Emptied with the turn: `step_pass`.)
pub const NEXT_COPIED: &str = "nextCopied:";

/// Which spells the effect waits for; None for one that does anything else than copy that spell X times.
pub fn copies_next(effect: &Ir) -> Option<&Ir> {
    let [copied] = effect.get("effects").items() else {
        return None;
    };
    let times = copied.get("times");
    (effect.kind() == "installDelayedSpellCastTrigger"
        && controller_of_self(effect.get("player"))
        && effect.get("duration").kind() == "untilEndOfCurrentTurn"
        && copied.kind() == "copyStackItem"
        && copied.get("object").kind() == "triggeringStackObject"
        && controller_of_self(copied.get("controller"))
        && times.kind() == "decisionResult"
        && times.get("decisionId").text() == X_DECISION)
        .then(|| effect.get("where"))
}

/// Life gained or lost, or cards drawn, whatever happened before: by one player, or by each opponent (CR 608.2f).
fn changes_a_player(effect: &Ir) -> bool {
    if effect.get("condition").truthy() {
        return false;
    }
    match effect.kind() {
        "gainLife" | "loseLife" | "drawCards" => true,
        "forEachPlayer" => {
            effect.get("players").kind() == "opponentsOf"
                && !effect.get("record").truthy()
                && effect.get("effects").items().iter().all(changes_a_player)
        }
        _ => false,
    }
}

/// Whether a copy of the spell does the same again: such effects only, no target, no keyword the copy would have too.
fn repeats(definition: &Ir) -> bool {
    let rules = definition.get("rules").items();
    let spell = |rule: &Ir| {
        let decisions = rule.get("declaration").get("decisions").items();
        !rule.get("condition").truthy()
            && decisions
                .iter()
                .all(|d| d.kind() == "chooseNumber" && d.get("id").text() == X_DECISION)
            && rule.get("effects").items().iter().all(changes_a_player)
    };
    rules.iter().any(|rule| rule.kind() == "spellAbility")
        && rules.iter().all(|rule| match rule.kind() {
            "spellAbility" => spell(rule),
            "keywordAbility" | "keywordAbilityGroup" => true,
            _ => false,
        })
        && keyword_abilities(definition)
            .iter()
            .all(|a| matches!(a.kind(), "flash" | "flashback" | "convoke"))
}

/// The arcs a copy adds, by their rank; None when a number is not known yet, or when two players may lose by them (which one
/// loses first would tell the games apart, CR 704.3).
fn effects_of(outputs: &Arcs) -> Option<Vec<usize>> {
    let (mut found, mut harmed) = (vec![], vec![]);
    for (at, (place, weight)) in outputs.iter().enumerate() {
        let Some((what, whose)) = place.as_str().split_once(':') else {
            continue;
        };
        if !matches!(what, "lifeGained" | "lifeLost" | "drawReq") {
            continue;
        }
        weight.constant().filter(|n| *n >= 0.0)?;
        if what != "lifeGained" && !harmed.contains(&whose) {
            harmed.push(whose);
        }
        found.push(at);
    }
    (harmed.len() < 2 && !found.is_empty()).then_some(found)
}

impl Builder {
    /// What the spell being cast installs: X copies owed.
    pub fn next_copies(&mut self, side: Sym, name: Sym, rule: &Ir) -> Arcs {
        let effects = rule.get("effects").items().iter();
        let owed = effects.filter(|e| copies_next(e).is_some()).count();
        if owed == 0 {
            return vec![];
        }
        let place = self.passing_place(sym!("{NEXT_COPIED}{side}:{name}"), side);
        vec![(place, tok(sym!("bound:chosen:{X_DECISION}"))); owed]
    }

    /// The casts that take the copies owed. Run once the casts are made and counted, before the moves that hold a spell on
    /// the stack are made of them.
    pub fn next_spells_copied(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                let place = sym!("{NEXT_COPIED}{side}:{name}");
                if !self.net.has(place) {
                    continue;
                }
                let waits: Vec<Ir> = (definition.get("rules").items().iter())
                    .flat_map(|rule| rule.get("effects").items())
                    .filter_map(copies_next)
                    .cloned()
                    .collect();
                let (mut unread, mut read) = (false, false);
                for t in self.net.transitions.all() {
                    let spell = self.card_of_move(&t);
                    if !t.is("cast")
                        || t.side != Some(side)
                        || !waits.iter().any(|w| self.matches(&spell, w))
                    {
                        continue;
                    }
                    let copied = Some(&spell)
                        .filter(|spell| repeats(spell))
                        .and_then(|_| effects_of(&t.outputs));
                    let t = self.at(t.id);
                    for at in copied.iter().flatten() {
                        let once = t.outputs[*at].1.constant().unwrap_or(0.0);
                        t.outputs[*at].1 = lin(once, [(once, place, false)], 0.0);
                    }
                    t.resets.push(place);
                    unread |= copied.is_none();
                    read |= copied.is_some();
                }
                self.now_reading(side, name, -1);
                if unread {
                    self.said("copyStackItem:nextSpell");
                }
                if read && self.life_watched() {
                    self.said("copyStackItem:nextSpell:eachLifeChange"); // (one change of life per copy)
                }
                if read && self.may_be_countered(side) {
                    self.said("copyStackItem:nextSpell:countered"); // (its copies would resolve alone)
                }
                self.reading = None;
            }
        }
    }

    /// Whether a card here triggers on a change of life, or replaces one.
    fn life_watched(&self) -> bool {
        self.any_node(&self.net.players, |n| {
            matches!(n.kind(), "lifeGained" | "lifeLost") || n.kind().starts_with("replaceLife")
        })
    }
    /// Whether the other player has something to counter a spell of `side`'s with.
    fn may_be_countered(&self, side: Sym) -> bool {
        self.any_node(&[other(side)], |n| {
            matches!(
                n.kind(),
                "counterSpell" | "counterStackObject" | "counterStackObjects"
            )
        })
    }
    fn any_node(&self, sides: &[Sym], test: impl Fn(&Ir) -> bool) -> bool {
        sides.iter().any(|side| {
            self.cards_of(*side)
                .iter()
                .any(|(_, card)| card.get("rules").walk().into_iter().any(&test))
        })
    }
}

/// The copies the Engine still owes a player for this delayed trigger: its X was fixed as the spell resolved.
pub fn copies_owed(net: &PetriNet, marking: &mut Marking, side: Sym, modifier: &Ir) {
    let name = text_of(modifier.get("sourceCard").get("definition").get("name"));
    let place = sym!("{NEXT_COPIED}{side}:{name}");
    if net.has(place) {
        for effect in modifier.get("effects").items() {
            let times = effect.get("times");
            let held = if times.is_map() {
                times.get("value")
            } else {
                times
            };
            marking.add(place, number(held));
        }
    }
}
