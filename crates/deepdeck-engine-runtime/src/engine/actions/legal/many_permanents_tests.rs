//! A wide board that keeps triggering: Springheart Nantuko on Dryad Arbor
//! copies it each time a land enters, the copy is a land and a creature, and
//! Guide of Souls sees it enter too. Each copy is a new event with its own two
//! triggers, so each asks for their order and then for the Nantuko's payment.
//! A recorded game took 11 to 20 seconds per copy with 56 permanents.
use super::super::super::super::*;
use super::{card_instance, compiled, empty_engine, recorded_states};

fn arbor() -> CardDefinition {
    compiled(
        "Dryad Arbor",
        "Land Creature — Forest Dryad",
        "",
        "(This land isn't a spell, it's affected by summoning sickness, and it has \"{T}: Add {G}.\")",
        Some("1/1"),
    )
}

fn forest() -> CardDefinition {
    compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)", None)
}

/// `copies` untapped Dryad Arbors beside the permanents of the recorded game,
/// with the mana Gaea's Cradle made: it pays, and Lazotep Quarry stays untapped.
fn landfall_board(copies: usize) -> GameEngine {
    let arbor = arbor();
    let token = |name: &str, types: &str| compiled(name, types, "", "", Some("1/1"));
    let nantuko = compiled(
        "Springheart Nantuko",
        "Enchantment Creature — Insect Monk",
        "{1}{G}",
        "Bestow {1}{G}\nEnchanted creature gets +1/+1.\nLandfall — Whenever a land you control enters, you may pay {1}{G} if this permanent is attached to a creature you control. If you do, create a token that's a copy of that creature. If you didn't create a token this way, create a 1/1 green Insect creature token.",
        Some("1/1"),
    );
    let guide = compiled(
        "Guide of Souls",
        "Creature — Human Cleric",
        "{W}",
        "Whenever another creature you control enters, you gain 1 life and get {E} (an energy counter).\nWhenever you attack, you may pay {E}{E}{E}. When you do, put two +1/+1 counters and a flying counter on target attacking creature. It becomes an Angel in addition to its other types.",
        Some("1/2"),
    );
    let scout = compiled(
        "Sand Scout",
        "Creature — Human Scout",
        "{1}{W}",
        "When this creature enters, if an opponent controls more lands than you, search your library for a Desert card, put it onto the battlefield tapped, then shuffle.\nWhenever one or more land cards are put into your graveyard from anywhere, create a 1/1 red, green, and white Sand Warrior creature token. This ability triggers only once each turn.",
        Some("2/2"),
    );
    let quarry = compiled(
        "Lazotep Quarry",
        "Land — Desert",
        "",
        "{T}: Add {C}.\n{T}, Sacrifice a creature: Add one mana of any color.\n{X}{2}, {T}, Sacrifice a Desert: Exile target creature card with mana value X from your graveyard. Create a token that's a copy of it, except it's a 4/4 black Zombie. Activate only as a sorcery.",
        None,
    );
    let rainforest = compiled(
        "Misty Rainforest",
        "Land",
        "",
        "{T}, Pay 1 life, Sacrifice this land: Search your library for a Forest or Island card, put it onto the battlefield, then shuffle.",
        None,
    );
    let cradle = compiled(
        "Gaea's Cradle",
        "Legendary Land",
        "",
        "{T}: Add {G} for each creature you control.",
        None,
    );
    let swords = compiled(
        "Swords to Plowshares",
        "Instant",
        "{W}",
        "Exile target creature. Its controller gains life equal to its power.",
        None,
    );
    let bowmasters = compiled(
        "Orcish Bowmasters",
        "Creature — Orc Archer",
        "{1}{B}",
        "Flash\nWhen this creature enters and whenever an opponent draws a card except the first one they draw in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.",
        Some("1/1"),
    );
    let karakas = compiled(
        "Karakas",
        "Legendary Land",
        "",
        "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
        None,
    );
    let mut engine = empty_engine();
    let mut serial = 100;
    let mut put = |definition: &CardDefinition, player: &str, tapped: bool| {
        serial += 1;
        let mut card = card_instance(player, definition, serial);
        card.tapped = tapped;
        card
    };
    let me = "player-0";
    let enchanted = put(&arbor, me, true);
    let mut aura = put(&nantuko, me, false);
    aura.attached_to = Some(enchanted.instance_id.clone());
    let mut battlefield = vec![
        put(&scout, me, false),
        enchanted,
        put(&cradle, me, true),
        put(&guide, me, false),
        aura,
        put(&quarry, me, false),
        put(&forest(), me, true),
        put(&rainforest, me, false),
    ];
    for n in 0..8.min(copies) {
        let (name, types) = if n % 2 == 0 {
            ("Sand Warrior", "Token Creature — Sand Warrior")
        } else {
            ("Insect", "Token Creature — Insect")
        };
        battlefield.push(put(&token(name, types), me, false));
    }
    battlefield.extend((0..copies).map(|_| put(&arbor, me, false)));
    let you = "player-1";
    let opposing = vec![
        put(&karakas, you, false),
        put(&forest(), you, false),
        put(&bowmasters, you, false),
    ];
    let hand = vec![put(&forest(), me, false), put(&swords, me, false)];
    let theirs = vec![put(&bowmasters, you, false), put(&swords, you, false)];
    let [mine, other] = engine.state.players.as_mut_slice() else {
        unreachable!("two players");
    };
    (mine.battlefield, mine.hand) = (battlefield, hand);
    mine.mana_pool = vec![
        FloatingMana {
            symbol: "G".to_string(),
            spend_restriction: None,
        };
        8
    ];
    (other.battlefield, other.hand) = (opposing, theirs);
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Plays a land, then only answers its triggers: their collected order, and
/// the payment as long as `payments` are left.
struct Landfall {
    play: Option<String>,
    submitted: bool,
    payments: usize,
    answers: Vec<String>,
    waits: Vec<(String, Duration)>,
    since: Instant,
}

impl Landfall {
    fn new(play: Option<String>, payments: usize) -> Self {
        Self {
            play,
            submitted: false,
            payments,
            answers: Vec::new(),
            waits: Vec::new(),
            since: Instant::now(),
        }
    }

    fn waited(&mut self, decision: &str) {
        self.waits
            .push((decision.to_string(), self.since.elapsed()));
    }
}

impl DecisionProvider for Landfall {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.waited(&request.id);
        let submitted = std::mem::take(&mut self.submitted);
        let index = if request.kind == DecisionKind::Priority {
            request
                .options
                .iter()
                .position(|action| (action.kind == ActionKind::PassPriority) != submitted)
                .unwrap_or(0)
        } else if request.id.starts_with("optionalPayment")
            && request.options.len() > 1
            && self.payments > 0
        {
            self.payments -= 1;
            1
        } else {
            0
        };
        self.answers.push(format!(
            "{} {} permanents, stack {}: {}",
            request.id,
            state.players[0].battlefield.len(),
            state.stack.len(),
            serde_json::to_string(&request.options).unwrap(),
        ));
        self.since = Instant::now();
        Ok(index)
    }

    fn proposes_priority_actions(&self, _player_id: &str) -> bool {
        true
    }

    fn submits_priority_actions(&self, _player_id: &str) -> bool {
        true
    }

    fn propose_priority_action(
        &mut self,
        _state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        self.waited(&request.decision.id);
        let play = self.play.take();
        self.submitted = play.is_some();
        self.since = Instant::now();
        Ok(match play {
            Some(card) => PriorityProposal::Submit(card, Box::default()),
            None => PriorityProposal::Pass,
        })
    }
}

/// Everything a player was offered, then the whole game state.
fn digest(answers: &[String], engine: &GameEngine) -> String {
    let state = serde_json::to_string(&engine.state).unwrap();
    let hash = answers
        .iter()
        .map(String::as_str)
        .chain([state.as_str()])
        .flat_map(str::bytes)
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

fn landfall(engine: &mut GameEngine, land: Option<String>, payments: usize) -> Landfall {
    let mut player = Landfall::new(land, payments);
    engine.run_priority_window(&mut player).unwrap();
    player
}

fn report(name: &str, player: &Landfall, engine: &GameEngine) {
    let total = player.waits.iter().map(|(_, wait)| *wait).sum::<Duration>();
    let slowest = player.waits.iter().max_by_key(|(_, wait)| *wait);
    println!(
        "[landfall] {name}: {} decisions, {} permanents, total {:.1} ms, slowest {slowest:?}, digest {}",
        player.waits.len(),
        engine.state.players[0].battlefield.len(),
        total.as_secs_f64() * 1000.0,
        digest(&player.answers, engine),
    );
    if std::env::var_os("DEEPDECK_PERF_WAITS").is_some() {
        for (decision, wait) in &player.waits {
            println!(
                "[landfall]   {decision} {:.1} ms",
                wait.as_secs_f64() * 1000.0
            );
        }
    }
}

#[test]
fn a_landfall_chain_on_a_wide_board() {
    let mut projected = Vec::new();
    for (name, copies, payments) in [("few", 4, 2), ("wide", 36, 3)] {
        let mut engine = landfall_board(copies);
        let land = engine.state.players[0].hand[0].instance_id.clone();
        let before = mana_postcost_ordered::projected_mana_worlds();
        let player = landfall(&mut engine, Some(land), payments);
        let worlds = mana_postcost_ordered::projected_mana_worlds() - before;
        report(name, &player, &engine);
        let paid = engine
            .state
            .events
            .iter()
            .filter(|event| event.kind == "tokenCreated")
            .count();
        // One copy per payment, then the Insect of the last landfall.
        assert_eq!(paid, payments + 1, "{name}");
        // Swords to Plowshares needs a white mana that only the Quarry's
        // sacrifice of a chosen creature makes, which no automatic payment
        // activates: counting tells it. The search used to try the Arbors in
        // every combination until its budget of 4,096 worlds ran out, each
        // time a player received priority.
        println!("[landfall] {name}: {worlds} projected worlds");
        projected.push(worlds);
    }
    for (name, mut engine, _) in recorded_states() {
        let player = landfall(&mut engine, None, 3);
        report(&name, &player, &engine);
    }
    assert!(
        projected.iter().all(|worlds| *worlds <= 40),
        "{projected:?}"
    );
}
