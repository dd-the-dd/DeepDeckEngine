//! The cards of my graveyard that pay for a spell (delve, escape), and a card I may put onto the battlefield from my hand: the
//! agent chooses them by what they leave, the script only casts.

use crate::{Match, Printed, asked, at, nothing, read};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState,
};
use serde_json::{Value, json};

const MURKTIDE: Printed = (
    "Murktide Regent",
    "Creature — Dragon",
    "{5}{U}{U}",
    "3/3",
    "Delve (Each card you exile from your graveyard while casting this spell pays for {1}.)\nFlying\nMurktide Regent enters with a +1/+1 counter on it for each instant and sorcery card exiled with it.\nWhenever an instant or sorcery card leaves your graveyard, put a +1/+1 counter on Murktide Regent.",
);
const DIVINATION: Printed = ("Divination", "Sorcery", "{2}{U}", "", "Draw two cards.");
const FIREBOLT: Printed = (
    "Firebolt",
    "Sorcery",
    "{R}",
    "",
    "Firebolt deals 2 damage to any target.\nFlashback {4}{R}",
);
const HOUND: Printed = (
    "Small Hound",
    "Creature — Dog",
    "{1}{R}",
    "2/1",
    "Escape—{1}{R}, Exile three other cards from your graveyard. (You may cast this card from your graveyard for its escape cost.)",
);
const SPIRAL: Printed = (
    "Growth Spiral",
    "Instant",
    "{G}{U}",
    "",
    "Draw a card. You may put a land card from your hand onto the battlefield.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn row(cards: &[(&str, usize)]) -> Vec<Value> {
    let each = |(name, n): &(&str, usize)| vec![at(name, json!({})); *n];
    cards.iter().flat_map(each).collect()
}

/// Casts the spell once; the agent answers the choice of cards `kind`.
struct Caster {
    agent: TreeAgent,
    spell: &'static str,
    kind: &'static str,
    cast: bool,
    /// The names of the cards chosen, in order.
    chosen: Option<Vec<String>>,
}

impl Caster {
    fn plays(cards: &Match, spell: &'static str, kind: &'static str, there: &Value) -> Self {
        let mut caster = Self {
            agent: cards.agent(),
            spell,
            kind,
            cast: false,
            chosen: None,
        };
        let mut engine = cards.engine(there);
        let last = engine.state().turn_number + 1;
        let ended = engine.run_next_turn_dyn(&mut caster, last);
        assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
        assert!(caster.cast, "{spell} is never cast");
        caster
    }

    fn told(&self) -> String {
        format!("{:?}", self.agent.value_counters.borrow())
    }
}

impl DecisionProvider for Caster {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.agent.remember_stack(&asked(state, request));
        if request.kind == DecisionKind::Priority && request.player_id == "me" && !self.cast {
            let mut options = request.options.iter();
            if let Some(cast) = options.position(|o| o.label.contains(self.spell)) {
                self.cast = true;
                return Ok(cast);
            }
        }
        Ok(nothing(request))
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let ids = |held: &deepdeck_net::Ir, key: &str| -> Vec<String> {
            let ids = held.get(key).items().iter();
            ids.map(|id| id.py_str()).collect()
        };
        let choice = read(&request.choice);
        if !request.id.contains(self.kind) || self.chosen.is_some() {
            let least = choice.get("minimum").num().map_or(0, |n| n as usize);
            let mut some = ids(&choice, "candidateCardInstanceIds");
            some.truncate(least);
            return Ok(some);
        }
        let taken = ids(
            &self.agent.make_decision(&asked(state, request)),
            "cardInstanceIds",
        );
        let mine = &state.players[0];
        let name = |id: &String| {
            let mut cards = mine.graveyard.iter().chain(&mine.hand);
            let card = cards.find(|c| c.instance_id == *id);
            card.expect("a card of mine").definition.name.clone()
        };
        let mut names: Vec<String> = taken.iter().map(name).collect();
        names.sort();
        self.chosen = Some(names);
        Ok(taken)
    }
}

fn position(mine: Value) -> Value {
    json!({"turnNumber": 7, "activePlayerId": "me", "step": "precombatMain", "players": [
        mine,
        {"playerId": "opponent", "life": 2, "battlefield": [], "library": row(&[("Island", 12)])},
    ]})
}

/// Five of eight cards pay for it: the sorceries, which make it greater, and not the lands.
#[test]
fn what_the_spell_counts_is_exiled_with_it() {
    let cards = Match::new(&[MURKTIDE, DIVINATION, ISLAND], &[ISLAND]);
    let mut there = position(json!({
        "playerId": "me", "life": 20, "hand": row(&[("Murktide Regent", 1)]), "battlefield": row(&[("Island", 2)]),
        "graveyard": row(&[("Island", 3), ("Divination", 5)]), "library": row(&[("Island", 12)]),
    }));
    there["players"][1]["life"] = json!(16);
    let caster = Caster::plays(&cards, "Murktide Regent", "delveCards", &there);
    let told = caster.told();
    let chosen = caster.chosen.expect("the cards are asked");
    assert_eq!(chosen, ["Divination"; 5], "{told}");
    assert!(told.contains("costs.weighed"), "{told}");
    assert!(!told.contains("costs.unread"), "{told}");
}

/// The flashback of the card in the graveyard wins: the lands beside it are exiled.
#[test]
fn a_card_still_of_use_is_not_exiled() {
    let cards = Match::new(&[HOUND, FIREBOLT, MOUNTAIN], &[ISLAND]);
    let there = position(json!({
        "playerId": "me", "life": 20, "hand": [], "battlefield": row(&[("Mountain", 7)]),
        "graveyard": row(&[("Firebolt", 1), ("Small Hound", 1), ("Mountain", 3)]), "library": row(&[("Mountain", 12)]),
    }));
    let caster = Caster::plays(&cards, "Small Hound", "escapeExileCards", &there);
    let told = caster.told();
    let chosen = caster.chosen.expect("the cards are asked");
    assert_eq!(chosen, ["Mountain"; 3], "{told}");
    assert!(!told.contains("costs.unread"), "{told}");
}

#[test]
fn a_land_is_put_onto_the_battlefield() {
    let cards = Match::new(&[SPIRAL, FOREST, ISLAND], &[ISLAND]);
    let mut there = position(json!({
        "playerId": "me", "life": 20, "hand": row(&[("Growth Spiral", 1), ("Forest", 2)]),
        "battlefield": row(&[("Forest", 1), ("Island", 1)]), "library": row(&[("Growth Spiral", 12)]),
    }));
    there["players"][1]["life"] = json!(20);
    let caster = Caster::plays(&cards, "Growth Spiral", "optionalCardDeployment", &there);
    let told = caster.told();
    let chosen = caster.chosen.expect("the card is asked");
    assert_eq!(chosen, ["Forest"], "{told}");
    assert!(!told.contains("picks.unread"), "{told}");
}
