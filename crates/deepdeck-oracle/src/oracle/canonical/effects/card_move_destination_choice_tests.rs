use super::*;

fn destination(zone: CardZoneName) -> CardMoveDestinationNode {
    CardMoveDestinationNode {
        zone,
        owner: CardMoveOwnerNode::Player(LocalPlayerReference::Controller),
        position: None,
        order: None,
        tapped: false,
        entering_counters: None,
        face_down: false,
        transformed: false,
        shuffle: false,
        attached_to: None,
        origin_library: false,
        attacking: None,
        origin: None,
        until: None,
        alternatives: Vec::new(),
    }
}

/// `into your hand or onto the battlefield`: the battlefield is offered
/// first, so its entry binding names exactly the cards that entered; the
/// other destinations keep their written order and carry no alternatives.
#[test]
fn battlefield_destination_is_offered_first_without_nested_alternatives() {
    let mut written = destination(CardZoneName::Hand);
    written.alternatives = vec![
        destination(CardZoneName::Graveyard),
        destination(CardZoneName::Battlefield),
    ];
    let offered = offered_destinations(&written);
    let zones = offered.iter().map(|option| option.zone).collect::<Vec<_>>();
    assert_eq!(
        zones,
        vec![
            CardZoneName::Battlefield,
            CardZoneName::Hand,
            CardZoneName::Graveyard
        ]
    );
    assert!(offered.iter().all(|option| option.alternatives.is_empty()));
}

/// Two lowered moves of one choice compare equal once their destination
/// keys are removed; a different moved collection does not.
#[test]
fn moves_of_one_choice_share_everything_but_the_destination() {
    let cards = json!({"kind":"boundObjects", "binding":"topCards"});
    let to_battlefield = json!({"kind":"moveCards", "cards":cards, "bind":"movedOntoBattlefield",
        "to":{"kind":"battlefield", "tapped":false}});
    let to_hand = json!({"kind":"moveCards", "cards":cards, "to":{"kind":"hand"}});
    assert_eq!(
        move_without_destination(&to_battlefield),
        move_without_destination(&to_hand)
    );
    let other_cards = json!({"kind":"moveCards", "cards":{"kind":"boundObjects", "binding":"other"},
        "to":{"kind":"hand"}});
    assert_ne!(
        move_without_destination(&to_hand),
        move_without_destination(&other_cards)
    );
}
