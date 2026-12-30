//! What a card counts among the events of the turn, and what triggers on one of them: the same position in the Engine and in
//! the net, the move played in both, each beside a position where the part does nothing.

use super::lasting::{deck, idle, option_of};
use super::*;
use deepdeck_engine_runtime::engine::{DecisionKind, GameStep};

const WHISPER: Printed = (
    "Night's Whisper",
    "Sorcery",
    "{1}{B}",
    "",
    "You draw two cards and you lose 2 life.",
);
const BEARS: Printed = ("Grizzly Bears", "Creature — Bear", "{1}{G}", "2/2", "");
const WURM: Printed = ("Craw Wurm", "Creature — Wurm", "{4}{G}{G}", "6/4", "");
const CRYPT: Printed = (
    "Tormod's Crypt",
    "Artifact",
    "{0}",
    "",
    "{T}, Sacrifice this artifact: Exile target player's graveyard.",
);
const ROT: Printed = (
    "Mind Rot",
    "Sorcery",
    "{2}{B}",
    "",
    "Target player discards two cards.",
);
const SALVAGE: Printed = (
    "Dream Salvage",
    "Instant",
    "{U/B}",
    "",
    "Draw cards equal to the number of cards target opponent discarded this turn.",
);
const TWICE: Printed = (
    "Think Twice",
    "Instant",
    "{1}{U}",
    "",
    "Draw a card.\nFlashback {2}{U} (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
);
pub const SURGE: Printed = (
    "Surge of Brilliance",
    "Instant",
    "{1}{U}",
    "",
    "Paradox — Draw a card for each spell you've cast this turn from anywhere other than your hand.\nForetell {1}{U} (During your turn, you may pay {2} and exile this card from your hand face down. Cast it on a later turn for its foretell cost.)",
);
const WORK: Printed = (
    "Bitter Work",
    "Enchantment",
    "{1}{R}{G}",
    "",
    "Whenever you attack a player with one or more creatures with power 4 or greater, draw a card.\nExhaust — {4}: Earthbend 4. Activate only during your turn. (Target land you control becomes a 0/0 creature with haste that's still a land. Put four +1/+1 counters on it. When it dies or is exiled, return it to the battlefield tapped. Activate each exhaust ability only once.)",
);
const LEADER: Printed = (
    "Ainok Strike Leader",
    "Creature — Dog Warrior",
    "{1}{W}",
    "2/2",
    "Whenever you attack with this creature and/or your commander, for each opponent, create a 1/1 red Goblin creature token that's tapped and attacking that player.\nSacrifice this creature: Creature tokens you control gain indestructible until end of turn.",
);
const FONT: Printed = (
    "Font of Agonies",
    "Enchantment",
    "{B}",
    "",
    "Whenever you pay life, put that many blood counters on this enchantment.\n{1}{B}, Remove four blood counters from this enchantment: Destroy target creature.",
);
const GREED: Printed = (
    "Greed",
    "Enchantment",
    "{3}{B}",
    "",
    "{B}, Pay 2 life: Draw a card.",
);
const JUSTICE: Printed = (
    "Karmic Justice",
    "Enchantment",
    "{2}{W}",
    "",
    "Whenever a spell or ability an opponent controls destroys a noncreature permanent you control, you may destroy target permanent that opponent controls.",
);
const DISENCHANT: Printed = (
    "Disenchant",
    "Instant",
    "{1}{W}",
    "",
    "Destroy target artifact or enchantment.",
);
const STORM: Printed = (
    "Shatterstorm",
    "Sorcery",
    "{2}{R}{R}",
    "",
    "Destroy all artifacts. They can't be regenerated.",
);
const MURDER: Printed = (
    "Murder",
    "Instant",
    "{1}{B}{B}",
    "",
    "Destroy target creature.",
);

/// My main phase or another step, with these cards of mine and of the other player's.
pub fn position(step: &str, pool: &[&str], [mine, foes]: [Value; 2]) -> Value {
    let library = vec![json!({"definitionId": "Swamp"}); 15];
    let mut me = json!({"playerId": "me", "life": 20, "manaPool": pool, "library": library});
    let mut foe = json!({"playerId": "opponent", "life": 20, "library": library});
    for (player, cards) in [(&mut me, mine), (&mut foe, foes)] {
        let more = cards.as_object().expect("zones").clone();
        player.as_object_mut().expect("a player").extend(more);
    }
    json!({"turnNumber": 3, "activePlayerId": "me", "step": step, "players": [me, foe]})
}
pub fn card(name: &str) -> Value {
    json!({"definitionId": name})
}

/// `held`, and the life a player is at under `life:side`.
pub fn shown(marking: &Marking, places: &[&str]) -> Vec<String> {
    let of = |place: &str| match place.strip_prefix("life:") {
        Some(side) => {
            let at = |what: &str| marking.of(&format!("{what}:{side}"));
            at("startLife") + at("lifeGained") - at("lifeLost")
        }
        None => marking.of(place),
    };
    places.iter().map(|p| format!("{p}={}", of(p))).collect()
}

/// Every position a move leaves once all it brought is done: nobody casts, activates, attacks nor ends the step.
pub fn ends(net: &Live, start: &Marking, places: &[&str]) -> BTreeSet<Vec<String>> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![net.resolve_held(start)];
    let mut seen = BTreeSet::new();
    while let Some(marking) = waiting.pop() {
        assert!(seen.len() < 20_000, "it does not end");
        let played = [
            "cast", "activate", "mana", "land", "attack", "block", "pass",
        ];
        let mut last = true;
        for t in net.enabled_transitions(&marking) {
            if played.iter().any(|kind| t.is(kind)) {
                continue;
            }
            last = false;
            let after = net.resolve_held(&net.fire(&marking, &t));
            if seen.insert(format!("{:?}", deepdeck_net::marking::marking_key(&after))) {
                waiting.push(after);
            }
        }
        if last {
            found.insert(shown(&marking, places));
        }
    }
    found
}

/// The net the agent reads, and the compact one.
pub fn tables(mine: &[Printed], theirs: &[Printed]) -> [Table; 2] {
    [Form::Agent, Form::Compact].map(|form| Table::formed(form, &deck(mine), &deck(theirs)))
}

/// Does it leave me alone? (A spell that says "target player" is for the other one.)
fn spares_me(option: &LegalAction) -> bool {
    let me =
        |target: &TargetRef| matches!(target, TargetRef::Player { player_id } if player_id == "me");
    !option.targets.values().any(me)
}

/// The spells or abilities `names` played one after the other from this position, `target` naming what the last one aims at:
/// what these places hold then in the Engine, and all they may hold in the net, read just before the last one.
pub fn compared(
    table: &Table,
    position: &Value,
    names: &[&str],
    target: Option<&str>,
    places: &[&str],
) -> (Vec<String>, BTreeSet<Vec<String>>) {
    let mut left = names.iter().copied().peekable();
    let mut before = None;
    let mut aimed = target.is_none();
    let (state, _) = table.play(position, |state, request| {
        let free = request.player_id == "me"
            && request.kind == DecisionKind::Priority
            && state.stack.is_empty();
        if !free {
            // (a spell of several targets is asked for them as it is cast)
            let wanted = target.map(|target| format!("Target {target}"));
            let wanted = wanted.filter(|_| request.player_id == "me" && before.is_some());
            let named = wanted.and_then(|w| request.options.iter().position(|o| o.label == w));
            aimed |= named.is_some();
            return Some(named.unwrap_or_else(|| idle(request)));
        }
        let name = left.next()?;
        let target = target.filter(|_| left.peek().is_none());
        if left.peek().is_none() {
            before = Some(state.clone());
        }
        let own = |o: &LegalAction| {
            matches!(o.kind, ActionKind::CastSpell | ActionKind::ActivateAbility)
                && spares_me(o)
                && o.card_instance_id
                    .as_ref()
                    .is_some_and(|id| name_of(state, id) == name)
        };
        let named = target.and_then(|target| {
            let mut options = request.options.iter();
            options.position(|o| own(o) && targeted(state, o).iter().any(|t| t == target))
        });
        aimed |= named.is_some();
        let open = |o: &LegalAction| own(o) && (target.is_none() || o.targets.is_empty());
        let chosen = named.or_else(|| request.options.iter().position(open));
        Some(chosen.unwrap_or_else(|| {
            let options = request.options.iter();
            let listed: Vec<_> = options.map(|o| (&o.label, targeted(state, o))).collect();
            panic!("{name} may be played: {listed:?}")
        }))
    });
    assert!(aimed, "{names:?} aimed at {target:?}");
    let last = names[names.len() - 1];
    let before = before.expect("my priority");
    let found = table.whole(|| {
        let (net, start) = (table.net(), table.marking(&before, "me"));
        let mut found = BTreeSet::new();
        for t in net.enabled_transitions(&start) {
            if (t.is("cast") || t.is("activate"))
                && t.side == Some("me".into())
                && t.card.is_some_and(|c| c == last)
            {
                found.extend(ends(net, &net.fire(&start, &t), places));
            }
        }
        found
    });
    let after = table.whole(|| shown(&table.marking(&state, "me"), places));
    (after, found)
}
/// What the Engine comes to is among what the net does. What these places hold then.
pub fn agrees(
    table: &Table,
    position: &Value,
    names: &[&str],
    target: Option<&str>,
    places: &[&str],
) -> Vec<String> {
    let (after, found) = compared(table, position, names, target, places);
    assert!(found.contains(&after), "{names:?}: {after:?} in {found:?}");
    after
}

#[test]
fn cards_an_opponent_discarded_this_turn() {
    for table in tables(&[ROT, SALVAGE], &[BEARS]) {
        let zones = || {
            [
                json!({"hand": [card("Mind Rot"), card("Dream Salvage")]}),
                json!({"hand": [card("Grizzly Bears"), card("Grizzly Bears"), card("Swamp")]}),
            ]
        };
        let place = position("precombatMain", &["B", "B", "B", "B"], zones());
        let drawn = |names: &[&str]| agrees(&table, &place, names, None, &["hand:me"]);
        assert_eq!(drawn(&["Mind Rot", "Dream Salvage"]), ["hand:me=2"]);
        // (nothing discarded: nothing drawn, and Mind Rot is still in hand)
        assert_eq!(drawn(&["Dream Salvage"]), ["hand:me=1"]);
    }
}

#[test]
fn spells_cast_from_elsewhere_than_the_hand() {
    for table in tables(&[TWICE, SURGE], &[BEARS]) {
        let place = position(
            "precombatMain",
            &["U", "U", "U", "U", "U", "U"],
            [
                json!({"hand": [card("Surge of Brilliance")], "graveyard": [card("Think Twice")]}),
                json!({}),
            ],
        );
        let drawn = |names: &[&str]| agrees(&table, &place, names, None, &["hand:me"]);
        // (one card of Think Twice, one of the Surge)
        assert_eq!(
            drawn(&["Think Twice", "Surge of Brilliance"]),
            ["hand:me=2"]
        );
        // (itself cast from the hand: it does not count)
        assert_eq!(drawn(&["Surge of Brilliance"]), ["hand:me=0"]);
    }
}

/// My creatures of these names attack: what these places hold in my second main phase in the Engine, and in the net once the
/// attack triggers are done.
fn attack(table: &Table, position: &Value, names: &[&str], place: &str) -> (f64, f64) {
    let mut left = names.to_vec();
    let (mut before, mut after) = (None, None);
    let _ = table.try_turns(position, 1, |state, request| {
        if request.player_id != "me" {
            return Some(idle(request));
        }
        if request.kind == DecisionKind::Attackers {
            before.get_or_insert_with(|| state.clone());
            let next = left.first().copied();
            let found = request.options.iter().position(|o| {
                let id = o.attacker_id.as_ref();
                id.is_some_and(|id| Some(name_of(state, id).as_str()) == next)
            });
            if found.is_some() {
                left.remove(0);
                return found;
            }
        }
        if request.kind == DecisionKind::Priority && state.step == GameStep::PostcombatMain {
            after.get_or_insert_with(|| table.whole(|| table.marking(state, "me").of(place)));
        }
        Some(idle(request))
    });
    assert!(left.is_empty(), "{left:?} did not attack");
    let before = before.expect("my attackers");
    let found = table.whole(|| {
        let (net, mut marking) = (table.net(), table.marking(&before, "me"));
        for name in names {
            let moves = net.enabled_transitions(&marking);
            let mut moves = moves.iter();
            let declared = moves.find(|t| t.is("attack") && t.card.is_some_and(|c| c == *name));
            let declared = declared.unwrap_or_else(|| {
                let ids: Vec<Sym> = net
                    .enabled_transitions(&marking)
                    .iter()
                    .map(|t| t.id)
                    .collect();
                panic!("{name} attacks in the net: {ids:?}")
            });
            // (what one attacker sets off is done before the net declares the next)
            marking = net.resolve_held(&net.fire(&marking, declared));
        }
        ends(net, &marking, &[place])
    });
    assert_eq!(found.len(), 1, "{found:?}");
    let said = found
        .first()
        .expect("one")
        .first()
        .expect("a place")
        .clone();
    let net = said.split_once('=').expect("place=count").1.parse();
    (after.expect("my second main phase"), net.expect("a count"))
}

#[test]
fn a_declaration_with_great_power_draws_once() {
    for table in tables(&[WORK, WURM, BEARS], &[BEARS]) {
        let field = |names: &[&str]| {
            let mut held = vec![at("Bitter Work", json!({})), at("Swamp", json!({}))];
            for (n, name) in names.iter().enumerate() {
                held.push(at(name, json!({"localId": format!("{name}{n}")})));
            }
            position(
                "beginningOfCombat",
                &[],
                [json!({"battlefield": held}), json!({})],
            )
        };
        for (names, cards) in [
            (vec!["Craw Wurm"], 1.0),
            (vec!["Craw Wurm", "Craw Wurm"], 1.0),
            (vec!["Grizzly Bears", "Craw Wurm"], 1.0),
            (vec!["Grizzly Bears"], 0.0),
        ] {
            let seen = attack(&table, &field(&names), &names, "hand:me");
            assert_eq!(seen, (cards, cards), "{names:?}");
        }
    }
}

#[test]
fn a_goblin_for_this_creature_or_the_commander() {
    let mut mine: Vec<CardDefinition> = deck(&[LEADER, BEARS]).into_iter().map(compiled).collect();
    let mut chief = compiled(WURM);
    chief.is_commander = true;
    mine.push(chief);
    let theirs = deck(&[BEARS]).into_iter().map(compiled).collect();
    let table = Table::of([mine, theirs]);
    let held = ["Ainok Strike Leader", "Craw Wurm", "Grizzly Bears", "Swamp"];
    let field: Vec<Value> = held.iter().map(|name| at(name, json!({}))).collect();
    let place = position(
        "beginningOfCombat",
        &[],
        [json!({"battlefield": field}), json!({})],
    );
    for (names, creatures) in [
        (vec!["Ainok Strike Leader"], 4.0),
        (vec!["Craw Wurm"], 4.0),
        (vec!["Ainok Strike Leader", "Craw Wurm"], 4.0),
        (vec!["Craw Wurm", "Ainok Strike Leader"], 4.0),
        (vec!["Grizzly Bears"], 3.0),
    ] {
        let seen = attack(&table, &place, &names, "creatures:me");
        assert_eq!(seen, (creatures, creatures), "{names:?}");
    }
}

#[test]
fn life_paid_is_counted_and_life_lost_is_not() {
    for table in tables(&[FONT, GREED, WHISPER], &[BEARS]) {
        let place = position(
            "precombatMain",
            &["B", "B", "B"],
            [
                json!({"hand": [card("Night's Whisper")],
                   "battlefield": [at("Font of Agonies", json!({})), at("Greed", json!({}))]}),
                json!({}),
            ],
        );
        let blood = "pctr:me:Font of Agonies:blood";
        let counters = |name: &str| agrees(&table, &place, &[name], None, &[blood]);
        assert_eq!(counters("Greed"), [format!("{blood}=2")]);
        assert_eq!(counters("Night's Whisper"), [format!("{blood}=0")]);
    }
}

/// Its second ability: four counters and {1}{B} destroy a creature, three do not.
#[test]
fn four_blood_counters_destroy_a_creature() {
    for table in tables(&[FONT, GREED, WHISPER], &[BEARS]) {
        let there = |blood: i64| {
            let font = at("Font of Agonies", json!({"counters": {"blood": blood}}));
            position(
                "precombatMain",
                &["B", "B"],
                [
                    // (a land to play: I am asked, whatever the counters)
                    json!({"battlefield": [font], "hand": [card("Swamp")]}),
                    json!({"battlefield": [at("Grizzly Bears", json!({}))]}),
                ],
            )
        };
        let places = ["pctr:me:Font of Agonies:blood", "creatures:opponent"];
        let bears = Some("Grizzly Bears");
        let after = agrees(&table, &there(5), &["Font of Agonies"], bears, &places);
        assert_eq!(
            after,
            ["pctr:me:Font of Agonies:blood=1", "creatures:opponent=0"]
        );
        let asked = table.try_turns(&there(3), 1, |state, request| {
            assert_eq!(option_of(state, request, "Font of Agonies"), None);
            let marking = table.whole(|| table.marking(state, "me"));
            for t in table.net().enabled_transitions(&marking) {
                assert!(
                    !(t.is("activate") && t.id.contains("Font of Agonies")),
                    "{}",
                    t.id
                );
            }
            (request.player_id != "me").then(|| idle(request))
        });
        assert!(asked.is_some());
    }
}

#[test]
fn a_noncreature_permanent_destroyed_is_avenged() {
    let table = Table::new(
        &deck(&[DISENCHANT, MURDER]),
        &deck(&[JUSTICE, CRYPT, BEARS]),
    );
    let foes = ["Karmic Justice", "Tormod's Crypt", "Grizzly Bears"];
    let foes: Vec<Value> = foes.iter().map(|name| at(name, json!({}))).collect();
    let place = position(
        "precombatMain",
        &["W", "W", "B", "B", "B"],
        [
            json!({"hand": [card("Disenchant"), card("Murder")], "battlefield": [at("Swamp", json!({}))]}),
            json!({"battlefield": foes}),
        ],
    );
    let places = ["perms:me", "perms:opponent"];
    let after = |name: &str, target: &str| agrees(&table, &place, &[name], Some(target), &places);
    let avenged = after("Disenchant", "Tormod's Crypt");
    assert_eq!(avenged[1], "perms:opponent=2");
    // (a creature destroyed: nothing triggers)
    let quiet = after("Murder", "Grizzly Bears");
    assert_eq!(quiet, ["perms:me=1", "perms:opponent=2"]);
}

/// Two artifacts destroyed at once: one trigger each (CR 603.2c), so up to two of my three lands. With no artifact there: none.
#[test]
fn each_permanent_a_sweep_destroys_is_avenged() {
    for table in tables(&[STORM], &[JUSTICE, CRYPT, BEARS]) {
        for artifacts in [2, 1, 0] {
            let mut foes = vec![
                at("Karmic Justice", json!({})),
                at("Grizzly Bears", json!({})),
            ];
            foes.extend(
                (0..artifacts)
                    .map(|n| at("Tormod's Crypt", json!({"localId": format!("crypt {n}")}))),
            );
            let lands: Vec<Value> = (0..3)
                .map(|n| at("Swamp", json!({"localId": format!("land {n}")})))
                .collect();
            let place = position(
                "precombatMain",
                &["R", "R", "R", "R"],
                [
                    json!({"hand": [card("Shatterstorm")], "battlefield": lands}),
                    json!({"battlefield": foes}),
                ],
            );
            let mut most = 0;
            let mut cast = false;
            table.play(&place, |state, request| {
                let triggers = state
                    .stack
                    .iter()
                    .filter(|o| o.controller == "opponent")
                    .count();
                most = most.max(triggers);
                let free = request.player_id == "me" && request.kind == DecisionKind::Priority;
                if free && !cast {
                    cast = true;
                    return option_of(state, request, "Shatterstorm");
                }
                if free && state.stack.is_empty() {
                    return None;
                }
                Some(idle(request))
            });
            assert_eq!(most, artifacts, "the Engine's triggers");
            let places = ["perms:me", "perms:opponent"];
            let (after, found) = compared(&table, &place, &["Shatterstorm"], None, &places);
            assert!(found.contains(&after), "{after:?} in {found:?}");
            // (each may be declined: from none to one land per artifact, and never one more)
            let all: BTreeSet<Vec<String>> = (0..=artifacts)
                .map(|n| vec![format!("perms:me={}", 3 - n), "perms:opponent=2".into()])
                .collect();
            assert_eq!(found, all);
        }
    }
}
