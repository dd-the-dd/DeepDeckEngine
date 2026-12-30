//! Two creatures of one card, one of them marked: a counter, a bonus, damage, an Equipment, an Aura. The list of what the net has
//! to tell apart: each mark, then each thing done to one of the two. The Engine plays it on the one and on the other; the net's
//! moves, from the position the mark leaves, must end in the same two positions.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::kinds::{in_play_places, power_of, toughness_of};
use deepdeck_net::sym;

const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const fn spell(name: &'static str, text: &'static str) -> Printed {
    (name, "Instant", "{0}", "", text)
}
const MARKS: [Printed; 6] = [
    spell("Plain Growth", "Put a +1/+1 counter on target creature."),
    spell("Plain Wither", "Put a -1/-1 counter on target creature."),
    spell(
        "Plain Pump",
        "Target creature gets +1/+1 until end of turn.",
    ),
    spell(
        "Plain Shock",
        "Plain Shock deals 1 damage to target creature.",
    ),
    (
        "Plain Gear",
        "Artifact — Equipment",
        "{0}",
        "",
        "Equipped creature gets +1/+1.\nEquip {0}",
    ),
    (
        "Plain Veil",
        "Enchantment — Aura",
        "{0}",
        "",
        "Enchant creature\nEnchanted creature gets +1/+1.",
    ),
];
const ACTS: [Printed; 7] = [
    spell("Plain Kill", "Destroy target creature."),
    spell("Plain Exile", "Exile target creature."),
    spell(
        "Plain Bounce",
        "Return target creature to its owner's hand.",
    ),
    spell(
        "Plain Blink",
        "Exile target creature you control, then return it to the battlefield under your control.",
    ),
    spell(
        "Plain Burn",
        "Plain Burn deals 1 damage to target creature.",
    ),
    spell(
        "Plain Boon",
        "Target creature gets +2/+0 until end of turn.",
    ),
    spell(
        "Plain Ward",
        "Target creature you control gains protection from white until end of turn.",
    ),
];

/// My creatures one by one, as the Engine has them: power, toughness, damage.
fn there(state: &GameState) -> Vec<String> {
    let sizes = GameEngine::calculated_permanent_stats(state);
    let mine = state.players[0].battlefield.iter();
    let mut held: Vec<String> = mine
        .filter_map(|c| {
            let size = sizes.get(&c.instance_id)?;
            let (power, toughness) = (size.current_power?, size.current_toughness?);
            Some(format!("{power}/{toughness} -{}", c.damage_marked))
        })
        .collect();
    held.sort();
    held
}
/// The same, as the net reads them.
fn held(net: &Live, marking: &Marking) -> Vec<String> {
    let me = Sym::new("me");
    let mut held = vec![];
    for ((side, kind), info) in net.kinds.iter().filter(|((side, _), _)| *side == me) {
        let places = in_play_places(net, *side, *kind);
        let count: f64 = places.iter().map(|p| marking.at(*p)).sum();
        // what each of them has, and what one of them has more
        let each = marking.at(sym!("dmgEach:me:{kind}"));
        for n in 0..count as usize {
            let hurt = each
                + if n == 0 {
                    marking.at(sym!("dmg:me:{kind}"))
                } else {
                    0.0
                };
            held.push(format!(
                "{}/{} -{hurt}",
                power_of(me, *kind, info).value(marking),
                toughness_of(me, *kind, info).value(marking),
            ));
        }
    }
    held.sort();
    held
}

/// The mark put on the first Bear, then the act (if any) on the Bear of this number: the position before the act, and the last.
fn played(
    table: &Table,
    mark: Printed,
    act: Option<Printed>,
    victim: usize,
) -> (GameState, GameState) {
    let hand: Vec<Value> = std::iter::once(mark)
        .filter(|m| !m.1.contains("Equipment"))
        .chain(act)
        .map(|c| json!({"definitionId": c.0}))
        .collect();
    let bear = |n: usize| at(BEAR.0, json!({"localId": format!("bear {n}")}));
    let mut mine = vec![bear(1), bear(2)];
    if mark.1.contains("Equipment") {
        mine.push(at(mark.0, json!({})));
    }
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": hand, "battlefield": mine},
        {"playerId": "opponent", "life": 20, "library": [{"definitionId": "Swamp"}]}]});
    let mut done = 0;
    let mut marked: Option<GameState> = None;
    let (last, _) = table.play(&position, |state, request| {
        let mine = request.kind == DecisionKind::Priority && request.player_id == "me";
        if !mine || !state.stack.is_empty() {
            let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
            return request.options.iter().position(pass).or(Some(0));
        }
        let (card, which) = match done {
            0 => (mark, 0),
            1 => {
                marked = Some(state.clone());
                (act?, victim)
            }
            _ => return None,
        };
        done += 1;
        let ways = request.options.iter().enumerate().filter(|(_, o)| {
            let id = o.card_instance_id.as_ref();
            matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility)
                && id.is_some_and(|id| name_of(state, id) == card.0)
        });
        let way = ways.map(|(n, _)| n).nth(which);
        Some(way.unwrap_or_else(|| panic!("{} has no target number {which}", card.0)))
    });
    (marked.expect("a marked Bear"), last)
}

#[test]
fn each_of_two_like_creatures_is_told_apart() {
    let mut wrong = vec![];
    let mut asked = 0;
    for mark in MARKS {
        for act in std::iter::once(None).chain(ACTS.map(Some)) {
            let mine = [BEAR, BEAR, SWAMP, mark].into_iter().chain(act);
            let table = Table::new(&mine.collect::<Vec<_>>(), &[SWAMP; 4]);
            let title = format!("{}, {}", mark.0, act.map_or("as it is", |a| a.0));
            let mut engine = BTreeSet::new();
            let mut start = None;
            for victim in 0..if act.is_some() { 2 } else { 1 } {
                let (marked, last) = played(&table, mark, act, victim);
                engine.insert(there(&last));
                start = Some(marked);
            }
            let start = table.marking(&start.expect("a position"), "me");
            let mut net = BTreeSet::new();
            if let Some(act) = act {
                for t in table.net().enabled_transitions(&start) {
                    if t.is("cast") && t.card == Some(Sym::from(act.0)) {
                        let end = table.net().settle(&table.net().fire(&start, &t));
                        net.insert(held(table.net(), &end));
                    }
                }
            } else {
                net.insert(held(table.net(), &start));
            }
            asked += 1;
            let right = engine == net;
            println!(
                "IDENTITY|{title}|{}|{engine:?}|{net:?}",
                if right { "right" } else { "wrong" }
            );
            if !right {
                wrong.push(title);
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {asked}: {wrong:#?}", wrong.len());
}
