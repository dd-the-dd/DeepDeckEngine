//! The time of a line, counted in renewals: a player untaps, draws and may play a land again. What is played between two renewals
//! takes no time, however long it is: a loop of a thousand moves gives the other side nothing more to answer with than one move
//! does, for it answers from the same cards and the same mana. A turn taken twice in a row is a renewal of its player alone.

use deepdeck_net::zones::{STEPS, phase_place};
use deepdeck_net::{Live, Marking, Sym};

/// The renewals seen on the way, by player in the order of the net's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Renewals(pub [usize; 2]);

/// Whose turn it is, and the rank of its step.
fn step(net: &Live, m: &Marking) -> Option<(usize, usize)> {
    net.players.iter().enumerate().find_map(|(i, q)| {
        let there = |s: &&str| m.at(phase_place(q, s)) >= 1.0;
        STEPS.iter().position(|s| there(&s)).map(|s| (i, s))
    })
}

/// These moves played in order, the automatic ones after each: what is renewed on the way, and where they lead. None: one of
/// them cannot be made.
pub fn renewed(net: &Live, start: &Marking, line: &[Sym]) -> Option<(Renewals, Marking)> {
    let main = STEPS.iter().position(|s| *s == "main1")?;
    let mut m = net.settle(start);
    let mut out = Renewals::default();
    for id in line {
        let before = step(net, &m);
        let t = net.transitions.get(*id)?;
        m = net.settle(&net.try_fire(&m, &t)?);
        if let (Some((was, late)), Some((is, now))) = (before, step(net, &m))
            // (a step of the same turn may come twice, but no turn goes back to its beginning)
            && (was != is || now < late && now <= main)
        {
            out.0[is] += 1;
        }
    }
    Some((out, m))
}
