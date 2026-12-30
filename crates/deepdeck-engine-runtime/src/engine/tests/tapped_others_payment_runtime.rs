//! A cost paid with mana abilities that tap other permanents (Heritage
//! Druid): found, minimal, told exactly, and chosen by the player.
use super::super::priority::cost_left;
use super::minimal_payment_runtime::{card, cast, elf, forest, main_phase, tapped};
use super::*;

const ELF: &str = "Creature \u{2014} Elf Druid";
const BEHEMOTH: &str = "{5}{G}{G}{G}";

fn ready(mut permanent: CardInstance) -> CardInstance {
    permanent.summoning_sick = false;
    permanent
}

fn druid() -> CardInstance {
    ready(card(
        "druid",
        "Heritage Druid",
        ELF,
        "{G}",
        "Tap three untapped Elves you control: Add {G}{G}{G}.",
    ))
}

fn llanowar(id: &str) -> CardInstance {
    ready(card(id, "Llanowar Elves", ELF, "{G}", "{T}: Add {G}."))
}

fn elves(count: usize) -> Vec<CardInstance> {
    let other = |index| ready(card(&format!("elf-{index}"), "Other Elf", ELF, "{G}", ""));
    (0..count).map(other).collect()
}

fn forests(count: usize) -> Vec<CardInstance> {
    (0..count)
        .map(|index| forest(&format!("forest-{index}")))
        .collect()
}

/// A game with this board and one creature in hand.
fn holding(cost: &str, board: Vec<Vec<CardInstance>>) -> GameEngine {
    main_phase(board.concat(), vec![elf(cost)])
}

fn castable(engine: &GameEngine) -> bool {
    engine.legal_priority_actions(0).iter().any(|action| {
        action.kind == ActionKind::CastSpell && action.card_instance_id.as_deref() == Some("elf")
    })
}

/// Each activation that taps others: its source, them, and its mana.
fn activations(action: &LegalAction) -> Vec<(String, Vec<String>, usize)> {
    let entries = action.decisions["manaPayment"].as_array().unwrap();
    entries
        .iter()
        .filter_map(|entry| {
            let taps = entry["activationDeclaration"]["targets"]
                .as_object()
                .filter(|targets| !targets.is_empty())?
                .values()
                .map(|target| {
                    target["permanent"]["instanceId"]
                        .as_str()
                        .unwrap()
                        .to_string()
                })
                .collect();
            let source = entry["sourceId"].as_str().unwrap().to_string();
            Some((source, taps, entry["mana"].as_array().unwrap().len()))
        })
        .collect()
}

/// The creature is cast as it is offered; how many permanents it tapped.
fn cast_it(engine: &mut GameEngine) -> usize {
    let action = cast(engine);
    engine
        .apply_checked_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert_eq!(engine.state.stack.len(), 1);
    tapped(engine).len()
}

#[test]
fn heritage_druid_alone_pays_for_a_behemoth() {
    let mut engine = holding(BEHEMOTH, vec![vec![druid()], elves(8)]);
    let paid = activations(&cast(&engine));
    assert_eq!(paid.len(), 3, "{paid:?}");
    let named = paid.iter().flat_map(|(_, taps, _)| taps);
    assert_eq!(named.collect::<BTreeSet<_>>().len(), 9, "{paid:?}");
    for (source, _, mana) in &paid {
        assert_eq!((source.as_str(), *mana), ("druid", 3));
    }
    assert_eq!(cast_it(&mut engine), 9);
    // Nine mana for eight: the last one stays in the pool.
    assert_eq!(engine.state.players[0].mana_pool.len(), 1);
}

#[test]
fn an_elf_makes_its_own_mana_or_is_one_of_the_three() {
    let board = |plain| {
        holding(
            BEHEMOTH,
            vec![
                forests(4),
                vec![druid(), llanowar("llanowar")],
                elves(plain),
            ],
        )
    };
    // Four lands, one Elf for itself, three for the Druid.
    let mut engine = board(2);
    let paid = activations(&cast(&engine));
    assert_eq!(paid.len(), 1, "{paid:?}");
    assert!(!paid[0].1.contains(&"llanowar".to_string()), "{paid:?}");
    assert_eq!(cast_it(&mut engine), 8);
    assert!(engine.state.players[0].mana_pool.is_empty());
    // One Elf less: it cannot do both.
    assert!(!castable(&board(1)));
}

/// CR 302.6: only a creature's own `{T}` ability waits.
#[test]
fn elves_that_just_arrived_are_tapped_for_the_druid() {
    let mut fresh = [vec![druid(), llanowar("llanowar")], elves(1)].concat();
    for permanent in &mut fresh {
        permanent.summoning_sick = true;
    }
    let mut engine = holding(BEHEMOTH, vec![forests(5), fresh.clone()]);
    assert_eq!(cast_it(&mut engine), 8);
    assert!(!castable(&holding(BEHEMOTH, vec![forests(4), fresh])));
}

#[test]
fn the_automatic_payment_taps_no_more_than_needed() {
    // The lands are enough: no creature is tapped.
    let mut engine = holding("{2}{G}", vec![vec![druid()], elves(3), forests(3)]);
    assert_eq!(cast_it(&mut engine), 3);
    assert!(tapped(&engine).iter().all(|id| id.starts_with("forest")));
    // Three Elves are, without any land.
    let mut engine = holding("{2}{G}", vec![forests(2), vec![druid()], elves(3)]);
    assert_eq!(cast_it(&mut engine), 3);
    assert!(!tapped(&engine).iter().any(|id| id.starts_with("forest")));
}

#[test]
fn rangers_and_drum_pay_the_same_way() {
    let rangers = || {
        let text = "Tap two untapped Elves you control: Add one mana of any color.";
        ready(card("rangers", "Birchlore Rangers", ELF, "{G}", text))
    };
    let drum = || {
        let text = "{T}, Tap an untapped creature you control: Add one mana of any color.";
        card("drum", "Springleaf Drum", "Artifact", "{1}", text)
    };
    let mut engine = holding("{W}", vec![vec![rangers()], elves(2)]);
    assert_eq!(cast_it(&mut engine), 2);
    assert!(!castable(&holding("{W}", vec![vec![rangers()]])));
    // Four Elves, two colors.
    let mut engine = holding("{W}{U}", vec![vec![rangers()], elves(3)]);
    assert_eq!(cast_it(&mut engine), 4);

    let mut engine = holding("{W}", vec![vec![drum()], elves(1)]);
    assert_eq!(cast_it(&mut engine), 2);
    assert!(!castable(&holding("{W}", vec![vec![drum()]])));
    // The creature it taps makes no mana of its own.
    let board = vec![vec![drum(), llanowar("llanowar")]];
    assert!(!castable(&holding("{W}{G}", board)));
}

#[test]
fn a_spell_with_x_counts_the_mana_of_the_druid() {
    let spell = card("elf", "Long Rest", "Sorcery", "{X}{G}", "You gain X life.");
    let board = [forests(1), vec![druid()], elves(5)].concat();
    let engine = main_phase(board, vec![spell]);
    let greatest = engine
        .legal_priority_actions(0)
        .iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .filter_map(|action| action.decisions["xValue"].as_i64())
        .max();
    assert_eq!(greatest, Some(6));
}

fn payment(engine: &GameEngine, steps: &[&str]) -> Option<Value> {
    let steps = steps.iter().map(|id| (*id).to_string()).collect::<Vec<_>>();
    let payment = engine.payment_choice(0, &cast(engine), &steps).unwrap()?;
    Some(serde_json::to_value(payment).unwrap())
}

/// What the payment asks about the Druid: one question, not one per trio.
fn of_druid(payment: &Value) -> Value {
    let sources = payment["sources"].as_array().unwrap();
    let mut asked = sources
        .iter()
        .filter(|source| source["cardInstanceId"] == "druid");
    let source = asked.next().expect("the Druid can pay").clone();
    assert!(asked.next().is_none(), "{payment}");
    source
}

#[test]
fn the_player_chooses_the_elves_that_are_tapped() {
    let mut engine = holding(BEHEMOTH, vec![forests(5), vec![druid()], elves(4)]);
    let start = payment(&engine, &[]).unwrap();
    // The automatic payment says who makes what, and whom it taps.
    let automatic = start["automaticSteps"].as_array().unwrap();
    let told = automatic
        .iter()
        .find(|step| step["cardInstanceId"] == "druid")
        .expect("the Druid pays");
    assert_eq!(told["tapped"].as_array().unwrap().len(), 3);
    assert_eq!(told["mana"], json!(["G", "G", "G"]));

    assert_eq!(start["cost"], BEHEMOTH);
    assert!(start.get("costLeft").is_none(), "{start}");
    let source = of_druid(&start);
    assert_eq!(source["taps"], 3);
    assert_eq!(source["tappable"].as_array().unwrap().len(), 5);
    let id = source["actionId"].as_str().unwrap();
    for wrong in [
        id.to_string(),
        format!("{id}=elf-1,elf-2"),
        format!("{id}=elf-1,elf-2,elf-2"),
        format!("{id}=elf-1,elf-2,forest-0"),
        format!("{id}=elf-1,elf-2,nobody"),
    ] {
        assert!(payment(&engine, &[&wrong]).is_none(), "{wrong}");
    }
    let step = format!("{id}=elf-1,elf-3,druid");
    let after = payment(&engine, &[&step]).unwrap();
    assert_eq!(
        after["steps"][0]["tapped"],
        json!(["elf-1", "elf-3", "druid"])
    );
    assert_eq!(after["paid"], json!(["G", "G", "G"]));
    assert_eq!(after["costLeft"], "{5}");
    let action = engine
        .paid_by_hand(0, &cast(&engine), &[step])
        .unwrap()
        .expect("the payment is whole");
    engine
        .apply_checked_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    let tapped = tapped(&engine);
    for (id, expected) in [
        ("elf-0", false),
        ("elf-1", true),
        ("elf-2", false),
        ("elf-3", true),
        ("druid", true),
    ] {
        assert_eq!(tapped.contains(&id), expected, "{id}: {tapped:?}");
    }
}

/// Fifteen Elves make 560 trios with the Druid: none is listed to pay.
#[test]
fn fifteen_elves_are_one_question() {
    let mut engine = holding(BEHEMOTH, vec![vec![druid()], elves(15)]);
    let action = cast(&engine);
    let began = std::time::Instant::now();
    let start = payment(&engine, &[]).unwrap();
    let asked = began.elapsed();
    let source = of_druid(&start);
    assert_eq!(source["tappable"].as_array().unwrap().len(), 16);
    let id = source["actionId"].as_str().unwrap();
    let steps = [
        format!("{id}=elf-0,elf-1,elf-2"),
        format!("{id}=elf-3,elf-4,elf-5"),
        format!("{id}=elf-6,elf-7,elf-8"),
    ];
    let began = std::time::Instant::now();
    let paid = engine
        .paid_by_hand(0, &action, &steps)
        .unwrap()
        .expect("the payment is whole");
    println!("asked in {asked:?}, answered in {:?}", began.elapsed());
    engine
        .apply_checked_priority_action(&paid, &mut EmeritusDecisionProvider)
        .expect("the creature is cast");
    assert_eq!(tapped(&engine).len(), 9);
}

#[test]
fn what_is_left_of_a_cost_is_the_easiest_to_pay() {
    let left = |cost: &str, paid: &[&str]| {
        let paid = paid
            .iter()
            .map(|unit| (*unit).to_string())
            .collect::<Vec<_>>();
        cost_left(cost, &paid)
    };
    assert_eq!(
        left("{5}{G}{G}{G}", &["G", "G", "G"]).as_deref(),
        Some("{5}")
    );
    assert_eq!(left("{5}{G}", &["G", "G", "R"]).as_deref(), Some("{3}"));
    assert_eq!(left("{1}{G/W}{G}", &["G"]).as_deref(), Some("{1}{G/W}"));
    assert_eq!(left("{1}{G/W}{U}", &["W"]).as_deref(), Some("{1}{U}"));
    // Nothing paid, all paid, or mana spent as another color.
    assert_eq!(left("{5}{G}", &[]), None);
    assert_eq!(left("{1}{G}", &["G", "R"]), None);
    assert_eq!(left("{G}{G}", &["R"]), None);
}
