//! Banding (CR 702.22): attacking bands, blocking them as a group and who
//! divides combat damage.
use super::*;

/// Printed cards with banding: name, type line and Oracle text.
const PRINTED: &[(&str, &str, &str)] = &[
    (
        "Benalish Hero",
        "Creature — Human Soldier",
        "Banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Mesa Pegasus",
        "Creature — Pegasus",
        "Flying; banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Pikemen",
        "Creature — Human Soldier",
        "First strike; banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "War Elephant",
        "Creature — Elephant",
        "Trample; banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Wall of Shields",
        "Artifact Creature — Wall",
        "Defender (This creature can't attack.)\nBanding (If any creatures with banding you control are blocking a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by.)",
    ),
    (
        "Kjeldoran Skyknight",
        "Creature — Human Knight",
        "Flying; first strike; banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Knights of Thorn",
        "Creature — Human Knight",
        "Protection from red; banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Beast Walkers",
        "Creature — Human Beast Soldier",
        "{G}: This creature gains banding until end of turn. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Icatian Infantry",
        "Creature — Human Soldier",
        "{1}: This creature gains first strike until end of turn.\n{1}: This creature gains banding until end of turn. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Kjeldoran Knight",
        "Creature — Human Knight",
        "Banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)\n{1}{W}: This creature gets +1/+0 until end of turn.\n{W}{W}: This creature gets +0/+2 until end of turn.",
    ),
    (
        "Cooperation",
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature has banding. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding a player controls are blocking or being blocked by a creature, that player divides that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Banding Sliver",
        "Creature — Sliver",
        "All Slivers have banding. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Fortified Area",
        "Enchantment",
        "Wall creatures you control get +1/+0 and have banding. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Dire Wolves",
        "Creature — Wolf",
        "This creature has banding as long as you control a Plains. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Helm of Chatzuk",
        "Artifact",
        "{1}, {T}: Target creature gains banding until end of turn. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding a player controls are blocking or being blocked by a creature, that player divides that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Baton of Morale",
        "Artifact",
        "{2}: Target creature gains banding until end of turn. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding a player controls are blocking or being blocked by a creature, that player divides that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Soraya the Falconer",
        "Legendary Creature — Human",
        "Bird creatures get +1/+1.\n{1}{W}: Target Bird creature gains banding until end of turn. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding a player controls are blocking or being blocked by a creature, that player divides that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Formation",
        "Instant",
        "Target creature gains banding until end of turn. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding a player controls are blocking or being blocked by a creature, that player divides that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)\nDraw a card at the beginning of the next turn's upkeep.",
    ),
    (
        "Errand of Duty",
        "Instant",
        "Create a 1/1 white Knight creature token with banding. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)",
    ),
    (
        "Battering Ram",
        "Artifact Creature — Construct",
        "At the beginning of combat on your turn, this creature gains banding until end of combat. (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's blocking.)\nWhenever this creature becomes blocked by a Wall, destroy that Wall at end of combat.",
    ),
    (
        "Volunteer Reserves",
        "Creature — Human Soldier",
        "Banding (Any creatures with banding, and up to one without, can attack in a band. Bands are blocked as a group. If any creatures with banding you control are blocking or being blocked by a creature, you divide that creature's combat damage, not its controller, among any of the creatures it's being blocked by or is blocking.)\nCumulative upkeep {1} (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)",
    ),
];

#[test]
fn printed_cards_with_banding_are_executable() {
    let mut refused = Vec::new();
    for (name, type_line, text) in PRINTED {
        let parsed = parse_oracle_card(OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{2}{W}".to_string()),
            oracle_text: Some(text.to_string()),
            layout: None,
            faces: Vec::new(),
        });
        let executable = parsed
            .abilities
            .iter()
            .filter_map(|ability| ability.rule.as_ref())
            .all(rule_is_executable);
        if parsed.status != "canonical" || !executable {
            refused.push((name, parsed.diagnostics, executable));
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

fn creature(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
    power: i32,
    toughness: i32,
    keywords: &[&str],
) {
    let mut definition = test_definition(id, "Creature - Soldier");
    definition.power = Some(power.to_string());
    definition.toughness = Some(toughness.to_string());
    definition.rules = keywords
        .iter()
        .map(|kind| {
            json!({
                "kind": "keywordAbility",
                "source": { "kind": "self" },
                "ability": { "kind": kind },
            })
        })
        .collect();
    let mut card = test_instance(id, definition, &format!("player-{player}"));
    card.summoning_sick = false;
    engine.state.players[player].battlefield.push(card);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

/// Declares the attack options and block pairs in order, then divides combat
/// damage with the given amounts, and keeps who was asked to divide what.
#[derive(Default)]
struct BandScript {
    attacks: Vec<&'static str>,
    blocks: Vec<(&'static str, &'static str)>,
    amounts: Vec<i32>,
    divided: Vec<(String, String)>,
    offered_attacks: Vec<Vec<String>>,
}

impl DecisionProvider for BandScript {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let options = &request.options;
        let position = |matches: &dyn Fn(&LegalAction) -> bool| options.iter().position(matches);
        match request.kind {
            DecisionKind::Attackers => {
                self.offered_attacks.push(
                    options
                        .iter()
                        .filter(|option| option.kind == ActionKind::DeclareAttacker)
                        .map(|option| option.id.clone())
                        .collect(),
                );
                if self.attacks.is_empty() {
                    position(&|option| option.kind == ActionKind::FinishAttackers)
                } else {
                    let id = self.attacks.remove(0);
                    position(&|option| option.id == id)
                }
            }
            DecisionKind::Blockers => {
                if self.blocks.is_empty() {
                    position(&|option| option.kind == ActionKind::FinishBlockers)
                } else {
                    let (blocker, attacker) = self.blocks.remove(0);
                    position(&|option| {
                        option.blocker_id.as_deref() == Some(blocker)
                            && option.attacker_id.as_deref() == Some(attacker)
                    })
                }
            }
            DecisionKind::CombatDamage => {
                self.divided.push((
                    request.player_id.clone(),
                    request.source_card_instance_id.clone().unwrap_or_default(),
                ));
                let amount = self.amounts.remove(0);
                position(&|option| option.decisions["combatDamageAmount"] == amount)
            }
            DecisionKind::Priority => position(&|option| option.kind == ActionKind::PassPriority),
            _ => Some(0),
        }
        .ok_or_else(|| EngineError::new(format!("scripted option is unavailable: {request:?}")))
    }
}

fn on_battlefield(engine: &GameEngine, id: &str) -> bool {
    engine.permanent_position(id).is_some()
}

/// A flier in a band is blocked with its ground partner by a creature that
/// could not block it alone, and the attacking player divides the blocker's
/// damage (CR 702.22h, 702.22k).
#[test]
fn a_band_is_blocked_as_a_group_and_its_player_divides_the_blockers_damage() {
    let mut engine = test_engine(2);
    creature(&mut engine, 0, "pegasus", 1, 1, &["flying", "banding"]);
    creature(&mut engine, 0, "bear", 2, 2, &[]);
    creature(&mut engine, 1, "ogre", 3, 3, &[]);
    let mut script = BandScript {
        attacks: vec![
            "attack:pegasus:player:player-1",
            "attack:bear:player:player-1:band:pegasus",
        ],
        blocks: vec![("ogre", "bear")],
        // Among the bear first: it receives none, the pegasus all 3.
        amounts: vec![0],
        ..Default::default()
    };
    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(
        script.divided,
        vec![("player-0".to_string(), "ogre".to_string())]
    );
    assert_eq!(engine.state.players[1].life, 20, "both are blocked");
    assert!(!on_battlefield(&engine, "ogre"), "1 + 2 damage");
    assert!(!on_battlefield(&engine, "pegasus"));
    assert!(on_battlefield(&engine, "bear"));
}

/// A defending creature with banding lets the defending player divide the
/// attacker's damage, trample included (CR 702.22j).
#[test]
fn a_blocker_with_banding_lets_its_player_divide_the_attackers_damage() {
    let mut engine = test_engine(2);
    creature(&mut engine, 0, "giant", 4, 4, &["trample"]);
    creature(&mut engine, 1, "hero", 1, 1, &["banding"]);
    creature(&mut engine, 1, "guard", 2, 2, &[]);
    let mut script = BandScript {
        attacks: vec!["attack:giant:player:player-1"],
        blocks: vec![("hero", "giant"), ("guard", "giant")],
        amounts: vec![4],
        ..Default::default()
    };
    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(
        script.divided,
        vec![("player-1".to_string(), "giant".to_string())]
    );
    assert_eq!(engine.state.players[1].life, 20);
    assert!(!on_battlefield(&engine, "hero"));
    assert!(on_battlefield(&engine, "guard"));
}

/// Creatures with banding and up to one without (CR 702.22c).
#[test]
fn a_band_holds_at_most_one_creature_without_banding() {
    let mut engine = test_engine(2);
    creature(&mut engine, 0, "bear", 2, 2, &[]);
    creature(&mut engine, 0, "ogre", 3, 3, &[]);
    creature(&mut engine, 0, "hero", 1, 1, &["banding"]);
    creature(&mut engine, 0, "scout", 1, 1, &["banding"]);
    let mut script = BandScript {
        attacks: vec![
            "attack:bear:player:player-1",
            "attack:hero:player:player-1:band:bear",
            "attack:scout:player:player-1:band:bear",
        ],
        ..Default::default()
    };
    engine.run_combat(&mut script).expect("combat completes");
    let banded = |round: usize| {
        script.offered_attacks[round]
            .iter()
            .filter(|id| id.contains(":band:"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(banded(0).is_empty(), "no declared creature to join");
    assert_eq!(
        banded(1),
        vec![
            "attack:hero:player:player-1:band:bear",
            "attack:scout:player:player-1:band:bear",
        ]
    );
    assert_eq!(banded(2), vec!["attack:scout:player:player-1:band:bear"]);
    assert!(banded(3).is_empty(), "the ogre has no banding");
    let bands = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "attackingBandsDeclared")
        .map(|event| event.detail["bands"].clone());
    assert_eq!(bands, Some(json!([["bear", "hero", "scout"]])));
    assert_eq!(engine.state.players[1].life, 16);
}

/// A creature blocking two attackers divides its damage as its controller
/// chooses (CR 510.1d).
#[test]
fn a_creature_blocking_two_attackers_divides_its_damage() {
    let mut engine = test_engine(2);
    creature(&mut engine, 0, "left", 1, 2, &[]);
    creature(&mut engine, 0, "right", 1, 2, &[]);
    creature(
        &mut engine,
        1,
        "wide",
        4,
        5,
        &["canBlockAdditionalCreature"],
    );
    let mut script = BandScript {
        attacks: vec![
            "attack:left:player:player-1",
            "attack:right:player:player-1",
        ],
        blocks: vec![("wide", "left"), ("wide", "right")],
        amounts: vec![2],
        ..Default::default()
    };
    engine.run_combat(&mut script).expect("combat completes");
    assert_eq!(
        script.divided,
        vec![("player-1".to_string(), "wide".to_string())]
    );
    assert!(!on_battlefield(&engine, "left"));
    assert!(!on_battlefield(&engine, "right"));
}
