//! The Rust side of the comparison with Python (`compare/run.py` runs it):
//! `net_dump <pair.json> <folder> <levels>`, levels among `small,cards,graph,net,walk`.
//!
//! It writes `<folder>/rs.<level>.tsv`, line for line what `compare/dump_python.py` writes to
//! `py.<level>.tsv`; `small` and `walk` answer the questions Python left in `ask.<level>.tsv`. One net in
//! memory, everything else goes line by line to the disk.

mod canon;

use canon::{
    Out, a_move, answer, arcs, crc, delta, exact, guard, guarded, marking, names, order_of,
    records, row, text,
};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::reader::{known_library_depth, marking_declared};
use deepdeck_net::cards::cast_profile::cast_profile;
use deepdeck_net::cards::game_pieces::{inline_tokens, named_tokens};
use deepdeck_net::cards::graph::build_effect_graph;
use deepdeck_net::cards::repeated_process::processes;
use deepdeck_net::moves::optimistic;
use deepdeck_net::net::NAMING;
use deepdeck_net::prune::Pruned;
use deepdeck_net::pynum;
use deepdeck_net::pyrandom::Random;
use deepdeck_net::relax::{HResult, Relaxation};
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Kind, Live, Map, Marking, PetriNet, Sym, expr, sym};
use std::sync::Arc;
use std::time::Instant;

/// One listed move in this many has its derived moves (payments, names, larger numbers) written.
const DERIVED: u32 = 17;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pair, folder, levels] = args.as_slice() else {
        eprintln!("net_dump <pair.json> <folder> <levels>");
        std::process::exit(2);
    };
    canon::quiet();
    let wants = |level: &str| levels.split(',').any(|l| l == level);
    let (a, b) = canon::decks(pair);
    let file = |level: &str| format!("{folder}/rs.{level}.tsv");
    if wants("small") {
        small(&format!("{folder}/ask.small.tsv"), Out::new(&file("small")));
    }
    if wants("cards") {
        cards(&a, &b, Out::new(&file("cards")));
    }
    if wants("graph") {
        graph(&a, &b, Out::new(&file("graph")));
    }
    if !wants("net") && !wants("walk") {
        return;
    }
    let started = Instant::now();
    let built = guarded(|| build_petri_net(&a, &b, false, 0, None, &Breath::default()));
    let seconds = started.elapsed().as_secs_f64();
    let net = match built {
        Ok(net) => Arc::new(net),
        Err(said) => {
            println!("rust: no net: {said}");
            for level in ["net", "walk"].into_iter().filter(|l| wants(l)) {
                Out::new(&file(level)).put(
                    "!",
                    "build",
                    &Ir::map([("raised", Ir::from(said.clone()))]),
                    0,
                );
            }
            return;
        }
    };
    println!(
        "rust: {} moves, {} places, {seconds:.1} s to build",
        net.transitions.len(),
        net.places.len()
    );
    if wants("net") {
        the_net(&net, Out::new(&file("net")));
    }
    if wants("walk") {
        walk(
            &net,
            &a,
            &format!("{folder}/ask.walk.tsv"),
            Out::new(&file("walk")),
        );
    }
    let (held, bytes) = deepdeck_net::sym::interned();
    println!(
        "rust: {held} names kept ({} KB), {} weights kept",
        bytes / 1024,
        expr::kept()
    );
}

fn small(asks: &str, mut out: Out) {
    for asked in records(asks) {
        let args = asked.value.items();
        let value = answer(|| small_one(args[0].text(), &args[1..]));
        out.put("S", &asked.key, &row([args[0].clone(), value]), 0);
    }
}

fn small_one(op: &str, args: &[Ir]) -> Ir {
    let whole = |i: usize| args[i].num().expect("a number") as i64;
    match op {
        "round" => pynum::round_to(exact(&args[0]), whole(1) as usize).into(),
        "roundInt" => pynum::round_int(exact(&args[0])).into(),
        "repr" => pynum::float_repr(exact(&args[0])).into(),
        "g" => pynum::fmt_g(exact(&args[0])).into(),
        "+g" => pynum::fmt_plus_g(exact(&args[0])).into(),
        "//" => pynum::floor_div(whole(0), whole(1)).into(),
        "%" => pynum::modulo(whole(0), whole(1)).into(),
        "//f" => pynum::floor_div_f(exact(&args[0]), exact(&args[1])).into(),
        "crc" => i64::from(pynum::crc32(args[0].text().as_bytes())).into(),
        "reprText" => pynum::str_repr(args[0].text()).into(),
        "json" => pynum::json_str(args[0].text()).into(),
        "random" => {
            let mut rng = if args[0].is_str() {
                Random::from_text(args[0].text())
            } else {
                Random::new(whole(0))
            };
            Ir::list(
                args[1]
                    .items()
                    .iter()
                    .map(|draw| drawn(&mut rng, draw.items())),
            )
        }
        other => panic!("no such function: {other}"),
    }
}

fn drawn(rng: &mut Random, draw: &[Ir]) -> Ir {
    let n = draw.get(1).and_then(Ir::num).unwrap_or(0.0) as i64;
    let items: Vec<i64> = (0..n).collect();
    match draw[0].text() {
        "random" => rng.random().into(),
        "bits" => format!("{}", rng.bits(n as u32)).into(),
        "below" => rng.below(n as usize).into(),
        "choice" => (*rng.choice(&items)).into(),
        "shuffle" => {
            let mut items = items;
            rng.shuffle(&mut items);
            Ir::list(items)
        }
        "sample" => Ir::list(rng.sample(&items, draw[2].num().expect("a size") as usize)),
        "weighted" => rng
            .weighted(&draw[1].items().iter().map(exact).collect::<Vec<f64>>())
            .into(),
        other => panic!("no such draw: {other}"),
    }
}

fn cards(a: &[Ir], b: &[Ir], mut out: Out) {
    let mut by_name: Map<String, &Ir> = Map::default();
    for card in a.iter().chain(b) {
        by_name.entry(card.get("name").py_str()).or_insert(card);
    }
    out.sorted(
        "C",
        by_name.into_iter().map(|(name, card)| {
            let rules = card.get("rules");
            let told = Ir::map([
                ("profile", answer(|| cast_profile(card))),
                (
                    "inline",
                    answer(|| {
                        Ir::list(
                            inline_tokens(rules)
                                .into_iter()
                                .map(|(d, who, token)| row([d, who, token])),
                        )
                    }),
                ),
                (
                    "named",
                    answer(|| {
                        Ir::list(
                            named_tokens(rules)
                                .into_iter()
                                .map(|(n, who)| row([Ir::Str(n), who])),
                        )
                    }),
                ),
                (
                    "processes",
                    answer(|| {
                        Ir::list(processes(card).into_iter().map(|(i, p)| row([i.into(), p])))
                    }),
                ),
                ("json", crc([rules.json(true)]).into()),
                ("repr", crc([rules.repr()]).into()),
            ]);
            (name, told)
        }),
    );
}

fn graph(a: &[Ir], b: &[Ir], mut out: Out) {
    let graph = match guarded(|| build_effect_graph(a, b)) {
        Ok(graph) => graph,
        Err(said) => return out.put("!", "graph", &Ir::map([("raised", Ir::from(said))]), 0),
    };
    let mut rows = Vec::new();
    for (name, part) in graph.entries() {
        if part.is_map() && !part.entries().is_empty() {
            rows.extend(
                part.entries()
                    .iter()
                    .map(|(key, v)| (format!("{name}|{key}"), v.clone())),
            );
        } else if part.is_list() && !part.items().is_empty() {
            rows.extend(part.items().iter().enumerate().map(|(i, v)| {
                let key = v.get("id");
                (
                    if key.is_null() {
                        format!("{name}|{i:06}")
                    } else {
                        format!("{name}|{}", key.py_str())
                    },
                    v.clone(),
                )
            }));
        } else {
            rows.push((name.to_string(), part.clone()));
        }
    }
    out.sorted("G", rows);
}

fn a_kind(info: &Kind, side: Sym, kind: Sym) -> Ir {
    let kept = |(key, v): &(Sym, Ir)| {
        !matches!(
            key.as_str(),
            "side" | "kind" | "colors" | "mayAttack" | "turnOf"
        ) && (v.truthy() || matches!(key.as_str(), "power" | "toughness"))
    };
    let mut held: Vec<(Sym, Ir)> = info
        .to_ir(side, kind)
        .entries()
        .iter()
        .filter(|entry| kept(entry))
        .cloned()
        .collect();
    if let Some(may) = info.may_attack {
        held.push((Sym::new("mayAttack"), may.into()));
    }
    if let Some(whose) = info.turn_of {
        held.push((Sym::new("turnOf"), whose.map_or("nobody".into(), Ir::Str)));
    }
    if let Some(colors) = &info.colors {
        held.push((Sym::new("colors"), names(colors.iter())));
    }
    Ir::map(held)
}

fn tables(net: &PetriNet) -> Vec<(String, Ir)> {
    let mut out: Vec<(String, Ir)> = vec![("players".into(), names(net.players.iter().copied()))];
    let two = |a: Sym, b: Sym| row([Ir::Str(a), Ir::Str(b)]);
    let mut put = |table: &str, key: String, value: Ir| out.push((format!("{table}|{key}"), value));
    for (place, (side, kind)) in net.pairs.iter() {
        put("pairs", place.to_string(), two(*side, *kind));
    }
    for (place, moves) in net.resolvers.iter().filter(|(_, held)| !held.is_empty()) {
        put("resolvers", place.to_string(), names(moves.iter().copied()));
    }
    for (side, held) in net
        .counter_grants
        .iter()
        .filter(|(_, held)| !held.is_empty())
    {
        put(
            "counterGrants",
            side.to_string(),
            Ir::list(held.iter().map(|(k, card)| two(*k, *card))),
        );
    }
    for ((side, name), gear) in &net.equipment {
        put(
            "equipment",
            format!("{side}|{name}"),
            Ir::map([
                ("power", Ir::from(gear.power)),
                ("toughness", gear.toughness.into()),
                ("hasty", gear.hasty.into()),
                ("keywords", names(gear.keywords.iter().copied())),
            ]),
        );
    }
    for ((side, name), (least, keywords)) in &net.poison_keywords {
        put(
            "poisonKeywords",
            format!("{side}|{name}"),
            row([(*least).into(), names(keywords.iter().copied())]),
        );
    }
    for (id, asks) in net.asks.iter().filter(|(_, held)| !held.is_empty()) {
        put(
            "asks",
            id.to_string(),
            Ir::list(asks.iter().map(|ask| {
                row([
                    Ir::list(ask.under.iter().map(|(l, op, r, must)| {
                        row([text(*l), op.text().into(), text(*r), (*must).into()])
                    })),
                    ask.amount.map_or(Ir::Null, text),
                    text(ask.times),
                ])
            })),
        );
    }
    for ((q, name), held) in net.arrivals.iter().filter(|(_, held)| !held.is_empty()) {
        put(
            "arrivals",
            format!("{q}|{name}"),
            Ir::list(
                held.iter()
                    .map(|(p, w, from)| row([Ir::Str(*p), text(*w), (*from).into()])),
            ),
        );
    }
    for ((to, from), held) in net.shields.iter().filter(|(_, held)| !held.is_empty()) {
        put(
            "shields",
            format!("{to}|{from}"),
            Ir::list(
                held.iter()
                    .map(|(p, combat)| row([Ir::Str(*p), (*combat).into()])),
            ),
        );
    }
    for (place, w) in &net.counted {
        put("counted", place.to_string(), text(*w));
    }
    for (place, n) in &net.counted_per {
        put("countedPer", place.to_string(), (*n).into());
    }
    for (i, (counted, kind, bonus, unit)) in net.count_unborn.iter().enumerate() {
        put(
            "countUnborn",
            format!("{i:06}"),
            row([
                Ir::Str(*counted),
                Ir::Str(*kind),
                Ir::Str(*bonus),
                (*unit).into(),
            ]),
        );
    }
    for (place, (side, game, cards)) in &net.cast_counts {
        let cards = cards.as_ref().map_or(Ir::Null, |held| {
            let mut held: Vec<Sym> = held.iter().copied().collect();
            held.sort_unstable();
            names(held)
        });
        put(
            "castCounts",
            place.to_string(),
            row([Ir::Str(*side), (*game).into(), cards]),
        );
    }
    for (place, (side, card)) in &net.fired_once {
        put("firedOnce", place.to_string(), two(*side, *card));
    }
    for (place, n) in &net.wished {
        put("wished", place.to_string(), (*n).into());
    }
    for (table, held) in [
        ("families", &net.families),
        ("unclassified", &net.unclassified),
    ] {
        for (key, n) in held {
            put(table, key.to_string(), (*n).into());
        }
    }
    for (name, parts) in &net.unread {
        put("unread", name.to_string(), names(parts.iter().copied()));
    }
    for id in &net.aimless {
        put("aimless", id.to_string(), true.into());
    }
    for (side, kind) in &net.builder_base_kinds {
        put("baseKinds", format!("{side}|{kind}"), true.into());
    }
    for (key, card) in net.cards.iter() {
        put(
            "cards",
            key.to_string(),
            Ir::map([
                ("presence", arcs(&card.presence)),
                ("power", card.power.into()),
                ("creature", card.creature.into()),
                ("land", card.land.into()),
                ("rules", card.rules.len().into()),
                (
                    "gated",
                    Ir::list(
                        card.gated
                            .iter()
                            .map(|(p, holds, held)| row([Ir::Str(*p), guard(holds), arcs(held)])),
                    ),
                ),
            ]),
        );
    }
    out
}

fn the_net(net: &PetriNet, mut out: Out) {
    out.sorted(
        "K",
        net.kinds
            .iter()
            .map(|((side, kind), info)| (format!("{side}|{kind}"), a_kind(info, *side, *kind))),
    );
    out.sorted("N", tables(net));
    let mut places: Vec<(usize, Sym)> = net.places.keys().copied().enumerate().collect();
    places.sort_by_key(|(_, id)| *id);
    for (rank, id) in places {
        let p = &net.places[&id];
        out.put(
            "P",
            &id,
            &Ir::map([
                ("kind", Ir::Str(p.kind)),
                ("side", p.side.into()),
                ("label", Ir::Str(p.label)),
                ("conserved", p.conserved.into()),
            ]),
            rank,
        );
    }
    let mut ids: Vec<(usize, Sym)> = net
        .transitions
        .iter()
        .map(|(id, _)| id)
        .enumerate()
        .collect();
    ids.sort_by_key(|(_, id)| *id);
    for (rank, id) in &ids {
        out.put("T", id, &a_move(net.transitions.at(*rank)), *rank);
    }
    for (rank, id) in &ids {
        let t = net.transitions.at(*rank);
        if !t.told("openNumber").truthy() && pynum::crc32(id.as_bytes()) % DERIVED != 0 {
            continue;
        }
        let mut made: Vec<(String, Ir)> = Vec::new();
        let told = guarded(|| {
            let mut made: Vec<_> = net
                .transitions
                .payments(t)
                .iter()
                .map(|x| (x.id.to_string(), a_move(x)))
                .collect();
            for named in t.told("names").items() {
                let id = sym!("{}{NAMING}{}", t.id, named.items()[0].py_str());
                made.extend(
                    net.transitions
                        .payment(id)
                        .map(|x| (x.id.to_string(), a_move(&x))),
                );
            }
            if let Some(numbers) = &net.transitions.numbers {
                made.extend(
                    numbers
                        .larger(t)
                        .take(2)
                        .map(|x| (x.id.to_string(), a_move(&x))),
                );
            }
            made.extend(optimistic(net, t).map(|x| ("~optimistic".to_owned(), a_move(&x))));
            made
        });
        match told {
            Ok(rows) => made.extend(rows),
            Err(said) => made.push(("!".into(), Ir::map([("raised", Ir::from(said))]))),
        }
        for (i, (name, value)) in made.into_iter().enumerate() {
            out.put(
                "V",
                &format!("{id} >{i:02}"),
                &Ir::map([("id", name.into()), ("move", value)]),
                0,
            );
        }
    }
}

fn read(found: &HResult) -> Ir {
    Ir::map([
        ("h", Ir::from(found.h)),
        ("hmax", found.hmax.into()),
        ("actions", found.actions.into()),
        ("passes", found.passes.into()),
        (
            "plan",
            Ir::list(
                found
                    .plan
                    .iter()
                    .map(|(id, n)| row([Ir::Str(*id), (*n).into()])),
            ),
        ),
        ("cards", names(found.relevant_cards.iter().copied())),
        ("layers", found.layers.into()),
        ("jumps", found.jumps.into()),
        // Python's words are the names of the variants
        (
            "capped",
            found
                .capped
                .map_or(String::new(), |why| format!("{why:?}").to_lowercase())
                .as_str()
                .into(),
        ),
    ])
}

fn walk(net: &Arc<PetriNet>, deck: &[Ir], asks: &str, mut out: Out) {
    let first = Live::new(net.clone());
    let mut relaxed: Map<Sym, Relaxation> = Map::default();
    let mut pruned: Option<Pruned> = None;
    let decks: Map<Sym, Vec<Ir>> = [(Sym::new("me"), deck.to_vec())].into_iter().collect();
    let mut declared = PetriNet::clone(net); // (as in Python, a decision's unlisted permanents stay declared)
    for asked in records(asks) {
        let live = first.fork(); // (a panic leaves its scratch dirty)
        if asked.kind == "D" {
            let decision = &asked.value;
            let mut told = vec![(
                "depth",
                answer(|| (known_library_depth(decision.get("observation")) as i64).into()),
            )];
            match guarded(|| marking_declared(&mut declared, decision, Some(&decks))) {
                Ok(m) => told.extend([
                    ("marking", delta(&Marking::new(), &m)),
                    ("order", order_of(&m)),
                ]),
                Err(said) => told.push(("raised", said.into())),
            }
            out.put("D", &asked.key, &Ir::map(told), 0);
            continue;
        }
        if asked.kind != "W" {
            continue; // (a question for the readers)
        }
        let m = marking(asked.value.get("m"));
        let mut told = vec![
            (
                "enabled",
                answer(|| names(live.enabled_transitions(&m).iter().map(|t| t.id))),
            ),
            (
                "settle",
                answer(|| {
                    let after = live.settle(&m);
                    row([delta(&m, &after), order_of(&after)])
                }),
            ),
            (
                "held",
                answer(|| {
                    let after = live.resolve_held(&m);
                    row([delta(&m, &after), order_of(&after)])
                }),
            ),
        ];
        if let Some(pick) = asked.value.get("pick").sym() {
            told.push((
                "fire",
                answer(|| match live.try_fire(&m, &net.transitions.need(pick)) {
                    Some(after) => row([Ir::Str(pick), delta(&m, &after), order_of(&after)]),
                    None => row([Ir::Str(pick), "not enabled".into()]),
                }),
            ));
        }
        if asked.value.get("slow").truthy() {
            // the net's own path, move by move, against the kernel's
            told.push((
                "slow",
                answer(|| {
                    net.transitions
                        .values()
                        .filter(|t| {
                            let ready = net.enabled(&m, t);
                            ready != live.enabled(&m, t)
                                || ready
                                    && delta(&Marking::new(), &net.fire(&m, t))
                                        != delta(&Marking::new(), &live.fire(&m, t))
                        })
                        .count()
                        .into()
                }),
            ));
        }
        if asked.value.get("prune").truthy() {
            pruned = guarded(|| Pruned::new(net, [&m], true)).ok();
            told.push((
                "prune",
                pruned.as_ref().map_or("raised".into(), |p| {
                    let mut kept: Vec<Sym> = p.net.transitions.ids();
                    kept.sort_unstable();
                    row([p.dropped.into(), crc(kept).into()])
                }),
            ));
        }
        told.push((
            "covers",
            answer(|| pruned.as_ref().is_some_and(|p| p.covers(&m)).into()),
        ));
        if asked.value.get("relax").truthy() {
            for q in ["me", "opponent"].map(Sym::new) {
                let relaxation = relaxed
                    .entry(q)
                    .or_insert_with(|| Relaxation::new(net.clone(), q, true));
                told.push((
                    if q == *"me" { "relax" } else { "relaxTheirs" },
                    answer(|| read(&relaxation.evaluate(&m, true))),
                ));
            }
            let pumps: Vec<(Sym, Vec<Sym>, Vec<Sym>)> = asked
                .value
                .get("pumps")
                .items()
                .iter()
                .map(|p| {
                    let all = |v: &Ir| v.items().iter().filter_map(Ir::sym).collect();
                    (
                        p.items()[0].sym().expect("an id"),
                        all(&p.items()[1]),
                        all(&p.items()[2]),
                    )
                })
                .collect();
            if !pumps.is_empty() {
                let mine = &mut relaxed[&Sym::new("me")];
                mine.set_pumps(pumps);
                told.push(("relaxPumped", answer(|| read(&mine.evaluate(&m, true)))));
                mine.set_pumps([]);
            }
        }
        out.put("W", &asked.key, &Ir::map(told), 0);
    }
}
