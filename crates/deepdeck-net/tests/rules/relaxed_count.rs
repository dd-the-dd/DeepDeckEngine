use super::*;
use deepdeck_net::build::turn::{add_control_net, rules_net};
use deepdeck_net::relax::{Capped, FIRES_CAP, HResult, Reach, Relaxation};
use deepdeck_net::{Guard, constant};

/// Each token of a step gives a thousand of the next; the last step's `asked` tokens win.
fn growing(steps: usize, asked: f64) -> HResult {
    let me = Some(Sym::new("me"));
    let mut net = rules_net(&["me".into(), "you".into()], None, false);
    for i in 0..=steps {
        net.place(sym!("step{i}"), "rule", me);
    }
    for i in 0..steps {
        net.add(Transition {
            inputs: vec![(sym!("step{i}"), constant(1.0))],
            outputs: vec![(sym!("step{}", i + 1), constant(1000.0))],
            ..Transition::new(sym!("grow{i}"), "activate", me, None, "")
        });
    }
    net.add(Transition {
        inputs: vec![(sym!("step{steps}"), constant(asked))],
        outputs: vec![(sym!("lifeLost:you"), constant(20.0))],
        ..Transition::new("win", "activate", me, None, "")
    });
    add_control_net(&mut net);
    let marking = put!(initial(&net, "me", "main1"); "step0" => 1);
    Relaxation::new(Arc::new(net), "me".into(), true).evaluate(&marking, true)
}

#[test]
fn counts_that_fit_are_exact() {
    let result = growing(4, 1e9);
    assert_eq!(
        ["grow3", "grow2", "grow0"].map(|t| result.plan[&Sym::new(t)]),
        [1_000_000, 1_000, 1]
    );
    assert!(result.capped.is_none());
    assert_eq!(result.h, result.plan.values().sum::<i64>() as f64);
}

#[test]
fn counts_past_the_cap_stay_there_and_say_so() {
    let result = growing(9, 1e26);
    assert_eq!(
        (result.plan[&Sym::new("grow8")], result.h),
        (FIRES_CAP, FIRES_CAP as f64)
    ); // 1e23 firings asked
    assert!(result.plan.values().all(|n| (1..=FIRES_CAP).contains(n)));
    assert!(matches!(result.capped, Some(Capped::Fires)));
    assert!(result.actions >= 0.0 && result.passes >= 0.0);
}

/// What the Python version answered: h, the last layer, and the firings of the first step to the last.
#[test]
fn the_same_counts_as_the_python_on_six_sizes() {
    const CAP: i64 = 9_007_199_254_740_992;
    let cases: [(usize, f64, i64, f64, &[i64]); 6] = [
        (4, 1e9, 1_001_005, 7.0, &[1, 1, 1_000, 1_000_000]),
        (
            5,
            1e15,
            1_001_001_001_004,
            8.0,
            &[1, 1_000, 1_000_000, 1_000_000_000, 1_000_000_000_000],
        ),
        (
            6,
            9e15,
            9_009_009_009_013,
            9.0,
            &[1, 9, 9_000, 9_000_000, 9_000_000_000, 9_000_000_000_000],
        ),
        (
            6,
            1e17,
            100_100_100_100_104,
            9.0,
            &[
                1,
                100,
                100_000,
                100_000_000,
                100_000_000_000,
                100_000_000_000_000,
            ],
        ),
        (
            7,
            1e19,
            CAP,
            10.0,
            &[
                1,
                10,
                9_008,
                9_007_200,
                9_007_199_255,
                9_007_199_254_741,
                CAP,
            ],
        ),
        (
            9,
            1e26,
            CAP,
            12.0,
            &[
                1,
                1,
                1,
                10,
                9_008,
                9_007_200,
                9_007_199_255,
                9_007_199_254_741,
                CAP,
            ],
        ),
    ];
    for (steps, asked, h, hmax, firings) in cases {
        let result = growing(steps, asked);
        assert_eq!(
            (result.h, result.hmax, result.actions, result.passes),
            (h as f64, hmax, h as f64, 0.0),
            "{asked}"
        );
        let grown: Vec<i64> = (0..steps).map(|i| result.plan[&sym!("grow{i}")]).collect();
        assert_eq!(grown, firings, "{asked}");
        assert_eq!((result.plan.len(), result.jumps), (steps + 3, 0));
        assert_eq!(matches!(result.capped, Some(Capped::Fires)), h == CAP);
    }
}

/// Two moves: one spends the card, and the other, which wins, is only possible with none left.
fn emptied(spends: bool) -> [HResult; 2] {
    let me = Some(Sym::new("me"));
    let mut net = rules_net(&["me".into(), "you".into()], None, false);
    for place in ["card", "open"] {
        net.place(Sym::new(place), "rule", me);
    }
    if spends {
        net.add(Transition {
            inputs: vec![("card".into(), constant(1.0))],
            ..Transition::new("spend", "activate", me, None, "")
        });
    }
    net.add(Transition {
        inputs: vec![("open".into(), constant(1.0))],
        guards: vec![Guard::le("card", constant(0.0))],
        outputs: vec![("lifeLost:you".into(), constant(20.0))],
        ..Transition::new("win", "activate", me, None, "")
    });
    add_control_net(&mut net);
    let marking = put!(initial(&net, "me", "main1"); "card" => 1, "open" => 1);
    let net = Arc::new(net);
    let reach = Reach {
        made: &|t| !t.is("pass"),
        beyond: &|_| false,
        withheld: &|_, _| false,
    };
    [
        Relaxation::new(net.clone(), "me".into(), true),
        Relaxation::reach(net, "me".into(), reach),
    ]
    .map(|relaxation| relaxation.evaluate(&marking, false))
}

#[test]
fn what_is_out_of_reach_is_so_in_any_order() {
    let [guide, proof] = emptied(true);
    let won = Sym::new("win");
    assert!(!guide.plan.contains_key(&won)); // (a guide, that reads the card as staying there)
    assert!(proof.plan.contains_key(&won));
    let [_, proof] = emptied(false);
    assert!(proof.h.is_infinite() && proof.capped.is_none());
}

/// What a move leaves unsaid counts as the goal, once that move can be made; a move left out never is.
#[test]
fn what_the_net_leaves_unsaid_is_no_proof() {
    let me = Some(Sym::new("me"));
    let mut net = rules_net(&["me".into(), "you".into()], None, false);
    net.place(Sym::new("card"), "rule", me);
    net.add(Transition {
        inputs: vec![("card".into(), constant(1.0))],
        ..Transition::new("ask", "activate", me, None, "")
    });
    add_control_net(&mut net);
    let net = Arc::new(net);
    let empty = initial(&net, "me", "main1");
    let held = put!(empty.clone(); "card" => 1);
    let reached = |made: bool, marking: &Marking| {
        let reach = Reach {
            made: &|t| made && !t.is("pass"),
            beyond: &|t| t.id == Sym::new("ask"),
            withheld: &|_, _| false,
        };
        let relaxation = Relaxation::reach(net.clone(), "me".into(), reach);
        relaxation.evaluate(marking, false).h.is_finite()
    };
    assert!(reached(true, &held));
    assert!(!reached(true, &empty));
    assert!(!reached(false, &held));
}

/// A card that never comes is not there to be played.
#[test]
fn what_never_comes_reaches_nothing() {
    let me = Some(Sym::new("me"));
    let mut net = rules_net(&["me".into(), "you".into()], None, false);
    for place in ["asked", "card"] {
        net.place(Sym::new(place), "rule", me);
    }
    net.add(Transition {
        inputs: vec![("asked".into(), constant(1.0))],
        outputs: vec![("card".into(), constant(1.0))],
        ..Transition::new("take", "activate", me, None, "")
    });
    net.add(Transition {
        inputs: vec![("card".into(), constant(1.0))],
        outputs: vec![("lifeLost:you".into(), constant(20.0))],
        ..Transition::new("win", "activate", me, None, "")
    });
    add_control_net(&mut net);
    let net = Arc::new(net);
    let asked = put!(initial(&net, "me", "main1"); "asked" => 1);
    for held in [false, true] {
        let reach = Reach {
            made: &|t| !t.is("pass"),
            beyond: &|_| false,
            withheld: &|_, p| held && p == Sym::new("card"),
        };
        let relaxation = Relaxation::reach(net.clone(), "me".into(), reach);
        let read = relaxation.evaluate(&asked, false);
        assert_eq!(read.h.is_infinite(), held);
    }
}
