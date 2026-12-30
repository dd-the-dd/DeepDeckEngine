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

/// My creatures: how many of a card, their size, and what is marked on them.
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
    held.sort();
    held
}

/// I cast these one after the other, the first two to make and to mark a creature, the others until another one is there. What
/// is wrong with the last creature in the net, read before the third.
fn wrong(acts: &[Printed]) -> Option<String> {
    let title = acts.iter().map(|c| c.0).collect::<Vec<_>>().join(", ");
    let mut mine = acts.to_vec();
    mine.extend([SWAMP; 12]);
    let table = Table::new(&mine, &[SWAMP; 12]);
    let library = vec![json!({"definitionId": "Swamp"}); 8];
    let hand: Vec<Value> = acts.iter().map(|c| json!({"definitionId": c.0})).collect();
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "library": library, "battlefield": [at("Swamp", json!({}))]},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let mut shown: Vec<GameState> = vec![];
    // (a creature back in hand is cast again)
    let again = acts.iter().any(|c| c.0 == BOUNCE.0);
    let mut names: Vec<&str> = acts.iter().map(|c| c.0).collect();
    if again {
        names.push(BEAR.0);
    }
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
    let read = |state: &GameState| table.whole(|| bodies(table.net(), &table.marking(state, "me")));
    let expected = read(shown.last().expect("a state"));
    let marked = read(&shown[2]);
    assert_ne!(expected, marked, "{title}: nothing was on the first one");
    let ends = table.whole(|| {
        let mut now = vec![table.marking(&shown[2], "me")];
        for name in &names[2..] {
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

#[test]
fn a_new_object_has_nothing_of_the_one_that_left() {
    let mut faults = vec![];
    for mark in [GROWTH, WITHER, PUMP, SHOCK] {
        for leaves in [KILL, BURN, EXILE, RITE] {
            faults.extend(wrong(&[BEAR, mark, leaves, BEAR]));
            faults.extend(wrong(&[CALL, mark, leaves, CALL]));
        }
        faults.extend(wrong(&[BEAR, mark, BOUNCE]));
        faults.extend(wrong(&[BEAR, mark, BLINK]));
    }
    assert!(
        faults.is_empty(),
        "{} wrong:\n{}",
        faults.len(),
        faults.join("\n")
    );
}
