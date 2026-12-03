//! Division of a damage amount among declared targets (CR 601.2d): the
//! announced shares are kept as declared, and an even division rounds down.
use super::*;

#[test]
fn announced_shares_assign_each_declared_target_its_own_amount() {
    // `deals 3 damage divided as you choose among one, two, or three
    // targets` with three targets: one share each, in declaration order.
    let shares = divided_damage_shares(DividedDamageShares::Announced(&[1, 1, 1]), 3)
        .expect("three positive shares for three targets");
    assert_eq!(shares, vec![1, 1, 1]);
    let uneven = divided_damage_shares(DividedDamageShares::Announced(&[2, 1]), 2)
        .expect("two positive shares for two targets");
    assert_eq!(uneven, vec![2, 1]);
}

#[test]
fn announced_shares_must_match_the_declared_targets() {
    assert!(divided_damage_shares(DividedDamageShares::Announced(&[2, 1]), 3).is_err());
    assert!(divided_damage_shares(DividedDamageShares::Announced(&[3, 0]), 2).is_err());
}

#[test]
fn even_division_rounds_each_share_down() {
    // Fireball with X = 7 among three targets: 7 / 3 = 2 each.
    assert_eq!(
        divided_damage_shares(DividedDamageShares::EvenlyRoundedDown(7), 3).unwrap(),
        vec![2, 2, 2]
    );
    // One target receives the whole amount.
    assert_eq!(
        divided_damage_shares(DividedDamageShares::EvenlyRoundedDown(7), 1).unwrap(),
        vec![7]
    );
    // A negative amount deals nothing.
    assert_eq!(
        divided_damage_shares(DividedDamageShares::EvenlyRoundedDown(-1), 2).unwrap(),
        vec![0, 0]
    );
}
