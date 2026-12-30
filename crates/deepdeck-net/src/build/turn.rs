//! Port of `petri_turn.py`: the turn structure and the end of the game, the rules net no card changes.
//! Not used by v5, not ported: `initial_marking`.

use super::combat_moves::{
    FIRST_STRIKE_PASS, add_combat, block_requirements, combat_pass_arcs, first_strikers_in_combat,
    lasting_counters, one, rest_of, tok,
};
use super::copied_spells::NEXT_COPIED;
use super::event_counts::CAST_FROM_HAND;
use crate::net::BIG_GUARD;
use crate::zones::{
    COLORS, IDLE_ZONES, SORCERY_STEPS, STEPS, instant_window, is_priority_step, phase_place,
    sorcery_window,
};
use crate::{
    Expr, Family, Guard, Map, Marking, PetriNet, Sym, Transition, constant, least, lin, sym, unless,
};

pub const POISON: f64 = 10.0;

/// `add_player_places`: rule parameters and counters of one player.
pub fn add_player_places(net: &mut PetriNet, player: Sym) {
    let places: [(&str, &str, bool); 34] = [
        ("landDrops", "rule", true),
        ("extraLand", "permission", false),
        ("handLimit", "rule", false),
        ("noMaxHand", "permission", false),
        ("attacks", "rule", true),
        ("drawReq", "rule", true),
        ("hand", "zone", true),
        ("lib", "zone", true),
        ("gy", "zone", true),
        ("exile", "zone", true),
        ("lands", "zone", true),
        ("creatures", "zone", true),
        ("artifacts", "zone", true),
        ("perms", "zone", true),
        ("leftThisTurn", "counter", false),
        ("creaturesDied", "counter", false),
        ("powerEot", "clock", true),
        ("anthem", "clock", false),
        ("unblockedHits", "combat", true),
        ("storm", "counter", false),
        ("counters", "counter", true),
        ("lifeLost", "counter", false),
        ("lifeGained", "counter", false),
        ("startLife", "rule", false),
        ("poison", "counter", false),
        ("libOut", "counter", false),
        ("discarded", "counter", false),
        ("libSeen", "rule", false),
        ("libSize", "rule", false),
        ("wins", "counter", false),
        ("Alive", "victory", true),
        ("Lost", "victory", false),
        ("Victory", "victory", false),
        ("mana", "mana", true),
    ];
    for (place, kind, conserved) in places {
        net.place_as(sym!("{place}:{player}"), kind, Some(player), "", conserved);
    }
    net.place_as(sorcery_window(&player), "window", Some(player), "", false);
    net.place_as(instant_window(&player), "window", Some(player), "", false);
    for color in COLORS.chars() {
        net.place(sym!("mana:{player}:{color}"), "mana", Some(player));
    }
    for step in STEPS {
        net.place(phase_place(&player, step), "phase", Some(player));
    }
}

/// `add_control_net`: one phase token runs through every player's steps.
pub fn add_control_net(net: &mut PetriNet) {
    add_combat(net);
    let cycle: Vec<(Sym, Sym)> = net
        .players
        .iter()
        .flat_map(|p| STEPS.iter().map(|s| (*p, Sym::new(s))))
        .collect();
    let early = first_strikers_in_combat(net);
    for (index, &(player, step)) in cycle.iter().enumerate() {
        let (nxt_player, nxt_step) = cycle[(index + 1) % cycle.len()];
        if step != "declareBlockers" {
            let t = step_pass(
                net,
                player,
                step,
                nxt_player,
                nxt_step,
                sym!("pass:{player}:{step}"),
            );
            net.add(t);
            continue;
        }
        let mut direct = step_pass(
            net,
            player,
            step,
            player,
            "combatDamage".into(),
            sym!("pass:{player}:{step}"),
        );
        if let Some((anchor, others)) = early.split_first() {
            // some first or double striker in combat (their count >= 1), or none (<= 0)
            let rest =
                |base: f64| lin(base, others.iter().map(|place| (-1.0, *place, false)), -1e9);
            let mut first = step_pass(
                net,
                player,
                step,
                nxt_player,
                nxt_step,
                sym!("pass:{player}:{step}{FIRST_STRIKE_PASS}"),
            );
            first
                .guards
                .push(Guard::ge(*anchor, rest(1.0)).family(Family::Order));
            direct
                .guards
                .push(Guard::le(*anchor, rest(0.0)).family(Family::Order));
            net.add(direct);
            net.add(first);
        } else {
            net.add(direct);
        }
    }
    lasting_counters(net);
}

/// Is this the place of what an effect lets happen, or forbids, until then (`lasting:side:kind:until:…`)?
fn lasts_until(place: Sym, until: &str) -> bool {
    place.as_str().split(':').nth(3) == Some(until)
}

/// The permanents that were creatures until `player`'s next turn (`animations`) are none as it begins, before they untap (CR
/// 502.1). The places they leave.
fn no_longer_animated(net: &PetriNet, t: &mut Transition, player: Sym) -> Vec<Sym> {
    let mut left = vec![];
    for ((side, kind), info) in net.kinds.iter() {
        let Some(base) = info.base.filter(|_| info.until == Some(player)) else {
            continue;
        };
        let zones = ["bf", "tapped", "new"].map(|zone| sym!("{zone}:{side}:{kind}"));
        for (zone, place) in ["bf", "tapped", "new"].into_iter().zip(zones) {
            let stays = zone == "tapped" && *side != player;
            let to = if stays { "tapped" } else { "bf" };
            t.transfers.push((place, sym!("{to}:{side}:{base}")));
        }
        let gone = lin(0.0, zones.map(|place| (1.0, place, false)), 0.0);
        t.inputs.push((sym!("creatures:{side}"), gone));
        left.extend(zones);
    }
    left
}

/// `_step_pass`: the pass of `player`'s `step` into `nxt_player`'s `nxt_step` with its arcs.
pub fn step_pass(
    net: &mut PetriNet,
    player: Sym,
    step: Sym,
    nxt_player: Sym,
    nxt_step: Sym,
    tid: Sym,
) -> Transition {
    let players = net.players.clone();
    let mut t = Transition::new(
        tid,
        "pass",
        Some(player),
        None,
        sym!("pass {player} {step} -> {nxt_player} {nxt_step}"),
    );
    t.inputs.push((phase_place(&player, &step), one()));
    t.outputs.push((phase_place(&nxt_player, &nxt_step), one()));
    fn starting(net: &PetriNet, prefixes: &[&str]) -> Vec<Sym> {
        net.places
            .keys()
            .copied()
            .filter(|p| prefixes.iter().any(|x| p.starts_with(x)))
            .collect()
    }
    // mana empties at the end of each step
    t.resets.extend(players.iter().map(|q| sym!("mana:{q}")));
    t.resets.extend(
        players
            .iter()
            .flat_map(|q| COLORS.chars().map(move |c| sym!("mana:{q}:{c}"))),
    );
    // windows: sorcery speed in the active player's main phases, instant speed with priority
    if SORCERY_STEPS.contains(&step.as_str()) {
        t.inputs.push((sorcery_window(&player), one()));
    }
    if SORCERY_STEPS.contains(&nxt_step.as_str()) {
        t.outputs.push((sorcery_window(&nxt_player), one()));
    }
    if is_priority_step(&step) && !is_priority_step(&nxt_step) {
        t.inputs
            .extend(players.iter().map(|q| (instant_window(q), one())));
    }
    if !is_priority_step(&step) && is_priority_step(&nxt_step) {
        t.outputs
            .extend(players.iter().map(|q| (instant_window(q), one())));
    }
    if nxt_step == "untap" {
        // turn start: land drops back to 1 + extra-land permissions, one attack
        let p = nxt_player;
        t.resets.push(sym!("landDrops:{p}"));
        t.resets
            .extend(players.iter().map(|q| sym!("attacked:{q}"))); // "this turn" counts start again
        t.resets
            .extend(players.iter().map(|q| sym!("leftThisTurn:{q}")));
        t.resets
            .extend(starting(net, &[&format!("playableNext:{p}:")])); // their last turn (`play_exiled`)
        // "until your next turn": no longer playable (`filtered_exiles`)
        for soon in starting(net, &[&format!("playableSoon:{p}:")]) {
            let [now, next] = ["playable:", "playableNext:"]
                .map(|zone| Sym::new(&soon.replacen("playableSoon:", zone, 1)));
            t.inputs
                .push((now, least(least(tok(now), tok(next)), tok(soon))));
            t.resets.push(soon);
        }
        let lasting = starting(net, &[&format!("lasting:{p}:")]); // "until your next turn" (`lasting_statics`)
        t.resets
            .extend(lasting.into_iter().filter(|p| lasts_until(*p, "next")));
        t.resets
            .extend(players.iter().map(|q| sym!("creaturesDied:{q}")));
        t.resets
            .extend(starting(net, &["counteredSpells:", CAST_FROM_HAND]));
        let counts = ["creaturesLeft", "drawnThisTurn", "damaged", "gyArrived"];
        t.resets.extend(
            std::iter::once(sym!("exiledThisTurn"))
                .chain(
                    counts
                        .iter()
                        .flat_map(|c| players.iter().map(move |q| sym!("{c}:{q}"))),
                )
                .filter(|place| net.has(*place)),
        );
        for q in &players {
            // the life gained and the cards discarded so far, as `lostAtTurn` for the life lost
            for (start, total) in [
                ("gainedAtTurn", "lifeGained"),
                ("discardedAtTurn", "discarded"),
            ] {
                let start = sym!("{start}:{q}");
                if net.has(start) {
                    t.resets.push(start);
                    t.outputs.push((start, tok(sym!("{total}:{q}"))));
                }
            }
        }
        t.resets.extend(starting(net, &["fired:"])); // "once each turn" triggers
        super::speed::speed_of_the_turn(net, &mut t, p);
        // the life each player has lost so far: "life lost this turn" counts from here
        t.resets
            .extend(players.iter().map(|q| sym!("lostAtTurn:{q}")));
        t.outputs.extend(
            players
                .iter()
                .map(|q| (sym!("lostAtTurn:{q}"), tok(sym!("lifeLost:{q}")))),
        );
        t.outputs.push((
            sym!("landDrops:{p}"),
            lin(1.0, [(1.0, sym!("extraLand:{p}"), false)], 0.0),
        ));
        let over = no_longer_animated(net, &mut t, p);
        let (tapped, new) = (format!("tapped:{p}:"), format!("new:{p}:"));
        let (once, fresh) = (format!("once:{p}:"), format!("fresh:{p}:"));
        for place in net.places.keys().copied() {
            if over.contains(&place) {
                continue;
            }
            if place.starts_with(&tapped) || place.starts_with(&new) {
                t.transfers.push((place, sym!("bf:{p}:{}", rest_of(place))));
            } else if place.starts_with(&once) {
                t.resets.push(place);
                t.outputs.push((place, one()));
            } else if place.starts_with(&fresh) {
                t.resets.push(place); // its lands entered before this turn (`animated_variants`)
            }
        }
    }
    if nxt_step == "declareBlockers" {
        // summoning sickness keeps a creature from attacking and from {T}, not from blocking (CR 302.6)
        for q in players.iter().filter(|q| **q != nxt_player) {
            t.transfers.extend(
                starting(net, &[&format!("new:{q}:")])
                    .into_iter()
                    .map(|p| (p, sym!("bf:{q}:{}", rest_of(p)))),
            );
        }
    }
    if nxt_step == "draw" {
        t.outputs.push((sym!("drawReq:{nxt_player}"), one()));
    }
    if step == "cleanup" {
        // discard down to the hand limit (no limit with the permission), end of turn
        let hand = sym!("hand:{player}");
        let excess = unless(
            sym!("noMaxHand:{player}"),
            lin(
                0.0,
                [
                    (1.0, hand, false),
                    (-1.0, sym!("handLimit:{player}"), false),
                ],
                0.0,
            ),
        );
        t.inputs.push((hand, excess));
        t.outputs.push((sym!("gy:{player}"), excess));
        // the cards that may no longer be played from exile (`play_exiled`)
        t.inputs
            .extend(starting(net, &["playable:"]).into_iter().map(|place| {
                let next = Sym::new(&place.replacen("playable:", "playableNext:", 1));
                (
                    place,
                    lin(0.0, [(1.0, place, false), (-1.0, next, false)], 0.0),
                )
            }));
        t.resets
            .extend(players.iter().map(|q| sym!("powerEot:{q}")));
        t.resets.extend(players.iter().map(|q| sym!("storm:{q}")));
        t.resets.extend(
            net.cast_counts
                .iter()
                .filter(|(_, (_, game, _))| !game)
                .map(|(place, _)| *place),
        );
        // damage wears off, like the mana pool
        for zones in [["dmg", "dmgEach"], ["boostEot", "toughEot"]] {
            t.resets.extend(
                net.kinds
                    .keys()
                    .flat_map(|(side, kind)| zones.map(|zone| sym!("{zone}:{side}:{kind}"))),
            );
        }
        t.resets
            .extend(starting(net, &["shield:", "flash:", "mayCast:"])); // regeneration shields, casts given from the graveyard
        // what a team, or a creature, has until end of turn (`read_flags`)
        t.resets.extend(starting(net, &["team:", "indestEot:"]));
        t.resets.extend(starting(
            net,
            &[
                "untapLands:",
                "granted:",
                "equipped:",
                "installed:",
                NEXT_COPIED,
                "gyExileEot:",
                "stays:",
            ],
        ));
        let lasting = starting(net, &["lasting:"]); // "this turn" (`lasting_statics`)
        t.resets
            .extend(lasting.into_iter().filter(|p| lasts_until(*p, "turn")));
        // a keyword granted until end of turn ends: the creature is its base kind again
        for ((side, kind), info) in net.kinds.iter() {
            if info.until.is_some() {
                continue; // (until that player's next turn: `no_longer_animated`)
            }
            if let Some(base) = info.base.filter(|b| !b.is_empty()) {
                // (a permanent that was a creature is no summoning-sick one: it is ready again)
                t.transfers.extend(["bf", "tapped", "new"].map(|zone| {
                    let to = if zone == "new" && info.animated {
                        "bf"
                    } else {
                        zone
                    };
                    (sym!("{zone}:{side}:{kind}"), sym!("{to}:{side}:{base}"))
                }));
            }
            if info.animated {
                // and it is no creature any more
                t.inputs.push((
                    sym!("creatures:{side}"),
                    lin(
                        0.0,
                        ["bf", "tapped", "new"]
                            .map(|zone| (1.0, sym!("{zone}:{side}:{kind}"), false)),
                        0.0,
                    ),
                ));
            }
        }
    }
    if step == "declareBlockers" {
        t.guards.extend(block_requirements(net, player));
    }
    combat_pass_arcs(net, &mut t, player, step, nxt_step);
    let (every, whose) = (
        format!("step:{nxt_step}"),
        format!("step:{nxt_step}@{nxt_player}"),
    );
    for q in &players {
        let prefix = format!("trig:{q}:");
        for (event_place, held) in net.places.iter().filter(|(p, _)| p.starts_with(&prefix)) {
            let heard = held.label;
            if heard != *every.as_str() && heard != *whose.as_str() {
                continue;
            }
            let mut parts = event_place.as_str().split(':').skip(1);
            let owner = parts.next().unwrap_or_default();
            if nxt_player == *owner || heard == *whose.as_str() {
                let card = parts.next().unwrap_or_default();
                // tapped or just arrived, it triggers too (CR 603.2)
                let there = IDLE_ZONES
                    .iter()
                    .map(|z| (z, sym!("{z}:{owner}:{card}")))
                    .filter(|(z, place)| **z == "bf" || net.has(*place))
                    .map(|(_, place)| (1.0, place, false));
                t.outputs.push((*event_place, lin(0.0, there, 0.0)));
            }
        }
    }
    t
}

/// `_life_payable`: a cost that pays life is paid only with that much life (CR 119.4).
pub fn life_payable(side: Sym, amounts: &[Expr]) -> Vec<Guard> {
    let paid: Vec<_> = amounts.iter().filter_map(|a| a.as_lin()).collect();
    if paid.is_empty() {
        return vec![];
    }
    let total = paid.iter().fold(0.0, |sum, a| sum + a.constant);
    let terms = paid
        .iter()
        .flat_map(|a| a.terms.iter().map(|t| (-t.coef, t.place, t.harmful)));
    let life = [
        (1.0, sym!("startLife:{side}"), false),
        (1.0, sym!("lifeGained:{side}"), false),
    ];
    vec![Guard::le(
        sym!("lifeLost:{side}"),
        lin(-total, life.into_iter().chain(terms), -BIG_GUARD),
    )]
}

/// `add_draws`: a draw spends a draw request and a card of the library.
pub fn add_draws(net: &mut PetriNet, libraries: Option<&Map<Sym, Map<Sym, i64>>>) {
    for player in net.players.clone() {
        let common_in = [
            (sym!("drawReq:{player}"), one()),
            (sym!("lib:{player}"), one()),
        ];
        let common_out = [
            (sym!("hand:{player}"), one()),
            (sym!("libOut:{player}"), one()),
        ];
        let mut names: Vec<Sym> = libraries
            .and_then(|l| l.get(&player))
            .into_iter()
            .flat_map(|l| l.keys().copied())
            .collect();
        names.sort();
        for name in &names {
            net.add(Transition {
                inputs: common_in
                    .into_iter()
                    .chain([(sym!("lib:{player}:{name}"), one())])
                    .collect(),
                outputs: common_out
                    .into_iter()
                    .chain([(sym!("hand:{player}:{name}"), one())])
                    .collect(),
                ..Transition::new(
                    sym!("draw:{player}:{name}"),
                    "draw",
                    Some(player),
                    Some(*name),
                    sym!("{player} draws {name}"),
                )
            });
        }
        if names.is_empty() {
            net.add(Transition {
                inputs: common_in.to_vec(),
                outputs: common_out.to_vec(),
                ..Transition::new(
                    sym!("draw:{player}"),
                    "draw",
                    Some(player),
                    None,
                    sym!("{player} draws"),
                )
            });
        }
    }
}

/// `add_end_of_game`: loss thresholds (urgent, once), the `Alive` cascade and the `Victory` claim.
pub fn add_end_of_game(net: &mut PetriNet, zero_test_library: bool) {
    let players = net.players.clone();
    for &player in &players {
        let others: Vec<Sym> = players.iter().copied().filter(|q| *q != player).collect();
        let not_lost = Guard::le(sym!("Lost:{player}"), constant(0.0));
        let lose = |tid: Sym, label: Sym, guard: Guard, inputs: Vec<(Sym, Expr)>| Transition {
            inputs,
            guards: vec![guard, not_lost],
            resets: vec![sym!("Alive:{player}")],
            outputs: std::iter::once((sym!("Lost:{player}"), one()))
                .chain(
                    others
                        .iter()
                        .map(|q| (sym!("Alive:{q}"), unless(sym!("Lost:{q}"), one()))),
                )
                .collect(),
            max_fires: Some(1),
            urgent: true,
            ..Transition::new(tid, "lose", Some(player), None, label)
        };
        let life = lin(
            0.0,
            [
                (1.0, sym!("startLife:{player}"), false),
                (1.0, sym!("lifeGained:{player}"), false),
            ],
            1.0,
        );
        let losses = [
            ("life", Some(Guard::ge(sym!("lifeLost:{player}"), life))),
            (
                "poison",
                Some(Guard::ge(sym!("poison:{player}"), constant(POISON))),
            ),
            (
                "opponentWon",
                others.first().map(|q| Guard::ge(sym!("wins:{q}"), one())),
            ),
        ];
        for (reason, guard) in losses {
            if let Some(guard) = guard {
                net.add(lose(
                    sym!("lose:{player}:{reason}"),
                    sym!("{player} loses ({reason})"),
                    guard,
                    vec![],
                ));
            }
        }
        if players.len() > 2 {
            for q in &others {
                net.add(lose(
                    sym!("lose:{player}:wonBy:{q}"),
                    sym!("{player} loses ({q} won)"),
                    Guard::ge(sym!("wins:{q}"), one()),
                    vec![],
                ));
            }
        }
        // an empty library: the growing counter, then a draw (or the zero test, to compare)
        let deck_guard = if zero_test_library {
            Guard::le(sym!("lib:{player}"), constant(0.0))
        } else {
            Guard::ge(sym!("libOut:{player}"), tok(sym!("libSize:{player}")))
        };
        net.add(lose(
            sym!("lose:{player}:library"),
            sym!("{player} loses (draws from an empty library)"),
            deck_guard,
            vec![(sym!("drawReq:{player}"), one())],
        ));
        net.add(Transition {
            inputs: vec![(sym!("Alive:{player}"), constant(players.len() as f64))],
            outputs: vec![(sym!("Victory:{player}"), one())],
            max_fires: Some(1),
            ..Transition::new(
                sym!("claim:{player}"),
                "claim",
                Some(player),
                None,
                sym!("{player} claims victory"),
            )
        });
    }
}

/// `rules_net`: the net of the rules alone.
pub fn rules_net(
    players: &[Sym],
    libraries: Option<&Map<Sym, Map<Sym, i64>>>,
    zero_test_library: bool,
) -> PetriNet {
    let mut net = PetriNet {
        players: players.to_vec(),
        ..PetriNet::default()
    };
    for player in players {
        add_player_places(&mut net, *player);
    }
    add_draws(&mut net, libraries);
    add_end_of_game(&mut net, zero_test_library);
    net
}

/// `_set_phase`.
pub fn set_phase(marking: &mut Marking, players: &[Sym], active: Sym, step: Sym) {
    marking.set(phase_place(&active, &step), 1.0);
    if SORCERY_STEPS.contains(&step.as_str()) {
        marking.set(sorcery_window(&active), 1.0);
    }
    if is_priority_step(&step) {
        for q in players {
            marking.set(instant_window(q), 1.0);
        }
    }
}
