//! The card on top of the library, revealed and cast for free against the triggering spell's mana value (CR 202.3, 608.2g),
//! or exiled and cast until its owner's next turn (CR 611.2a): the same ends as the Engine's.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "");
const PIKER: Printed = (
    "Goblin Piker",
    "Creature — Goblin Warrior",
    "{1}{R}",
    "2/1",
    "",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const CRAFTER: Printed = (
    "Rashmi, Eternities Crafter",
    "Legendary Creature — Elf Druid",
    "{2}{G}{U}",
    "2/3",
    "Whenever you cast your first spell each turn, reveal the top card of your library. You may cast it without paying its mana cost if it's a spell with lesser mana value. If you don't cast it, put it into your hand.",
);
const BALANCE: Printed = (
    "Powerbalance",
    "Enchantment",
    "{R}{R}",
    "",
    "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, you may cast that card without paying its mana cost if the two spells have the same mana value.",
);
const AERIE: Printed = (
    "Nivix, Aerie of the Firemind",
    "Land",
    "",
    "",
    "{T}: Add {C}.\n{2}{U}{R}, {T}: Exile the top card of your library. Until your next turn, you may cast it if it's an instant or sorcery spell.",
);

fn table() -> Table {
    let mut deck = vec![CRAFTER, BALANCE, AERIE];
    for card in [PIKER, GIANT, BOLT] {
        deck.extend([card; 8]);
    }
    deck.extend([MOUNTAIN; 33]);
    Table::new(&deck, &deck)
}

/// `caster` with a Hill Giant to cast in their main phase, this permanent of mine, and this card all over my library.
fn position(caster: &str, permanent: &str, top: &str) -> Value {
    let players = ["me", "opponent"].map(|q| {
        let mut player =
            json!({"playerId": q, "life": 20, "library": vec![json!({"definitionId": top}); 6]});
        if q == "me" {
            player["battlefield"] = json!([at(permanent, json!({}))]);
        }
        if q == caster {
            player["hand"] = json!([{"definitionId": "Hill Giant"}]);
            player["manaPool"] = json!(["R", "R", "R", "R"]);
        }
        player
    });
    json!({"turnNumber": 3, "activePlayerId": caster, "step": "precombatMain", "players": players})
}

fn seen(marking: &Marking) -> Vec<String> {
    let zones = ["hand:me", "lib:me", "exile:me", "gy:me", "creatures:me"];
    let mut read = held(marking, &zones);
    read.extend(held(
        marking,
        &["creatures:opponent", "hand:me:Goblin Piker"],
    ));
    read
}

/// Each end the Engine comes to once the Hill Giant is cast, every answer of mine followed.
fn engine_ends(table: &Table, position: &Value) -> BTreeSet<Vec<String>> {
    let mut found = BTreeSet::new();
    let mut paths: Vec<Vec<usize>> = vec![vec![]];
    while let Some(path) = paths.pop() {
        let (mut cast, mut asked) = (false, 0);
        let mut more = vec![];
        let (after, _) = table.play(position, |state, request| {
            if request.kind == DecisionKind::Priority {
                let wanted = if cast {
                    ActionKind::PassPriority
                } else {
                    ActionKind::CastSpell
                };
                if cast && state.stack.is_empty() {
                    return None;
                }
                cast = true;
                return request.options.iter().position(|o| o.kind == wanted);
            }
            let answer = path.get(asked).copied().unwrap_or(0);
            if asked >= path.len() {
                more.push((asked, request.options.len()));
            }
            asked += 1;
            Some(answer)
        });
        for (depth, options) in more {
            for other in 1..options {
                let mut next = path.clone();
                next.resize(depth, 0);
                next.push(other);
                paths.push(next);
            }
        }
        found.insert(seen(&table.marking(&after, "me")));
    }
    found
}

/// The same in the net, the card on top being `top`.
fn net_ends(table: &Table, position: &Value, caster: &str, top: &str) -> BTreeSet<Vec<String>> {
    let (state, _) = table.play(position, |_, _| None);
    let (net, mut start) = (table.net, table.marking(&state, "me"));
    let held = Sym::from(format!("hand:{caster}:Hill Giant"));
    if start.at(held) < 1.0 {
        start.add(held, 1.0); // a card of the opponent's hand, that I do not see
    }
    let moves = net.enabled_transitions(&start);
    let mut waiting: Vec<Marking> = moves
        .iter()
        .filter(|t| t.is("cast") && t.side == Some(caster.into()))
        .filter(|t| t.card == Some("Hill Giant".into()))
        .map(|t| net.resolve_held(&net.fire(&start, t)))
        .collect();
    assert!(!waiting.is_empty(), "the net lets it be cast");
    let (mut found, mut met) = (BTreeSet::new(), BTreeSet::new());
    while let Some(marking) = waiting.pop() {
        let mut over = true;
        for t in net.enabled_transitions(&marking) {
            let given = t.inputs.iter().any(|(p, _)| p.starts_with("given"));
            let goes_on = t.is("trigger")
                || t.is("clear")
                || t.is("draw") && t.card == Some(top.into())
                || t.is("cast") && given;
            if !goes_on {
                continue;
            }
            over = false;
            let after = net.resolve_held(&net.fire(&marking, &t));
            if met.insert(format!("{:?}", deepdeck_net::marking::marking_key(&after))) {
                waiting.push(after);
            }
        }
        if over {
            found.insert(seen(&marking));
        }
    }
    found
}

fn same(caster: &str, permanent: &str, top: &str) -> usize {
    let table = table();
    let position = position(caster, permanent, top);
    let ends = engine_ends(&table, &position);
    assert_eq!(
        net_ends(&table, &position, caster, top),
        ends,
        "{permanent}, {top}"
    );
    ends.len()
}

#[test]
fn a_lesser_spell_is_cast_or_goes_to_the_hand() {
    assert_eq!(same("me", CRAFTER.0, "Goblin Piker"), 2);
}

#[test]
fn a_land_or_an_equal_spell_goes_to_the_hand() {
    for top in ["Mountain", "Hill Giant"] {
        assert_eq!(same("me", CRAFTER.0, top), 1);
    }
}

#[test]
fn a_spell_of_the_same_value_is_cast_or_stays_on_top() {
    assert_eq!(same("opponent", BALANCE.0, "Hill Giant"), 2);
}

#[test]
fn a_spell_of_another_value_stays_on_top() {
    for top in ["Mountain", "Goblin Piker"] {
        assert_eq!(same("opponent", BALANCE.0, top), 1);
    }
}

/// Every move that makes this trigger names the value of its spell: none leaves it where nothing resolves it.
#[test]
fn no_move_makes_a_trigger_without_its_value() {
    let table = table();
    let moves = table.net.transitions.all();
    for card in [CRAFTER, BALANCE] {
        for q in ["me", "opponent"] {
            let front = format!("trig:{q}:{}:", card.0);
            let made: BTreeSet<Sym> = moves
                .iter()
                .flat_map(|t| &t.outputs)
                .map(|(p, _)| *p)
                .filter(|p| p.starts_with(&front))
                .collect();
            assert!(!made.is_empty(), "{front}");
            for place in made {
                let resolved = moves
                    .iter()
                    .any(|t| t.inputs.iter().any(|(p, _)| *p == place));
                assert!(place.contains('@') && resolved, "{place}");
            }
        }
    }
}

/// The card on top, once exiled by the net's own moves: playable through the opponent's turn, not in my next one.
#[test]
fn the_net_ends_the_permission_as_my_next_turn_begins() {
    let table = table();
    let net = table.net;
    for (top, held) in [("Lightning Bolt", 1.0), ("Goblin Piker", 0.0)] {
        let position = aerie(top);
        let (state, _) = table.play(&position, |_, _| None);
        let start = table.marking(&state, "me");
        let place = format!("playable:me:{top}");
        let read = |marking: &Marking| vec![marking.of(&place).to_string()];
        let mut later = position.clone();
        later["activePlayerId"] = json!("opponent");
        later["turnNumber"] = json!(4);
        let (state, _) = table.play(&later, |_, _| None);
        let their_turn = table.marking(&state, "me");
        let moves = net.enabled_transitions(&start);
        let used: Vec<_> = moves
            .iter()
            .filter(|t| t.is("activate") && t.card == Some(AERIE.0.into()))
            .collect();
        assert!(!used.is_empty());
        for t in used {
            let asked = net.resolve_held(&net.fire(&start, t));
            let shown = net.enabled_transitions(&asked);
            let shown = shown
                .iter()
                .find(|t| t.is("draw") && t.card == Some(top.into()));
            let made = net.resolve_held(&net.fire(&asked, shown.expect("the card is exiled")));
            assert_eq!((made.of("exile:me"), made.of(&place)), (1.0, held));
            let ends = outcomes(net, &made, "phase:opponent:precombatMain", read);
            assert_eq!(ends, BTreeSet::from([vec![held.to_string()]]), "{top}");
            // the opponent's turn finds the same cards in exile, and ends
            let mut from = their_turn.clone();
            for zone in ["playable", "playableNext", "playableSoon"] {
                let kept = format!("{zone}:me:{top}");
                from.set(Sym::from(kept.as_str()), made.of(&kept));
            }
            let ends = outcomes(net, &from, "phase:me:precombatMain", read);
            assert_eq!(ends, BTreeSet::from([vec!["0".to_string()]]), "{top}");
        }
    }
}

fn aerie(top: &str) -> Value {
    let mut position = position("me", AERIE.0, top);
    position["players"][0]["hand"] = json!([]);
    position["players"][0]["manaPool"] = json!(["U", "R", "R", "R"]);
    position["players"][0]["battlefield"] =
        json!([at(AERIE.0, json!({})), at("Mountain", json!({}))]);
    position
}

/// Whether the card exiled may be cast: at once, in the opponent's turn, in my next turn.
fn exiled_and_cast(top: &str) -> Vec<bool> {
    let table = table();
    let position = aerie(top);
    let cast = format!("cast {top}");
    [3, 4, 5]
        .map(|turn| {
            let mut activated = false;
            let (state, request) = table.play_turns(&position, 3, |state, request| {
                let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
                if mine && !activated {
                    activated = true;
                    return request.options.iter().position(|o| {
                        o.kind == ActionKind::ActivateAbility
                            && o.decisions.get("manaAbility") != Some(&json!(true))
                    });
                }
                if mine && state.stack.is_empty() && state.turn_number == turn {
                    return None;
                }
                let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
                Some(request.options.iter().position(pass).unwrap_or(0))
            });
            let engine = offered(&state, &request).contains(&cast);
            let marking = with_mana(&table.marking(&state, "me"));
            assert_eq!(
                allowed(table.net, &marking).contains(&cast),
                engine,
                "turn {turn}"
            );
            engine
        })
        .to_vec()
}

#[test]
fn the_exiled_instant_is_cast_until_my_next_turn() {
    assert_eq!(exiled_and_cast("Lightning Bolt"), [true, true, false]);
}

#[test]
fn another_card_stays_in_exile() {
    assert_eq!(exiled_and_cast("Goblin Piker"), [false, false, false]);
}
