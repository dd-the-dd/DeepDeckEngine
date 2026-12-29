use super::*;
use deepdeck_net::build::turn::{add_control_net, rules_net};
use deepdeck_net::constant;
use deepdeck_net::relax::{Capped, FIRES_CAP, HResult, Relaxation};

/// Each token of a step gives a thousand of the next; the last step's `asked` tokens win.
fn growing(steps: usize, asked: f64) -> HResult {
    let me = Some(Sym::new("me"));
    let mut net = rules_net(&["me".into(), "you".into()], None, false);
    for i in 0..=steps {
        net.place(sym!("step{i}"), "rule", me);
    }
    for i in 0..steps {
        net.add(Transition {
            inputs: vec![(sym!("step{i}"), constant(1.0))], outputs: vec![(sym!("step{}", i + 1), constant(1000.0))],
            ..Transition::new(sym!("grow{i}"), "activate", me, None, "")
        });
    }
    net.add(Transition {
        inputs: vec![(sym!("step{steps}"), constant(asked))], outputs: vec![(sym!("lifeLost:you"), constant(20.0))],
        ..Transition::new("win", "activate", me, None, "")
    });
    add_control_net(&mut net);
    let marking = put!(initial(&net, "me", "main1"); "step0" => 1);
    Relaxation::new(Arc::new(net), "me".into(), true).evaluate(&marking, true)
}

#[test]
fn counts_that_fit_are_exact() {
    let result = growing(4, 1e9);
    assert_eq!(["grow3", "grow2", "grow0"].map(|t| result.plan[&Sym::new(t)]), [1_000_000, 1_000, 1]);
    assert!(result.capped.is_none());
    assert_eq!(result.h, result.plan.values().sum::<i64>() as f64);
}

#[test]
fn counts_past_the_cap_stay_there_and_say_so() {
    let result = growing(9, 1e26);
    assert_eq!((result.plan[&Sym::new("grow8")], result.h), (FIRES_CAP, FIRES_CAP as f64)); // 1e23 firings asked
    assert!(result.plan.values().all(|n| (1..=FIRES_CAP).contains(n)));
    assert!(matches!(result.capped, Some(Capped::Fires)));
    assert!(result.actions >= 0.0 && result.passes >= 0.0);
}
