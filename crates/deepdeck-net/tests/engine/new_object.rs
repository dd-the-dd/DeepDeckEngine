//! A creature that has left the battlefield is a new object when it is back, and another one of its name never was it (CR 400.7):
//! what the first had (counters, a bonus until end of turn, damage) is not on the second. Played by the Engine, then by the
//! net's moves from the position before the creature leaves.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::kinds::{in_play_places, power_of, toughness_of};
use deepdeck_net::sym;

const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{0}", "2/2", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");

/// A free instant with this text, or a sorcery.
const fn spell(name: &'static str, text: &'static str) -> Printed {
    (name, "Instant", "{0}", "", text)
}
const GROWTH: Printed = spell("Plain Growth", "Put two +1/+1 counters on target creature.");
const WITHER: Printed = spell("Plain Wither", "Put a -1/-1 counter on target creature.");
const PUMP: Printed = spell(
    "Plain Pump",
    "Target creature gets +2/+2 until end of turn.",
);
const SHOCK: Printed = spell(
    "Plain Shock",
    "Plain Shock deals 1 damage to target creature.",
);
const KILL: Printed = spell("Plain Kill", "Destroy target creature.");
const BURN: Printed = spell(
    "Plain Burn",
    "Plain Burn deals 5 damage to target creature.",
);
const EXILE: Printed = spell("Plain Exile", "Exile target creature.");
const BOUNCE: Printed = spell(
    "Plain Bounce",
    "Return target creature to its owner's hand.",
);
const BLINK: Printed = spell(
    "Plain Blink",
    "Exile target creature you control, then return it to the battlefield under your control.",
);
const RITE: Printed = spell(
    "Plain Rite",
    "As an additional cost to cast this spell, sacrifice a creature.\nYou gain 1 life.",
);
const CALL: Printed = spell("Plain Call", "Create a 2/2 green Bear creature token.");

const RETURN: Printed = spell(
    "Plain Return",
    "Exile target creature you control, then return it to the battlefield under its owner's control with a +1/+1 counter on it.",
);
const BANNER: Printed = (
    "Plain Banner",
    "Enchantment",
    "{0}",
    "",
    "Creatures you control get +1/+1.",
);
const FLING: Printed = spell(
    "Plain Fling",
    "As an additional cost to cast this spell, sacrifice a creature.\nPlain Fling deals damage equal to the sacrificed creature's power to any target.",
);

const SWEEP: Printed = spell("Plain Sweep", "Destroy all nonland permanents.");
const PUP: Printed = (
    "Plain Pup",
    "Creature — Dog",
    "{0}",
    "1/1",
    "This creature enters with two +1/+1 counters on it.",
);
const DEN: Printed = (
    "Plain Den",
    "Land",
    "",
    "",
    "{0}: Until end of turn, this land becomes a 2/2 green Bear creature. It's still a land.",
);

const GEAR: Printed = (
    "Plain Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1.\nEquip {5}",
);
const WINGS: Printed = (
    "Flying Gear",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1 and has flying.\nEquip {5}",
);

/// My creatures: how many of a card, their size, and what is marked on them; and where my Equipment is.
fn bodies(net: &Live, marking: &Marking) -> Vec<String> {
    let me = Sym::new("me");
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter().filter(|((side, _), _)| *side == me) {
        let places = in_play_places(net, *side, *kind);
        let there: f64 = places.iter().map(|p| marking.at(*p)).sum();
        if there <= 0.0 {
            continue;
        }
        let mut text = format!(
            "{} x{there} {}/{}",
            info.card.unwrap_or(*kind),
            power_of(me, *kind, info).value(marking),
            toughness_of(me, *kind, info).value(marking),
        );
        for mark in ["ctr", "mctr", "dmg", "dmgEach"] {
            let n = marking.at(sym!("{mark}:me:{kind}"));
            if n != 0.0 {
                text += &format!(" {mark} {n}");
            }
        }
        held.push(text);
    }
    let gear = |p: &Sym| p.starts_with("loose:me:") || p.starts_with("carry:me:");
    let worn = marking.iter().filter(|(p, v)| *v != 0.0 && gear(p));
    held.extend(worn.map(|(p, v)| format!("{p} {v}")));
    held.sort();
    held
}

/// I cast these one after the other: one marks a creature, the others follow until another one is there. What is wrong with
/// the last creature in the net, its moves played from the position the mark leaves.
fn wrong(acts: &[Printed]) -> Option<String> {
    wrong_from(&[], acts, None)
}
/// The same with these in play from the start, and one of them cast `again` in the end, back in hand.
fn wrong_from(
    there: &[(Printed, Value)],
    acts: &[Printed],
    again: Option<Printed>,
) -> Option<String> {
    let title = there.iter().map(|(card, _)| card).chain(acts).map(|c| c.0);
    let title = title.collect::<Vec<_>>().join(", ");
    let mut mine = acts.to_vec();
    mine.extend(there.iter().map(|(card, _)| *card));
    let mut field = vec![at("Swamp", json!({}))];
    field.extend(
        there
            .iter()
            .map(|(card, fields)| at(card.0, fields.clone())),
    );
    mine.extend([SWAMP; 12]);
    let table = Table::new(&mine, &[SWAMP; 12]);
    let library = vec![json!({"definitionId": "Swamp"}); 8];
    let hand: Vec<Value> = acts.iter().map(|c| json!({"definitionId": c.0})).collect();
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "library": library, "battlefield": field},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let mut shown: Vec<GameState> = vec![];
    let names: Vec<&str> = acts.iter().chain(&again).map(|c| c.0).collect();
    let _ = table.play(&position, |state, request| {
        let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine || !state.stack.is_empty() {
            return request.options.iter().position(pass).or(Some(0));
        }
        shown.push(state.clone());
        let next = names.get(shown.len() - 1)?;
        let cast = request.options.iter().position(|o| {
            let id = o.card_instance_id.as_ref();
            o.kind == ActionKind::CastSpell && id.is_some_and(|id| name_of(state, id) == *next)
        });
        Some(cast.unwrap_or_else(|| panic!("{title}: the Engine does not offer {next}")))
    });
    assert_eq!(shown.len(), names.len() + 1, "{title}");
    let last = &shown.last().expect("a state").players[0];
    let there = last.battlefield.iter();
    let there: Vec<&str> = there.map(|c| c.definition.name.as_str()).collect();
    let sizes = GameEngine::calculated_permanent_stats(shown.last().expect("a state"));
    let creature = last.battlefield.iter().any(|c| {
        let size = sizes.get(&c.instance_id);
        size.is_some_and(|size| size.current_toughness.is_some())
    });
    if !creature {
        let hand = last.hand.len();
        return Some(format!(
            "{title}: no creature in the Engine, {there:?}, {hand} in hand"
        ));
    }
    let read = |state: &GameState| table.whole(|| bodies(table.net(), &table.marking(state, "me")));
    let expected = read(shown.last().expect("a state"));
    let marks = [GROWTH.0, WITHER.0, PUMP.0, SHOCK.0];
    let mark = acts.iter().position(|c| marks.contains(&c.0));
    let from = mark.expect("a mark") + 1;
    let marked = read(&shown[from]);
    assert_ne!(expected, marked, "{title}: nothing was on the first one");
    let ends = table.whole(|| {
        let mut now = vec![table.marking(&shown[from], "me")];
        for name in &names[from..] {
            let mut next = vec![];
            for marking in &now {
                for t in table.net().enabled_transitions(marking) {
                    if t.is("cast") && t.card == Some(Sym::from(*name)) {
                        next.push(table.net().settle(&table.net().fire(marking, &t)));
                    }
                }
            }
            now = next;
        }
        now.iter()
            .map(|m| bodies(table.net(), m))
            .collect::<BTreeSet<_>>()
    });
    (ends != BTreeSet::from([expected.clone()])).then(|| {
        format!("{title}: marked {marked:?}, then {expected:?} in the Engine, {ends:?} in the net")
    })
}

/// What is wrong for each of these lists of cards cast.
fn all_right(cases: impl IntoIterator<Item = Vec<Printed>>) {
    let faults: Vec<String> = cases.into_iter().filter_map(|acts| wrong(&acts)).collect();
    assert!(
        faults.is_empty(),
        "{} wrong:\n{}",
        faults.len(),
        faults.join("\n")
    );
}

#[test]
fn a_new_object_has_nothing_of_the_one_that_left() {
    all_right([GROWTH, WITHER, PUMP, SHOCK].into_iter().flat_map(|mark| {
        let leaves = [KILL, BURN, EXILE, RITE].into_iter();
        leaves
            .flat_map(move |leaves| {
                [
                    vec![BEAR, mark, leaves, BEAR],
                    vec![CALL, mark, leaves, CALL],
                ]
            })
            .chain([vec![BEAR, mark, BLINK]])
    }));
}
/// So has a creature back in hand and cast again.
#[test]
fn a_creature_cast_again_has_nothing_of_what_it_had() {
    let mut faults = vec![];
    for mark in [GROWTH, WITHER, PUMP, SHOCK] {
        for (card, fields) in [(BEAR, json!({})), (PUP, json!({"counters": {"+1/+1": 2}}))] {
            faults.extend(wrong_from(&[(card, fields)], &[mark, BOUNCE], Some(card)));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
/// It is back with counters of its own, and only those.
#[test]
fn what_it_comes_back_with_is_its_own() {
    all_right([GROWTH, WITHER, PUMP].map(|mark| vec![BEAR, mark, RETURN]));
}
/// A bonus another permanent gives is there for the next one too.
#[test]
fn what_another_permanent_gives_stays() {
    for mark in [GROWTH, WITHER, PUMP] {
        all_right(
            [
                vec![BEAR, mark, KILL, BEAR],
                vec![BEAR, mark, BLINK],
                vec![CALL, mark, KILL, CALL],
            ]
            .map(|acts| [vec![BANNER], acts].concat()),
        );
    }
}
/// What reads the creature that left reads it as it last was.
#[test]
fn its_last_size_is_still_read() {
    let table = Table::new(&[BEAR, GROWTH, FLING, SWAMP, SWAMP], &[SWAMP; 8]);
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [{"definitionId": FLING.0}],
         "battlefield": [at("Swamp", json!({})), at(BEAR.0, json!({"counters": {"+1/+1": 2}}))]},
        {"playerId": "opponent", "life": 20, "library": vec![json!({"definitionId": "Swamp"}); 4]},
    ]});
    let start = table.marking(&table.placed(&position), "me");
    assert_eq!(bodies(table.net(), &start), ["Plain Bear x1 4/4 ctr 2"]);
    let casts = table.net().enabled_transitions(&start);
    let casts = casts
        .iter()
        .filter(|t| t.is("cast") && t.card == Some(Sym::from(FLING.0)));
    let ends: Vec<f64> = casts
        .map(|t| table.net().settle(&table.net().fire(&start, t)))
        .map(|end| end.at(sym!("lifeLost:opponent")))
        .collect();
    assert!(ends.contains(&4.0), "{ends:?}");
}
/// The permanent that gives it leaves with the creature: the next one has nothing of either.
#[test]
fn what_leaves_with_it_gives_nothing_any_more() {
    all_right([GROWTH, WITHER, PUMP].map(|mark| vec![BANNER, BEAR, mark, SWEEP, BEAR]));
}
/// A creature that enters with counters has those, whatever the one before had.
#[test]
fn the_counters_it_enters_with_stay() {
    all_right(
        [GROWTH, WITHER, PUMP]
            .into_iter()
            .flat_map(|mark| [vec![PUP, mark, KILL, PUP], vec![PUP, mark, BLINK]]),
    );
}
/// A land that is a creature until end of turn is the same object after: its counters are still on it.
#[test]
fn a_land_that_was_a_creature_keeps_its_counters() {
    let table = Table::new(&[DEN, GROWTH, SWAMP, SWAMP], &[SWAMP; 8]);
    let library = vec![json!({"definitionId": "Swamp"}); 2];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [{"definitionId": GROWTH.0}], "library": library,
         "battlefield": [at(DEN.0, json!({}))]},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let mut done = 0;
    let mut grown: Option<GameState> = None;
    let (after, _) = table.play_turns(&position, 2, |state, request| {
        let pass = request.options.iter().position(|o| {
            matches!(
                o.kind,
                ActionKind::PassPriority | ActionKind::FinishAttackers | ActionKind::FinishBlockers
            )
        });
        if state.turn_number == 4 {
            return None;
        }
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine || !state.stack.is_empty() {
            return pass.or(Some(0));
        }
        let (kind, name) = match done {
            0 => (ActionKind::ActivateAbility, DEN.0),
            1 => (ActionKind::CastSpell, GROWTH.0),
            _ => {
                grown.get_or_insert_with(|| state.clone());
                return pass;
            }
        };
        done += 1;
        let act = request.options.iter().position(|o| {
            let id = o.card_instance_id.as_ref();
            o.kind == kind
                && id.is_some_and(|id| name_of(state, id) == name)
                && o.decisions.get("manaAbility") != Some(&json!(true))
        });
        Some(act.unwrap_or_else(|| panic!("the Engine does not offer {name}")))
    });
    let held = &after.players[0].battlefield[0];
    assert_eq!(held.counters.get("+1/+1"), Some(&2), "in the Engine");
    let mut marking = table.marking(&grown.expect("a land with counters"), "me");
    let counters: Vec<Sym> = table.net().places_from("ctr:me:Plain Den");
    let on_it = |m: &Marking| counters.iter().map(|p| m.at(*p)).sum::<f64>();
    assert_eq!(on_it(&marking), 2.0, "{counters:?}");
    for _ in 0..40 {
        if marking
            .iter()
            .any(|(p, v)| v > 0.0 && p.starts_with("phase:opponent:upkeep"))
        {
            break;
        }
        let on = table.net().enabled_transitions(&marking);
        let pass = on.iter().find(|t| t.is("pass")).expect("a pass");
        marking = table.net().settle(&table.net().fire(&marking, pass));
    }
    assert_eq!(on_it(&marking), 2.0, "after the turn");
}

/// Of two alike, the one that has the mark leaves, or the other: the net counts a kind's marks together, so where what is left
/// is not what the Engine shows, it says so.
#[test]
fn one_of_two_alike_leaves_right_or_said() {
    for mark in [GROWTH, WITHER, PUMP] {
        let table = Table::new(&[BEAR, BEAR, mark, KILL, SWAMP], &[SWAMP; 8]);
        let hand = [mark, KILL].map(|c| json!({"definitionId": c.0}));
        let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "hand": hand, "battlefield": [
                at(BEAR.0, json!({"localId": "bear 1"})), at(BEAR.0, json!({"localId": "bear 2"}))]},
            {"playerId": "opponent", "life": 20},
        ]});
        let mut marked: Option<GameState> = None;
        let mut left = BTreeSet::new();
        // the mark goes on the first target offered, the kill on each in turn
        for victim in 0..2 {
            let mut done = 0;
            let (state, _) = table.play(&position, |state, request| {
                let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
                let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
                if !mine || !state.stack.is_empty() {
                    return request.options.iter().position(pass).or(Some(0));
                }
                let (name, which) = match done {
                    0 => (mark.0, 0),
                    1 => {
                        marked = Some(state.clone());
                        (KILL.0, victim)
                    }
                    _ => return None,
                };
                done += 1;
                let casts = request.options.iter().enumerate().filter(|(_, o)| {
                    let id = o.card_instance_id.as_ref();
                    o.kind == ActionKind::CastSpell
                        && id.is_some_and(|id| name_of(state, id) == name)
                });
                casts.map(|(n, _)| n).nth(which)
            });
            left.insert(bodies(table.net(), &table.marking(&state, "me")));
        }
        assert_eq!(left.len(), 2, "{}: the two are not the same", mark.0);
        let start = table.marking(&marked.expect("a marked one"), "me");
        let kills = table.net().enabled_transitions(&start);
        let kills = kills
            .iter()
            .filter(|t| t.is("cast") && t.card == Some(Sym::from(KILL.0)));
        let ends: BTreeSet<_> = kills
            .map(|t| table.net().settle(&table.net().fire(&start, t)))
            .map(|end| bodies(table.net(), &end))
            .collect();
        assert!(!ends.is_empty(), "{}: the net kills nothing", mark.0);
        let said = table.net().unclassified.keys();
        let said = said.into_iter().any(|k| *k == *"marks:oneOfSeveral");
        assert!(
            ends == left || said,
            "{}: {left:?} in the Engine, {ends:?} in the net, which says nothing",
            mark.0
        );
    }
}

/// The creature that leaves wore an Equipment: its bonus comes off once, and the next one has neither that nor the marks.
#[test]
fn what_its_equipment_gave_leaves_with_it() {
    let mut faults = vec![];
    for gear in [GEAR, WINGS] {
        for mark in [GROWTH, WITHER, PUMP, SHOCK] {
            for leaves in [KILL, BURN, EXILE, RITE, SWEEP] {
                let worn = [(BEAR, json!({})), (gear, json!({"attachedTo": BEAR.0}))];
                faults.extend(wrong_from(&worn, &[mark, leaves, BEAR], None));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "{} wrong:\n{}",
        faults.len(),
        faults.join("\n")
    );
}
