//! "Return target legendary creature to its owner's hand": a legendary token is one, it ceases to exist once it has left, and
//! with none in play the ability cannot be activated (CR 602.2b, 704.5d). Played by the Engine, then by the net's moves.

use super::*;

const HALL: Printed = (
    "Quiet Hall",
    "Land",
    "",
    "",
    "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
);
const CALL: Printed = (
    "Old Call",
    "Sorcery",
    "{0}",
    "",
    "Create Old Hunger, a legendary 6/6 black Avatar creature token with flying.",
);
const BEARS: Printed = ("Plain Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

/// The hall in play with Plain Bears, and these cards in hand.
fn position(hand: &[&str]) -> Value {
    let hand: Vec<Value> = hand.iter().map(|c| json!({"definitionId": c})).collect();
    let library = vec![json!({"definitionId": "Swamp"}); 6];
    json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "library": library.clone(),
         "battlefield": [at("Quiet Hall", json!({})), at("Plain Bears", json!({}))]},
        {"playerId": "opponent", "life": 20, "library": library},
    ]})
}

fn table() -> Table {
    let mine = [[HALL, CALL, BEARS].as_slice(), &[SWAMP; 6]].concat();
    Table::new(&mine, &[SWAMP; 6])
}

/// The ability that returns a creature, among the moves I may make here.
fn returns(net: &Live, marking: &Marking) -> Vec<Arc<deepdeck_net::Transition>> {
    let moves = net.enabled_transitions(marking).into_iter();
    moves
        .filter(|t| t.is("activate") && t.id.starts_with("act:me:Quiet Hall"))
        .collect()
}

fn hall(state: &GameState, request: &EngineDecisionRequest) -> Option<usize> {
    let is_it =
        |o: &LegalAction| o.kind == ActionKind::ActivateAbility && !targeted(state, o).is_empty();
    request.options.iter().position(is_it)
}

#[test]
fn with_no_legendary_creature_it_is_not_activated() {
    let table = table();
    let (state, request) = table.play(&position(&[]), |_, _| None);
    assert_eq!(hall(&state, &request), None, "the Engine has a target");
    let marking = table.net().settle(&table.marking(&state, "me"));
    let found: Vec<Sym> = returns(table.net(), &marking)
        .iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(found, [] as [Sym; 0]);
}

#[test]
fn a_legendary_token_is_its_target_and_is_gone_for_good() {
    let table = table();
    // the token is made, then I am asked again: `before` is the position with it
    let (before, request) = table.play(&position(&["Old Call"]), |state, request| {
        let of = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        let made = state.players[0]
            .battlefield
            .iter()
            .any(|c| c.definition.name == "Old Hunger");
        if made && request.player_id == "me" {
            return None;
        }
        of("Old Call").or_else(|| of("Pass"))
    });
    let at = hall(&before, &request).expect("the Engine targets the token");
    assert_eq!(targeted(&before, &request.options[at]), ["Old Hunger"]);
    let net = table.net();
    let marking = net.settle(&table.marking(&before, "me"));
    let there = |m: &Marking| {
        let zones = ["bf", "new", "tapped"].iter();
        zones.map(|z| m.at(sym!("{z}:me:Old Hunger"))).sum::<f64>()
    };
    assert_eq!(there(&marking), 1.0, "{marking:?}");
    let ways = returns(net, &marking);
    assert!(
        !ways.is_empty(),
        "{:?}",
        lacking(net, &marking, "act:me:Quiet Hall")
    );
    for way in ways {
        let after = net.settle(&net.resolve_held(&net.fire(&marking, &way)));
        assert_eq!(there(&after), 0.0, "{}", way.id);
        assert_eq!(after.of("hand:me"), marking.of("hand:me"), "{}", way.id);
        assert_eq!(after.of("creatures:me"), 1.0, "{}", way.id);
    }
}
