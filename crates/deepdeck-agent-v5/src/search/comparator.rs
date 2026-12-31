//! Port of `comparator.py`: a net's position and the Engine's, compared quantity by quantity.

use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::kinds::{SHOWN_KEYWORDS, STILLED, power_of, toughness_of};
use deepdeck_net::pynum::{pymax, round_to};
use deepdeck_net::{Ir, Live, Map, Marking, PetriNet, Set, Sym, sym};

/// The places of a permanent on the battlefield: ready, tapped, summoning-sick, attacking (before, between and after its
/// strikes) and blocking.
pub const ON_BATTLEFIELD: [&str; 7] = ["bf", "tapped", "new", "atk", "struck", "done", "blocking"];
pub const TAPPED: [&str; 4] = ["tapped", "atk", "struck", "done"];
/// View quantities compared as changes from a baseline position (the Engine's live values).
pub const CHANGES: [&str; 3] = ["power", "toughness", "triggers"];
pub const COUNTED: [&str; 9] = [
    "poison",
    "hand",
    "gy",
    "exile",
    "lib",
    "perms",
    "creatures",
    "lands",
    "artifacts",
];
pub const EPSILON: f64 = 1e-6;

/// The comparable quantities of a position.
pub type View = Map<Sym, f64>;

/// `comparator.py:56`: one view quantity the net and the Engine disagree on.
#[derive(Clone, Debug, PartialEq)]
pub struct Divergence {
    pub quantity: Sym,
    pub predicted: f64,
    pub observed: f64,
    pub transition: Option<Sym>,
    pub primitive: Option<Sym>,
    pub card: Option<Sym>,
}

impl Divergence {
    pub fn to_dict(&self) -> Ir {
        Ir::map([
            ("quantity", Ir::Str(self.quantity)),
            ("predicted", round_to(self.predicted, 3).into()),
            ("observed", round_to(self.observed, 3).into()),
            ("transition", self.transition.into()),
            ("primitive", self.primitive.into()),
            ("card", self.card.into()),
        ])
    }
}

/// `kind.split("+", 1)[0]`
pub fn base_name(kind: &str) -> &str {
    kind.split('+').next().unwrap_or("")
}

fn add(out: &mut View, key: Sym, more: f64) {
    *out.entry(key).or_insert(0.0) += more;
}

/// The keywords a derived kind (a keyword grant, an Aura) has that its card's own kind lacks, of those the Engine shows.
pub fn gained(net: &PetriNet, side: Sym, kind: Sym) -> Set<Sym> {
    let base = base_name(&kind);
    let Some(info) = net.kinds.get(&(side, kind)).filter(|_| *base != *kind) else {
        return Set::default();
    };
    let own = net.kinds.get(&(side, Sym::new(base)));
    info.keywords
        .iter()
        .filter(|k| !own.is_some_and(|o| o.keywords.has(k)) && SHOWN_KEYWORDS.contains(&k.as_str()))
        .collect()
}

/// The mana a land's own ability makes when it taps.
pub fn land_mana(net: &PetriNet, side: Sym, land: &str) -> f64 {
    if !net.cards.contains_key(&sym!("{side}:{land}")) {
        return 1.0;
    }
    let (ready, pool) = (sym!("bf:{side}:{land}"), sym!("mana:{side}"));
    let mut most: Option<f64> = None;
    for t in net
        .transitions
        .values()
        .filter(|t| t.is("mana") && t.card.is_some_and(|c| *c == *land) && t.takes(ready))
    {
        for (_, w) in t.outputs.iter().filter(|(p, _)| *p == pool) {
            let made = w.constant().filter(|x| *x != 0.0).unwrap_or(1.0);
            most = Some(most.map_or(made, |m| pymax(m, made)));
        }
    }
    most.unwrap_or(1.0)
}

/// The comparable quantities of a net marking.
pub fn view(net: &PetriNet, marking: &Marking) -> View {
    let mut out = View::default();
    let mut lands: Map<(Sym, Sym), f64> = Map::default();
    for side in &net.players {
        out.insert(
            sym!("life:{side}"),
            marking.at(sym!("startLife:{side}")) - marking.at(sym!("lifeLost:{side}"))
                + marking.at(sym!("lifeGained:{side}")),
        );
        out.insert(sym!("lost:{side}"), marking.at(sym!("Lost:{side}")));
        for family in COUNTED {
            let place = sym!("{family}:{side}");
            out.insert(place, marking.at(place));
        }
        // mana left: the pool plus the untapped lands, each the mana it makes (the net makes mana before a cast, the
        // Engine as it pays; which lands it taps is the Engine's choice)
        out.insert(
            sym!("manaLeft:{side}"),
            marking.at(sym!("mana:{side}")) + marking.at(sym!("lands:{side}")),
        );
    }
    let vigilant = |side: Sym, kind: Sym| {
        net.kinds
            .get(&(side, kind))
            .is_some_and(|i| i.keywords.has("vigilance") || i.keywords.has(STILLED))
    };
    let mut paired: Map<(Sym, Sym), f64> = Map::default();
    for (place, value) in marking.iter().filter(|(_, v)| *v != 0.0) {
        if let Some((side, kind)) = net.pairs.get(&place).copied() {
            // a blocked attacker: still on the battlefield, attacking (tapped unless vigilant)
            let base = base_name(&kind);
            *paired.entry((side, kind)).or_insert(0.0) += value;
            add(&mut out, sym!("bf:{side}:{base}"), value);
            add(&mut out, sym!("attacking:{side}:{base}"), value);
            if !vigilant(side, kind) {
                add(&mut out, sym!("tapped:{side}:{base}"), value);
            }
            continue;
        }
        if place.starts_with("phase:") {
            out.insert(place, value);
            continue;
        }
        // a kind's name may hold a colon (`stolen:<card>`, `token:<name>`): zone and side first
        let parts: Vec<&str> = place.as_str().splitn(3, ':').collect();
        if parts[0] == "trig" && parts.len() >= 2 {
            add(&mut out, sym!("triggers:{}", parts[1]), value);
            continue;
        }
        let [zone, side, name] = parts[..] else {
            continue;
        };
        let base = base_name(name);
        if zone == "hand" || zone == "gy" {
            add(&mut out, place, value);
        } else if ON_BATTLEFIELD.contains(&zone) {
            add(&mut out, sym!("bf:{side}:{base}"), value);
            let land = net
                .cards
                .get(&sym!("{side}:{base}"))
                .is_some_and(|c| c.land);
            let (player, kind) = (Sym::new(side), Sym::new(name));
            if TAPPED.contains(&zone) && !(zone != "tapped" && vigilant(player, kind)) {
                if land {
                    *out.entry(sym!("manaLeft:{side}")).or_insert(0.0) -= value;
                } else {
                    add(&mut out, sym!("tapped:{side}:{base}"), value);
                }
            } else if land {
                // an untapped land is worth the mana it makes (`lands` counted it as one)
                let made = *lands
                    .entry((player, Sym::new(base)))
                    .or_insert_with(|| land_mana(net, player, base));
                add(&mut out, sym!("manaLeft:{side}"), (made - 1.0) * value);
            }
            if ["atk", "struck", "done", "blocking"].contains(&zone) {
                let what = if zone == "blocking" {
                    "blocking"
                } else {
                    "attacking"
                };
                add(&mut out, sym!("{what}:{side}:{base}"), value);
            }
        } else if zone == "dmg" {
            add(&mut out, sym!("dmg:{side}:{base}"), value);
        }
    }
    for ((side, kind), info) in net.kinds.iter() {
        let count = ON_BATTLEFIELD
            .iter()
            .fold(0.0, |n, zone| n + marking.at(sym!("{zone}:{side}:{kind}")))
            + paired.get(&(*side, *kind)).copied().unwrap_or(0.0);
        if count != 0.0 {
            let base = base_name(kind);
            add(
                &mut out,
                sym!("power:{side}"),
                count * power_of(*side, *kind, info).value(marking),
            );
            add(
                &mut out,
                sym!("toughness:{side}"),
                count * toughness_of(*side, *kind, info).value(marking),
            );
            // the damage on each creature of the kind, summed as the Engine's is
            add(
                &mut out,
                sym!("dmg:{side}:{base}"),
                count * marking.at(sym!("dmgEach:{side}:{kind}")),
            );
            for keyword in gained(net, *side, *kind) {
                add(&mut out, sym!("keyword:{side}:{base}:{keyword}"), count);
            }
        }
    }
    for side in &net.players {
        add(
            &mut out,
            sym!("power:{side}"),
            marking.at(sym!("powerEot:{side}")),
        );
    }
    out.retain(|_, v| v.abs() > EPSILON);
    out
}

/// The net marking of an Engine observation (as the agents read it).
pub fn observed_marking(
    net: &PetriNet,
    observation: &Ir,
    player_id: &str,
    decks: Option<&Map<Sym, Vec<Ir>>>,
) -> Marking {
    marking_from_decision(
        net,
        &Ir::map([
            ("playerId", Ir::from(player_id)),
            ("observation", observation.clone()),
        ]),
        decks,
    )
}

/// The view of an Engine observation: the view of its marking, with the creatures' live power and toughness and the
/// triggers waiting on the stack read from the Engine's own model.
pub fn observed_view(
    net: &PetriNet,
    observation: &Ir,
    player_id: &str,
    marking: Option<&Marking>,
    decks: Option<&Map<Sym, Vec<Ir>>>,
) -> View {
    let mut out = match marking {
        Some(marking) => view(net, marking),
        None => view(net, &observed_marking(net, observation, player_id, decks)),
    };
    let sides = sides(observation, player_id);
    let stats = observation.get("calculatedStats");
    for side in &net.players {
        for family in CHANGES {
            out.shift_remove(&sym!("{family}:{side}"));
        }
    }
    for (key, side) in &sides {
        for card in zone(observation, key, "battlefield") {
            let own = definition(card);
            if !own
                .get("typeLine")
                .or(card.get("typeLine"))
                .text()
                .contains("Creature")
            {
                continue;
            }
            let live = stats.get(&card.get("instanceId").py_str());
            let (power, toughness) = if live.is_map() && live.has("currentPower") {
                (
                    number(live.get("currentPower")),
                    number(live.get("currentToughness")),
                )
            } else {
                (
                    number(own.get("power")) + number(card.get("powerModifier")),
                    number(own.get("toughness")) + number(card.get("toughnessModifier")),
                )
            };
            add(&mut out, sym!("power:{side}"), power);
            add(&mut out, sym!("toughness:{side}"), toughness);
        }
    }
    for item in observation.get("stack").items() {
        if *item.get("abilityKind") == "triggeredAbility" {
            if let Some(owner) = sides.get(&Sym::from(item.get("controller").py_str())) {
                add(&mut out, sym!("triggers:{owner}"), 1.0);
            }
        }
    }
    out.retain(|_, v| v.abs() > EPSILON);
    out
}

/// Families the observation does not show.
pub fn hidden_keys(observation: &Ir, player_id: &str) -> Set<Sym> {
    let mut out: Vec<Sym> = vec![];
    if observation.get("outcome").truthy()
        || observation
            .get("players")
            .items()
            .iter()
            .any(|p| p.get("hasLost").truthy())
    {
        out.extend(["attacking:", "blocking:"].map(Sym::new));
    }
    if !observation.get("calculatedStats").truthy() {
        out.extend(["power:", "toughness:"].map(Sym::new));
    }
    for (key, side) in sides(observation, player_id) {
        if zone(observation, &key, "hand").into_iter().any(hidden)
            || !player(observation, &key).get("hand").is_list()
        {
            out.push(sym!("hand:{side}:"));
        }
    }
    out.into_iter().collect()
}

/// The view quantities two views disagree on. With a baseline (the predicted and observed views of the position the line
/// started from), the Engine's live quantities are compared as changes from it. `skip`: key prefixes neither side can see.
pub fn compare(
    predicted: &View,
    observed: &View,
    baseline: Option<(&View, &View)>,
    skip: &[Sym],
) -> Vec<Divergence> {
    let of = |view: &View, key: Sym| view.get(&key).copied().unwrap_or(0.0);
    let mut keys: Vec<Sym> = predicted
        .keys()
        .chain(observed.keys())
        .copied()
        .collect::<Set<Sym>>()
        .into_iter()
        .collect();
    keys.sort();
    // a player both sides show lost: the game is over (CR 104.1), only who lost is compared
    let over = keys
        .iter()
        .any(|k| k.starts_with("lost:") && of(predicted, *k) >= 1.0 && of(observed, *k) >= 1.0);
    let mut out = vec![];
    for key in keys {
        if skip.iter().any(|s| key.starts_with(s.as_str())) || over && !key.starts_with("lost:") {
            continue;
        }
        let (mut p, mut o) = (of(predicted, key), of(observed, key));
        if let Some((mine, engine)) =
            baseline.filter(|_| CHANGES.contains(&key.split(':').next().unwrap_or("")))
        {
            (p, o) = (p - of(mine, key), o - of(engine, key));
        }
        if (p - o).abs() > 1e-3 {
            out.push(Divergence {
                quantity: key,
                predicted: p,
                observed: o,
                transition: None,
                primitive: None,
                card: None,
            });
        }
    }
    out
}

/// The direction in which a quantity of mine is better for me (`FAVOURABLE`).
fn favoured(quantity: &str) -> Option<f64> {
    match quantity {
        "life" | "power" | "toughness" | "manaLeft" => Some(1.0),
        "poison" | "tapped" => Some(-1.0),
        _ => None,
    }
}

/// The Engine's position is ahead of the prediction for `me` on this quantity.
pub fn favourable(d: &Divergence, me: &str) -> bool {
    let parts: Vec<&str> = d.quantity.as_str().split(':').collect();
    let Some(mut sign) = favoured(parts[0]) else {
        return false;
    };
    if parts.len() < 2 || parts.len() > 2 && parts[0] != "tapped" {
        return false;
    }
    if parts[1] != me {
        sign = -sign;
    }
    sign * (d.observed - d.predicted) > 0.0
}

pub fn sides(observation: &Ir, player_id: &str) -> Map<Sym, Sym> {
    observation
        .get("players")
        .items()
        .iter()
        .filter(|p| p.is_map())
        .map(|p| Sym::from(p.get("id").py_str()))
        .map(|id| {
            (
                id,
                Sym::new(if *id == *player_id { "me" } else { "opponent" }),
            )
        })
        .collect()
}

pub fn player<'a>(observation: &'a Ir, key: &str) -> &'a Ir {
    observation
        .get("players")
        .items()
        .iter()
        .find(|p| p.is_map() && p.get("id").py_str() == key)
        .unwrap_or(&Ir::Null)
}

pub fn zone<'a>(observation: &'a Ir, key: &str, zone: &str) -> Vec<&'a Ir> {
    player(observation, key)
        .get(zone)
        .items()
        .iter()
        .filter(|c| c.is_map())
        .collect()
}

pub fn definition(card: &Ir) -> &Ir {
    let own = card.get("definition");
    if own.is_map() { own } else { card }
}

pub fn hidden(card: &Ir) -> bool {
    card.get("instanceId").text().starts_with("hidden:") || *card.get("name") == "Hidden card"
}

pub fn number(value: &Ir) -> f64 {
    value.num().unwrap_or(0.0)
}

// Not used by v5, not ported: Reach, unmodeled, blame, primitive_of, rule_primitives, _effects, _family, _keys_written, _keys_of_place, reach, _successors, _phase_position, _block_order, complete_hidden, _key, engine_primitives
