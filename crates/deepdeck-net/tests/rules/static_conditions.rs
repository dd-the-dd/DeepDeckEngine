use super::*;

fn net(mine: &[&str], theirs: &[&str]) -> Live {
    let cards = Cards::read(include_str!("../fixtures/static_conditions_ir.json"))
        .with(basic("Forest"))
        .with(basic("Island"))
        .with(basic("Mountain"));
    built(
        &cards.four(&[mine, &["Forest"]].concat()),
        &cards.four(&[theirs, &["Mountain"]].concat()),
    )
}

fn mine(net: &Live, card: &str) -> Marking {
    put!(initial(net, "me", "main1"); "bf:me:{card}" => 1, "creatures:me" => 1, "perms:me" => 1)
}

#[test]
fn the_reclaimer_grows_with_the_third_land_in_the_graveyard_and_shrinks_without() {
    let name = "Elvish Reclaimer";
    let net = net(&[name], &[]);
    let (tough, boost) = (sym!("tough:me:{name}"), sym!("boost:me:{name}"));
    let two = net.settle(&put!(mine(&net, name); "gy:me" => 2, "gy:me:Forest" => 2));
    let three = net.settle(&put!(mine(&net, name); "gy:me" => 3, "gy:me:Forest" => 3));
    assert_eq!(
        (two.at(tough), three.at(tough), three.at(boost)),
        (0.0, 2.0, 2.0)
    );
    assert_eq!(
        net.settle(&put!(three; "gy:me" => 0, "gy:me:Forest" => 0))
            .at(tough),
        0.0
    );
    let other = net.settle(&put!(mine(&net, name); "gy:me" => 3, "gy:me:{name}" => 3)); // three cards, no land
    assert_eq!(other.at(tough), 0.0);
}

#[test]
fn two_copies_have_the_bonus_once_each() {
    let name = "Wild Nacatl";
    for (list, more) in [(vec![name], 0.0), (vec![name, "Mountain"], 1.0)] {
        // (no Mountain in the first: nothing of mine is one)
        let net = net(&list, &[]);
        let after = net.settle(&put!(initial(&net, "me", "main1"); "bf:me:{name}" => 2, "creatures:me" => 2, "perms:me" => 3,
            "lands:me" => 1, "bf:me:Mountain" => 1));
        assert_eq!(
            (
                after.at(sym!("tough:me:{name}")),
                after.at(sym!("boost:me:{name}"))
            ),
            (more, more)
        );
    }
}

#[test]
fn bloodghast_has_haste_while_the_opponent_is_at_ten() {
    let net = net(&["Bloodghast"], &[]);
    for (life, hasty) in [(10, true), (11, false)] {
        let after = net.settle(&put!(initial(&net, "me", "main1"); "new:me:Bloodghast" => 1, "creatures:me" => 1, "perms:me" => 1,
            "startLife:opponent" => life));
        let there = held(&after, "new:me:Bloodghast");
        let kind = there[0].strip_prefix("new:me:").expect("a kind");
        assert_eq!(
            net.kinds[&("me".into(), kind.into())].keywords.has("haste"),
            hasty
        );
    }
}

#[test]
fn what_the_opponent_has_counts_for_them_alone() {
    let name = "Tide Shaper";
    let net = net(&[name, "Island"], &["Island"]);
    let there = || put!(mine(&net, name); "perms:me" => 2, "lands:me" => 1);
    let tough = sym!("tough:me:{name}");
    assert_eq!(
        net.settle(&put!(there(); "bf:me:Island" => 1)).at(tough),
        0.0
    );
    let theirs =
        put!(there(); "bf:opponent:Island" => 1, "lands:opponent" => 1, "perms:opponent" => 1);
    assert_eq!(net.settle(&theirs).at(tough), 1.0);
}

#[test]
fn the_abolisher_stops_the_opponent_on_its_controller_s_turn_alone() {
    let (name, bolt) = ("Grand Abolisher", "Lightning Bolt");
    let net = net(&[name], &[bolt]);
    for (active, may) in [("me", false), ("opponent", true)] {
        let marking = put!(initial(&net, active, "main1"); "hand:me" => 1, "hand:me:{name}" => 1, "mana:me" => 2, "mana:me:W" => 2,
            "hand:opponent" => 1, "hand:opponent:{bolt}" => 1, "mana:opponent" => 1, "mana:opponent:R" => 1);
        let marking = if active == "me" {
            let ready = net.enabled_transitions(&marking);
            go(
                &net,
                &marking,
                ready.iter().find(|t| of_card(t, name)).expect("its cast"),
            )
        } else {
            // it is there already
            net.settle(&put!(marking; "bf:me:{name}" => 1, "static:me:{name}:0" => 1, "creatures:me" => 1, "perms:me" => 1))
        };
        assert_eq!(
            net.enabled_transitions(&marking)
                .iter()
                .any(|t| of_card(t, bolt)),
            may
        );
    }
}

#[test]
fn a_condition_the_net_does_not_read_is_reported() {
    assert_eq!(
        reported(&net(&["Trinisphere"], &[]), "staticCondition:not"),
        0
    ); // (its untapped copies are counted)
    assert_eq!(
        reported(
            &net(&["Fireblade Charger"], &[]),
            "staticCondition:objectMatchesFilter"
        ),
        1
    );
    let read = net(&["Elvish Reclaimer", "Bloodghast"], &["Grand Abolisher"]);
    assert!(
        !read
            .unclassified
            .keys()
            .any(|k| k.starts_with("staticCondition"))
    );
}
