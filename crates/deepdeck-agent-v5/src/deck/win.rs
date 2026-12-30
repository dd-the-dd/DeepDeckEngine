//! Port of `win.py`: how a game is won, and how much of a win one threat is.

use deepdeck_net::Ir;
use deepdeck_net::pynum::{pymax, pymin};

pub const LIFE: f64 = 20.0;
/// The starting life of a player whose deck has a commander (CR 903.7).
pub const COMMANDER_LIFE: f64 = 40.0;
pub const POISON: f64 = 10.0;
pub const OPENING_HAND: i64 = 7;
pub const CLOCK_HITS: i64 = 3;

/// `win.py:32`. The 21 combat damage of one commander is counted by commander (`Potential::commander_share`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WinTargets {
    pub life: f64,
    pub poison: f64,
    pub library: f64,
}

impl WinTargets {
    /// The opponent is assumed to play a deck of the same size as mine.
    pub fn for_deck(deck_size: i64, led: bool) -> WinTargets {
        WinTargets {
            life: if led { COMMANDER_LIFE } else { LIFE },
            poison: POISON,
            library: (deck_size - OPENING_HAND).max(1) as f64,
        }
    }
}

/// `win.py:52`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Push {
    pub life: f64,
    pub poison: f64,
    pub mill: f64,
}

impl std::ops::Add for Push {
    type Output = Push;
    fn add(self, other: Push) -> Push {
        Push {
            life: self.life + other.life,
            poison: self.poison + other.poison,
            mill: self.mill + other.mill,
        }
    }
}

impl Push {
    pub fn life(life: f64) -> Push {
        Push {
            life,
            ..Push::default()
        }
    }
    pub fn scaled(&self, k: f64) -> Push {
        Push {
            life: self.life * k,
            poison: self.poison * k,
            mill: self.mill * k,
        }
    }
    pub fn any(&self) -> bool {
        self.life > 0.0 || self.poison > 0.0 || self.mill > 0.0
    }
}

pub fn share(push: &Push, targets: &WinTargets) -> f64 {
    pymax(
        pymax(push.life / targets.life, push.poison / targets.poison),
        push.mill / targets.library,
    )
}

pub fn impact(once: &Push, per_turn: &Push, targets: &WinTargets, hits: i64) -> f64 {
    pymin(1.0, share(&(*once + per_turn.scaled(hits as f64)), targets))
}

/// One unblocked hit: infect deals poison instead of damage (CR 702.90b), toxic adds poison (CR 702.164).
pub fn combat_push(power: f64, infect: bool, toxic: f64) -> Push {
    if power <= 0.0 {
        Push::default()
    } else if infect {
        Push {
            poison: power + toxic,
            ..Push::default()
        }
    } else {
        Push {
            life: power,
            poison: toxic,
            mill: 0.0,
        }
    }
}

/// Toxic N from the IR (`keywordAbility` toxic with its count).
pub fn toxic_of(rules: &[Ir]) -> f64 {
    let mut total = 0.0;
    for rule in rules {
        let abilities: &[Ir] = match rule.kind() {
            "keywordAbility" => std::slice::from_ref(rule.get("ability")),
            "keywordAbilityGroup" => rule.get("abilities").items(),
            _ => &[],
        };
        for ability in abilities.iter().filter(|a| a.kind() == "toxic") {
            let count = ability.get("count");
            let value = if count.is_map() {
                count.get("value")
            } else {
                count
            };
            total += if value.truthy() {
                value.num().unwrap_or(1.0)
            } else {
                1.0
            };
        }
    }
    total
}
