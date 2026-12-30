//! "You may cast this card from your graveyard or from exile" (CR 601.3b): from both zones, for its cost and at its timing.

use super::*;

const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "");
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "");
const IMMORTAL: Printed = (
    "Squee, the Immortal",
    "Legendary Creature — Goblin",
    "{1}{R}{R}",
    "3/2",
    "You may cast this card from your graveyard or from exile.",
);
const SWORDS: Printed = (
    "Swords to Plowshares",
    "Instant",
    "{W}",
    "",
    "Exile target creature. Its controller gains life equal to its power.",
);
const NAME: &str = "Squee, the Immortal";

fn table() -> Table {
    let mut deck = vec![IMMORTAL; 2];
    deck.extend([SWORDS; 4]);
    deck.extend([MOUNTAIN; 30]);
    deck.extend([PLAINS; 24]);
    Table::new(&deck, &deck)
}

/// My main phase, or the opponent's, with this mana and these cards of mine.
fn position(active: &str, pool: &[&str], mine: Value) -> Value {
    let library = vec![json!({"definitionId": "Mountain"}); 15];
    let land = at("Mountain", json!({"tapped": true}));
    let mut me = json!({"playerId": "me", "life": 20, "manaPool": pool, "battlefield": [land], "library": library});
    let more = mine.as_object().expect("fields").clone();
    me.as_object_mut().expect("a player").extend(more);
    json!({"turnNumber": 3, "activePlayerId": active, "step": "precombatMain", "players": [
        me, {"playerId": "opponent", "life": 20, "library": library},
    ]})
}

/// Whether I may cast it, as both say at my first decision.
fn castable(table: &Table, position: &Value) -> bool {
    let asked = table.try_turns(position, 1, |_, request| {
        let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
        (request.player_id != "me")
            .then(|| request.options.iter().position(pass))
            .flatten()
    });
    let cast = format!("cast {NAME}");
    // (a player who can do nothing is not asked)
    let (state, engine) = match asked.filter(|(_, request)| request.player_id == "me") {
        Some((state, request)) => {
            let engine = offered(&state, &request).contains(&cast);
            (state, engine)
        }
        None => (table.placed(position), false),
    };
    let marking = table.marking(&state, "me");
    let net = allowed(table.net, &marking).contains(&cast);
    assert_eq!(
        net,
        engine,
        "{:?}",
        lacking(table.net, &marking, "cast:me:Squee")
    );
    engine
}

#[test]
fn it_is_cast_from_the_graveyard_or_from_exile() {
    let table = table();
    let there = json!([{"definitionId": NAME}]);
    let enough = ["R", "R", "R"];
    for zone in ["graveyard", "exile"] {
        let cards = json!({ zone: there });
        assert!(
            castable(&table, &position("me", &enough, cards.clone())),
            "{zone}"
        );
        // not without its cost, nor when a creature may not be cast
        assert!(!castable(
            &table,
            &position("me", &["R", "R"], cards.clone())
        ));
        assert!(!castable(&table, &position("opponent", &enough, cards)));
    }
}

#[test]
fn it_leaves_the_exile_it_is_cast_from() {
    let table = table();
    let position = position(
        "me",
        &["R", "R", "R"],
        json!({"exile": [{"definitionId": NAME}]}),
    );
    let (state, _) = table.play(&position, |_, _| None);
    let start = table.marking(&state, "me");
    let mut cast = false;
    let (after, _) = table.play(&position, |state, request| {
        let wanted = if cast {
            ActionKind::PassPriority
        } else {
            ActionKind::CastSpell
        };
        if cast && state.stack.is_empty() {
            return None;
        }
        cast = true;
        request.options.iter().position(|o| o.kind == wanted)
    });
    let seen = |marking: &Marking| held(marking, &["exile:me", "creatures:me", "gy:me", "mana:me"]);
    let expected = seen(&table.marking(&after, "me"));
    let net = table.net;
    let moves = net.enabled_transitions(&start);
    let casts: Vec<_> = moves
        .iter()
        .filter(|t| t.is("cast") && t.card == Some(NAME.into()))
        .collect();
    assert!(!casts.is_empty());
    for t in casts {
        let made = net.resolve_held(&net.fire(&start, t));
        assert_eq!(seen(&made), expected, "{}", t.id);
        assert!(!allowed(net, &with_mana(&made)).contains(&format!("cast {NAME}")));
    }
}

/// A spell of the net's own exiles it: it may be cast from there then.
#[test]
fn a_card_the_net_exiles_is_castable() {
    let table = table();
    let mine = json!({
        "hand": [{"definitionId": "Swords to Plowshares"}],
        "battlefield": [at(NAME, json!({}))],
    });
    let (state, _) = table.play(&position("me", &["W"], mine), |_, _| None);
    let (net, start) = (table.net, table.marking(&state, "me"));
    let cast = format!("cast {NAME}");
    assert!(!allowed(net, &with_mana(&start)).contains(&cast));
    let moves = net.enabled_transitions(&start);
    let exiles: Vec<_> = moves
        .iter()
        .filter(|t| t.is("cast") && t.card == Some("Swords to Plowshares".into()))
        .collect();
    assert!(!exiles.is_empty());
    for t in exiles {
        let made = net.resolve_held(&net.fire(&start, t));
        assert_eq!(made.of("exile:me"), 1.0, "{}", t.id);
        assert!(allowed(net, &with_mana(&made)).contains(&cast), "{}", t.id);
    }
}
