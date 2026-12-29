use super::*;

const LAVINIA: &str = "Lavinia, Foil to Conspiracy";
const VERGE: &str = "Bleachbone Verge";
const OPAL: &str = "Mox Opal";

fn net(mine: &[&str], theirs: &[&str]) -> Live {
    let cards = Cards::read(include_str!("../fixtures/mana_condition_ir.json"))
        .with(basic("Swamp"))
        .with(basic("Island"));
    built(&cards.four(mine), &cards.four(theirs))
}

/// The colours the enabled mana abilities of `name` add.
fn made(net: &Live, name: &str, side: &str, marking: Marking) -> String {
    let front = format!("mana:{side}:");
    let mut out: Vec<char> = moves(net, &net.settle(&marking), "mana", side, name)
        .iter()
        .flat_map(|t| {
            t.outputs
                .iter()
                .filter_map(|(p, _)| p.strip_prefix(front.as_str())?.chars().next())
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out.into_iter().collect()
}

#[test]
fn three_artifacts_of_its_controller_and_not_the_other_s() {
    let net = net(&[OPAL, "Lotus Petal"], &[OPAL, "Lotus Petal"]);
    for (side, foe) in SEATS {
        let there = |petals: i32| {
            put!(initial(&net, side, "main1"); "bf:{side}:{OPAL}" => 1, "perms:{side}" => 3,
            "bf:{side}:Lotus Petal" => petals)
        };
        assert_eq!(made(&net, OPAL, side, there(1)), "");
        assert_eq!(
            made(
                &net,
                OPAL,
                side,
                put!(there(1); "bf:{foe}:Lotus Petal" => 4)
            ),
            ""
        );
        assert_eq!(made(&net, OPAL, side, there(2)), "BGRUW");
    }
}

#[test]
fn one_ability_with_a_condition_and_one_without() {
    let net = net(&[VERGE, "Swamp"], &["Island"]);
    let there = || put!(initial(&net, "me", "main1"); "bf:me:{VERGE}" => 1);
    assert_eq!(made(&net, VERGE, "me", there()), "B");
    assert_eq!(
        made(&net, VERGE, "me", put!(there(); "bf:me:Swamp" => 1)),
        "BW"
    );
    assert_eq!(
        made(&net, VERGE, "me", put!(there(); "tapped:me:Swamp" => 1)),
        "BW"
    );
}

#[test]
fn only_when_it_is_not_its_controller_s_turn() {
    let net = net(&[LAVINIA], &["Island"]);
    for (active, may) in [("me", false), ("opponent", true)] {
        let there = put!(initial(&net, active, "main1"); "bf:me:{LAVINIA}" => 1, "creatures:me" => 1, "perms:me" => 1);
        assert_eq!(!made(&net, LAVINIA, "me", there).is_empty(), may);
    }
}

#[test]
fn a_condition_the_net_does_not_read_is_reported() {
    assert_eq!(
        reported(
            &net(&["Mirrex"], &["Island"]),
            "activationCondition:objectMatchesFilter"
        ),
        1
    );
    let read = net(&[OPAL, VERGE, LAVINIA], &["Island"]);
    assert!(
        !read
            .unclassified
            .keys()
            .any(|k| k.starts_with("activationCondition"))
    );
}
