//! What the Engine plays and the net does not hold is told with the card and the rule it is in (`PetriNet.unread`), and an
//! ability whose cost the net cannot pay is not there for nothing (CR 118.3).

use super::lasting::deck;
use super::*;

const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");

/// The net of a deck with this card, and what it says it does not read of it.
fn told(card: Printed) -> (Table, Vec<Sym>) {
    let table = Table::new(&deck(&[card, BEARS]), &deck(&[BEARS]));
    let parts = table.net.unread.get(&Sym::from(card.0)).cloned();
    (table, parts.unwrap_or_default())
}
fn tells(card: Printed, part: &str) {
    let (_, parts) = told(card);
    assert!(
        parts.iter().any(|p| p.starts_with(part)),
        "{}: {part} is not among {parts:?}",
        card.0
    );
}

#[test]
fn what_is_done_from_the_opening_hand() {
    tells(
        (
            "Gemstone Caverns",
            "Legendary Land",
            "",
            "",
            "If this card is in your opening hand and you're not the starting player, you may begin the game with Gemstone Caverns on the battlefield with a luck counter on it. If you do, exile a card from your hand.\n{T}: Add {C}. If Gemstone Caverns has a luck counter on it, instead add one mana of any color.",
        ),
        "keyword:openingHandAction@rules[0]",
    );
}
#[test]
fn an_ability_given_to_every_creature() {
    tells(
        (
            "The Tabernacle at Pendrell Vale",
            "Legendary Land",
            "",
            "",
            "All creatures have \"At the beginning of your upkeep, destroy this creature unless you pay {1}.\"",
        ),
        "modifier:grantTriggeredAbility@rules[0]",
    );
}
#[test]
fn an_ability_given_to_the_lands_of_a_name() {
    tells(
        (
            "Petrified Hamlet",
            "Land",
            "",
            "",
            "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.",
        ),
        "modifier:grantActivatedAbility@rules[2]",
    );
}
#[test]
fn an_attacker_untapped_and_its_damage_prevented() {
    tells(
        (
            "Maze of Ith",
            "Land",
            "",
            "",
            "{T}: Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt by that creature this turn.",
        ),
        "untap:noTarget@rules[0]",
    );
}
#[test]
fn a_search_controlled_by_another_player() {
    tells(
        (
            "Opposition Agent",
            "Creature — Human Rogue",
            "{2}{B}",
            "3/2",
            "Flash\nYou control your opponents while they're searching their libraries.\nWhile an opponent is searching their library, they exile each card they find. You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them.",
        ),
        "modifier:exileCardsFoundInLibrary@rules[2]",
    );
}
#[test]
fn a_cost_the_net_cannot_pay_leaves_no_free_ability() {
    let glutton: Printed = (
        "Gristle Glutton",
        "Creature — Goblin Scout",
        "{1}{R}",
        "1/3",
        "{T}, Blight 1: Discard a card. If you do, draw a card. (To blight 1, put a -1/-1 counter on a creature you control.)",
    );
    tells(glutton, "cost:putCounters@rules[0]");
    let (table, _) = told(glutton);
    let moves = table.net.transitions.all().into_iter();
    let free: Vec<_> = moves
        .filter(|t| t.is("activate") && t.card == Some(glutton.0.into()))
        .map(|t| t.id)
        .collect();
    assert!(free.is_empty(), "{free:?}");
}

#[test]
fn a_part_the_net_forgets_without_a_word_is_found() {
    use deepdeck_net::build::unread::silent_parts;
    let ir = |card: Printed| {
        let json = serde_json::to_string(&compiled(card)).expect("a definition");
        Ir::parse(&json).expect("a definition")
    };
    let swamp: Printed = ("Swamp", "Basic Land — Swamp", "", "", "");
    let around: Vec<Ir> = [BEARS, swamp].map(ir).to_vec();
    let of = |card: &Ir| silent_parts(card, &around, &Breath::default());
    let whisper = ir((
        "Night's Whisper",
        "Sorcery",
        "{1}{B}",
        "",
        "You draw two cards and you lose 2 life.",
    ));
    assert_eq!(of(&whisper), Vec::<Sym>::new());
    // an effect no rule of the net knows, nor says
    let more = ir!({"kind": "spellAbility", "source": {"kind": "self"}, "effects": Ir::list([
        ir!({"kind": "whistleATune", "player": {"kind": "controllerOf", "object": {"kind": "self"}}}),
    ])});
    let rules: Vec<Ir> = whisper
        .get("rules")
        .items()
        .iter()
        .cloned()
        .chain([more])
        .collect();
    let forgets = whisper.with("rules", Ir::list(rules));
    let silent = of(&forgets);
    let told = build_petri_net(
        &[forgets.clone()],
        &around,
        false,
        0,
        None,
        &Breath::default(),
    )
    .unread;
    assert!(
        silent
            .iter()
            .any(|p| p.starts_with("spellAbility@rules[") || p.starts_with("whistleATune@"))
            || told.contains_key(&Sym::from("Night's Whisper")),
        "{silent:?} {told:?}"
    );
}
