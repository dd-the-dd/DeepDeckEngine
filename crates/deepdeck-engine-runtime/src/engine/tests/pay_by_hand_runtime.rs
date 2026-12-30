//! A player told its playable cards pays by hand: asked when the payment
//! changes something, and nothing happens before it is whole.
use super::minimal_payment_runtime::*;
use super::*;
use std::collections::VecDeque;

fn wastes(id: &str) -> CardInstance {
    card(id, "Wastes", "Basic Land", "", "{T}: Add {C}.")
}

fn asked(engine: &GameEngine, steps: &[&str]) -> Option<OpenPayment> {
    let steps = steps.iter().map(|id| (*id).to_string()).collect::<Vec<_>>();
    let before = serde_json::to_string(&engine.state).unwrap();
    let payment = engine.payment_choice(0, &cast(engine), &steps).unwrap();
    assert_eq!(before, serde_json::to_string(&engine.state).unwrap());
    payment
}

/// The id of the ability of `source` that makes `mana`.
fn ability<'a>(payment: &'a OpenPayment, source: &str, mana: &str) -> &'a str {
    payment
        .sources
        .iter()
        .find(|offered| offered.card_instance_id == source && offered.mana == [mana])
        .map(|offered| offered.action_id.as_str())
        .unwrap_or_else(|| panic!("{source} makes {mana}: {payment:?}"))
}

fn sources(payment: &OpenPayment) -> Vec<&str> {
    let mut sources = payment
        .sources
        .iter()
        .map(|source| source.card_instance_id.as_str())
        .collect::<Vec<_>>();
    sources.dedup();
    sources
}

#[test]
fn a_payment_is_asked_only_when_it_changes_something() {
    let tomb = || overgrown_tomb("tomb");
    let ancient = || {
        card(
            "ancient",
            "Ancient Tomb",
            "Land",
            "",
            "{T}: Add {C}{C}. This land deals 2 damage to you.",
        )
    };
    let mut fresh = forest("fresh");
    fresh.summoning_sick = true;
    for (name, lands, cost, matters) in [
        (
            "identical lands",
            vec![forest("a"), forest("b")],
            "{G}",
            false,
        ),
        (
            "one played this turn",
            vec![forest("a"), fresh],
            "{G}",
            false,
        ),
        (
            "another color stays",
            vec![forest("a"), tomb()],
            "{G}",
            true,
        ),
        (
            "every land pays",
            vec![forest("a"), tomb()],
            "{1}{G}",
            false,
        ),
        (
            "the only green one",
            vec![forest("a"), wastes("w")],
            "{G}",
            false,
        ),
        (
            "which of the others",
            vec![forest("a"), wastes("w"), tomb()],
            "{1}{G}",
            true,
        ),
        (
            "two of one kind or one of each",
            vec![forest("a"), forest("b"), tomb()],
            "{1}{G}",
            true,
        ),
        (
            "damage or not",
            vec![ancient(), wastes("v"), wastes("w")],
            "{2}",
            true,
        ),
        (
            "a spell that can't be countered",
            vec![cavern("cavern", "Elf")],
            "{1}",
            true,
        ),
        (
            "a rider this spell cannot have",
            vec![cavern("cavern", "Goblin")],
            "{1}",
            false,
        ),
    ] {
        let engine = main_phase(lands, vec![elf(cost)]);
        let payment = asked(&engine, &[]).expect("the cast can be paid");
        assert_eq!(payment.matters, matters, "{name}: {payment:?}");
    }
}

#[test]
fn each_step_says_what_can_pay_the_rest() {
    let engine = main_phase(
        vec![forest("forest"), overgrown_tomb("tomb"), wastes("wastes")],
        vec![elf("{1}{G}")],
    );
    let start = asked(&engine, &[]).unwrap();
    assert_eq!(sources(&start), ["forest", "tomb", "wastes"]);
    assert_eq!(start.cost.as_deref(), Some("{1}{G}"));
    assert_eq!(start.automatic.len(), 2);

    let colorless = ability(&start, "wastes", "C");
    let one = asked(&engine, &[colorless]).unwrap();
    assert_eq!(one.paid, ["C"]);
    // Only green is left to pay: the Tomb's {B} no longer helps.
    assert!(one.sources.iter().all(|source| source.mana == ["G"]));
    assert_eq!(sources(&one), ["forest", "tomb"]);

    let green = ability(&one, "tomb", "G");
    let whole = asked(&engine, &[colorless, green]).unwrap();
    assert!(whole.complete && whole.sources.is_empty());
    assert_eq!(whole.steps.len(), 2);

    // A source is used once, and one that is not there never.
    assert!(asked(&engine, &[colorless, colorless]).is_none());
    assert!(asked(&engine, &["mana:nothing:0:0:0"]).is_none());
}

/// A Tomb pays a last {1} with {B} as with {G}: one way is enough. The
/// Druid is one source too, whichever creatures it can tap.
#[test]
fn equivalent_ways_are_offered_once_and_so_is_an_ability_that_taps_others() {
    let mut druid = card(
        "druid",
        "Heritage Druid",
        "Creature \u{2014} Elf Druid",
        "{G}",
        "Tap three untapped Elves you control: Add {G}{G}{G}.",
    );
    druid.summoning_sick = false;
    let mut battlefield = vec![overgrown_tomb("tomb"), wastes("wastes"), druid];
    battlefield.extend((0..3).map(|index| {
        let mut other = elf("{G}");
        other.instance_id = format!("elf-{index}");
        other
    }));
    let engine = main_phase(battlefield, vec![elf("{1}")]);
    let payment = asked(&engine, &[]).unwrap();
    assert_eq!(payment.sources.len(), 3, "{payment:?}");
    assert_eq!(sources(&payment), ["tomb", "wastes", "druid"]);
}

fn paid_with(engine: &mut GameEngine, steps: &[&str]) {
    let steps = steps.iter().map(|id| (*id).to_string()).collect::<Vec<_>>();
    let action = engine
        .paid_by_hand(0, &cast(engine), &steps)
        .unwrap()
        .expect("the payment is whole");
    engine
        .apply_checked_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert!(engine.state.players[0].mana_pool.is_empty());
    assert_eq!(engine.state.stack.len(), 1);
}

#[test]
fn the_chosen_lands_pay_and_the_rest_is_automatic() {
    let board = || {
        main_phase(
            vec![forest("forest"), overgrown_tomb("tomb"), wastes("wastes")],
            vec![elf("{1}{G}")],
        )
    };
    let mut engine = board();
    let start = asked(&engine, &[]).unwrap();
    let tomb = ability(&start, "tomb", "G").to_string();
    let colorless = ability(&start, "wastes", "C").to_string();
    paid_with(&mut engine, &[&tomb, &colorless]);
    assert_eq!(tapped(&engine), ["tomb", "wastes"]);

    // One chosen land, then the automatic payment of what is left.
    let mut engine = board();
    paid_with(&mut engine, &[&tomb]);
    assert_eq!(tapped(&engine).len(), 2);
    assert!(tapped(&engine).contains(&"tomb"));
}

#[test]
fn a_cavern_of_souls_chosen_for_it_makes_the_spell_uncounterable() {
    // Its colors are equivalent for {1}: only the first is offered.
    for (mana, protected) in [("C", false), ("W", true)] {
        let mut engine = main_phase(
            vec![cavern("cavern", "Elf"), wastes("wastes")],
            vec![elf("{1}")],
        );
        let start = asked(&engine, &[]).unwrap();
        let step = ability(&start, "cavern", mana).to_string();
        let told = start.sources.iter().find(|source| source.action_id == step);
        assert_eq!(told.map(|source| source.uncounterable), Some(protected));
        paid_with(&mut engine, &[&step]);
        assert_eq!(tapped(&engine), ["cavern"]);
        let spell = serde_json::to_value(&engine.state.stack[0]).unwrap();
        assert_eq!(
            spell["cantBeCountered"].as_bool().unwrap_or(false),
            protected,
            "{spell}"
        );
    }
}

#[test]
fn mana_already_floating_pays_first() {
    let mut engine = main_phase(
        vec![forest("forest"), overgrown_tomb("tomb")],
        vec![elf("{1}{G}")],
    );
    let floating = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("forest"))
        .expect("the Forest makes mana");
    engine
        .apply_priority_action(&floating, &mut EmeritusDecisionProvider)
        .unwrap();
    let payment = asked(&engine, &[]).unwrap();
    assert_eq!(payment.paid, ["G"]);
    assert_eq!(sources(&payment), ["tomb"]);
    assert!(!payment.matters);
}

/// Player 0 opens its creature and answers with these payments.
#[derive(Default)]
struct Paying {
    opened: bool,
    proposals: VecDeque<PaymentProposal>,
    settled: Option<String>,
    asked: Vec<Option<OpenPayment>>,
}

impl DecisionProvider for Paying {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let settled = self.settled.take();
        Ok(request
            .options
            .iter()
            .position(|action| match &settled {
                Some(id) => action.id == *id,
                None => action.kind == ActionKind::PassPriority,
            })
            .unwrap_or(0))
    }

    fn submits_priority_actions(&self, player_id: &str) -> bool {
        self.told_playable_cards(player_id)
    }

    fn told_playable_cards(&self, player_id: &str) -> bool {
        player_id == "player-0"
    }

    fn propose_priority_action(
        &mut self,
        _state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        if !std::mem::replace(&mut self.opened, true) {
            return Ok(PriorityProposal::Open("elf".to_string()));
        }
        self.asked
            .push(request.opened.and_then(|opened| opened.payment.clone()));
        let Some(mut proposal) = self.proposals.pop_front() else {
            return Ok(PriorityProposal::Pass);
        };
        if proposal.action_id.is_empty() {
            proposal.action_id = request.decision.options[0].id.clone();
        }
        // `source=mana` stands for the ability the payment offers.
        for step in &mut proposal.steps {
            if let Some((source, mana)) = step.split_once('=') {
                let payment = request
                    .opened
                    .and_then(|opened| opened.payment.as_ref())
                    .expect("a payment is asked");
                *step = ability(payment, source, mana).to_string();
            }
        }
        self.settled = Some(proposal.action_id.clone());
        Ok(PriorityProposal::Pay(proposal))
    }
}

#[test]
fn a_told_player_is_asked_then_casts_when_the_cost_is_met() {
    let proposal = |steps: &[&str]| PaymentProposal {
        steps: steps.iter().map(|step| (*step).to_string()).collect(),
        ..PaymentProposal::default()
    };
    let mut engine = main_phase(
        vec![forest("forest"), overgrown_tomb("tomb")],
        vec![elf("{G}")],
    );
    let mut player = Paying {
        proposals: VecDeque::from([proposal(&[]), proposal(&["tomb=G"])]),
        ..Paying::default()
    };
    engine.run_priority_window(&mut player).unwrap();
    assert_eq!(player.asked.first(), Some(&None));
    assert!(player.asked[1].is_some());
    assert_eq!(tapped(&engine), ["tomb"]);
    assert!(engine.state.players[0].hand.is_empty());

    // Two Forests: cast at once, without a question.
    let mut engine = main_phase(vec![forest("a"), forest("b")], vec![elf("{G}")]);
    let mut player = Paying {
        proposals: VecDeque::from([proposal(&[])]),
        ..Paying::default()
    };
    engine.run_priority_window(&mut player).unwrap();
    assert!(player.asked.iter().all(Option::is_none));
    assert_eq!(tapped(&engine).len(), 1);
    assert!(engine.state.players[0].hand.is_empty());
}
