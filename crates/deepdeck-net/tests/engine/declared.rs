//! Each kind of part the net does not play is said with the rule it is in: a keyword, what is done as a spell is cast, a
//! choice made as a permanent enters, an effect at a later step, a condition nothing reads.

use super::unread::{tells, told};
use super::*;

fn all(card: Printed, parts: &[&str]) {
    for part in parts {
        // (`*@rules[n]`: something of that rule)
        match part.strip_prefix('*') {
            None => tells(card, part),
            Some(rule) => {
                let told = told(card).1;
                assert!(
                    told.iter().any(|p| p.contains(rule)),
                    "{}: {told:?}",
                    card.0
                );
            }
        }
    }
}

#[test]
fn a_keyword_no_pass_plays() {
    all(
        (
            "Jaxis, the Troublemaker",
            "Legendary Creature — Human Warrior",
            "{3}{R}",
            "2/3",
            "{R}, {T}, Discard a card: Create a token that's a copy of another target creature you control. It gains haste and \"When this token dies, draw a card.\" Sacrifice it at the beginning of the next end step. Activate only as a sorcery.\nBlitz {1}{R} (If you cast this spell for its blitz cost, it gains haste and \"When this creature dies, draw a card.\" Sacrifice it at the beginning of the next end step.)",
        ),
        &["keyword:blitz@rules[1]"],
    );
    all(
        (
            "Elturel Survivors",
            "Creature — Tiefling Peasant",
            "{3}{R}",
            "0/4",
            "Trample, myriad (Whenever this creature attacks, for each opponent other than defending player, you may create a token copy that's tapped and attacking that player or a planeswalker they control. Exile the tokens at end of combat.)\nAs long as this creature is attacking, it gets +X/+0, where X is the number of lands defending player controls.",
        ),
        &["keyword:myriad@rules[0]"],
    );
    all(
        (
            "Battle Angels of Tyr",
            "Creature — Angel Knight",
            "{2}{W}{W}",
            "4/4",
            "Flying, myriad\nWhenever this creature deals combat damage to a player, draw a card if that player has more cards in hand than each other player. Then you create a Treasure token if that player controls more lands than each other player. Then you gain 3 life if that player has more life than each other player.",
        ),
        &["keyword:myriad@rules[0]"],
    );
    all(
        (
            "Outlaw Stitcher",
            "Creature — Human Warlock",
            "{3}{U}",
            "1/4",
            "When this creature enters, create a 2/2 blue and black Zombie Rogue creature token, then put two +1/+1 counters on that token for each spell you've cast this turn other than the first.\nPlot {4}{U} (You may pay {4}{U} and exile this card from your hand. Cast it as a sorcery on a later turn without paying its mana cost. Plot only as a sorcery.)",
        ),
        &["keyword:plot@rules[1]"],
    );
    all(
        (
            "Realmwalker",
            "Creature — Shapeshifter",
            "{2}{G}",
            "2/3",
            "Changeling (This card is every creature type.)\nAs this creature enters, choose a creature type.\nYou may look at the top card of your library any time.\nYou may cast creature spells of the chosen type from the top of your library.",
        ),
        &[
            "keyword:changeling@rules[0]",
            "decision:chooseCreatureType@rules[1]",
        ],
    );
}
#[test]
fn an_instruction_done_as_the_spell_is_cast() {
    all(
        (
            "Tectonic Split",
            "Enchantment",
            "{4}{G}{G}",
            "",
            "As an additional cost to cast this spell, sacrifice half the lands you control, rounded up.\nHexproof\nLands you control have \"{T}: Add three mana of any one color.\"",
        ),
        &["castingInstruction:sacrificeHalfControlledLands@rules[0]"],
    );
}
#[test]
fn a_choice_made_as_it_enters() {
    all(
        (
            "Banner of Kinship",
            "Artifact",
            "{5}",
            "",
            "As this artifact enters, choose a creature type. This artifact enters with a fellowship counter on it for each creature you control of the chosen type.\nCreatures you control of the chosen type get +1/+1 for each fellowship counter on this artifact.",
        ),
        &[
            "decision:chooseCreatureType@rules[0]",
            "entersWith:fellowship@rules[0]",
            "modifier:modifyPowerToughness:amount@rules[1]",
        ],
    );
    all(
        (
            "Stenn, Paranoid Partisan",
            "Legendary Creature — Human Wizard",
            "{W}{U}",
            "2/2",
            "As Stenn enters, choose a card type other than creature or land.\nSpells you cast of the chosen type cost {1} less to cast.\n{1}{W}{U}: Exile Stenn. Return it to the battlefield under its owner's control at the beginning of the next end step.",
        ),
        &["decision:chooseCardType@rules[0]"],
    );
}
#[test]
fn counters_it_enters_with_if_not_cast_from_the_hand() {
    all(
        (
            "Epochrasite",
            "Artifact Creature — Construct",
            "{2}",
            "1/1",
            "This creature enters with three +1/+1 counters on it if you didn't cast it from your hand.\nWhen this creature dies, exile it with three time counters on it and it gains suspend. (At the beginning of its owner's upkeep, they remove a time counter. When the last is removed, they may cast this card without paying its mana cost. It has haste.)",
        ),
        &[
            "entersWith:condition:wasCastFromHand@rules[0]",
            "moveCards:gainsSuspend@rules[1]",
        ],
    );
}
#[test]
fn another_permanent_attached() {
    all(
        (
            "Ajani's Chosen",
            "Creature — Cat Soldier",
            "{2}{W}{W}",
            "3/3",
            "Whenever an enchantment you control enters, create a 2/2 white Cat creature token. If that enchantment is an Aura, you may attach it to the token.",
        ),
        &["attachPermanent:"],
    );
}
#[test]
fn an_effect_at_a_later_step() {
    all(
        (
            "Redoubled Stormsinger",
            "Creature — Orc Wizard",
            "{2}{R}",
            "3/3",
            "First strike\nWhenever this creature attacks, for each creature token you control that entered this turn, create a tapped and attacking token that's a copy of that token. At the beginning of the next end step, sacrifice those tokens.",
        ),
        &[
            "delayed:sacrificePermanent",
            "token:copyOf:boundValue@rules[1]",
        ],
    );
    all(
        (
            "Mana Drain",
            "Instant",
            "{U}{U}",
            "",
            "Counter target spell. At the beginning of your next main phase, add an amount of {C} equal to that spell's mana value.",
        ),
        &["delayed:addMana@rules[0]"],
    );
    all(
        (
            "Plasm Capture",
            "Instant",
            "{G}{G}{U}{U}",
            "",
            "Counter target spell. At the beginning of your next first main phase, add X mana in any combination of colors, where X is that spell's mana value.",
        ),
        &["delayed:addMana@rules[0]"],
    );
}
#[test]
fn a_permanent_that_changes_hands_otherwise_than_as_a_target() {
    all(
        (
            "Treasure Nabber",
            "Creature — Goblin Rogue",
            "{2}{R}",
            "3/2",
            "Whenever an opponent taps an artifact for mana, gain control of that artifact until the end of your next turn.",
        ),
        &[
            "gainControl:triggeringPermanent@rules[0]",
            "trigger:controlledPermanentManaAbilityActivated@rules[0]",
        ],
    );
    all(
        (
            "Stardew Valley",
            "Land",
            "",
            "",
            "{T}: Add {C}.\n{2}, {T}, Tap an untapped creature you control: Create a Food token.\n{3}, {T}: Choose target permanent you control. Draw a card, then another player of your choice may gain control of that permanent. Activate only as a sorcery.",
        ),
        &["*@rules[2]"],
    );
}
#[test]
fn what_is_done_when_the_offer_is_declined() {
    all(
        (
            "The Biblioplex",
            "Land",
            "",
            "",
            "{T}: Add {C}.\n{2}, {T}: Look at the top card of your library. If it's an instant or sorcery card, you may reveal it and put it into your hand. If you don't put the card into your hand, you may put it into your graveyard. Activate only if you have exactly zero or seven cards in hand.",
        ),
        &["onDeclined@rules[1]"],
    );
}
#[test]
fn a_condition_no_pass_reads_leaves_no_free_effect_unsaid() {
    all(
        (
            "Mysterious Limousine",
            "Artifact — Vehicle",
            "{3}{W}{W}",
            "4/4",
            "Whenever this Vehicle enters or attacks, exile up to one other target creature until this Vehicle leaves the battlefield. If a creature is put into exile this way, return each other card exiled with this Vehicle to the battlefield under its owner's control.\nCrew 2",
        ),
        &["condition:countObjects@rules[0]"],
    );
}
#[test]
fn what_another_player_chooses() {
    all(
        (
            "Azula, Cunning Usurper",
            "Legendary Creature — Human Noble Rogue",
            "{2}{U}{B}{B}",
            "4/4",
            "Firebending 2 (Whenever this creature attacks, add {R}{R}. This mana lasts until end of combat.)\nWhen Azula enters, target opponent exiles a nontoken creature they control, then they exile a nonland card from their graveyard.\nDuring your turn, you may cast cards exiled with Azula and you may cast them as though they had flash. Mana of any type can be spent to cast those spells.",
        ),
        &["performer:choosePermanents@rules[1]"],
    );
}
#[test]
fn a_land_untapped_by_each_player() {
    all(
        (
            "Rising Waters",
            "Enchantment",
            "{3}{U}",
            "",
            "Lands don't untap during their controllers' untap steps.\nAt the beginning of each player's upkeep, that player untaps a land they control.",
        ),
        &["untap:"],
    );
}
#[test]
fn a_spell_that_changes_or_counters_another() {
    all(
        (
            "Wild Ricochet",
            "Instant",
            "{2}{R}{R}",
            "",
            "You may choose new targets for target instant or sorcery spell. Then copy that spell. You may choose new targets for the copy.",
        ),
        &["changeTargets@rules[0]"],
    );
    all(
        (
            "Perplex",
            "Instant",
            "{1}{U}{B}",
            "",
            "Counter target spell unless its controller discards their hand.\nTransmute {1}{U}{B} ({1}{U}{B}, Discard this card: Search your library for a card with the same mana value as this card, reveal it, put it into your hand, then shuffle. Transmute only as a sorcery.)",
        ),
        &["tryPayCost:", "filter:sharesCharacteristic@rules[1]"],
    );
    all(
        (
            "Katara's Reversal",
            "Instant",
            "{2}{U}{U}",
            "",
            "Counter up to four target spells and/or abilities.\nUntap up to four target artifacts and/or creatures.",
        ),
        &["untap:chosenTargets@rules[1]"],
    );
}
#[test]
fn a_card_exiled_that_gains_suspend() {
    all(
        (
            "Suspend",
            "Instant",
            "{U}",
            "",
            "Exile target creature and put two time counters on it. If it doesn't have suspend, it gains suspend. (At the beginning of its owner's upkeep, they remove a time counter. When the last is removed, they may play it without paying its mana cost. If it's a creature, it has haste.)",
        ),
        &["suspendPermanent@rules[0]"],
    );
}
#[test]
fn a_spell_cast_from_exile_later() {
    all(
        (
            "Haunting Voyage",
            "Sorcery",
            "{4}{B}{B}",
            "",
            "Choose a creature type. Return up to two creature cards of that type from your graveyard to the battlefield. If this spell was foretold, return all creature cards of that type from your graveyard to the battlefield instead.\nForetell {5}{B}{B} (During your turn, you may pay {2} and exile this card from your hand face down. Cast it on a later turn for its foretell cost.)",
        ),
        &[
            "decision:chooseCreatureType@rules[0]",
            "keyword:foretell@rules[1]",
        ],
    );
}
#[test]
fn what_is_played_is_not_said() {
    let parts = |card: Printed| {
        let table = Table::new(&super::lasting::deck(&[card]), &super::lasting::deck(&[]));
        table.net.unread.get(&Sym::from(card.0)).cloned()
    };
    let shaman: Printed = (
        "Wall Climber",
        "Creature — Elf",
        "{G}",
        "1/1",
        "Flash\nVigilance, trample, haste",
    );
    assert_eq!(parts(shaman), None);
    let ring: Printed = ("Sol Ring", "Artifact", "{1}", "", "{T}: Add {C}{C}.");
    assert_eq!(parts(ring), None);
}
