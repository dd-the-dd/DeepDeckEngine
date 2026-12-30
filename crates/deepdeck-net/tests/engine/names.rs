//! A card name chosen for good (Disruptor Flute), and a card with two faces: only the name it is cast by taxes it.

use super::*;
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind, GameStep};
use deepdeck_net::sym;
use deepdeck_oracle::oracle::OracleCardFace;

const DELVER: &str = "Delver of Secrets // Insectile Aberration";
const FACES: [Printed; 2] = [
    (
        "Delver of Secrets",
        "Creature — Human Wizard",
        "{U}",
        "1/1",
        "At the beginning of your upkeep, look at the top card of your library. You may reveal that card. If an instant or sorcery card is revealed this way, transform this creature.",
    ),
    (
        "Insectile Aberration",
        "Creature — Human Insect",
        "",
        "3/2",
        "Flying",
    ),
];
const FLUTE: Printed = (
    "Disruptor Flute",
    "Artifact",
    "{2}",
    "",
    "Flash\nAs this artifact enters, choose a card name.\nSpells with the chosen name cost {3} more to cast.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
);
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

/// A transforming card, by its two faces as printed.
fn transforming(name: &str, faces: [Printed; 2]) -> CardDefinition {
    let size = |size: &str| -> (Option<String>, Option<String>) {
        size.split_once('/')
            .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())))
    };
    let [front, back] = faces;
    let (power, toughness) = size(front.3);
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: format!("{} // {}", front.1, back.1),
            mana_cost: Some(front.2.into()),
            oracle_text: None,
            layout: Some("transform".into()),
            faces: faces
                .iter()
                .map(|(name, type_line, cost, printed, text)| {
                    let (power, toughness) = size(printed);
                    OracleCardFace {
                        id: (*name).into(),
                        name: (*name).into(),
                        type_line: (*type_line).into(),
                        mana_cost: Some((*cost).into()),
                        oracle_text: (*text).into(),
                        power,
                        toughness,
                        loyalty: None,
                    }
                })
                .collect(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(compilation.unexecutable_rule_count, 0, "{name}");
    // (a deck list has the whole name, the Engine shows the face that is up)
    CardDefinition {
        name: name.into(),
        ..compilation.card
    }
}

/// My main phase, one Island up and a Delver in hand, once the opponent's Flute has named a card in my draw step: whether
/// the Engine lets me cast the Delver, and whether the net does.
fn castable(table: &Table, chosen: &str) -> (bool, bool) {
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "draw", "players": [
        {"playerId": "me", "life": 20, "hand": [{"definitionId": DELVER}], "graveyard": [{"definitionId": DELVER}],
         "battlefield": [
            {"definitionId": DELVER, "transformed": true, "noEnterTriggers": true},
            {"definitionId": "Island", "noEnterTriggers": true}]},
        {"playerId": "opponent", "life": 20, "hand": [{"definitionId": "Disruptor Flute"}], "manaPool": ["C", "C"]}]});
    let wanted = format!("Choose {chosen}");
    let mut named = false;
    let (state, request) = table.play(&there, |state, request| {
        let find = |is: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(is);
        if let Some(i) = find(&|o| o.label == wanted) {
            named = true;
            return Some(i);
        }
        if request.kind != DecisionKind::Priority {
            return Some(0);
        }
        if request.player_id == "me" && state.step == GameStep::PrecombatMain {
            return None;
        }
        let flute = find(&|o| request.player_id != "me" && o.kind == ActionKind::CastSpell);
        flute.or_else(|| find(&|o| o.kind == ActionKind::PassPriority))
    });
    assert!(named, "{chosen} was never asked");
    let engine = request.options.iter().any(|o| {
        let id = o.card_instance_id.as_deref().unwrap_or_default();
        o.kind == ActionKind::CastSpell && name_of(&state, id) == "Delver of Secrets"
    });
    let marking = table.marking(&state, "me");
    // the Engine taps the Island as the spell is paid for, the net in a move of its own
    let moves = table.net.enabled_transitions(&marking);
    let tap = moves.iter().find(|t| t.is("mana")).expect("the Island");
    let net = table
        .net
        .enabled_transitions(&table.net.fire(&marking, tap));
    (
        engine,
        net.iter()
            .any(|t| t.is("cast") && t.card.is_some_and(|c| c == *DELVER)),
    )
}

#[test]
fn naming_the_back_of_a_transforming_card_taxes_nothing() {
    let delver = transforming(DELVER, FACES);
    let mut mine = vec![delver; 3];
    mine.push(compiled(ISLAND));
    let table = Table::of([mine, vec![compiled(FLUTE)]]);
    let has = |name: &str| {
        let place = sym!("named:opponent:Disruptor Flute:{name}");
        table.net.places.contains_key(&place)
    };
    assert!(has("Delver of Secrets"));
    assert!(!has("Insectile Aberration") && !has(DELVER));
    assert_eq!(castable(&table, "Insectile Aberration"), (true, true));
    assert_eq!(castable(&table, "Delver of Secrets"), (false, false));
}
