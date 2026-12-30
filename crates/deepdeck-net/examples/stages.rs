//! Temporary: what each stage of the build takes on four lists of well-known public cards, and the print of the net made.
use deepdeck_net::Ir;
use deepdeck_net::build::builder::{TIMES, build_petri_net};
use deepdeck_net::stop::{Breath, catching};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::time::Instant;

fn main() {
    let lists = Ir::parse(include_str!("stages.json")).expect("JSON");
    for (mine, theirs) in [
        ("blue tempo", "white creatures"),
        ("white creatures", "blue tempo"),
        ("locus ramp", "green toolbox"),
        ("green toolbox", "locus ramp"),
    ] {
        let started = Instant::now();
        let made = catching(|| {
            build_petri_net(
                lists.get(mine).items(),
                lists.get(theirs).items(),
                false,
                0,
                Some(400_000),
                &Breath::default(),
            )
        });
        let took = started.elapsed().as_secs_f64();
        let mut by: BTreeMap<&str, (f64, i64, u32)> = BTreeMap::new();
        let mut last = 0;
        for (name, ms, moves) in TIMES.take() {
            if name == "-- pass" {
                println!("PASS|{mine} / {theirs}|{moves} moves");
                last = 0;
                continue;
            }
            let held = by.entry(name).or_default();
            *held = (held.0 + ms, held.1 + moves as i64 - last, held.2 + 1);
            last = moves as i64;
        }
        let Ok(net) = made else {
            println!("NET|{mine} / {theirs}|too large|{took:.1} s");
            continue;
        };
        let mut print = std::hash::DefaultHasher::new();
        net.to_ir().json(false).hash(&mut print);
        println!(
            "NET|{mine} / {theirs}|{} moves|{} places|{} kinds|{took:.1} s|print {:016x}",
            net.transitions.len(),
            net.places.len(),
            net.kinds.len(),
            print.finish()
        );
        let mut by: Vec<_> = by.into_iter().collect();
        by.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        let all: f64 = by.iter().map(|(_, (ms, ..))| ms).sum();
        println!("TIMED|{all:.0} ms");
        for (name, (ms, grew, calls)) in by.iter().take(45) {
            println!("STAGE|{name}|{ms:.0} ms|{grew:+} moves|{calls} calls");
        }
    }
}
