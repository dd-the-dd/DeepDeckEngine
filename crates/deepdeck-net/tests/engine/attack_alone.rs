//! "Enchanted creature gets +3/+0 and can only attack alone" (CR 506.5, 508.1c): every declaration the Engine allows, and no
//! other, is the net's.

use super::lasting::{Scene, idle};
use super::plays::{RELIC, after, reads, sizes};
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const ELF: Printed = ("Quiet Elf", "Creature — Elf", "{G}", "1/1", "");
const ERRANTRY: Printed = (
    "Errantry",
    "Enchantment — Aura",
    "{1}{R}",
    "",
    "Enchant creature\nEnchanted creature gets +3/+0 and can only attack alone.",
);

fn table() -> Table {
    let mut deck = vec![BEARS, GIANT, ELF, ERRANTRY, RELIC];
    deck.extend([SWAMP; 20]);
    let table = Table::new(&deck, &deck);
    reads(&table, &["attack", "modifier:attackAlone"]);
    table
}

/// The creatures a player may declare next, and whether they may stop there.
type Declaration = (BTreeSet<String>, bool);

fn in_the_net(net: &Live, marking: &Marking) -> Declaration {
    let moves = net.enabled_transitions(marking);
    let attacks = moves.iter().filter(|t| t.is("attack"));
    let names = attacks.filter_map(|t| t.card.map(|c| c.to_string()));
    (names.collect(), moves.iter().any(|t| t.is("pass")))
}
/// The creatures of `order` declared in turn: at each step what the Engine asks is what the net has, on the position read and
/// on the one the net's own attacks lead to. The creatures that may attack at each step, the one after the last included.
fn declared(table: &Table, scene: &Scene, order: &[&str]) -> Vec<BTreeSet<String>> {
    let mut seen: Vec<BTreeSet<String>> = vec![];
    let mut own: Option<Marking> = None;
    let _ = table.try_turns(&scene.position(), 1, |state, request| {
        if request.kind != DecisionKind::Attackers {
            return Some(idle(request));
        }
        let named = |o: &LegalAction| Some(name_of(state, o.attacker_id.as_ref()?));
        let options = &request.options;
        let engine: Declaration = (
            options.iter().filter_map(named).collect(),
            options
                .iter()
                .any(|o| o.kind == ActionKind::FinishAttackers),
        );
        let marking = table.marking(state, "me");
        let step = seen.len();
        assert_eq!(in_the_net(table.net, &marking), engine, "{step}, read");
        let before = own.take().unwrap_or(marking);
        assert_eq!(in_the_net(table.net, &before), engine, "{step}, played");
        seen.push(engine.0);
        let next = *order.get(step)?;
        let moves = table.net.enabled_transitions(&before);
        let attack = moves
            .iter()
            .find(|t| t.is("attack") && t.card == Some(next.into()));
        let attack = attack.expect("the net declares it");
        own = Some(table.net.fire(&before, attack));
        let chosen = |o: &LegalAction| named(o).is_some_and(|name| name == next);
        Some(options.iter().position(chosen).expect("it attacks"))
    });
    if let Some(left) = own {
        // the Engine asks nothing once no other creature may be declared
        let (more, may_stop) = in_the_net(table.net, &left);
        assert!(may_stop && more.is_empty(), "{more:?}");
        seen.push(more);
    }
    seen
}
fn names(cards: &[Printed]) -> BTreeSet<String> {
    cards.iter().map(|card| card.0.to_owned()).collect()
}
/// My three creatures as combat begins, this Aura on one of them.
fn combat(worn_by: Option<Printed>, by_me: bool) -> Scene<'static> {
    let mut mine: Vec<Value> = [BEARS, GIANT, ELF].map(|c| at(c.0, json!({}))).into();
    let aura = worn_by.map(|c| at(ERRANTRY.0, json!({"attachedTo": c.0})));
    let mut foes = vec![];
    if by_me {
        mine.extend(aura);
    } else {
        foes.extend(aura);
    }
    Scene {
        step: "beginningOfCombat",
        mine,
        foes,
        ..Scene::default()
    }
}

#[test]
fn it_attacks_alone_or_not_at_all() {
    let table = table();
    let every = names(&[BEARS, GIANT, ELF]);
    for by_me in [true, false] {
        let scene = combat(Some(BEARS), by_me);
        let alone = declared(&table, &scene, &[BEARS.0]);
        assert_eq!(alone, [every.clone(), BTreeSet::new()]);
        // another one first: it stays behind
        let others = declared(&table, &scene, &[GIANT.0]);
        assert_eq!(others, [every.clone(), names(&[ELF])]);
        let both = declared(&table, &scene, &[GIANT.0, ELF.0]);
        assert_eq!(both.last(), Some(&BTreeSet::new()));
    }
}
#[test]
fn creatures_that_do_not_wear_it_attack_together() {
    let table = table();
    let seen = declared(&table, &combat(None, true), &[BEARS.0, GIANT.0]);
    let left = [
        names(&[BEARS, GIANT, ELF]),
        names(&[GIANT, ELF]),
        names(&[ELF]),
    ];
    assert_eq!(seen, left);
}
#[test]
fn the_creature_it_is_cast_on_has_three_more_power() {
    let table = table();
    let scene = Scene {
        pool: &["R", "R"],
        hand: &["Errantry"],
        mine: [BEARS, GIANT, RELIC].map(|c| at(c.0, json!({}))).into(),
        ..Scene::default()
    };
    let seen = after(&table, &scene, &[(ERRANTRY.0, BEARS.0)], sizes);
    assert_eq!(seen, ["me Grizzly Bears x1: 5/2", "me Hill Giant x1: 3/3"]);
}
