//! Event-language residuals: each event slot composes the shared readers
//! (object query relations, player superlatives, the verb lexicon, the cast
//! record) and lowers to the matcher attribute that evaluates it; an event
//! verb the frames do not observe is refused under its lexicon lemma.
use super::*;
use crate::oracle::{
    model::AbilitySource,
    syntax::{AbilityInput, recognize_entities},
};

fn program(text: &str, face_type: &str) -> GenericTriggerProgramAttempt {
    let source = AbilitySource {
        face_id: None,
        text: text.into(),
        line_start: 0,
        line_end: 0,
    };
    let tokens = recognize_entities(text);
    try_parse_generic_trigger_program(&AbilityInput {
        face_name: "Synthetic event residual",
        face_type_line: face_type,
        source: &source,
        tokens: &tokens,
        name_links: &[],
        name_resolution_failure: None,
    })
}

fn event_of(text: &str, face_type: &str) -> Value {
    match program(text, face_type) {
        GenericTriggerProgramAttempt::Parsed(draft) => draft.rule["event"].clone(),
        GenericTriggerProgramAttempt::FailedCommitted(failure)
        | GenericTriggerProgramAttempt::RejectedCandidate(failure) => {
            panic!("{text}: {failure}")
        }
        GenericTriggerProgramAttempt::NotApplicable => panic!("{text}: not applicable"),
    }
}

fn event(text: &str) -> Value {
    event_of(text, "Creature")
}

/// The committed failure of a claimed trigger, with the owner the
/// dispatcher assigns to a sink state.
fn owned_failure(text: &str) -> MachineFailure {
    let tokens = recognize_entities(text);
    match program(text, "Creature") {
        GenericTriggerProgramAttempt::FailedCommitted(failure) => {
            crate::oracle::canonical::failure_owner::assign_failure_owner(failure, &tokens)
        }
        GenericTriggerProgramAttempt::Parsed(_) => panic!("{text}: unexpectedly parsed"),
        GenericTriggerProgramAttempt::RejectedCandidate(failure) => {
            panic!("{text}: claimed trigger was only rejected: {failure}")
        }
        GenericTriggerProgramAttempt::NotApplicable => panic!("{text}: not claimed"),
    }
}

fn opponents() -> Value {
    json!({"kind": "opponentsOf", "player": controller()})
}

#[test]
fn an_ownership_relation_of_a_zone_change_subject_is_a_pattern_relation() {
    // Unused combination: the owner filter with the dies event, without a
    // controller relation.
    let died = event("Whenever a creature you don't own dies, draw a card.");
    assert_eq!(died["kind"], json!("permanentDied"));
    assert_eq!(died["ownership"], json!("notOwned"));
    assert!(!died["where"].to_string().contains("ownedBy"), "{died}");
    let entered = event("Whenever another creature you own enters, draw a card.");
    assert_eq!(entered["kind"], json!("permanentEntered"));
    assert_eq!(entered["ownership"], json!("owned"));
    assert_eq!(entered["excludeSource"], json!(true));
    // `you control but don't own`: both relations, each in its own field.
    let stolen = event("Whenever a creature you control but don't own dies, draw a card.");
    assert_eq!(stolen["player"], controller());
    assert_eq!(stolen["ownership"], json!("notOwned"));
}

#[test]
fn attackers_of_you_left_unblocked_are_one_grouped_attack_event() {
    let jewel = event(
        "Whenever one or more creatures an opponent controls attack you and aren't blocked, draw a card.",
    );
    assert_eq!(jewel["kind"], json!("attackersAttackedPlayer"));
    assert_eq!(jewel["attacked"], controller());
    assert_eq!(jewel["attackers"]["controller"], opponents());
    assert_eq!(jewel["unblocked"], json!(true));
    // Without the modifier the declaration itself is the event.
    let declared =
        event("Whenever one or more creatures an opponent controls attack you, draw a card.");
    assert!(declared.get("unblocked").is_none(), "{declared}");
}

#[test]
fn an_attached_attacker_takes_the_shared_attacked_player_superlative() {
    let tied = event_of(
        "Whenever equipped creature attacks the player with the most life or tied for most life, draw a card.",
        "Artifact \u{2014} Equipment",
    );
    assert_eq!(tied["lemma"], json!("attack"));
    assert_eq!(
        tied["subject"]["object"]["kind"],
        json!("attachedPermanent")
    );
    let superlative = &tied["attacked"]["anyOf"][0]["superlative"];
    assert_eq!(superlative["extremum"], json!("greatest"));
    assert!(superlative.get("unique").is_none(), "{tied}");
    // The definite description alone names a sole holder.
    let unique = event_of(
        "Whenever equipped creature attacks the player with the most life, draw a card.",
        "Artifact \u{2014} Equipment",
    );
    assert_eq!(
        unique["attacked"]["anyOf"][0]["superlative"]["unique"],
        json!(true)
    );
    // A restatement of another measure is not the same superlative.
    assert!(matches!(
        program(
            "Whenever equipped creature attacks the player with the most life or tied for most cards, draw a card.",
            "Artifact \u{2014} Equipment",
        ),
        GenericTriggerProgramAttempt::FailedCommitted(_)
    ));
}

#[test]
fn player_event_verbs_come_from_the_lexicon() {
    assert_eq!(
        event("Whenever the Ring tempts you, draw a card."),
        json!({"kind": "ringTempted", "player": controller()})
    );
    let per_card = event("Whenever a player mills a nonland card, you gain 1 life.");
    assert_eq!(per_card["kind"], json!("cardMilled"));
    assert_eq!(per_card["player"], json!({"kind": "eachPlayer"}));
    assert!(per_card.get("where").is_some(), "{per_card}");
    assert_eq!(
        event("Whenever an opponent mills one or more cards, draw a card."),
        json!({"kind": "cardsMilled", "player": opponents()})
    );
    // CR 800.4a: each eliminated player's loss, observed by the others.
    assert_eq!(
        event("Whenever an opponent loses the game, draw a card."),
        json!({"kind": "playerLostGame", "player": opponents()})
    );
    // A recognized player action without a runtime matcher is an engine
    // gap, never a grammar failure or a silent approximation.
    for text in [
        "Whenever you shuffle your library, draw a card.",
        "Whenever an opponent shuffles their library, draw a card.",
    ] {
        assert_eq!(
            owned_failure(text).state,
            "engine.gap.event-matcher",
            "{text}"
        );
    }
}

#[test]
fn an_event_verb_the_frames_do_not_observe_is_refused_under_its_lemma() {
    // `kick` has no lexicon entry: its owner names the unknown lemma.
    let unknown = owned_failure("Whenever a player kicks a spell, draw a card.");
    assert_eq!(unknown.token_index, 3, "{unknown}");
    let owner = unknown.owner.expect("a sink failure is owned");
    assert!(owner.ends_with("verb-unknown.kick"), "{owner}");
    // `pay` is a lexicon lemma without a player-event frame here.
    let known =
        owned_failure("Whenever you pay this enchantment's cumulative upkeep, draw a card.");
    let owner = known.owner.expect("a sink failure is owned");
    assert!(owner.ends_with("verb.pay"), "{owner}");
}

#[test]
fn cast_record_facts_are_fields_of_the_one_cast_pattern() {
    let kicked = event("Whenever you cast a kicked spell, draw a card.");
    assert_eq!(kicked["kind"], json!("spellCast"));
    assert_eq!(kicked["kicked"], json!(true));
    assert_eq!(kicked["player"], controller());
    assert_eq!(
        event("Whenever you cast a prepared spell, draw a card.")["preparedOnly"],
        json!(true)
    );
    assert_eq!(
        event("Whenever you cast a spell for its spectacle cost, draw a card.")["castChoice"],
        json!({"kind": "castChoice", "choice": "alternativeCost", "mode": "spectacle"})
    );
    assert_eq!(
        event("Whenever you cast a spell that isn't from your starting deck, draw a card.")["fromStartingDeck"],
        json!(false)
    );
    // Unused combination: a kicked spell of an opponent during your turn.
    let opponent =
        event("Whenever an opponent casts a kicked creature spell during your turn, draw a card.");
    assert_eq!(opponent["kicked"], json!(true));
    assert_eq!(opponent["opponentOfSourceController"], json!(true));
    assert_eq!(opponent["duringControllerTurn"], json!(true));
    // A casting keyword whose alternative cost the record does not keep.
    assert!(matches!(
        program(
            "Whenever you cast a spell for its warp cost, draw a card.",
            "Creature"
        ),
        GenericTriggerProgramAttempt::FailedCommitted(_)
    ));
}

#[test]
fn unclaimed_reminders_after_a_trigger_limit_have_no_rules_meaning() {
    assert_eq!(
        event(
            "Whenever you commit a crime, draw a card. This ability triggers only once each turn. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime.)"
        )["kind"],
        json!("crimeCommitted")
    );
}

#[test]
fn a_saga_chapter_label_is_not_a_trigger_label() {
    assert!(matches!(
        program(
            "II, III \u{2014} Whenever you cast a spell this turn, draw a card.",
            "Enchantment \u{2014} Saga",
        ),
        GenericTriggerProgramAttempt::NotApplicable
            | GenericTriggerProgramAttempt::RejectedCandidate(_)
    ));
    // A mechanic label still claims and fails inside the trigger frame.
    assert!(matches!(
        program(
            "Max speed \u{2014} When this creature enters, draw a card.",
            "Creature"
        ),
        GenericTriggerProgramAttempt::FailedCommitted(_)
    ));
}

#[test]
fn an_occurrence_union_elides_the_source_subject_of_a_frame_its_reader_does_not_join() {
    let self_ref = json!({"kind": "self"});
    assert_eq!(
        event("Whenever this creature enters or deals combat damage to a player, draw a card."),
        json!({"kind": "oneOf", "events": [
            {"kind": "enterBattlefield", "object": self_ref},
            {"kind": "combatDamageToPlayer", "source": self_ref},
        ]})
    );
    let reversed =
        event("Whenever this creature deals combat damage to a player or dies, draw a card.");
    assert_eq!(reversed["kind"], json!("oneOf"));
    assert_eq!(
        reversed["events"][0],
        json!({"kind": "combatDamageToPlayer", "source": self_ref})
    );
    // A union another reader already typed keeps its established IR (the
    // declared-attacker event of the shared attack frame).
    let established = event("Whenever this creature enters or attacks, draw a card.");
    assert_eq!(
        established,
        json!({"kind": "oneOf", "events": [
            {"kind": "enterBattlefield", "object": self_ref},
            {"kind": "declaredAttacker", "object": self_ref},
        ]})
    );
}

#[test]
fn playing_a_card_is_the_land_play_or_the_spell_cast_of_it() {
    let played = event("Whenever you play a card from exile, draw a card.");
    assert_eq!(played["kind"], json!("oneOf"));
    assert_eq!(
        played["events"][0],
        json!({"kind": "landPlayedFromExile", "player": controller()})
    );
    assert_eq!(played["events"][1]["kind"], json!("spellCast"));
    assert_eq!(played["events"][1]["fromZone"], json!("exile"));
    assert_eq!(
        event("Whenever you play a card, draw a card.")["events"][0],
        json!({"kind": "landPlayed", "player": controller()})
    );
    // A card predicate neither record keeps is refused.
    assert!(matches!(
        program(
            "Whenever you play a card with two or more card types, draw a card.",
            "Creature"
        ),
        GenericTriggerProgramAttempt::FailedCommitted(_)
    ));
}
