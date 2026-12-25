//! Boards of recorded games whose priority lists took from 5 seconds to
//! seven minutes. Each asserts how many game states the payment searches of
//! one list project, a count that does not depend on the machine.
use super::super::super::super::*;
use super::{card_instance, chosen_land_name, compiled, digest, empty_engine};

/// Name, mana cost, type line, Oracle text, power and toughness.
type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

const CARDS: &[Printed] = &[
    (
        "Taiga",
        "",
        "Land — Mountain Forest",
        "({T}: Add {R} or {G}.)",
        None,
    ),
    (
        "Hickory Woodlot",
        "",
        "Land",
        "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {G}{G}. If there are no depletion counters on this land, sacrifice it.",
        None,
    ),
    ("Forest", "", "Basic Land — Forest", "({T}: Add {G}.)", None),
    (
        "Mountain",
        "",
        "Basic Land — Mountain",
        "({T}: Add {R}.)",
        None,
    ),
    (
        "Petrified Hamlet",
        "",
        "Land",
        "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.",
        None,
    ),
    (
        "Sandstone Needle",
        "",
        "Land",
        "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {R}{R}. If there are no depletion counters on this land, sacrifice it.",
        None,
    ),
    (
        "Apex Devastator",
        "{8}{G}{G}",
        "Creature — Chimera Hydra",
        "Cascade, cascade, cascade, cascade (When you cast this spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order. Multiple instances of cascade each trigger separately.)",
        Some("10/10"),
    ),
    (
        "Call Forth the Tempest",
        "{5}{R}{R}{R}",
        "Sorcery",
        "Cascade, cascade (When you cast this spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom of your library in a random order. Then do it again.)\nCall Forth the Tempest deals damage to each creature your opponents control equal to the total mana value of other spells you've cast this turn.",
        None,
    ),
    (
        "Maelstrom Wanderer",
        "{5}{G}{U}{R}",
        "Legendary Creature — Elemental",
        "Creatures you control have haste.\nCascade, cascade (When you cast this spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order. Then do it again.)",
        Some("7/5"),
    ),
    (
        "Throes of Chaos",
        "{3}{R}",
        "Sorcery",
        "Cascade (When you cast this spell, exile cards from the top of your library until you exile a nonland card that costs less. You may cast it without paying its mana cost. Put the exiled cards on the bottom in a random order.)\nRetrace (You may cast this card from your graveyard by discarding a land card in addition to paying its other costs.)",
        None,
    ),
    (
        "Boseiju, Who Endures",
        "",
        "Legendary Land",
        "{T}: Add {G}.\nChannel — {1}{G}, Discard this card: Destroy target artifact, enchantment, or nonbasic land an opponent controls. That player may search their library for a land card with a basic land type, put it onto the battlefield, then shuffle. This ability costs {1} less to activate for each legendary creature you control.",
        None,
    ),
    (
        "Urza's Tower",
        "",
        "Land — Urza's Tower",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
        None,
    ),
    (
        "Glimmerpost",
        "",
        "Land — Locus",
        "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
        None,
    ),
    (
        "The Tabernacle at Pendrell Vale",
        "",
        "Legendary Land",
        "All creatures have \"At the beginning of your upkeep, destroy this creature unless you pay {1}.\"",
        None,
    ),
    (
        "The One Ring",
        "{4}",
        "Legendary Artifact",
        "Indestructible\nWhen The One Ring enters, if you cast it, you gain protection from everything until your next turn.\nAt the beginning of your upkeep, you lose 1 life for each burden counter on The One Ring.\n{T}: Put a burden counter on The One Ring, then draw a card for each burden counter on The One Ring.",
        None,
    ),
    (
        "Emrakul, the Aeons Torn",
        "{15}",
        "Legendary Creature — Eldrazi",
        "This spell can't be countered.\nWhen you cast this spell, take an extra turn after this one.\nFlying, protection from spells that are one or more colors, annihilator 6\nWhen Emrakul is put into a graveyard from anywhere, its owner shuffles their graveyard into their library.",
        None,
    ),
    (
        "Primeval Titan",
        "{4}{G}{G}",
        "Creature — Giant",
        "Trample\nWhenever this creature enters or attacks, you may search your library for up to two land cards, put them onto the battlefield tapped, then shuffle.",
        Some("6/6"),
    ),
    (
        "Karn, the Great Creator",
        "{4}",
        "Legendary Planeswalker — Karn",
        "Activated abilities of artifacts your opponents control can't be activated.\n+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.\n−2: You may reveal an artifact card you own from outside the game or choose a face-up artifact card you own in exile. Put that card into your hand.",
        None,
    ),
    (
        "Ulamog, the Ceaseless Hunger",
        "{10}",
        "Legendary Creature — Eldrazi",
        "When you cast this spell, exile two target permanents.\nIndestructible\nWhenever Ulamog attacks, defending player exiles the top twenty cards of their library.",
        Some("10/10"),
    ),
    (
        "Dryad Arbor",
        "",
        "Land Creature — Forest Dryad",
        "(This land isn't a spell, it's affected by summoning sickness, and it has \"{T}: Add {G}.\")",
        Some("1/1"),
    ),
    (
        "Skateboard",
        "{1}",
        "Artifact — Equipment",
        "When this Equipment enters, tap target permanent.\nEquipped creature gets +1/+0 and has haste.\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)",
        None,
    ),
    (
        "Yavimaya, Cradle of Growth",
        "",
        "Legendary Land",
        "Each land is a Forest in addition to its other land types.",
        None,
    ),
    (
        "Elvish Reclaimer",
        "{G}",
        "Creature — Elf Warrior",
        "This creature gets +2/+2 as long as there are three or more land cards in your graveyard.\n{2}, {T}, Sacrifice a land: Search your library for a land card, put it onto the battlefield tapped, then shuffle.",
        Some("1/2"),
    ),
    (
        "Sejiri Steppe",
        "",
        "Land",
        "This land enters tapped.\nWhen this land enters, target creature you control gains protection from the color of your choice until end of turn.\n{T}: Add {W}.",
        None,
    ),
    (
        "Dark Depths",
        "",
        "Legendary Snow Land",
        "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
        None,
    ),
    (
        "The Naked Time",
        "{1}{R}",
        "Enchantment — Saga",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — Search your library for a basic Mountain card, put it onto the battlefield tapped, then shuffle.\nII — Whenever a creature you control enters this turn, put a +1/+1 counter on it and it gains haste until end of turn.\nIII — Sacrifice a land.",
        None,
    ),
    (
        "Carnivorous Cultivator",
        "{1}{G}",
        "Creature — Plant",
        "",
        Some("2/2"),
    ),
    (
        "Talon Gates of Madara",
        "",
        "Land — Gate",
        "When this land enters, up to one target creature phases out.\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.\n{4}: Put this card from your hand onto the battlefield.",
        None,
    ),
    (
        "Fell Mire",
        "",
        "Land",
        "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {B}.",
        None,
    ),
    (
        "Chrome Mox",
        "{0}",
        "Artifact",
        "Imprint — When this artifact enters, you may exile a nonartifact, nonland card from your hand.\n{T}: Add one mana of any of the exiled card's colors.",
        None,
    ),
    ("Swamp", "", "Basic Land — Swamp", "({T}: Add {B}.)", None),
    (
        "Chalice of the Void",
        "{X}{X}",
        "Artifact",
        "This artifact enters with X charge counters on it.\nWhenever a player casts a spell with mana value equal to the number of charge counters on this artifact, counter that spell.",
        None,
    ),
    (
        "Ancient Tomb",
        "",
        "Land",
        "{T}: Add {C}{C}. This land deals 2 damage to you.",
        None,
    ),
    (
        "City of Traitors",
        "",
        "Land",
        "When you play another land, sacrifice this land.\n{T}: Add {C}{C}.",
        None,
    ),
    (
        "Lion's Eye Diamond",
        "{0}",
        "Artifact",
        "Discard your hand, Sacrifice this artifact: Add three mana of any one color. Activate only as an instant.",
        None,
    ),
    (
        "Defense Grid",
        "{2}",
        "Artifact",
        "Each spell costs {3} more to cast except during its controller's turn.",
        None,
    ),
    (
        "Volcanic Island",
        "",
        "Land — Island Mountain",
        "({T}: Add {U} or {R}.)",
        None,
    ),
    (
        "Birgi, God of Storytelling",
        "{2}{R}",
        "Legendary Creature — God",
        "Whenever you cast a spell, add {R}. Until end of turn, you don't lose this mana as steps and phases end.\nCreatures you control can boast twice during each of your turns rather than once.",
        Some("3/3"),
    ),
    (
        "Lotus Petal",
        "{0}",
        "Artifact",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    ),
    (
        "Shatterskull, the Hammer Pass",
        "",
        "Land",
        "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {R}.",
        None,
    ),
    (
        "Reforge the Soul",
        "{3}{R}{R}",
        "Sorcery",
        "Each player discards their hand, then draws seven cards.\nMiracle {1}{R} (You may cast this card for its miracle cost when you draw it if it's the first card you drew this turn.)",
        None,
    ),
    (
        "Shattering Spree",
        "{R}",
        "Sorcery",
        "Replicate {R} (When you cast this spell, copy it for each time you paid its replicate cost. You may choose new targets for the copies.)\nDestroy target artifact.",
        None,
    ),
    (
        "Echo of Eons",
        "{4}{U}{U}",
        "Sorcery",
        "Each player shuffles their hand and graveyard into their library, then draws seven cards.\nFlashback {2}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
        None,
    ),
    (
        "Mox Opal",
        "{0}",
        "Legendary Artifact",
        "Metalcraft — {T}: Add one mana of any color. Activate only if you control three or more artifacts.",
        None,
    ),
    (
        "Glaring Fleshraker",
        "{2}{C}",
        "Creature — Eldrazi Drone",
        "Whenever you cast a colorless spell, create a 0/1 colorless Eldrazi Spawn creature token with \"Sacrifice this token: Add {C}.\"\nWhenever another colorless creature you control enters, this creature deals 1 damage to each opponent.",
        Some("2/2"),
    ),
    (
        "Eldrazi Spawn",
        "",
        "Creature — Eldrazi Spawn",
        "Sacrifice this token: Add {C}.",
        Some("0/1"),
    ),
    (
        "Mystic Forge",
        "{4}",
        "Artifact",
        "You may look at the top card of your library any time.\nYou may cast artifact spells and colorless spells from the top of your library.\n{T}, Pay 1 life: Exile the top card of your library.",
        None,
    ),
    (
        "Urza's Workshop",
        "",
        "Land — Urza's",
        "{T}: Add {C}.\nMetalcraft — {T}: Add {C} for each Urza's land you control. Activate only if you control three or more artifacts.",
        None,
    ),
    (
        "Goblin Welder",
        "{R}",
        "Creature — Goblin Artificer",
        "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
        Some("1/1"),
    ),
    (
        "Painter's Servant",
        "{2}",
        "Artifact Creature — Scarecrow",
        "As this creature enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors.",
        Some("1/3"),
    ),
    (
        "Chromatic Star",
        "{1}",
        "Artifact",
        "{1}, {T}, Sacrifice this artifact: Add one mana of any color.\nWhen this artifact is put into a graveyard from the battlefield, draw a card.",
        None,
    ),
    (
        "Goblin Engineer",
        "{1}{R}",
        "Creature — Goblin Artificer",
        "When this creature enters, you may search your library for an artifact card, put it into your graveyard, then shuffle.\n{R}, {T}, Sacrifice an artifact: Return target artifact card with mana value 3 or less from your graveyard to the battlefield.",
        Some("1/2"),
    ),
    (
        "Treasure",
        "",
        "Token Artifact — Treasure",
        "{T}, Sacrifice this token: Add one mana of any color.",
        None,
    ),
    (
        "Grindstone",
        "{1}",
        "Artifact",
        "{3}, {T}: Target player mills two cards. If two cards that share a color were milled this way, repeat this process.",
        None,
    ),
    (
        "Sewer-veillance Cam",
        "{U}",
        "Artifact",
        "Flash\nWhen this artifact enters or leaves the battlefield, you may tap or untap target creature.\n{3}{U}, Sacrifice this artifact: Draw two cards.",
        None,
    ),
    (
        "Construct Token",
        "",
        "Artifact Creature — Construct",
        "This token gets +1/+1 for each artifact you control.",
        Some("0/0"),
    ),
    (
        "Urza's Saga",
        "",
        "Enchantment Land — Urza's Saga",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — This Saga gains \"{T}: Add {C}.\"\nII — This Saga gains \"{2}, {T}: Create a 0/0 colorless Construct artifact creature token with 'This token gets +1/+1 for each artifact you control.'\"\nIII — Search your library for an artifact card with mana cost {0} or {1}, put it onto the battlefield, then shuffle.",
        None,
    ),
    (
        "Kappa Cannoneer",
        "{5}{U}",
        "Artifact Creature — Turtle Warrior",
        "Improvise (Your artifacts can help cast this spell. Each artifact you tap after you're done activating mana abilities pays for {1}.)\nWard {4}\nWhenever this creature or another artifact you control enters, put a +1/+1 counter on this creature. It can't be blocked this turn.",
        Some("4/4"),
    ),
    (
        "Pithing Needle",
        "{1}",
        "Artifact",
        "As this artifact enters, choose a card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
        None,
    ),
    (
        "Badlands",
        "",
        "Land — Swamp Mountain",
        "({T}: Add {B} or {R}.)",
        None,
    ),
    (
        "Bloodghast",
        "{B}{B}",
        "Creature — Vampire Spirit",
        "This creature can't block.\nThis creature has haste as long as an opponent has 10 or less life.\nLandfall — Whenever a land you control enters, you may return this card from your graveyard to the battlefield.",
        Some("2/1"),
    ),
    (
        "Raucous Theater",
        "",
        "Land — Swamp Mountain",
        "({T}: Add {B} or {R}.)\nThis land enters tapped.\nWhen this land enters, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
        None,
    ),
    (
        "Stitcher's Supplier",
        "{B}",
        "Creature — Zombie",
        "When this creature enters or dies, mill three cards. (Put the top three cards of your library into your graveyard.)",
        Some("1/1"),
    ),
    (
        "Darklight Phoenix",
        "{3}{B}",
        "Creature — Phoenix",
        "Flying, haste\nAt the beginning of combat on your turn, if two or more creatures died this turn, return this card from your graveyard to the battlefield.",
        Some("3/2"),
    ),
    (
        "Cabal Therapy",
        "{B}",
        "Sorcery",
        "Choose a nonland card name. Target player reveals their hand and discards all cards with that name.\nFlashback—Sacrifice a creature. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
        None,
    ),
    ("Island", "", "Basic Land — Island", "({T}: Add {U}.)", None),
    (
        "Murktide Regent",
        "{5}{U}{U}",
        "Creature — Dragon",
        "Delve (Each card you exile from your graveyard while casting this spell pays for {1}.)\nFlying\nThis creature enters with a +1/+1 counter on it for each instant and sorcery card exiled with it.\nWhenever an instant or sorcery card leaves your graveyard, put a +1/+1 counter on this creature.",
        Some("3/3"),
    ),
    (
        "Tropical Island",
        "",
        "Land — Forest Island",
        "({T}: Add {G} or {U}.)",
        None,
    ),
    (
        "Karakas",
        "",
        "Legendary Land",
        "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
        None,
    ),
    (
        "Hedge Maze",
        "",
        "Land — Forest Island",
        "({T}: Add {G} or {U}.)\nThis land enters tapped.\nWhen this land enters, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
        None,
    ),
    (
        "Exploration",
        "{G}",
        "Enchantment",
        "You may play an additional land on each of your turns.",
        None,
    ),
    (
        "Spell Snare",
        "{U}",
        "Instant",
        "Counter target spell with mana value 2.",
        None,
    ),
    (
        "Hogaak, Arisen Necropolis",
        "{5}{B/G}{B/G}",
        "Legendary Creature — Avatar",
        "You can't spend mana to cast this spell.\nConvoke, delve (Each creature you tap while casting this spell pays for {1} or one mana of that creature's color. Each card you exile from your graveyard pays for {1}.)\nYou may cast this card from your graveyard.\nTrample",
        Some("8/8"),
    ),
    (
        "Phyrexian Tower",
        "",
        "Legendary Land",
        "{T}: Add {C}.\n{T}, Sacrifice a creature: Add {B}{B}.",
        None,
    ),
    (
        "Volcanic Fissure",
        "",
        "Land",
        "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {R}.",
        None,
    ),
    (
        "Reflection of Kiki-Jiki",
        "",
        "Enchantment Creature — Goblin Shaman",
        "{1}, {T}: Create a token that's a copy of another target nonlegendary creature you control, except it has haste. Sacrifice it at the beginning of the next end step.",
        Some("2/2"),
    ),
    (
        "Fury",
        "{3}{R}{R}",
        "Creature — Elemental Incarnation",
        "Double strike\nWhen this creature enters, it deals 4 damage divided as you choose among any number of target creatures and/or planeswalkers.\nEvoke—Exile a red card from your hand.",
        Some("3/3"),
    ),
    (
        "Goblin Shaman Token",
        "",
        "Creature — Goblin Shaman",
        "Whenever this token attacks, create a Treasure token.",
        Some("2/2"),
    ),
    (
        "Planar Nexus",
        "",
        "Land",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
        None,
    ),
    (
        "Cloudpost",
        "",
        "Land — Locus",
        "This land enters tapped.\n{T}: Add {C} for each Locus on the battlefield.",
        None,
    ),
    (
        "Giant's Boulder",
        "{1}",
        "Artifact",
        "When this artifact enters, scry 2. (Look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)\n{1}, {T}: Add one mana of any color.\n{7}, {T}, Sacrifice this artifact: Destroy target permanent.",
        None,
    ),
    (
        "Bojuka Bog",
        "",
        "Land",
        "This land enters tapped.\nWhen this land enters, exile target player's graveyard.\n{T}: Add {B}.",
        None,
    ),
    (
        "Eye of Ugin",
        "",
        "Legendary Land",
        "Colorless Eldrazi spells you cast cost {2} less to cast.\n{7}, {T}: Search your library for a colorless creature card, reveal it, put it into your hand, then shuffle.",
        None,
    ),
    (
        "Urborg, Tomb of Yawgmoth",
        "",
        "Legendary Land",
        "Each land is a Swamp in addition to its other land types.",
        None,
    ),
    (
        "Ugin, Eye of the Storms",
        "{7}",
        "Legendary Planeswalker — Ugin",
        "When you cast this spell, exile up to one target permanent that's one or more colors.\nWhenever you cast a colorless spell, exile up to one target permanent that's one or more colors.\n+2: You gain 3 life and draw a card.\n0: Add {C}{C}{C}.\n−11: Search your library for any number of colorless nonland cards, exile them, then shuffle. Until end of turn, you may cast those cards without paying their mana costs.",
        None,
    ),
    (
        "Urza's Mine",
        "",
        "Land — Urza's Mine",
        "{T}: Add {C}. If you control an Urza's Power-Plant and an Urza's Tower, add {C}{C} instead.",
        None,
    ),
    (
        "Manifold Key",
        "{1}",
        "Artifact",
        "{1}, {T}: Untap another target artifact.\n{3}, {T}: Target creature can't be blocked this turn.",
        None,
    ),
    (
        "Disruptor Flute",
        "{2}",
        "Artifact",
        "Flash\nAs this artifact enters, choose a card name.\nSpells with the chosen name cost {3} more to cast.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
        None,
    ),
];

struct Board {
    name: &'static str,
    step: GameStep,
    battlefield: &'static [&'static str],
    hand: &'static [&'static str],
    graveyard: &'static [&'static str],
    /// The other player's permanents, all tapped.
    opposing: &'static [&'static str],
    /// Most states one list may project.
    most_states: usize,
}

const BOARDS: &[Board] = &[
    Board {
        name: "depletion",
        step: GameStep::Draw,
        battlefield: &[
            "Taiga",
            "Hickory Woodlot",
            "Forest",
            "Mountain",
            "Petrified Hamlet",
            "Sandstone Needle",
        ],
        hand: &[
            "Apex Devastator",
            "Call Forth the Tempest",
            "Maelstrom Wanderer",
            "Throes of Chaos",
        ],
        graveyard: &[],
        opposing: &[],
        most_states: 400,
    },
    Board {
        name: "tabernacle",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Boseiju, Who Endures",
            "Urza's Tower",
            "Urza's Tower",
            "Glimmerpost",
            "The Tabernacle at Pendrell Vale",
            "The One Ring",
        ],
        hand: &[
            "Emrakul, the Aeons Torn",
            "Primeval Titan",
            "Karn, the Great Creator",
            "Ulamog, the Ceaseless Hunger",
            "The One Ring",
            "Glimmerpost",
            "Forest",
        ],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "yavimaya",
        step: GameStep::Draw,
        battlefield: &[
            "Dryad Arbor",
            "Forest",
            "Skateboard",
            "Yavimaya, Cradle of Growth",
            "Elvish Reclaimer",
            "Sejiri Steppe",
        ],
        hand: &[
            "Dark Depths",
            "Yavimaya, Cradle of Growth",
            "The Naked Time",
            "Carnivorous Cultivator",
            "Talon Gates of Madara",
        ],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "moxes",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Fell Mire",
            "Chrome Mox",
            "Chrome Mox",
            "Swamp",
            "The One Ring",
            "Swamp",
            "Chalice of the Void",
            "Chrome Mox",
            "Swamp",
        ],
        hand: &[
            "Ancient Tomb",
            "City of Traitors",
            "Chalice of the Void",
            "The One Ring",
        ],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "diamonds",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Ancient Tomb",
            "Lion's Eye Diamond",
            "Defense Grid",
            "Volcanic Island",
            "Birgi, God of Storytelling",
            "Mountain",
            "Lion's Eye Diamond",
            "Lotus Petal",
            "Shatterskull, the Hammer Pass",
        ],
        hand: &[
            "Ancient Tomb",
            "Reforge the Soul",
            "Shattering Spree",
            "Echo of Eons",
        ],
        graveyard: &[
            "Reforge the Soul",
            "Reforge the Soul",
            "Lotus Petal",
            "Ancient Tomb",
        ],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "forge",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Urza's Tower",
            "Mox Opal",
            "Ancient Tomb",
            "Ancient Tomb",
            "Glaring Fleshraker",
            "Eldrazi Spawn",
            "The One Ring",
            "Eldrazi Spawn",
            "Eldrazi Spawn",
            "Urza's Tower",
            "Eldrazi Spawn",
            "Mystic Forge",
            "Eldrazi Spawn",
            "Urza's Tower",
        ],
        hand: &["Urza's Workshop", "The One Ring", "Urza's Workshop"],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "painter",
        step: GameStep::Draw,
        battlefield: &[
            "Mountain",
            "Goblin Welder",
            "Mountain",
            "Mountain",
            "Painter's Servant",
            "Mountain",
            "Painter's Servant",
            "Ancient Tomb",
            "Chromatic Star",
            "Goblin Engineer",
            "Treasure",
            "Painter's Servant",
            "Grindstone",
        ],
        hand: &["Sewer-veillance Cam"],
        graveyard: &["Goblin Welder", "Goblin Welder"],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "cannoneer",
        step: GameStep::Upkeep,
        battlefield: &[
            "Ancient Tomb",
            "Mox Opal",
            "Lion's Eye Diamond",
            "Ancient Tomb",
            "Construct Token",
            "Urza's Saga",
            "Kappa Cannoneer",
            "Urza's Saga",
            "Pithing Needle",
            "Construct Token",
        ],
        hand: &["Mox Opal"],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "hogaak",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Badlands",
            "Dryad Arbor",
            "Bloodghast",
            "Raucous Theater",
            "Stitcher's Supplier",
        ],
        hand: &[
            "Darklight Phoenix",
            "Stitcher's Supplier",
            "Cabal Therapy",
            "Cabal Therapy",
            "Bloodghast",
        ],
        graveyard: &[
            "Hogaak, Arisen Necropolis",
            "Stitcher's Supplier",
            "Phyrexian Tower",
        ],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "delver",
        step: GameStep::Draw,
        battlefield: &[
            "Island",
            "Murktide Regent",
            "Tropical Island",
            "Tropical Island",
            "Karakas",
            "Hedge Maze",
        ],
        hand: &["Carnivorous Cultivator", "Exploration", "Spell Snare"],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "treasures",
        step: GameStep::DeclareBlockers,
        battlefield: &[
            "Volcanic Fissure",
            "Chrome Mox",
            "Chalice of the Void",
            "Chalice of the Void",
            "Mountain",
            "Goblin Shaman Token",
            "Volcanic Fissure",
            "Reflection of Kiki-Jiki",
            "Shatterskull, the Hammer Pass",
            "Fury",
            "Treasure",
            "Ancient Tomb",
            "Treasure",
            "Treasure",
            "Goblin Shaman Token",
            "Treasure",
            "Treasure",
        ],
        hand: &[],
        graveyard: &[],
        opposing: &[],
        most_states: 40,
    },
    Board {
        name: "urborg",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Bojuka Bog",
            "Cloudpost",
            "Urza's Tower",
            "Planar Nexus",
            "Giant's Boulder",
            "Petrified Hamlet",
        ],
        hand: &[
            "Ugin, Eye of the Storms",
            "Primeval Titan",
            "Planar Nexus",
            "Petrified Hamlet",
            "Ulamog, the Ceaseless Hunger",
            "The One Ring",
            "Karn, the Great Creator",
            "Eye of Ugin",
            "Cloudpost",
            "Giant's Boulder",
        ],
        graveyard: &[],
        opposing: &[
            "Bojuka Bog",
            "Cloudpost",
            "Dark Depths",
            "Urza's Tower",
            "Urborg, Tomb of Yawgmoth",
        ],
        most_states: 40,
    },
    Board {
        name: "urborg_eye",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Bojuka Bog",
            "Cloudpost",
            "Urza's Tower",
            "Planar Nexus",
            "Giant's Boulder",
            "Petrified Hamlet",
            "Eye of Ugin",
        ],
        hand: &[
            "Ugin, Eye of the Storms",
            "Primeval Titan",
            "Planar Nexus",
            "Petrified Hamlet",
            "Ulamog, the Ceaseless Hunger",
            "The One Ring",
            "Karn, the Great Creator",
            "Cloudpost",
            "Giant's Boulder",
        ],
        graveyard: &[],
        opposing: &[
            "Bojuka Bog",
            "Cloudpost",
            "Dark Depths",
            "Urza's Tower",
            "Urborg, Tomb of Yawgmoth",
        ],
        most_states: 40,
    },
    Board {
        name: "urborg_late",
        step: GameStep::PrecombatMain,
        battlefield: &[
            "Bojuka Bog",
            "Cloudpost",
            "Urza's Tower",
            "Planar Nexus",
            "Giant's Boulder",
            "Cloudpost",
            "Planar Nexus",
            "Petrified Hamlet",
            "Eye of Ugin",
            "Primeval Titan",
            "Boseiju, Who Endures",
            "Karakas",
            "Urza's Tower",
            "Urza's Tower",
            "The Tabernacle at Pendrell Vale",
            "Forest",
            "Glimmerpost",
            "Glimmerpost",
            "Glimmerpost",
        ],
        hand: &[
            "Ulamog, the Ceaseless Hunger",
            "Karn, the Great Creator",
            "Emrakul, the Aeons Torn",
        ],
        graveyard: &[],
        opposing: &[
            "Bojuka Bog",
            "Cloudpost",
            "Dark Depths",
            "Urza's Tower",
            "Urborg, Tomb of Yawgmoth",
        ],
        most_states: 40,
    },
    Board {
        name: "fable_upkeep",
        step: GameStep::Upkeep,
        battlefield: &[
            "Volcanic Fissure",
            "Volcanic Fissure",
            "Chrome Mox",
            "Chalice of the Void",
            "Chalice of the Void",
            "Mountain",
            "Goblin Shaman Token",
            "Reflection of Kiki-Jiki",
            "Shatterskull, the Hammer Pass",
            "Treasure",
            "Treasure",
            "Treasure",
            "Treasure",
            "Treasure",
            "Ancient Tomb",
        ],
        hand: &[],
        graveyard: &["Chrome Mox", "Fury"],
        opposing: &[
            "Planar Nexus",
            "Manifold Key",
            "Disruptor Flute",
            "Urza's Tower",
            "Urza's Mine",
            "Manifold Key",
        ],
        most_states: 40,
    },
    Board {
        name: "fable_combat",
        step: GameStep::DeclareAttackers,
        battlefield: &[
            "Volcanic Fissure",
            "Volcanic Fissure",
            "Chrome Mox",
            "Chalice of the Void",
            "Chalice of the Void",
            "Mountain",
            "Goblin Shaman Token",
            "Reflection of Kiki-Jiki",
            "Shatterskull, the Hammer Pass",
            "Treasure",
            "Treasure",
            "Treasure",
            "Treasure",
            "Treasure",
            "Ancient Tomb",
            "Fury",
            "Treasure",
            "Treasure",
            "Goblin Shaman Token",
        ],
        hand: &[],
        graveyard: &["Chrome Mox", "Fury"],
        opposing: &[
            "Planar Nexus",
            "Manifold Key",
            "Disruptor Flute",
            "Urza's Tower",
            "Urza's Mine",
            "Manifold Key",
        ],
        most_states: 40,
    },
];

fn printed(name: &str) -> CardDefinition {
    let (name, mana, type_line, text, stats) = CARDS
        .iter()
        .find(|card| card.0 == name)
        .unwrap_or_else(|| panic!("{name} is not in the table"));
    let definition = compiled(name, type_line, mana, text, *stats);
    match *name {
        "Petrified Hamlet" => chosen_land_name(
            &definition,
            &std::env::var("DEEPDECK_HAMLET").unwrap_or_else(|_| "Forest".to_string()),
        ),
        "Disruptor Flute" => chosen_land_name(&definition, "Broadside Bombardiers"),
        "Pithing Needle" => chosen_land_name(&definition, "Goblin Welder"),
        _ => definition,
    }
}

fn recorded(board: &Board) -> GameEngine {
    let mut engine = empty_engine();
    engine.state.step = board.step.clone();
    let mut serial = 8_000;
    let mut cards = |names: &[&str]| {
        names
            .iter()
            .map(|name| {
                serial += 1;
                let mut card = card_instance("player-0", &printed(name), serial);
                card.summoning_sick = false;
                let counters = match *name {
                    "Hickory Woodlot" | "Sandstone Needle" => Some(("depletion", 2)),
                    "Urza's Saga" => Some(("lore", 1)),
                    "Chalice of the Void" => Some(("charge", 2)),
                    _ => None,
                };
                if let Some((kind, count)) = counters {
                    card.counters.insert(kind.to_string(), count);
                }
                card
            })
            .collect::<Vec<_>>()
    };
    let mut opposing = cards(board.opposing);
    for card in &mut opposing {
        card.owner = "player-1".to_string();
        card.controller = "player-1".to_string();
        card.tapped = true;
    }
    let (battlefield, hand, graveyard) = (
        cards(board.battlefield),
        cards(board.hand),
        cards(board.graveyard),
    );
    engine.state.players[1].battlefield = opposing;
    let player = &mut engine.state.players[0];
    player.battlefield = battlefield;
    player.hand = hand;
    player.graveyard = graveyard;
    // Each Chrome Mox exiled a black card.
    let moxes = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.name == "Chrome Mox")
        .cloned()
        .collect::<Vec<_>>();
    for (index, mox) in moxes.iter().enumerate() {
        let imprinted = card_instance("player-0", &printed("Darklight Phoenix"), 9_000 + index);
        let id = imprinted.instance_id.clone();
        engine.state.players[0].exile.push(imprinted);
        engine.register_linked_exiled_card(mox, &id).unwrap();
    }
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

#[test]
fn recorded_slow_boards_project_few_states() {
    let mut over = Vec::new();
    let only = std::env::var("DEEPDECK_PERF_BOARD").ok();
    for board in BOARDS
        .iter()
        .filter(|board| only.as_deref().is_none_or(|name| name == board.name))
    {
        let engine = recorded(board);
        let before = mana_postcost_ordered::projected_mana_worlds();
        let started = Instant::now();
        let actions = engine.try_legal_priority_actions(0);
        let states = mana_postcost_ordered::projected_mana_worlds() - before;
        let line = format!(
            "[recorded-board] {} states={states} ms={} actions={:?}",
            board.name,
            started.elapsed().as_millis(),
            actions.as_ref().map(|actions| digest(actions))
        );
        println!("{line}");
        if actions.is_err() || states > board.most_states {
            over.push(line);
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}
