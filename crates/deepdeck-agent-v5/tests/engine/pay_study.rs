//! Study.
use crate::{Match, Printed, compiled};

const CARDS: [Printed; 16] = [
    ("Guide of Souls", "Creature — Human Cleric", "{W}", "1/2", "Whenever another creature you control enters, you gain 1 life and get {E} (an energy counter).\nWhenever you attack, you may pay {E}{E}{E}. When you do, put two +1/+1 counters and a flying counter on target attacking creature. It becomes an Angel in addition to its other types."),
    ("Icewrought Sentry", "Creature — Elemental Soldier", "{2}{U}", "2/3", "Vigilance\nWhenever this creature attacks, you may pay {1}{U}. When you do, tap target creature an opponent controls."),
    ("Labyrinth Adversary", "Creature — Minotaur Warrior", "{2}{R}", "3/3", "Whenever you attack, you may pay {1}{R}. When you do, target creature can't block this turn."),
    ("Ambulatory Edifice", "Artifact Creature — Construct", "{2}{B}", "3/2", "When this creature enters, you may pay 2 life. When you do, target creature gets -1/-1 until end of turn."),
    ("Unscrupulous Contractor", "Creature — Human Assassin", "{2}{B}", "3/2", "When this creature enters, you may sacrifice a creature. When you do, target player draws two cards and loses 2 life."),
    ("Inti, Seneschal of the Sun", "Legendary Creature — Human Knight", "{1}{R}", "2/2", "Whenever you attack, you may discard a card. When you do, put a +1/+1 counter on target attacking creature. It gains trample until end of turn."),
    ("Kishla Trawlers", "Creature — Human Citizen", "{2}{U}", "3/2", "When this creature enters, you may exile a creature card from your graveyard. When you do, return target instant or sorcery card from your graveyard to your hand."),
    ("Pyroclastic Hellion", "Creature — Hellion", "{3}{R}", "4/3", "When this creature enters, you may return a land you control to its owner's hand. When you do, this creature deals 2 damage to each opponent."),
    ("Atraxa's Skitterfang", "Artifact Creature — Phyrexian Beast", "{3}", "2/2", "This creature enters with three oil counters on it.\nAt the beginning of combat on your turn, you may remove an oil counter from this creature. When you do, target creature you control gains your choice of flying, vigilance, deathtouch, or lifelink until end of turn."),
    ("The Fire Nation Drill", "Legendary Artifact — Vehicle", "{2}{B}{B}", "", "Trample\nWhen The Fire Nation Drill enters, you may tap it. When you do, destroy target creature with power 4 or less.\nCrew 2"),
    ("Saheeli, Radiant Creator", "Legendary Creature — Human Artificer", "{1}{U}{R}", "2/3", "Whenever you cast an Artificer or artifact spell, you get {E}.\nAt the beginning of combat on your turn, you may pay {E}{E}{E}. When you do, create a token that's a copy of target permanent you control, except it's a 5/5 artifact creature in addition to its other types and has haste. Sacrifice it at the beginning of the next end step."),
    ("Cyclops Superconductor", "Creature — Cyclops Wizard", "{2}{R}", "3/2", "When this creature enters, you get {E}{E}{E}.\nWhen this creature dies, you may pay {E}{E}{E}. When you do, this creature deals damage equal to its power to any target."),
    ("Nevinyrral, Urborg Tyrant", "Legendary Creature — Zombie Wizard", "{3}{W}{U}{B}", "3/6", "When Nevinyrral dies, you may pay {1}. When you do, destroy all artifacts, creatures, and enchantments."),
    ("Payer of Two", "Creature — Human", "{1}{W}", "2/2", "When this creature enters, you may pay {1}. If you do, draw a card."),
    ("Payer of Energy", "Creature — Human", "{1}{W}", "2/2", "When this creature enters, you may pay {E}{E}. If you do, destroy target creature."),
    ("Energizer", "Artifact", "{1}", "", "{T}: You get {E}{E}{E}."),
];
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const BOLT: Printed = ("Bolt", "Instant", "{R}", "", "Bolt deals 3 damage to any target.");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "({T}: Add {R}.)");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "({T}: Add {U}.)");

#[test]
fn study_pay() {
    for card in CARDS {
        let made = std::panic::catch_unwind(|| compiled(card));
        let Ok(made) = made else { println!("\nCARD {} NOT COMPILED", card.0); continue };
        println!("\nCARD {}", card.0);
        for (i, rule) in made.rules.iter().enumerate() {
            let text = rule.to_string();
            if text.contains("ptional") || text.contains("eflexive") { println!("  RULE {i} {text}"); }
        }
        let cards = Match::new(&[card, BEAR, BOLT, MOUNTAIN, ISLAND], &[BEAR, MOUNTAIN]);
        let net = cards.net();
        println!("  SIZE {} moves", net.transitions.values().count());
        for (n, p) in net.unread.iter() { println!("  UNREAD {n} {p:?}"); }
        let mut shown = 0;
        for t in net.transitions.values() {
            if t.of("me") && t.card.is_some_and(|c| c.as_str() == card.0) && !t.is("cast") && !t.is("activate") && !t.is("draw") {
                shown += 1;
                if shown > 14 { continue; }
                println!("  MOVE {} {} | in {:?} | read {:?} | out {:?} | guards {} | prov {}", t.kind, t.id, t.inputs, t.reads, t.outputs, t.guards.len(), t.provenance.py_str());
            }
        }
        println!("  SHOWN {shown}");
    }
}
