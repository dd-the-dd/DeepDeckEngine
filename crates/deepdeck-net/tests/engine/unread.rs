//! What the Engine plays and the net does not hold is told with the card and the rule it is in (`PetriNet.unread`), and an
//! ability whose cost the net cannot pay is not there for nothing (CR 118.3).

use super::lasting::{KARN, Scene, deck, idle};
use super::names::transforming;
use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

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
    let me = json!({"kind": "controllerOf", "object": {"kind": "self"}});
    let more = json!({"kind": "spellAbility", "source": {"kind": "self"}, "effects": [{"kind": "whistleATune", "player": me}]});
    let more = Ir::parse(&more.to_string()).expect("a rule");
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

#[test]
fn a_saga_that_counts_power_and_gives_a_land_type() {
    let name = "The Legend of Kyoshi // Avatar Kyoshi";
    let saga = transforming(
        name,
        [
            (
                "The Legend of Kyoshi",
                "Enchantment — Saga",
                "{4}{G}{G}",
                "",
                "(As this Saga enters and after your draw step, add a lore counter.)\nI — Draw cards equal to the greatest power among creatures you control.\nII — Earthbend X, where X is the number of cards in your hand. That land becomes an Island in addition to its other types.\nIII — Exile this Saga, then return it to the battlefield transformed under your control.",
            ),
            (
                "Avatar Kyoshi",
                "Legendary Creature — Avatar",
                "",
                "5/4",
                "Lands you control have trample and hexproof.\n{T}: Add X mana of any one color, where X is the greatest power among creatures you control.",
            ),
        ],
    );
    let others = || deck(&[BEARS]).into_iter().map(compiled);
    let table = Table::of([
        std::iter::repeat_n(saga, 4).chain(others()).collect(),
        others().collect(),
    ]);
    let parts = table.net.unread.get(&Sym::from(name)).cloned();
    let parts = parts.unwrap_or_default();
    for part in ["quantity:greatestPower", "modifySubtypeSet@rules[1]"] {
        assert!(
            parts.iter().any(|p| p.starts_with(part)),
            "{part} is not among {parts:?}"
        );
    }
}
#[test]
fn the_zones_spells_may_not_be_cast_from() {
    tells(
        (
            "Avatar's Wrath",
            "Sorcery",
            "{2}{W}{W}",
            "",
            "Choose up to one target creature, then airbend all other creatures. (Exile them. While each one is exiled, its owner may cast it for {2} rather than its mana cost.)\nUntil your next turn, your opponents can't cast spells from anywhere other than their hands.\nExile Avatar's Wrath.",
        ),
        "lasting:prohibitCastFromZones",
    );
}
#[test]
fn spells_that_cannot_be_countered_for_a_turn() {
    tells(
        (
            "Veil of Summer",
            "Instant",
            "{G}",
            "",
            "Draw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be countered this turn. You and permanents you control gain hexproof from blue and from black until end of turn. (You and they can't be the targets of blue or black spells or abilities your opponents control.)",
        ),
        "lasting:cantBeCountered",
    );
}
#[test]
fn an_artifact_taken_from_outside_the_game_or_exile() {
    tells(KARN, "activated:noProduct@rules[2]");
}
#[test]
fn a_card_cast_for_energy() {
    tells(
        (
            "Amped Raptor",
            "Creature — Dinosaur",
            "{1}{R}",
            "2/1",
            "First strike\nWhen this creature enters, you get {E}{E} (two energy counters). Then if you cast it from your hand, exile cards from the top of your library until you exile a nonland card. You may cast that card by paying an amount of {E} equal to its mana value rather than paying its mana cost.",
        ),
        "edge:moves:exile->stack@rules[1]",
    );
}
#[test]
fn a_card_played_from_outside_the_game() {
    tells(
        (
            "Wish",
            "Sorcery",
            "{2}{R}",
            "",
            "You may play a card you own from outside the game this turn.",
        ),
        "grantZonePlayPermission@rules[0]",
    );
}

/// Nothing is lost there: each instant or sorcery card that leaves my graveyard makes the Dragon bigger, as in the Engine.
#[test]
fn murktide_regent_grows_as_cards_leave_my_graveyard() {
    let murktide: Printed = (
        "Murktide Regent",
        "Creature — Dragon",
        "{5}{U}{U}",
        "3/3",
        "Delve (Each card you exile from your graveyard while casting this spell pays for {1}.)\nFlying\nThis creature enters with a +1/+1 counter on it for each instant and sorcery card exiled with it.\nWhenever an instant or sorcery card leaves your graveyard, put a +1/+1 counter on this creature.",
    );
    let crypt: Printed = (
        "Tormod's Crypt",
        "Artifact",
        "{0}",
        "",
        "{T}, Sacrifice this artifact: Exile target player's graveyard.",
    );
    let whisper: Printed = (
        "Night's Whisper",
        "Sorcery",
        "{1}{B}",
        "",
        "You draw two cards and you lose 2 life.",
    );
    let table = Table::new(&deck(&[murktide, crypt, whisper, BEARS]), &deck(&[BEARS]));
    let mut position = Scene {
        // (a land: the Engine gives no priority to a player who can do nothing)
        mine: [murktide.0, crypt.0, "Swamp"]
            .map(|c| at(c, json!({})))
            .to_vec(),
        ..Scene::default()
    }
    .position();
    let dead = [whisper.0, whisper.0, BEARS.0].map(|c| json!({"definitionId": c}));
    position["players"][0]["graveyard"] = json!(dead);
    let size = ["boost", "tough", "ctr"].map(|p| format!("{p}:me:{}", murktide.0));
    let size = size.each_ref().map(String::as_str);
    let mut start = None;
    let (state, _) = table.play(&position, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(idle(request));
        }
        if start.is_none() {
            start = Some(table.marking(state, "me"));
            let mine = |target: &TargetRef| matches!(target, TargetRef::Player { player_id } if player_id == "me");
            let used = request.options.iter().position(|o| {
                o.kind == ActionKind::ActivateAbility && o.targets.values().any(mine)
            });
            return Some(used.expect("it exiles my graveyard"));
        }
        (!state.stack.is_empty()).then(|| idle(request))
    });
    let dragon = state.players[0]
        .battlefield
        .iter()
        .find(|c| c.definition.name == murktide.0)
        .expect("the Dragon");
    assert_eq!(dragon.counters.get("+1/+1"), Some(&2));
    let start = start.expect("my priority");
    let engine = held(&table.marking(&state, "me"), &size);
    assert_ne!(engine, held(&start, &size));
    let moves = table.net.enabled_transitions(&start).into_iter();
    let net: BTreeSet<_> = moves
        .filter(|t| t.is("activate") && t.card == Some(crypt.0.into()))
        .map(|t| table.net.resolve_held(&table.net.fire(&start, &t)))
        .filter(|after| after.of("gy:me") == 0.0)
        .map(|after| held(&after, &size))
        .collect();
    assert_eq!(net, BTreeSet::from([engine]));
}
