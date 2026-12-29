//! Port of `proof_table.py`: how a line's steps are named. The rest is the proof tree's bookkeeping, and no decision of
//! v5 makes a proof.

use crate::search::loop_steps::{LOOP, loop_body};
use crate::search::seat::Seat;
use crate::search::step::Step;
use deepdeck_net::Sym;

impl Seat {
    /// `ProofTable._label` (`proof_table.py:336`).
    pub fn label(&self, steps: &[Step]) -> Sym {
        let mut shown: Vec<String> = Vec::new();
        for s in steps {
            if s.transition.starts_with(LOOP) {
                let body: Vec<String> = loop_body(s.transition)
                    .iter()
                    .map(|m| self.label(m).to_string())
                    .collect();
                shown.push(format!("repeat x{}: {}", s.times, body.join(" then ")));
                continue;
            }
            let t = self.net.transitions.need(s.transition);
            if !t.is("mana") {
                shown.push(if s.times > 1 {
                    format!("{} x{}", t.label, s.times)
                } else {
                    t.label.to_string()
                });
            }
        }
        Sym::from(shown.join("; "))
    }
}
