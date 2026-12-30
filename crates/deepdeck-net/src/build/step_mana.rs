//! Mana an ability adds at each of its controller's main phases, once each turn (Carpet of Flowers): "At the beginning of
//! each of your main phases, if you haven't added mana with this ability this turn, you may add X mana of any one color,
//! where X is the number of Islands target opponent controls."

use super::core::Builder;
use super::tools::{one, terms_of, text_of};
use crate::zones::{COLORS, SORCERY_STEPS, engine_step, phase_place};
use crate::{Ir, PetriNet, Sym, Transition, ir, least, lin, sym};

/// The amount of such an ability, a count of what an opponent controls; None for any other rule.
fn added_each_main_phase(rule: &Ir) -> Option<Ir> {
    let (event, asked) = (rule.get("event"), rule.get("condition"));
    let own = |step: &Ir| {
        step.kind() == "stepBegan"
            && step.get("player").kind() == "controllerOf"
            && engine_step(&text_of(step.get("step"))).is_some_and(|s| SORCERY_STEPS.contains(&s))
    };
    let once = asked.kind() == "compare"
        && asked.get("left").kind() == "abilityManaAddsThisTurn"
        && asked.get("operator").text() == "=="
        && asked.get("right").get("value").num() == Some(0.0);
    let [may] = rule.get("effects").items() else {
        return None;
    };
    let [adds] = may.get("effects").items() else {
        return None;
    };
    let mana = adds.get("mana");
    let amount = mana.get("amount");
    (event.kind() == "oneOf"
        && event.get("events").items().len() == SORCERY_STEPS.len()
        && event.get("events").items().iter().all(own)
        && once
        && may.kind() == "optionalEffects"
        && adds.kind() == "addMana"
        && adds.get("player").kind() == "controllerOf"
        && mana.kind() == "chooseColor"
        && amount.kind() == "countPermanents"
        && matches!(amount.get("player").kind(), "chosenTarget" | "opponentsOf"))
    .then(|| amount.clone())
}

/// How many copies have added their mana this turn. (`fired:` places empty as a turn begins, `step_pass`.)
fn done_place(side: Sym, name: Sym, index: i64) -> Sym {
    sym!("fired:{side}:{name}:{index}")
}

impl Builder {
    /// The trigger and its answers: one per colour, or none. False when the rule is another one.
    pub fn mana_each_main_phase(&mut self, side: Sym, name: Sym, index: i64, rule: &Ir) -> bool {
        let Some(amount) = added_each_main_phase(rule) else {
            return false;
        };
        let foe = amount.with(
            "player",
            ir!({"kind": "opponentsOf", "player": rule.get("event").get("events").items()[0].get("player")}),
        );
        let Some(count) = self.counted(&foe, side) else {
            self.said("manaEachMainPhase:amount");
            return true;
        };
        let place = self.net.place_as(
            sym!("trig:{side}:{name}:{index}"),
            "event",
            Some(side),
            &format!("step:{}", SORCERY_STEPS[0]), // (`second_main_phases`: and the other)
            true,
        );
        let done = self.passing_place(done_place(side, name, index), side);
        let answer = |how: Sym, label: Sym| Transition {
            inputs: vec![(place, one())],
            provenance: ir!({"card": name, "ability": index, "path": format!("rules[{index}].event")}),
            ..Transition::new(
                sym!("trigger:{side}:{name}:{index}:{how}"),
                "trigger",
                Some(side),
                Some(name),
                label,
            )
        };
        for color in COLORS.chars().filter(|c| *c != 'C') {
            let mut t = answer(
                color.to_string().into(),
                sym!("{name} trigger ({color} mana)"),
            );
            t.outputs = vec![
                (sym!("mana:{side}:{color}"), count),
                (sym!("mana:{side}"), count),
                (done, least(one(), count)), // (no mana added by a count of none)
            ];
            t.tell("color", color.to_string());
            self.net.add(t);
        }
        let mut declined = answer("declined".into(), sym!("{name} trigger declined"));
        declined.tell("declined", true);
        self.net.add(declined);
        let copies = terms_of(self.on_battlefield(side, name))
            .map(|(_, p, _)| (1.0, p, false))
            .chain([(-1.0, done, false)]);
        self.main_phases.push((place, side, lin(0.0, copies, 0.0)));
        true
    }

    /// The other main phase's triggers, one per copy that has added no mana yet this turn.
    pub fn second_main_phases(&mut self) {
        for (place, side, copies) in std::mem::take(&mut self.main_phases) {
            let into = phase_place(&side, SORCERY_STEPS[1]);
            for t in self.net.transitions.all() {
                if t.is("pass") && t.outputs.iter().any(|(p, _)| *p == into) {
                    self.at(t.id).outputs.push((place, copies));
                }
            }
        }
    }
}

/// The copies that have added their mana this turn, from the Engine's own record of it.
pub fn main_phase_marks(
    net: &PetriNet,
    marking: &mut crate::Marking,
    turn_events: &[&Ir],
    placed: &dyn Fn(&Ir) -> Option<(Sym, Sym)>,
) {
    let mut seen: Vec<Sym> = vec![];
    for event in turn_events.iter().filter(|e| e.kind() == "manaAdded") {
        let instance = text_of(event.get("cardInstanceId"));
        let Some((side, name)) = placed(event).filter(|_| !seen.contains(&instance)) else {
            continue;
        };
        let front = format!("trigger:{side}:{name}:");
        let Some(card) = net.cards.get(&sym!("{side}:{name}")) else {
            continue;
        };
        for (index, rule) in card.rules.iter().enumerate() {
            let done = done_place(side, name, index as i64);
            if added_each_main_phase(rule).is_some()
                && net.has(done)
                && net.transitions.contains(sym!("{front}{index}:declined"))
            {
                seen.push(instance);
                marking.add(done, 1.0);
            }
        }
    }
}
