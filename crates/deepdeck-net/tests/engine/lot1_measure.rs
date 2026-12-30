//! Temporary: what the net plays, tells and forgets of the cards of the lot.

use super::*;
use deepdeck_net::build::unread::silent_parts;

#[test]
fn what_the_net_does_of_each_card() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../deepdeck-parser-fixture-runner/fixtures"
    );
    let land = |name: &'static str, line: &'static str| compiled((name, line, "", "", ""));
    let basics = [
        land("Plains", "Basic Land — Plains"),
        land("Island", "Basic Land — Island"),
        land("Swamp", "Basic Land — Swamp"),
        land("Mountain", "Basic Land — Mountain"),
        land("Forest", "Basic Land — Forest"),
        compiled(("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "")),
        compiled((
            "Lightning Bolt",
            "Instant",
            "{R}",
            "",
            "Lightning Bolt deals 3 damage to any target.",
        )),
        compiled((
            "Ornithopter",
            "Artifact Creature — Thopter",
            "{0}",
            "0/2",
            "Flying",
        )),
    ];
    let ir = |cards: &[CardDefinition]| {
        Ir::parse(&serde_json::to_string(cards).expect("cards")).expect("cards")
    };
    let around = ir(&basics);
    let files = std::env::var("LOT_FILES").unwrap_or_default();
    let names = std::env::var("LOT_NAMES").unwrap_or_default();
    let names: BTreeSet<&str> = names.split('|').collect();
    let mut seen = BTreeSet::new();
    for file in files.split_whitespace() {
        let text = std::fs::read_to_string(format!("{folder}/{file}")).expect("a fixture file");
        let held: Value = serde_json::from_str(&text).expect("a fixture file");
        for case in held["cases"].as_array().expect("cases") {
            let asked = &case["request"];
            let name = asked["cardName"].as_str().unwrap_or("").to_owned();
            if case["expect"]["outcome"] != "success"
                || !names.contains(name.as_str())
                || !seen.insert(name.clone())
            {
                continue;
            }
            let word = |v: &Value, k: &str| v[k].as_str().map(str::to_owned);
            let creature = word(asked, "typeLine")
                .unwrap_or_default()
                .contains("Creature");
            let given = |k: &str| word(asked, k).or(creature.then(|| "2".to_owned()));
            let faces = serde_json::from_value(asked["faces"].clone()).unwrap_or_default();
            let made = compile_playable_card(PlayableCardInput {
                id: name.clone(),
                face_id: None,
                is_token: false,
                is_game_piece: false,
                is_sideboard: false,
                power: given("power"),
                toughness: given("toughness"),
                oracle: OracleCardParseRequest {
                    card_name: name.clone(),
                    type_line: word(asked, "typeLine").unwrap_or_default(),
                    mana_cost: word(asked, "manaCost"),
                    oracle_text: word(asked, "oracleText"),
                    layout: word(asked, "layout"),
                    faces,
                },
            });
            let made = match made {
                Ok(made) => made,
                Err(error) => {
                    println!("LOT {name} | NOT COMPILED {error}");
                    continue;
                }
            };
            let read = format!(
                "{} unread abilities {}",
                made.unexecutable_rule_count, made.unsupported_ability_count
            );
            let card = ir(&[made.card]).items()[0].clone();
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut deck = vec![card.clone(); 4];
                deck.extend_from_slice(around.items());
                let net =
                    build_petri_net(&deck, around.items(), false, 0, None, &Breath::default());
                let told = net.unread.get(&Sym::from(name.as_str())).cloned();
                let silent = silent_parts(&card, around.items(), &Breath::default());
                format!(
                    "told {:?} | unclassified {:?} | silent {silent:?}",
                    told.unwrap_or_default(),
                    net.unclassified
                )
            }));
            println!(
                "LOT {name} | unplayed rules {read} | {}",
                answer.unwrap_or_else(|_| "PANIC".into())
            );
            println!("RULES {name} | {}", card.get("rules").json(false));
        }
    }
}
