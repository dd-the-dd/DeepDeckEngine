//! Small races whose answer is known, each read over every draw.

use super::duel::*;
use crate::deck::line_odds::comb;

const TURNS: usize = 8;

fn mana(n: u8) -> Cost {
    Cost {
        mana: n,
        ..Cost::default()
    }
}
fn red(n: u8) -> Cost {
    Cost {
        pips: [0, 0, 0, 1, 0],
        ..mana(n)
    }
}
fn made(colours: u8) -> Source {
    Source {
        made: 1,
        colours,
        life: 0,
    }
}
/// Attacks from the next turn on; `flies` keeps blocks out of it.
fn unit(power: f64, toughness: f64, flies: bool) -> Unit {
    Unit {
        body: Body {
            power,
            toughness,
            flies,
            ..Body::default()
        },
        card: None,
        tapped: false,
        since: 0,
    }
}
fn seat(life: f64) -> Seat {
    Seat {
        life,
        library: 40,
        ..Seat::default()
    }
}
fn burn(cost: Cost, life: f64) -> Card {
    Card {
        cost,
        burn: life,
        ..Card::default()
    }
}
/// Lightning Bolt: the face, or a creature.
fn bolt() -> Card {
    Card {
        brake: Some(Brake::Kill { upto: 3.0 }),
        ..burn(red(1), 3.0)
    }
}
fn counter(cost: Cost) -> Card {
    Card {
        cost,
        brake: Some(Brake::Counter { unless: None }),
        ..Card::default()
    }
}
fn table(cards: Vec<Card>) -> Table {
    Table {
        cards,
        lines: vec![],
    }
}
fn need(card: u8, cost: Cost) -> Need {
    Need {
        ways: vec![Way {
            card,
            cost,
            ..Way::default()
        }],
        stays: true,
        binned: vec![],
        passing: vec![],
    }
}
/// Side 0 is me.
fn raced(tables: [&Table; 2], seats: [&Seat; 2], first: usize, begins: Begins) -> Race {
    let duel = Duel {
        tables,
        seats,
        first,
        begins,
        turns: TURNS,
    };
    let race = duel.exact(200_000).expect("a small race");
    let sum = race.chance(0) + race.chance(1) + race.open;
    assert!((sum - 1.0).abs() < 1e-9, "{sum}");
    // the same with each draw at its own probability, equal positions read once
    let opened = duel.opened(200_000, 0.0);
    is(opened.unseen, 0.0);
    is(opened.open, race.open);
    for q in 0..2 {
        for (a, b) in opened.first[q].iter().zip(&race.first[q]) {
            is(*a, *b);
        }
    }
    race
}
const NOW: Begins = Begins::Main { drops: 0 };
#[track_caller]
fn is(found: f64, expected: f64) {
    assert!((found - expected).abs() < 1e-9, "{found}, not {expected}");
}
fn hits(copies: i64, of: i64, draws: i64) -> f64 {
    1.0 - comb(of - copies, draws) as f64 / comb(of, draws) as f64
}

#[test]
fn the_three_parts_make_one_and_equal_odds_do_not_cancel() {
    // both finish on their second or third turn, each half the time: the one who plays first is first three times out of four
    let curve = [0.0, 0.5, 0.5];
    assert_eq!(apart(&curve, &curve, true), (0.75, 0.25, 0.0));
    let (won, lost, open) = apart(&[0.1, 0.2], &[0.3, 0.1], false);
    is(won + lost + open, 1.0);
    is(open, 0.7 * 0.6);
}

#[test]
fn a_turn_taken_from_them_is_a_turn_given_to_me() {
    // (T - 1 <= S) and (T <= S + 1) are the same event, when no time is under one turn or past the last one
    let mine = [0.0, 0.2, 0.3, 0.4, 0.1, 0.0];
    let theirs = [0.1, 0.3, 0.4, 0.2, 0.0, 0.0];
    let sooner = [0.2, 0.3, 0.4, 0.1, 0.0, 0.0];
    let later = [0.0, 0.1, 0.3, 0.4, 0.2, 0.0];
    for leads in [true, false] {
        let (a, b) = (apart(&sooner, &theirs, leads), apart(&mine, &later, leads));
        is(a.0, b.0);
        is(a.1, b.1);
        assert!(a.0 > apart(&mine, &theirs, leads).0);
    }
}

#[test]
fn the_bounds_hold_however_the_two_times_are_tied() {
    let mine = [0.2, 0.3, 0.1];
    let theirs = [0.1, 0.4, 0.3];
    for leads in [true, false] {
        let (low, high) = whatever_ties(&mine, &theirs, leads);
        let free = apart(&mine, &theirs, leads).0;
        // the most tied way: both read from one draw, the soonest with the soonest, then with the latest
        let turn = |curve: &[f64], u: f64| {
            let mut sum = 0.0;
            curve.iter().position(|p| {
                sum += p;
                u < sum
            })
        };
        let tied = |other: &dyn Fn(f64) -> f64| {
            let n = 1000;
            let first = (0..n).filter(|k| {
                let u = (f64::from(*k) + 0.5) / f64::from(n);
                match (turn(&mine, u), turn(&theirs, other(u))) {
                    (Some(a), Some(b)) => a < b || leads && a == b,
                    (a, _) => a.is_some(),
                }
            });
            first.count() as f64 / f64::from(n)
        };
        for p in [free, tied(&|u| u), tied(&|u| 1.0 - u)] {
            assert!(low - 1e-9 <= p && p <= high + 1e-9, "{low} {p} {high}");
        }
    }
}

#[test]
fn a_bolt_goes_to_the_face_or_to_the_creature_by_who_is_first() {
    let none = table(vec![]);
    let bolts = table(vec![bolt()]);
    let after = |their_life: f64, my_life: f64, creature: bool, held: bool| {
        let mut me = seat(my_life);
        me.units = vec![unit(3.0, 4.0, true)]; // (a Bolt does not kill it)
        let mut them = seat(their_life);
        them.sources = vec![made(8)];
        if creature {
            them.units = vec![unit(3.0, 4.0, false)];
        }
        if held {
            them.hand = vec![0];
        }
        raced([&none, &bolts], [&me, &them], 0, NOW)
    };
    let hidden = |life: f64, mine: f64, creature: bool| {
        let (with, without) = (
            after(life, mine, creature, true),
            after(life, mine, creature, false),
        );
        Race::mixed(&[(0.35, &with), (0.65, &without)]).chance(0)
    };
    // behind: they have 9 and one creature of 3 power, I have 6, one attacker of 3 and the Bolt
    is(hidden(6.0, 6.0, true), 0.65);
    is(hidden(9.0, 6.0, false), 1.0);
    // ahead: they have 6, I have 3: to the face it is over
    is(hidden(3.0, 3.0, true), 1.0);
    is(hidden(6.0, 3.0, false), 0.65);
    // the average hand instead of the two hands: 0.35 x 3 more life each turn, and the face looks as sure as the creature
    let theirs = simple_turn(6.0, 3.0 + 0.35 * 3.0, 0.0, TURNS);
    let mine = simple_turn(6.0, 3.0, 0.0, TURNS);
    assert_eq!((mine, theirs), (Some(2), Some(2)));
}

#[test]
fn a_life_paid_costs_a_turn_or_nothing() {
    let none = table(vec![]);
    let with = |life: f64| {
        let mut me = seat(life);
        me.units = vec![unit(3.0, 3.0, true)];
        let mut them = seat(6.0);
        them.units = vec![unit(3.0, 4.0, false)];
        raced([&none, &none], [&me, &them], 0, NOW).chance(0)
    };
    is(with(4.0), 1.0);
    is(with(3.0), 0.0);
    is(with(5.0), with(4.0));
}

#[test]
fn a_countered_piece_has_to_be_found_again() {
    // both pieces held and paid for, they hold a free counterspell: 3 copies left among 20 cards
    let mut pieces = table(vec![Card::default(), Card::default(), Card::default()]);
    pieces.cards[0].stays = true;
    pieces.cards[1].stays = true;
    pieces.lines = vec![Line {
        needs: vec![need(0, mana(1)), need(1, mana(1))],
        wins: true,
        ..Line::default()
    }];
    let counters = table(vec![counter(mana(0))]);
    let mut me = seat(20.0);
    me.play = vec![(1, 0)];
    me.hand = vec![0];
    me.sources = vec![made(0); 2];
    me.ready = me.sources.clone();
    me.pool = vec![3, 0, 17];
    let mut them = seat(20.0);
    let race = raced([&pieces, &counters], [&me, &them], 0, NOW);
    is(race.first[0][0], 1.0);
    them.hand = vec![0];
    let race = raced([&pieces, &counters], [&me, &them], 0, NOW);
    is(race.first[0][0], 0.0);
    for t in 1..TURNS {
        is(race.first[0][..=t].iter().sum(), hits(3, 20, t as i64));
    }
    is(race.open, 1.0 - hits(3, 20, TURNS as i64 - 1));
}

#[test]
fn an_attacker_is_worth_what_gets_through() {
    let none = table(vec![]);
    let turns = |attackers: usize, wall: bool| {
        let mut me = seat(20.0);
        me.units = vec![unit(2.0, 2.0, false); attackers];
        let mut them = seat(6.0);
        if wall {
            them.units = vec![unit(0.0, 4.0, false)];
        }
        let race = raced([&none, &none], [&me, &them], 0, NOW);
        race.first[0].iter().position(|p| *p == 1.0)
    };
    assert_eq!(turns(1, false), Some(2));
    assert_eq!(turns(1, true), None);
    assert_eq!(turns(2, true), Some(2));
    assert_eq!(turns(2, false), Some(1));
}

#[test]
fn a_creature_does_not_attack_and_block_in_the_same_round() {
    // it stops theirs as long as it stays: 3 life, their attacker of 3 power; attacking, it would need three turns
    let none = table(vec![]);
    let mut me = seat(3.0);
    me.units = vec![unit(2.0, 4.0, false)];
    let mut them = seat(6.0);
    them.units = vec![unit(3.0, 3.0, false)];
    let race = raced([&none, &none], [&me, &them], 0, NOW);
    is(race.open, 1.0);
    me.units[0].tapped = true;
    is(raced([&none, &none], [&me, &them], 0, NOW).first[1][0], 1.0);
}

#[test]
fn a_land_is_worth_what_it_pays_for() {
    let mut cards = table(vec![
        Card {
            land: true,
            makes: Some(made(2)),
            stays: true,
            ..Card::default()
        },
        burn(mana(5), 20.0),
        burn(red(5), 20.0),
        Card::default(),
    ]);
    let none = table(vec![]);
    let them = seat(20.0);
    let with = |cards: &Table, hand: &[u8], pool: [u8; 4], play: Vec<(u8, usize)>| {
        let mut me = seat(20.0);
        me.hand = hand.to_vec();
        me.pool = pool.to_vec();
        me.sources = vec![made(2); 4];
        me.ready = me.sources.clone();
        me.play = play;
        raced([cards, &none], [&me, &them], 0, Begins::Main { drops: 1 })
    };
    let nothing = [0, 0, 0, 0];
    is(with(&cards, &[0], nothing, vec![]).open, 1.0); // (nothing to pay for)
    is(with(&cards, &[], nothing, vec![]).open, 1.0);
    is(with(&cards, &[0, 1], nothing, vec![]).first[0][0], 1.0); // (a five-mana spell held)
    is(with(&cards, &[1], nothing, vec![]).open, 1.0);
    is(with(&cards, &[0, 2], nothing, vec![]).open, 1.0); // (the land is of the wrong colour)
    // two copies among ten cards to draw: the chance to have drawn one
    let drawn = with(&cards, &[0], [0, 2, 0, 8], vec![]);
    is(drawn.first[0][..=3].iter().sum(), hits(2, 10, 3));
    // an ability in play: 4 life for five mana, five turns
    cards.cards[3].ability = Some((mana(5), 4.0));
    is(with(&cards, &[0], nothing, vec![(3, 0)]).first[0][4], 1.0);
    is(with(&cards, &[], nothing, vec![(3, 0)]).open, 1.0);
}

#[test]
fn taking_their_card_is_worth_the_doubt_it_ends_when_there_is_time() {
    // my piece wins as it resolves; they hold a counterspell with chance p; no other draw
    let mine = table(vec![Card {
        burn: 20.0,
        cost: mana(2),
        ..Card::default()
    }]);
    let theirs = table(vec![counter(mana(0))]);
    let p = 0.3;
    let race = |life: f64, first: usize, held: bool| {
        let mut me = seat(life);
        me.hand = vec![0];
        me.sources = vec![made(0); 2];
        me.ready = me.sources.clone();
        let mut them = seat(20.0);
        them.units = vec![unit(3.0, 3.0, true)];
        if held {
            them.hand = vec![0];
        }
        raced(
            [&mine, &theirs],
            [&me, &them],
            first,
            if first == 0 { NOW } else { Begins::Turn },
        )
    };
    let now = |life| {
        Race::mixed(&[(p, &race(life, 0, true)), (1.0 - p, &race(life, 0, false))]).chance(0)
    };
    // (the turn goes into taking it, whatever they held: the next one finds an empty hand)
    let taken = |life| race(life, 1, false).chance(0);
    // (seen without taking: I play it only in the world where it resolves; in the other I wait, and lose the same)
    let seen = |life| {
        Race::mixed(&[(p, &race(life, 1, true)), (1.0 - p, &race(life, 0, false))]).chance(0)
    };
    is(now(6.0), 0.7);
    is(taken(6.0), 1.0);
    is(seen(6.0), 0.7); // (nothing else to wait for: what is seen changes no choice, it is worth nothing)
    is(taken(3.0), 0.0); // (one turn from losing there is no time)
    is(now(3.0), 0.7);
}

#[test]
fn a_counterspell_held_with_its_mana_is_a_turn_or_more_of_theirs() {
    let theirs = table(vec![burn(mana(2), 20.0), Card::default()]);
    let mine = table(vec![counter(mana(2))]);
    let race = |lands: usize| {
        let mut me = seat(20.0);
        me.hand = vec![0];
        me.units = vec![unit(5.0, 5.0, true)];
        me.sources = vec![made(2); lands];
        me.ready = me.sources.clone();
        let mut them = seat(20.0);
        them.sources = vec![made(0); 2];
        them.hand = vec![0];
        them.pool = vec![2, 18];
        raced([&mine, &theirs], [&me, &them], 1, Begins::Turn)
    };
    is(race(1).chance(0), 0.0); // (not paid for: they win at once)
    // paid for: they need one of the other two in the three draws left before my fourth attack, the first one drawn already
    is(race(2).chance(0), 1.0 - hits(2, 20, 4));
}

#[test]
fn a_closed_graveyard_ends_the_lines_that_fill_it_and_no_other() {
    // 0 puts 3 in the graveyard, 1 brings it back and wins, 2 removes the lock
    let mut deck = table(vec![
        Card::default(),
        Card::default(),
        Card::default(),
        Card::default(),
    ]);
    deck.cards[2] = Card {
        opens: true,
        cost: mana(1),
        ..Card::default()
    };
    deck.lines = vec![Line {
        needs: vec![
            Need {
                binned: vec![3],
                stays: false,
                ..need(0, mana(1))
            },
            Need {
                stays: false,
                ..need(1, mana(1))
            },
        ],
        wins: true,
        ..Line::default()
    }];
    let none = table(vec![]);
    let race = |locked: bool, filled: bool, answers: u8, attacker: bool| {
        let mut they = seat(20.0);
        they.hand = vec![0, 1];
        they.sources = vec![made(0); 3];
        they.pool = vec![0, 0, answers, 10 - answers];
        if locked {
            they.locks = vec![Lock {
                graveyard: true,
                lines: 0,
            }];
        }
        if filled {
            they.graveyard = vec![3];
        }
        if attacker {
            they.units = vec![unit(5.0, 5.0, true)];
        }
        raced([&deck, &none], [&they, &seat(20.0)], 0, Begins::Turn)
    };
    is(race(false, false, 0, false).first[0][0], 1.0);
    is(race(true, false, 0, false).open, 1.0); // (no answer in the deck: never)
    is(race(true, true, 0, false).first[0][0], 1.0); // (filled before the lock came: it changes nothing)
    let one = race(true, false, 1, false);
    for t in 0..TURNS {
        is(one.first[0][t], 0.1); // (its distance is now to draw the one answer)
    }
    is(race(true, false, 0, true).first[0][3], 1.0); // (its plain attacks go on)
}

#[test]
fn a_line_closed_by_a_permanent_never_comes() {
    let mut deck = table(vec![Card::default()]);
    deck.lines = vec![Line {
        needs: vec![need(0, mana(1))],
        wins: true,
        ..Line::default()
    }];
    let none = table(vec![]);
    let mut they = seat(20.0);
    they.hand = vec![0];
    they.sources = vec![made(0)];
    is(
        raced([&deck, &none], [&they, &seat(20.0)], 0, Begins::Turn).chance(0),
        1.0,
    );
    they.locks = vec![Lock {
        graveyard: false,
        lines: 1,
    }];
    is(
        raced([&deck, &none], [&they, &seat(20.0)], 0, Begins::Turn).open,
        1.0,
    );
}

#[test]
fn a_combination_is_not_a_speed() {
    // two pieces, two copies each among 20 cards, both needed: nothing moves until all is there
    let mut deck = table(vec![Card::default(), Card::default(), Card::default()]);
    let held = |card| Need {
        stays: false,
        ..need(card, mana(0))
    };
    deck.lines = vec![Line {
        needs: vec![held(0), held(1)],
        wins: true,
        ..Line::default()
    }];
    let none = table(vec![]);
    let mut they = seat(20.0);
    they.pool = vec![2, 2, 16];
    let race = raced([&deck, &none], [&they, &seat(20.0)], 0, Begins::Turn);
    // both seen by turn t: inclusion and exclusion
    for t in 1..=TURNS as i64 {
        let both = 2.0 * hits(2, 20, t) - hits(4, 20, t);
        is(race.first[0][..t as usize].iter().sum(), both);
    }
    // the simple formula, a piece every ten draws and two to find, says the tenth turn for sure; the race says 11 in 100 by the
    // fourth turn, and 41 in 100 by the eighth
    assert_eq!(simple_turn(2.0, 0.2, 0.0, 20), Some(10));
    is(race.first[0][..4].iter().sum(), 545.0 / 4845.0);
}

#[test]
fn what_removes_the_lock_comes_before_what_fills_the_graveyard() {
    // 0 a 1/1 that mills three, 1 removes the lock, 2 the creature to bring back, 3 brings it back and wins; two mana a turn
    let mut deck = table(vec![Card::default(); 4]);
    deck.cards[0] = Card {
        cost: mana(1),
        mills: 3,
        stays: true,
        body: Some(unit(1.0, 1.0, true).body),
        ..Card::default()
    };
    deck.cards[1] = Card {
        cost: mana(2),
        opens: true,
        ..Card::default()
    };
    deck.lines = vec![Line {
        needs: vec![
            Need {
                ways: vec![],
                stays: false,
                binned: vec![2],
                passing: vec![],
            },
            Need {
                stays: false,
                ..need(3, mana(1))
            },
        ],
        wins: true,
        ..Line::default()
    }];
    let none = table(vec![]);
    let race = |hand: &[u8], locked: bool, body: bool| {
        let mut they = seat(20.0);
        they.library = 12;
        they.hand = hand.to_vec();
        they.pool = vec![0, 0, 2, 10];
        they.pool[3] = 0;
        they.pool.push(10);
        they.sources = vec![made(0); 2];
        they.ready = they.sources.clone();
        if locked {
            they.locks = vec![Lock {
                graveyard: true,
                lines: 0,
            }];
        }
        if body {
            they.units = vec![unit(1.0, 1.0, true)];
        }
        let mut deck = deck.clone();
        deck.cards.push(Card::default());
        raced([&deck, &none], [&they, &seat(20.0)], 0, NOW)
    };
    // the answer first: the next turn mills three cards of twelve, two of them good, and brings one back
    let answer = race(&[0, 1, 3], true, false);
    is(answer.first[0][0], 0.0);
    is(answer.first[0][1], hits(2, 12, 3));
    // the mill first: its cards are gone for good, and the graveyard stays empty once it is open
    is(race(&[1, 3], true, true).chance(0), 0.0);
    // with nothing to remove the lock, it is its body and no more
    let milled = race(&[0, 3], true, false);
    let plain = race(&[3], true, true);
    is(milled.chance(0), 0.0);
    is(plain.chance(0), 0.0);
    // and with no lock it wins this very turn as often
    is(race(&[0, 3], false, false).first[0][0], hits(2, 12, 3));
}

#[test]
fn the_turns_said_one_after_the_other_add_up_to_the_same() {
    // the chance to win on a turn when nobody has yet, me then them: 0/0, 10/20, 40/50, 50/50 in a hundred
    let given = [[0.0, 0.1, 0.4, 0.5], [0.0, 0.2, 0.5, 0.5]];
    let (mut left, mut first) = (1.0, [vec![], vec![]]);
    for t in 0..4 {
        for side in 0..2 {
            let won: f64 = left * given[side][t];
            first[side].push(won);
            left -= won;
        }
    }
    let race = Race {
        first,
        open: left,
        ..Race::default()
    };
    is(race.chance(0), 0.496);
    is(race.chance(1), 0.45);
    is(race.open, 0.054);
    let back = race.given(0);
    for side in 0..2 {
        for t in 0..4 {
            is(back[side][t], given[side][t]);
        }
    }
}

#[test]
fn two_curves_read_apart_miss_what_one_side_does_to_the_other() {
    // I attack for 5 a turn; they hold with chance one half the creature that stops it, and it wins them the game in four
    let none = table(vec![]);
    let theirs = table(vec![Card {
        cost: mana(1),
        stays: true,
        body: Some(unit(5.0, 9.0, false).body),
        ..Card::default()
    }]);
    let race = |held: bool, mine: bool, them: bool| {
        let mut me = seat(20.0);
        me.units = vec![unit(if mine { 5.0 } else { 0.0 }, 5.0, false)];
        me.units[0].tapped = false;
        let mut they = seat(20.0);
        they.sources = vec![made(0)];
        if held && them {
            they.hand = vec![0];
        }
        raced([&none, &theirs], [&me, &they], 0, NOW)
    };
    let half = |a: &Race, b: &Race| Race::mixed(&[(0.5, a), (0.5, b)]);
    let whole = half(&race(true, true, true), &race(false, true, true));
    // each side alone on the table, then the two curves together
    let mine = race(false, true, false);
    let they = half(&race(true, false, true), &race(false, false, true));
    let (won, ..) = apart(&mine.first[0], &they.first[1], true);
    is(won, 1.0); // (I win on my fourth turn, they never before their fifth)
    is(whole.chance(0), 0.5); // (and half the time I do not get through)
}

#[test]
fn what_is_not_looked_at_stays_in_the_interval() {
    let cards = table(vec![
        burn(mana(2), 4.0),
        Card {
            land: true,
            makes: Some(made(8)),
            stays: true,
            ..Card::default()
        },
        burn(mana(9), 1.0),
        burn(mana(9), 1.0),
    ]);
    let mut side = seat(12.0);
    side.hidden = 3;
    side.pool = vec![9, 7, 2, 1];
    side.library = 16;
    let duel = Duel {
        tables: [&cards, &cards],
        seats: [&side, &side],
        first: 0,
        begins: Begins::Main { drops: 1 },
        turns: 5,
    };
    let all = duel.opened(10_000_000, 0.0);
    is(all.unseen, 0.0);
    let mut width = f64::INFINITY;
    for most in [1, 30, 300, 3000] {
        let some = duel.opened(most, 0.0);
        let (low, high) = some.interval(0);
        assert!(low - 1e-9 <= all.value(0) && all.value(0) <= high + 1e-9);
        is(
            some.chance(0) + some.chance(1) + some.open + some.unseen,
            1.0,
        );
        assert!(high - low <= width + 1e-9);
        width = high - low;
    }
}

#[test]
fn a_card_known_on_top_is_drawn_for_sure_until_the_library_is_shuffled() {
    let cards = table(vec![burn(mana(1), 20.0), Card::default()]);
    let none = table(vec![]);
    let mut me = seat(20.0);
    me.sources = vec![made(0)];
    me.pool = vec![0, 9];
    me.library = 10;
    me.top = vec![0];
    let race = raced([&cards, &none], [&me, &seat(20.0)], 0, Begins::Turn);
    is(race.first[0][0], 1.0);
    // one card deeper: a turn later
    me.top = vec![0, 1];
    me.pool = vec![0, 8];
    let race = raced([&cards, &none], [&me, &seat(20.0)], 0, Begins::Turn);
    is(race.first[0][1], 1.0);
}

#[test]
fn a_land_destroyed_or_held_tapped_delays_what_it_would_pay_for() {
    let land = |wastes, ties| Card {
        land: true,
        makes: Some(made(0)),
        stays: true,
        frail: true,
        wastes,
        ties,
        ..Card::default()
    };
    // they have two lands, no more to draw, and a spell of two mana that wins
    let theirs = table(vec![
        burn(mana(2), 20.0),
        land(false, None),
        Card::default(),
    ]);
    let mut it = seat(20.0);
    it.hand = vec![0];
    it.play = vec![(1, 0), (1, 0)];
    it.sources = vec![made(0); 2];
    it.pool = vec![0, 0, 9];
    it.library = 9;
    let first = |card: Card, lands: usize| {
        let mine = table(vec![card, Card::default()]);
        let mut me = seat(20.0);
        me.play = vec![(0, 0); lands];
        me.sources = vec![made(0); lands];
        me.pool = vec![0, 9];
        me.library = 9;
        raced([&mine, &theirs], [&me, &it], 0, Begins::Turn)
    };
    is(first(land(false, None), 2).first[1][0], 1.0);
    // destroyed: never; held tapped each turn: never either, for as long as it is paid for
    is(first(land(true, None), 1).open, 1.0);
    is(first(land(false, Some(mana(1))), 2).open, 1.0);
    is(first(land(false, Some(mana(1))), 1).first[1][0], 1.0);
}

/// A side of four lands with a library of 40: the pieces of `counts`, blanks after them.
fn pieces(counts: &[u8]) -> Seat {
    let rest = 40 - counts.iter().sum::<u8>();
    Seat {
        pool: counts.iter().copied().chain([rest]).collect(),
        sources: vec![made(4); 4],
        ..seat(20.0)
    }
}
fn wins(needs: &[u8]) -> Line {
    Line {
        needs: needs.iter().map(|c| need(*c, mana(1))).collect(),
        wins: true,
        ..Line::default()
    }
}
fn alone(tables: [&Table; 2], seats: [&Seat; 2]) -> super::opened::Hazard {
    let duel = Duel {
        tables,
        seats,
        first: 0,
        begins: Begins::Turn,
        turns: TURNS,
    };
    duel.alone(0, 200_000)
}

#[test]
fn a_combination_comes_all_at_once_and_a_turn_is_won_once() {
    let blank = Card::default();
    let piece = Card {
        cost: mana(1),
        stays: true,
        ..Card::default()
    };
    let cards = vec![piece.clone(), piece.clone(), piece, blank.clone()];
    let nothing = table(vec![blank]);
    let idle = Seat {
        pool: vec![40],
        ..seat(20.0)
    };
    let me = pieces(&[4, 4, 4]);
    let read = |lines: Vec<Line>| {
        let mine = Table {
            cards: cards.clone(),
            lines,
        };
        alone([&mine, &nothing], [&me, &idle])
    };
    // the first with one of the second or the third among n draws: counted, and compared
    let none = |copies: i64, n: i64| 1.0 - hits(copies, 40, n);
    let two = |n: i64| 1.0 - 2.0 * none(4, n) + none(8, n);
    let either = |n: i64| 1.0 - none(4, n) - none(8, n) + none(12, n);
    let one = read(vec![wins(&[0, 1])]);
    let both = read(vec![wins(&[0, 1]), wins(&[0, 2])]);
    is(one.chances[0], 0.0);
    for (found, expected) in [(&one, &two as &dyn Fn(i64) -> f64), (&both, &either)] {
        is(found.unseen, 0.0);
        let (mut so_far, mut before) = (0.0, 0.0);
        for t in 0..TURNS {
            so_far += found.first[t];
            let all = expected(t as i64 + 1);
            is(so_far, all);
            is(found.chances[t], (all - before) / (1.0 - before));
            before = all;
        }
    }
    // (not the sum of the two)
    let sum: f64 = both.first.iter().sum();
    assert!(sum < 2.0 * one.first.iter().sum::<f64>());
}

#[test]
fn a_hidden_counterspell_stops_the_line_as_often_as_it_is_held() {
    let piece = Card {
        cost: mana(1),
        ..Card::default()
    };
    let mine = Table {
        cards: vec![piece, Card::default()],
        lines: vec![wins(&[0])],
    };
    let theirs = table(vec![counter(Cost::default()), Card::default()]);
    let me = Seat {
        hand: vec![0],
        ..pieces(&[0])
    };
    let it = Seat {
        hidden: 2,
        pool: vec![4, 38],
        ..seat(20.0)
    };
    let found = alone([&mine, &theirs], [&me, &it]);
    is(found.first[0], 1.0 - hits(4, 42, 2));
    is(found.first[1..].iter().sum(), 0.0); // (the piece is lost, and it was the last)
}

#[test]
fn what_a_card_costs_is_paid_with_what_it_asks_for() {
    // a big creature paid by seven helpers, two of them creatures at least; two creatures there and five cards in the graveyard
    let big = Card {
        cost: Cost {
            helpers: 7,
            creatures: 2,
            ..Cost::default()
        },
        body: Some(Body {
            power: 20.0,
            toughness: 8.0,
            haste: true,
            ..Body::default()
        }),
        stays: true,
        returns: true,
        ..Card::default()
    };
    let mine = table(vec![big, Card::default()]);
    let none = table(vec![]);
    let with = |creatures: usize, cards: usize, hand: Vec<u8>, yard: Vec<u8>| {
        let me = Seat {
            hand,
            graveyard: yard.into_iter().chain(vec![1; cards]).collect(),
            units: vec![unit(0.0, 1.0, false); creatures],
            ..seat(20.0)
        };
        raced([&mine, &none], [&me, &seat(20.0)], 0, Begins::Turn).first[0][0]
    };
    is(with(2, 5, vec![0], vec![]), 1.0);
    is(with(2, 4, vec![0], vec![]), 0.0);
    is(with(1, 9, vec![0], vec![]), 0.0);
    // the same from the graveyard, where it is no card to pay with
    is(with(2, 5, vec![], vec![0]), 1.0);
    is(with(2, 4, vec![], vec![0]), 0.0);
}

#[test]
fn who_plays_first_and_one_renewal_decide_a_close_race() {
    // I win at my third, fourth or fifth renewal 50, 30 and 20 times in 100, they 20, 40 and 40: each said given nobody has yet
    let (mine, theirs) = ([0.0, 0.0, 0.5, 0.6, 1.0], [0.0, 0.0, 0.2, 0.5, 1.0]);
    let slowed = [0.0, 0.0, 0.0, 0.2, 0.5, 1.0];
    let (one, two, left) = super::opened::in_turn(&mine, &theirs);
    is(one, 0.82);
    is(one + two + left, 1.0);
    is(super::opened::in_turn(&theirs, &mine).1, 0.52);
    // (a renewal taken from them is worth as much as playing first)
    is(super::opened::in_turn(&slowed, &mine).1, 0.82);
}
