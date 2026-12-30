//! Commander's own rules, the same position in the Engine and in the net: the cast from the command zone and what it costs
//! more each time, the zone its owner puts it in, the 21 combat damage. A pair of decks without one keeps its net.

use super::compact::{
    BEAR, CHAINWHIRLER, GIVER, MUTAVAULT, OGRE, PACIFISM, PYROCLASM, STRENGTH, WISPS,
};
use super::lasting::{deck, idle, option_of};
use super::turn_events::{agrees, card, position};
use super::whole_cards::ends;
use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const HOUND: Printed = (
    "Isamaru, Hound of Konda",
    "Legendary Creature — Dog",
    "{W}",
    "2/2",
    "",
);
const FIST: Printed = (
    "Jerrard of the Closed Fist",
    "Legendary Creature — Human Knight",
    "{3}{R}{G}{G}",
    "6/5",
    "",
);
const MURDER: Printed = (
    "Murder",
    "Instant",
    "{1}{B}{B}",
    "",
    "Destroy target creature.",
);
const UNSUMMON: Printed = (
    "Unsummon",
    "Instant",
    "{U}",
    "",
    "Return target creature to its owner's hand.",
);
const SWORDS: Printed = (
    "Swords to Plowshares",
    "Instant",
    "{W}",
    "",
    "Exile target creature. Its controller gains life equal to its power.",
);
const RECLAIM: Printed = (
    "Reclaim",
    "Instant",
    "{G}",
    "",
    "Put target card from your graveyard on top of your library.",
);
const CRYPT: Printed = (
    "Tormod's Crypt",
    "Artifact",
    "{0}",
    "",
    "{T}, Sacrifice this artifact: Exile target player's graveyard.",
);
const RING: Printed = (
    "Oblivion Ring",
    "Enchantment",
    "{2}{W}",
    "",
    "When Oblivion Ring enters the battlefield, exile another target nonland permanent.\nWhen Oblivion Ring leaves the battlefield, return the exiled card to the battlefield under its owner's control.",
);

/// My deck led by `chief`, one copy of it; the other player's has none.
fn led(chief: Printed, mine: &[Printed], theirs: &[Printed]) -> Table {
    let read =
        |cards: Vec<Printed>| -> Vec<CardDefinition> { cards.into_iter().map(compiled).collect() };
    let mut mine = read(deck(mine));
    mine.push(leader(chief));
    Table::of([mine, read(deck(theirs))])
}
fn leader(chief: Printed) -> CardDefinition {
    let mut first = compiled(chief);
    first.is_commander = true;
    first
}
fn swamp() -> Value {
    json!({"battlefield": [at("Swamp", json!({"localId": "their swamp"}))]})
}

#[test]
fn a_commander_is_cast_from_the_command_zone() {
    let table = led(HOUND, &[BEAR], &[BEAR]);
    let hound = HOUND.0;
    let zones = [
        json!({"command": [card(hound)], "battlefield": [at("Swamp", json!({}))]}),
        swamp(),
    ];
    let places = [
        "command:me",
        "creatures:me",
        "commandCasts:me:Isamaru, Hound of Konda",
        "lib:me",
        "hand:me",
    ];
    let place = position("precombatMain", &["W"], zones.clone());
    let after = agrees(&table, &place, &[hound], None, &places);
    let one = [
        "command:me=0",
        "creatures:me=1",
        "commandCasts:me:Isamaru, Hound of Konda=1",
        "lib:me=15",
        "hand:me=0",
    ];
    assert_eq!(after, one);
    // (nothing pays for it)
    let poor = table.placed(&position("precombatMain", &["B"], zones));
    let net = allowed(table.net(), &table.marking(&poor, "me"));
    assert!(!net.contains("cast Isamaru, Hound of Konda"), "{net:?}");
}

#[test]
fn each_cast_from_there_costs_two_more() {
    let table = led(HOUND, &[UNSUMMON, CRYPT], &[BEAR]);
    let hound = HOUND.0;
    // cast, returned, back in the command zone, and what is left of the pool: enough for {2}{W}, or one short of it
    for (left, again) in [(vec!["W", "C", "C"], true), (vec!["W", "C"], false)] {
        let mut pool = vec!["W", "U"];
        pool.extend(&left);
        let zones = [
            json!({"command": [card(hound)], "hand": [card("Unsummon")], "battlefield": [at(CRYPT.0, json!({}))]}),
            json!({}),
        ];
        let place = position("precombatMain", &pool, zones);
        let mut names = [hound, "Unsummon"].into_iter();
        let mut paid = 0;
        let (state, request) = table.play(&place, |state, request| {
            if let Some(back) = request
                .options
                .iter()
                .position(|o| matches!(o.kind, ActionKind::MoveCommanderToCommandZone))
            {
                return Some(back);
            }
            let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
            if !mine || !state.stack.is_empty() {
                return Some(idle(request));
            }
            let name = names.next()?;
            paid += 1;
            Some(option_of(state, request, name).expect("it may be played"))
        });
        assert_eq!(paid, 2);
        assert_eq!(state.players[0].command_zone.len(), 1);
        let marking = table.marking(&state, "me");
        assert_eq!(marking.of("commandCasts:me:Isamaru, Hound of Konda"), 1.0);
        let engine = offered(&state, &request);
        // (the Engine does not ask a player who can do nothing: it may be another decision by then)
        assert_eq!(engine.contains("cast Isamaru, Hound of Konda"), again);
        let net = table.whole(|| allowed(table.net(), &marking));
        assert_eq!(
            net.contains("cast Isamaru, Hound of Konda"),
            again,
            "{net:?}"
        );
    }
}

#[test]
fn its_owner_chooses_the_zone_it_goes_to() {
    let hound = HOUND.0;
    for (spell, pool, zone, ways) in [
        (
            MURDER,
            vec!["B", "B", "B"],
            "gy:me:Isamaru, Hound of Konda",
            2,
        ),
        (UNSUMMON, vec!["U"], "hand:me:Isamaru, Hound of Konda", 2),
        (SWORDS, vec!["W"], "exile:me", 2),
    ] {
        let table = led(HOUND, &[spell], &[BEAR]);
        let zones = [
            json!({"hand": [card(spell.0)], "battlefield": [at(hound, json!({})), at("Swamp", json!({}))]}),
            json!({}),
        ];
        let place = position("precombatMain", &pool, zones);
        let places = [
            zone,
            "command:me",
            "command:me:Isamaru, Hound of Konda",
            "creatures:me",
            "lib:me",
            "hand:me",
        ];
        let (engine, net) = ends(&table, &place, spell.0, 0, &places);
        assert_eq!(net, engine, "{}", spell.0);
        assert_eq!(engine.len(), ways, "{}: {engine:?}", spell.0);
    }
}

#[test]
fn a_commander_exiled_until_something_leaves() {
    let table = led(HOUND, &[RING], &[BEAR]);
    let zones = [
        json!({"hand": [card(RING.0)], "battlefield": [at(HOUND.0, json!({})), at("Swamp", json!({}))]}),
        json!({}),
    ];
    let place = position("precombatMain", &["W", "W", "W"], zones);
    let places = ["exile:me", "command:me", "creatures:me"];
    let (engine, net) = ends(&table, &place, RING.0, 0, &places);
    assert_eq!(net, engine);
    assert_eq!(engine.len(), 2, "{engine:?}");
}

/// A commander its owner left in the graveyard, then moved from there by `name`, its owner asked again: what these places
/// hold each way in the Engine, and in the net from my priority before that.
fn moved_again(
    table: &Table,
    place: &Value,
    name: &str,
    aimed: impl Fn(&LegalAction) -> bool,
    places: &[&str],
) -> [BTreeSet<Vec<String>>; 2] {
    let mut engine = BTreeSet::new();
    let mut before = None;
    for back in [true, false] {
        let mut asked = 0;
        let (state, _) = table.play(place, |state, request| {
            if request.kind == DecisionKind::ReplacementChoice {
                asked += 1;
                let wanted = if back && asked == 2 {
                    ActionKind::MoveCommanderToCommandZone
                } else {
                    ActionKind::LeaveCommanderInZone
                };
                return request.options.iter().position(|o| o.kind == wanted);
            }
            if request.player_id != "me" || !state.stack.is_empty() {
                return Some(idle(request));
            }
            if asked == 2 {
                return None;
            }
            before = Some(state.clone());
            request.options.iter().position(|o| {
                let played = matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility);
                let id = o.card_instance_id.as_ref();
                played && aimed(o) && id.is_some_and(|id| name_of(state, id) == name)
            })
        });
        assert_eq!(asked, 2);
        engine.insert(held(&table.marking(&state, "me"), places));
    }
    let start = table.marking(&before.expect("my priority"), "me");
    let net = table.net();
    let mut found = BTreeSet::new();
    for t in net.enabled_transitions(&start) {
        if (t.is("activate") || t.is("cast")) && t.card == Some(name.into()) {
            let after = net.fire(&start, &t);
            found.extend(super::turn_events::ends(net, &after, places));
        }
    }
    [engine, found]
}

/// Their commander, left in the graveyard, is exiled with it: its owner chooses again.
#[test]
fn a_commander_exiled_with_its_graveyard() {
    let read = |cards: Vec<Printed>| cards.into_iter().map(compiled).collect::<Vec<_>>();
    let mut theirs = read(deck(&[BEAR]));
    theirs.push(leader(HOUND));
    let table = Table::of([read(deck(&[CRYPT])), theirs]);
    let zones = [
        json!({"battlefield": [at(CRYPT.0, json!({})), at("Swamp", json!({}))]}),
        json!({"graveyard": [card(HOUND.0), card(BEAR.0)]}),
    ];
    let place = position("precombatMain", &[], zones);
    let places = ["gy:opponent", "exile:opponent", "command:opponent"];
    let aimed = |o: &LegalAction| {
        let theirs =
            |t: &TargetRef| matches!(t, TargetRef::Player { player_id } if player_id == "opponent");
        o.targets.values().any(theirs)
    };
    let [engine, mut net] = moved_again(&table, &place, CRYPT.0, aimed, &places);
    // (the Crypt aimed at me leaves theirs)
    net.retain(|end| end[0] == "gy:opponent=0");
    assert_eq!(net, engine);
    assert_eq!(engine.len(), 2, "{engine:?}");
}

#[test]
fn a_commander_put_on_top_of_its_library() {
    let table = led(HOUND, &[RECLAIM], &[BEAR]);
    let zones = [
        json!({"hand": [card(RECLAIM.0)], "graveyard": [card(HOUND.0)], "battlefield": [at("Swamp", json!({}))]}),
        json!({}),
    ];
    let place = position("precombatMain", &["G"], zones);
    let places = [
        "gy:me",
        "gy:me:Isamaru, Hound of Konda",
        "lib:me",
        "known:me",
        "command:me",
    ];
    let [engine, net] = moved_again(&table, &place, RECLAIM.0, |_| true, &places);
    // (the Engine tells no player what is on top)
    let but_known = |ends: BTreeSet<Vec<String>>| -> BTreeSet<Vec<String>> {
        let cut = |mut end: Vec<String>| {
            end.remove(3);
            end
        };
        ends.into_iter().map(cut).collect()
    };
    // (the two cards known on top stay so, under it or not)
    let known: Vec<String> = net.iter().map(|end| end[2..4].join(" ")).collect();
    assert_eq!(known, ["lib:me=15 known:me=2", "lib:me=16 known:me=3"]);
    assert_eq!(but_known(net), but_known(engine.clone()));
    assert_eq!(engine.len(), 2, "{engine:?}");
}

/// Four attacks of `FIST` on a player at 40 life: whether that player has lost, in the Engine and in the net read as the
/// last of them is declared, and the damage the net counts before it.
fn four_attacks(led_by_it: bool) -> (bool, bool, f64) {
    let table = if led_by_it {
        led(FIST, &[BEAR], &[BEAR])
    } else {
        Table::new(&deck(&[FIST, BEAR]), &deck(&[BEAR]))
    };
    let mut place = position(
        "beginningOfCombat",
        &[],
        [
            json!({"battlefield": [at(FIST.0, json!({})), at("Swamp", json!({}))]}),
            swamp(),
        ],
    );
    place["players"][1]["life"] = json!(40);
    let mut before = vec![];
    // (my turns 3, 5, 7 and 9)
    let (state, _) = table.play_turns(&place, 7, |state, request| {
        if request.player_id == "me" && request.kind == DecisionKind::Attackers {
            let attack = request.options.iter().position(|o| o.attacker_id.is_some());
            if attack.is_some() {
                assert_ne!(state.step, GameStep::PostcombatMain);
                before.push(state.clone());
                return attack;
            }
        }
        Some(idle(request))
    });
    assert_eq!(before.len(), 4);
    let start = table.marking(&before[3], "me");
    let dealt = start.of("commanderDamage:opponent:me:Jerrard of the Closed Fist");
    assert_eq!(life(&start, "opponent"), 22.0);
    let net = table.net();
    let attack = net.enabled_transitions(&start);
    let attack = attack.iter().find(|t| t.is("attack")).expect("it attacks");
    let after = net.resolve_held(&net.fire(&start, attack));
    let read = |m: &Marking| held(m, &["Lost:opponent"]);
    let lost = outcomes(net, &after, "phase:me:main2", read);
    let gone = lost.is_empty() || lost.iter().all(|m| m[0] == "Lost:opponent=1");
    (state.players[1].has_lost, gone, dealt)
}

#[test]
fn twenty_one_combat_damage_of_one_commander() {
    assert_eq!(four_attacks(true), (true, true, 18.0));
    assert_eq!(four_attacks(false), (false, false, 0.0));
}

/// The nets of decks without a commander hold nothing of it: no place, no arc, no move.
#[test]
fn a_deck_without_a_commander_keeps_its_net() {
    let pairs: [(&[Printed], &[Printed]); 4] = [
        (&[BEAR, MURDER, UNSUMMON], &[OGRE, PYROCLASM]),
        (&[GIVER, PACIFISM, MUTAVAULT], &[CHAINWHIRLER, STRENGTH]),
        (&[HOUND, SWORDS, RING, RECLAIM], &[FIST, CRYPT, MURDER]),
        (&[WISPS, OGRE, CHAINWHIRLER], &[BEAR, MUTAVAULT, SWORDS]),
    ];
    let of_it = |net: &Live| {
        let moves = net.transitions.values().map(|t| t.to_ir().repr());
        let places = net.places.keys().map(|p| p.to_string());
        let named = |text: &String| text.to_lowercase().contains("command");
        moves.chain(places).filter(named).count()
    };
    for (mine, theirs) in pairs {
        let table = Table::new(&deck(mine), &deck(theirs));
        assert_eq!(of_it(table.net), 0);
    }
    // (the same decks, led)
    assert_ne!(of_it(led(HOUND, &[SWORDS], &[BEAR]).net), 0);
}
