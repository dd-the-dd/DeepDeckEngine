//! The permanent and number domains of the `choose` frame (CR 608.2d): a
//! counted permanent query with an optional `the rest` action, a bounded
//! number, and the explicit failures of the forms that have no binding.
use crate::oracle::syntax::recognize_entities;

use super::super::{ExpressedTargetCardinality, NumericAtom, ObjectControllerScope};
use super::{
    ChoiceDomainNode, ChoicePartition, ChoiceRemainderAction, ChosenTypeClass, NumberChoiceNode,
    OracleTokenCursor, TypeChoiceNode, recognize_choose_instruction,
};

fn domain(text: &str) -> ChoiceDomainNode {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("test.choose-object-domain", &tokens);
    let node = recognize_choose_instruction(&mut cursor).expect(text);
    assert_eq!(cursor.peek(), Some("."), "{text}");
    node.domain
}

fn failure_state(text: &str) -> String {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("test.choose-object-domain", &tokens);
    recognize_choose_instruction(&mut cursor)
        .expect_err(text)
        .state
        .to_string()
}

/// Positive card shape (Final Showdown, Guard Dogs): one permanent of the
/// chooser's own, read by the shared object query.
#[test]
fn one_controlled_permanent_is_a_counted_resolution_choice() {
    for text in [
        "Choose a creature you control.",
        "Choose a permanent you control.",
        "Choose a creature or planeswalker you control.",
    ] {
        let ChoiceDomainNode::Objects(choice) = domain(text) else {
            panic!("{text}: a permanent choice");
        };
        assert_eq!(
            choice.quantity,
            ExpressedTargetCardinality::EXACTLY_ONE,
            "{text}"
        );
        assert_eq!(
            choice.query.controller,
            Some(ObjectControllerScope::AbilityController),
            "{text}"
        );
        assert!(choice.singular() && choice.remainder.is_none(), "{text}");
    }
    // Sibling (Duneblast): an unrestricted domain, any controller.
    let ChoiceDomainNode::Objects(choice) = domain("Choose up to one creature. Destroy the rest.")
    else {
        panic!("a permanent choice with a remainder");
    };
    assert_eq!(choice.query.controller, None);
    assert_eq!(choice.remainder, Some(ChoiceRemainderAction::Destroy));
}

/// Siblings (Razia's Purification, Archfiend of Depravity, Limited
/// Resources): a literal or `up to` count followed by a noun counts
/// permanents, never modes, and `the rest` is the complement action.
#[test]
fn counted_permanents_and_the_rest_compose() {
    for (text, minimum, maximum, remainder) in [
        (
            "Choose three permanents you control, then sacrifice the rest.",
            3,
            3,
            ChoiceRemainderAction::Sacrifice,
        ),
        (
            "Choose up to two creatures you control, then sacrifice the rest.",
            0,
            2,
            ChoiceRemainderAction::Sacrifice,
        ),
        (
            "Choose five lands you control and sacrifice the rest.",
            5,
            5,
            ChoiceRemainderAction::Sacrifice,
        ),
        (
            "Choose a creature you control. Destroy the rest.",
            1,
            1,
            ChoiceRemainderAction::Destroy,
        ),
    ] {
        let ChoiceDomainNode::Objects(choice) = domain(text) else {
            panic!("{text}: a permanent choice");
        };
        assert_eq!(
            choice.quantity,
            ExpressedTargetCardinality {
                minimum: NumericAtom::Integer(minimum),
                maximum: NumericAtom::Integer(maximum),
            },
            "{text}"
        );
        assert_eq!(choice.remainder, Some(remainder), "{text}");
    }
}

/// Siblings (Selfless Glyphweaver's Deadly Vanity, Urza's Sylex): `destroy
/// all other QUERY` names every permanent of its own query no chooser chose.
#[test]
fn destroy_all_other_names_the_unchosen_members_of_its_query() {
    for text in [
        "Choose a creature or planeswalker, then destroy all other creatures and planeswalkers.",
        "Choose six lands you control. Destroy all other permanents.",
    ] {
        let ChoiceDomainNode::Objects(choice) = domain(text) else {
            panic!("{text}: a permanent choice");
        };
        let Some(ChoiceRemainderAction::DestroyOthers(others)) = choice.remainder else {
            panic!("{text}: a remainder over its own query");
        };
        assert_eq!(others.controller, None, "{text}");
        assert!(!others.exclude_source, "{text}");
    }
}

/// A bounded number (Expel the Interlopers, My Deck is About a Seven).
#[test]
fn a_bounded_number_is_a_resolution_choice() {
    assert_eq!(
        domain("Choose a number between 0 and 10."),
        ChoiceDomainNode::Number(NumberChoiceNode {
            minimum: 0,
            maximum: 10,
            random: false,
        })
    );
    assert_eq!(
        domain("Choose a number from 1 to 5."),
        ChoiceDomainNode::Number(NumberChoiceNode {
            minimum: 1,
            maximum: 5,
            random: false,
        })
    );
}

/// `at random` (Tibalt's Trickery): the game picks the number, stated as a
/// range or as a series of consecutive integers.
#[test]
fn a_random_number_is_one_number_choice_the_game_makes() {
    for (text, minimum, maximum) in [
        ("Choose 1, 2, or 3 at random.", 1, 3),
        ("Choose 1 or 2 at random.", 1, 2),
        ("Choose a number between 0 and 6 at random.", 0, 6),
    ] {
        assert_eq!(
            domain(text),
            ChoiceDomainNode::Number(NumberChoiceNode {
                minimum,
                maximum,
                random: true,
            }),
            "{text}"
        );
    }
}

/// Near-misses: a count closing the clause is still a mode count; cards in
/// another zone, a random selection of a range of objects, one object per coordinated head, an
/// unbounded or object-counted number and a reversed range fail at their
/// own states.
#[test]
fn unsupported_object_and_number_forms_fail_at_their_own_states() {
    for (text, state) in [
        ("Choose one \u{2014}", "choose.domain.mode"),
        ("Choose two.", "choose.domain.mode"),
        // An exact count is picked at random (`choose_instruction.rs`);
        // a range has no random size.
        (
            "Choose up to two creatures at random.",
            "choose.domain.object.selection",
        ),
        // After a choice, `other` names the unchosen permanents; a clause
        // that would read it as a source exclusion is refused.
        (
            "Choose a creature you control. Other creatures you control can't block this turn.",
            "choose.domain.object.other",
        ),
        ("Choose a number.", "choose.domain.number.range"),
        (
            "Choose a number of lands you control.",
            "choose.domain.number.objects",
        ),
        ("Choose a number between 5 and 2.", "choose.domain.number"),
        // Only a series of consecutive numbers is one range, and only
        // `at random` tells it from a choice of modes.
        ("Choose 1 or 3 at random.", "choose.domain.mode"),
        ("Choose 1, 2, or 3.", "choose.domain.mode"),
    ] {
        let state_reached = failure_state(text);
        assert!(state_reached.starts_with(state), "{text}: {state_reached}");
    }
    // Cards in another zone (an Alchemy `perpetually` card's choice) and a
    // coordinated list of articled heads (one choice per head) are refused;
    // the failing child keeps its own state.
    for text in [
        "Choose a creature card in your hand.",
        "Choose an artifact, a creature, and a land you control.",
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("test.choose-object-domain", &tokens);
        assert!(recognize_choose_instruction(&mut cursor).is_err(), "{text}");
    }
}

/// Slaughter the Strong (in the chooser's person after the performer
/// shift), Sigarda's Vanguard: `any number of QUERY` is an unbounded plural
/// choice; a set constraint stays in the shared query, and `sacrifice all
/// other QUERY` is the chooser's own unchosen permanents of that query.
#[test]
fn any_number_of_objects_is_an_unbounded_choice_with_its_set_constraint() {
    let ChoiceDomainNode::Objects(strong) = domain(
        "Choose any number of creatures you control with total power 4 or less, then sacrifice all other creatures you control.",
    ) else {
        panic!("an unbounded permanent choice");
    };
    assert!(strong.unbounded && !strong.singular() && !strong.random);
    assert!(strong.query.predicate.contains_set_constraint());
    assert_eq!(
        strong.query.controller,
        Some(ObjectControllerScope::AbilityController)
    );
    let Some(ChoiceRemainderAction::SacrificeOthers(others)) = strong.remainder else {
        panic!("the chooser's own unchosen creatures");
    };
    assert_eq!(
        others.controller,
        Some(ObjectControllerScope::AbilityController)
    );
    assert!(!others.predicate.contains_set_constraint());
    let ChoiceDomainNode::Objects(vanguard) =
        domain("Choose any number of creatures with different powers.")
    else {
        panic!("an unbounded permanent choice");
    };
    assert!(vanguard.unbounded && vanguard.remainder.is_none());
    assert!(vanguard.query.predicate.contains_set_constraint());
    // Previously unused combination: an unbounded choice of the chooser's
    // lands with a distinct-name constraint, then `destroy the rest`.
    let ChoiceDomainNode::Objects(lands) =
        domain("Choose any number of lands you control with different names. Destroy the rest.")
    else {
        panic!("an unbounded land choice");
    };
    assert!(lands.unbounded);
    assert_eq!(lands.remainder, Some(ChoiceRemainderAction::Destroy));
}

/// Near-misses: a total with no bound, a random unbounded pick, another
/// player's permanents sacrificed as the rest, and a partition of an
/// unbounded choice fail at their own states.
#[test]
fn unbounded_choice_near_misses_fail_explicitly() {
    // A total without its bound is never an unconstrained choice.
    let tokens = recognize_entities("Choose any number of creatures you control with total power.");
    let mut cursor = OracleTokenCursor::new("test.choose-object-domain", &tokens);
    assert!(recognize_choose_instruction(&mut cursor).is_err());
    for (text, state) in [
        (
            "Choose any number of creatures at random.",
            "choose.domain.object.selection",
        ),
        (
            "Choose any number of creatures you control, then sacrifice all other creatures.",
            "choose.domain.object.remainder.sacrifice-others",
        ),
        (
            "Choose any number of lands of each basic land type.",
            "choose.domain.object.boundary",
        ),
    ] {
        let state_reached = failure_state(text);
        assert!(state_reached.starts_with(state), "{text}: {state_reached}");
    }
}

/// Aether Spike, Scheming Symmetry, Erratic Explosion: every slot the
/// shared target grammar reads is declared as written; a source exclusion
/// still fails. New combination: an artifact-or-enchantment spell.
#[test]
fn every_target_slot_selector_is_a_declared_choice_domain() {
    for (text, slots) in [
        ("Choose target spell.", 1),
        ("Choose two target players.", 1),
        ("Choose any number of target players.", 1),
        ("Choose any target.", 1),
        (
            "Choose target spell or ability that targets a permanent you control.",
            1,
        ),
        ("Choose target artifact or enchantment spell.", 1),
    ] {
        let ChoiceDomainNode::DeclaredTargets(targets) = domain(text) else {
            panic!("{text}: declared target slots");
        };
        assert_eq!(targets.slots.len(), slots, "{text}");
    }
    assert!(matches!(
        domain("Choose target creature you control."),
        ChoiceDomainNode::PermanentTargets(_)
    ));
    assert!(matches!(
        domain("Choose target opponent."),
        ChoiceDomainNode::PlayerTarget(_)
    ));
    assert_eq!(
        failure_state("Choose another target player."),
        "choose.domain.target.kind"
    );
}

/// Sundering Titan: one land per basic land type (CR 305.6), a plural set
/// for `those lands`; sibling (Liliana, Dreadhorde General): one permanent
/// per permanent type (CR 110.4) with `the rest`; and the restated zone
/// `on the battlefield` (Cytoshape).
#[test]
fn one_object_of_each_characteristic_value_is_a_partitioned_choice() {
    let ChoiceDomainNode::Objects(lands) = domain("Choose a land of each basic land type.") else {
        panic!("a partitioned land choice");
    };
    assert_eq!(lands.partition, Some(ChoicePartition::EachBasicLandType));
    assert_eq!(lands.partition.as_ref().unwrap().parts().len(), 5);
    assert!(!lands.singular());
    let ChoiceDomainNode::Objects(permanents) =
        domain("Choose a permanent you control of each permanent type, then sacrifice the rest.")
    else {
        panic!("a partitioned permanent choice");
    };
    assert_eq!(
        permanents.partition,
        Some(ChoicePartition::EachPermanentType)
    );
    assert_eq!(permanents.remainder, Some(ChoiceRemainderAction::Sacrifice));
    let ChoiceDomainNode::Objects(on_battlefield) =
        domain("Choose a nonlegendary creature on the battlefield.")
    else {
        panic!("a permanent choice restating its zone");
    };
    assert!(on_battlefield.singular() && on_battlefield.partition.is_none());
    // A characteristic choice keeps its own domain.
    for text in ["Choose a basic land type.", "Choose a land type."] {
        assert!(
            matches!(
                domain(text),
                ChoiceDomainNode::Type(TypeChoiceNode {
                    class: ChosenTypeClass::Land,
                    ..
                })
            ),
            "{text}"
        );
    }
    // Near-misses: a partition of a counted choice, and an unread value.
    for text in [
        "Choose two lands of each basic land type.",
        "Choose a creature of each color.",
    ] {
        let state = failure_state(text);
        assert!(
            state.starts_with("choose.domain.object.partition"),
            "{text}: {state}"
        );
    }
}

fn type_domain(text: &str) -> TypeChoiceNode {
    let ChoiceDomainNode::Type(node) = domain(text) else {
        panic!("{text}: a type domain");
    };
    node
}

/// Real cards: Creeping Renaissance (`a permanent type`), World Queller
/// (`a card type`), Elsewhere Flask (`a basic land type`), March from Velis
/// Vel (`a nonbasic land type`), Standardize (`a creature type other than
/// Wall`). Sibling: a bare list of card types (Dimir Machinations-style).
/// Each is one typed value domain whose admitted values the node carries.
#[test]
fn type_domains_carry_their_class_and_admitted_values() {
    let permanent = type_domain("Choose a permanent type.");
    assert_eq!(permanent.class, ChosenTypeClass::Card);
    assert_eq!(
        permanent.options,
        [
            "Artifact",
            "Battle",
            "Creature",
            "Enchantment",
            "Land",
            "Planeswalker"
        ]
    );
    let card = type_domain("Choose a card type.");
    assert_eq!(card.options.len(), 9);
    let basic = type_domain("Choose a basic land type.");
    assert!(basic.is_basic_land_type());
    let nonbasic = type_domain("Choose a nonbasic land type.");
    assert_eq!(nonbasic.class, ChosenTypeClass::Land);
    assert!(
        nonbasic
            .options
            .iter()
            .all(|land| !basic.options.contains(land))
    );
    assert!(nonbasic.options.iter().any(|land| land == "Desert"));
    let listed = type_domain("Choose artifact, creature, or land.");
    assert_eq!(listed.options, ["Artifact", "Creature", "Land"]);
    let pair = type_domain("Choose artifact or enchantment.");
    assert_eq!(pair.options, ["Artifact", "Enchantment"]);
    let excluded = type_domain("Choose a creature type other than Wall.");
    assert_eq!(excluded.class, ChosenTypeClass::Creature);
    assert!(excluded.options.is_empty());
    assert_eq!(excluded.excluded, ["Wall"]);
}

/// Near-misses: a repeated list item, a list without its closing `or`, an
/// exclusion that names no creature type, and a qualified type domain.
#[test]
fn type_domain_near_misses_fail_at_their_own_states() {
    for (text, state) in [
        (
            "Choose artifact, artifact, or land.",
            "choose.domain.card-type.list",
        ),
        ("Choose artifact, creature.", "choose.domain.card-type.list"),
        (
            "Choose a creature type other than blue.",
            "choose.domain.creature-type.exclusion",
        ),
        (
            "Choose a card type you control.",
            "choose.domain.type.boundary",
        ),
    ] {
        assert_eq!(failure_state(text), state, "{text}");
    }
}
