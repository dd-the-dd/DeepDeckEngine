use super::*;

#[test]
fn nothing_of_these_costs_is_left_unread() {
    let deck = Cards::read(include_str!("../fixtures/convoke_delve_ir.json"))
        .with(basic("Swamp"))
        .with(basic("Island"))
        .four_of_all();
    let net = built(&deck, &deck);
    let left: Vec<_> = net
        .unclassified
        .keys()
        .filter(|k| {
            k.starts_with("delve:")
                || k.starts_with("convoke:")
                || k.contains("prohibitManaPayment")
        })
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
