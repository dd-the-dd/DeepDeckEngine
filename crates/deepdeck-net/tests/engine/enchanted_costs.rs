//! An Aura that makes what I aim at the creature it enchants cheaper, and that creature bigger for each of its attachments
//! (CR 601.2f, 602.2b, 611.3a): what I may aim at which creature, and its size after, are the Engine's.

use super::lasting::Scene;
use super::plays::{RELIC, after, aims, reads, sizes};
use super::*;

const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const STRONG: Printed = (
    "Strong Back",
    "Enchantment — Aura",
    "{2}{G}",
    "",
    "Enchant creature\nEquip abilities you activate that target enchanted creature cost {3} less to activate.\nAura spells you cast that target enchanted creature cost {3} less to cast.\nEnchanted creature gets +2/+2 for each Aura and Equipment attached to it.",
);
const BLADE: Printed = (
    "Plain Blade",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+1.\nEquip {4}",
);
const MANTLE: Printed = (
    "Quiet Mantle",
    "Enchantment — Aura",
    "{3}{G}",
    "",
    "Enchant creature\nEnchanted creature gets +1/+1.",
);
const BREAK: Printed = (
    "Plain Break",
    "Instant",
    "{0}",
    "",
    "Destroy target enchantment.",
);
const AIMED: [&str; 2] = [BLADE.0, MANTLE.0];

fn table() -> Table {
    let mut deck = vec![BEARS, GIANT, STRONG, BLADE, MANTLE, BREAK, RELIC];
    deck.extend([SWAMP; 20]);
    let mut theirs = vec![STRONG];
    theirs.extend([SWAMP; 20]);
    let table = Table::new(&deck, &theirs);
    reads(&table, &["cost:", "count:", "modifier:"]);
    table
}
/// My two creatures and the loose Blade; Strong Back on the Bears, mine or the other player's.
fn scene<'a>(strong: Option<&str>, pool: &'a [&'a str], hand: &'a [&'a str]) -> Scene<'a> {
    let mut mine: Vec<Value> = [BEARS, GIANT, BLADE, RELIC]
        .map(|c| at(c.0, json!({})))
        .into();
    let mut foes = vec![];
    let aura = at(STRONG.0, json!({"attachedTo": BEARS.0}));
    match strong {
        Some("me") => mine.push(aura),
        Some(_) => foes.push(aura),
        None => {}
    }
    Scene {
        pool,
        hand,
        mine,
        foes,
        ..Scene::default()
    }
}
fn all(moves: &[&str]) -> BTreeSet<String> {
    moves.iter().map(|m| (*m).to_owned()).collect()
}

#[test]
fn what_i_aim_at_its_creature_costs_three_less() {
    let table = table();
    let aimed = |strong, pool: &[&str]| aims(&table, &scene(strong, pool, &[MANTLE.0]), &AIMED);
    let on_the_bears = all(&[
        "Plain Blade > Grizzly Bears",
        "Quiet Mantle > Grizzly Bears",
    ]);
    assert_eq!(aimed(Some("me"), &["G"]), on_the_bears);
    assert_eq!(aimed(Some("me"), &["G", "G", "G"]), on_the_bears);
    // the whole cost at the other creature
    let everywhere = [
        "Plain Blade > Grizzly Bears",
        "Plain Blade > Hill Giant",
        "Quiet Mantle > Grizzly Bears",
        "Quiet Mantle > Hill Giant",
    ];
    assert_eq!(aimed(Some("me"), &["G"; 4]), all(&everywhere));
    // the coloured mana is still to pay: only the generic part is reduced (CR 118.7a)
    let blade = all(&["Plain Blade > Grizzly Bears"]);
    assert_eq!(aimed(Some("me"), &["B"]), blade);
}
/// Without it, or with the other player's: "you activate", "you cast".
#[test]
fn it_changes_nothing_for_another_player() {
    let table = table();
    for strong in [None, Some("opponent")] {
        let none = aims(&table, &scene(strong, &["G"; 3], &[MANTLE.0]), &AIMED);
        assert_eq!(none, BTreeSet::new(), "{strong:?}");
    }
}
#[test]
fn it_grows_for_each_attachment_and_shrinks_without_them() {
    let table = table();
    let hand = [MANTLE.0, BREAK.0, STRONG.0];
    let grown = |strong, cards: &[(&str, &str)]| {
        // (my one Strong Back is in hand or in play)
        let held = if strong == Some("me") { 2 } else { 3 };
        let scene = scene(strong, &["G"; 9], &hand[..held]);
        let mut seen = after(&table, &scene, cards, sizes);
        assert_eq!(seen.pop().as_deref(), Some("me Hill Giant x1: 3/3"));
        seen.pop().expect("the Bears")
    };
    let (strong, blade) = ((STRONG.0, BEARS.0), (BLADE.0, BEARS.0));
    let mantle = (MANTLE.0, BEARS.0);
    // it counts itself
    assert_eq!(grown(None, &[strong]), "me Grizzly Bears x1: 4/4");
    assert_eq!(grown(None, &[strong, blade]), "me Grizzly Bears x1: 7/7");
    assert_eq!(
        grown(Some("me"), &[mantle, blade]),
        "me Grizzly Bears x1: 10/10"
    );
    // another player's counts mine too (CR 611.3a)
    assert_eq!(
        grown(Some("opponent"), &[blade]),
        "me Grizzly Bears x1: 7/7"
    );
    // what is on another creature does not count
    assert_eq!(grown(None, &[blade]), "me Grizzly Bears x1: 3/3");
}
/// Strong Back destroyed: its bonus is gone, and the other attachments give their own alone.
#[test]
fn its_bonus_leaves_with_it() {
    let table = table();
    let mut scene = scene(Some("me"), &["G"; 4], &[BREAK.0]);
    scene.mine[2] = at(BLADE.0, json!({"attachedTo": BEARS.0}));
    let seen = after(&table, &scene, &[(BREAK.0, "")], sizes);
    let small = ["me Grizzly Bears x1: 3/3", "me Hill Giant x1: 3/3"];
    assert_eq!(seen, small);
}
/// Of two creatures of one kind, which one wears it is not known: the net says so.
#[test]
fn it_is_said_when_several_creatures_may_wear_it() {
    let mut deck = vec![BEARS, BEARS, STRONG, BLADE];
    deck.extend([SWAMP; 20]);
    let table = Table::new(&deck, &[SWAMP; 20]);
    for key in [
        "cost:enchanted:oneOfSeveral",
        "count:attachments:oneOfSeveral",
    ] {
        assert!(
            table.net.unclassified.contains_key(&Sym::from(key)),
            "{key}"
        );
    }
}
