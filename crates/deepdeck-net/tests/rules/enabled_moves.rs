use super::*;

/// The enabled moves as a walk over the whole net finds them.
fn by_the_whole_net(net: &Live, marking: &Marking) -> Vec<Sym> {
    let net = net.net();
    let mut ready: Vec<&Arc<Transition>> = net
        .transitions
        .values()
        .filter(|t| net.enabled(marking, t))
        .collect();
    let top = ready.iter().filter(|t| t.urgent).map(|t| t.priority).max();
    if let Some(top) = top {
        ready.retain(|t| t.urgent && t.priority == top);
    }
    ready.into_iter().map(|t| t.id).collect()
}

/// A position with a copy of each card in every zone it may be in, and mana.
fn full(net: &Live, side: &str, step: &str) -> Marking {
    let mut marking = with_mana(initial(net, side, step), side);
    for place in net.places.keys() {
        let (zone, rest) = place
            .as_str()
            .split_once(':')
            .unwrap_or((place.as_str(), ""));
        let named = rest.contains(':');
        if named && matches!(zone, "bf" | "tapped" | "hand" | "gy") {
            marking.set(*place, 1.0);
            marking.add(sym!("{zone}:{}", rest.split(':').next().unwrap_or("")), 1.0);
        } else if matches!(zone, "perms" | "creatures" | "lands" | "artifacts") && !named {
            marking.set(*place, 6.0);
        }
    }
    marking
}

#[test]
fn the_moves_of_the_held_places_are_all_the_enabled_ones() {
    let mut asked = 0;
    for text in [
        include_str!("../fixtures/free_spells_ir.json"),
        include_str!("../fixtures/escape_ir.json"),
        include_str!("../fixtures/enter_target_ir.json"),
        include_str!("../fixtures/convoke_delve_ir.json"),
    ] {
        let deck = Cards::read(text).four_of_all();
        let net = built(&deck, &deck);
        for (n, step) in ["main1", "declareAttackers", "declareBlockers", "endCombat"]
            .into_iter()
            .enumerate()
        {
            for (side, _) in SEATS {
                let mut marking = full(&net, side, step);
                // a walk that takes a different move each time
                for turn in 0..25 {
                    let ready = net.enabled_transitions(&marking);
                    let ids: Vec<Sym> = ready.iter().map(|t| t.id).collect();
                    assert_eq!(
                        ids,
                        by_the_whole_net(&net, &marking),
                        "{side} {step} {turn}"
                    );
                    asked += ids.len();
                    let Some(next) = ready.get((turn * 7919 + n * 31) % ready.len().max(1)) else {
                        break;
                    };
                    marking = net.fire(&marking, next);
                }
            }
        }
    }
    assert!(asked > 1000, "{asked}");
}
