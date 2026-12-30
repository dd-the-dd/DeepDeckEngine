//! "Counter target spell. At the beginning of your next main phase, add an amount of {C} equal to that spell's mana value":
//! the mana a countered spell leaves its player (CR 603.7, 608.2h, 202.3e). The amount is fixed as the spell is countered; it
//! waits in `drained:side:card`, and the pass into the phase puts it in the trigger that adds it.
//!
//! The net has no stack: it does not know which spell is countered as it casts the counterspell. What the Engine says is owed
//! is read from its delayed trigger (`mana_owed`); the line that counters a spell adds nothing by itself, and stays said
//! unread (`delayed:`).

use super::core::Builder;
use super::tools::{one, some_in, text_of, tok};
use crate::cards::readers::{controller_of_self, number};
use crate::zones::{COLORS, SORCERY_STEPS, engine_step, phase_place};
use crate::{Ir, Marking, PetriNet, Sym, Transition, ir, sym};

const DRAINED: &str = "drained:";

/// (the main phases it waits for, the mana it adds) of a spell that counters a spell and then gives mana for its mana value;
/// None for any other rule.
fn drains(rule: &Ir) -> Option<(Vec<&'static str>, Ir)> {
    let effects = rule.get("effects").items();
    let value = effects.iter().find(|e| {
        e.kind() == "bind"
            && e.get("value").kind() == "manaValueOf"
            && e.get("value").get("object").kind() == "chosenTarget"
    })?;
    let target = value.get("value").get("object").get("id");
    effects
        .iter()
        .find(|e| e.kind() == "counterSpell" && e.get("spell").get("id") == target)?;
    let later = effects
        .iter()
        .find(|e| e.kind() == "installDelayedStepTrigger")?;
    let [adds] = later.get("effects").items() else {
        return None;
    };
    let mana = adds.get("mana");
    let amount = mana.get("amount");
    let step = text_of(later.get("step"));
    let steps = if step == "mainPhase" {
        SORCERY_STEPS.to_vec()
    } else {
        let named = engine_step(&step).filter(|s| SORCERY_STEPS.contains(s))?;
        vec![named]
    };
    (rule.kind() == "spellAbility"
        && controller_of_self(later.get("controller"))
        && controller_of_self(later.get("turnOf"))
        && !later.get("condition").truthy()
        && !later.get("nextTurn").truthy()
        && !later.get("thisTurnOnly").truthy()
        && adds.kind() == "addMana"
        && controller_of_self(adds.get("player"))
        && amount.kind() == "boundValue"
        && amount.get("id") == value.get("id"))
    .then(|| (steps, mana.clone()))
}

impl Builder {
    /// The place, the pass that wakes it and the trigger: all the mana in its colour, or each mana in a colour chosen for it.
    /// Run once the passes are built (beside `later_triggers`), before the triggers a player must resolve are told apart.
    pub fn mana_of_the_countered(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let Some((steps, mana)) = drains(rule) else {
                        continue;
                    };
                    let symbol = text_of(mana.get("symbol"));
                    let colors: Vec<Sym> = match mana.kind() {
                        "fixedMana" if COLORS.contains(symbol.as_str()) => vec![symbol],
                        "chooseColors" => self
                            .asked_colors(side)
                            .chars()
                            .map(|c| sym!("{c}"))
                            .collect(),
                        _ => continue, // (still said unread, as its effect is read)
                    };
                    self.mana_waits(side, name, index as i64, &steps, &colors);
                }
            }
        }
    }

    fn mana_waits(&mut self, side: Sym, name: Sym, index: i64, steps: &[&str], colors: &[Sym]) {
        let owed = self.rule_place(sym!("{DRAINED}{side}:{name}"), side);
        let pending = self.net.place_as(
            sym!("trig:{side}:{name}:drained"),
            "event",
            Some(side),
            &format!("{name}: its mana"),
            true,
        );
        let phases: Vec<Sym> = steps.iter().map(|step| phase_place(&side, step)).collect();
        for t in self.net.transitions.all() {
            if t.is("pass") && t.outputs.iter().any(|(p, _)| phases.contains(p)) {
                self.at(t.id).transfers.push((owed, pending));
            }
        }
        let whole = colors.len() == 1;
        for color in colors {
            let n = if whole { tok(pending) } else { one() };
            self.net.add(Transition {
                inputs: vec![(pending, n)],
                guards: vec![some_in(pending)],
                outputs: vec![
                    (sym!("mana:{side}:{color}"), n),
                    (sym!("mana:{side}"), n),
                ],
                provenance: ir!({
                    "card": name, "ability": index, "path": sym!("rules[{index}].effects"), "color": *color
                }),
                ..Transition::new(
                    sym!("trigger:{side}:{name}:drained:{color}"),
                    "trigger",
                    Some(side),
                    Some(name),
                    sym!("{name}: its mana ({color})"),
                )
            });
        }
    }
}

/// The mana the Engine still owes a player for this delayed trigger, its amount fixed as it was made.
pub fn mana_owed(net: &PetriNet, marking: &mut Marking, side: Sym, modifier: &Ir) {
    let name = text_of(modifier.get("sourceCard").get("definition").get("name"));
    let place = sym!("{DRAINED}{side}:{name}");
    if net.has(place) {
        for effect in modifier.get("effects").items() {
            let amount = effect.get("mana").get("amount");
            let held = if amount.is_map() {
                amount.get("value")
            } else {
                amount
            };
            marking.add(place, number(held));
        }
    }
}
