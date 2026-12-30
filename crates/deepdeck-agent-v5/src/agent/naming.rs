//! Port of `net_naming.py`: choosing a card name, or a creature type for the opponent's creatures.

use crate::agent::tree::front;
use crate::search::turn_tree::{Ordre, Tirage, TurnTree};
use deepdeck_net::build::core::back_face;
use deepdeck_net::build::mana::typed_place;
use deepdeck_net::build::names::{is_chosen_name, naming, nodes};
use deepdeck_net::cards::cast_profile::matches;
use deepdeck_net::pynum::pymax;
use deepdeck_net::{Ir, Map, Marking, PetriNet, Set, Sym, sym};

/// What an answer starts with when it states a name the Engine did not offer (`statedCardNames`).
pub const STATED: &str = "cardName:";
/// No name: what the others are measured against.
pub const NONE: &str = "";
/// The deals a name is looked for in: met in none of them, it is worth what no name is.
pub const LOOKED: usize = 12;
const SHOWN: [&str; 7] = ["bf", "tapped", "new", "atk", "blocking", "hand", "gy"];

/// How a card uses the name (or the type) it asks: "keeps", "discards", "exiles", "reveals", "shrinks", "pays" (mana for
/// creatures of that type only); None when it is not read.
pub fn what_it_does(definition: &Ir) -> Option<&'static str> {
    if naming(definition).is_some() {
        return Some("keeps");
    }
    nodes(definition.get("rules")).iter().find_map(|node| {
        let kind = node.kind();
        let from = node.get("from");
        if kind == "discardCards" && is_chosen_name(node.get("cards").get("where")) {
            Some("discards")
        } else if kind == "revealFromTopUntilCount" && is_chosen_name(node.get("where")) {
            Some("reveals")
        } else if kind == "chooseCards"
            && from.kind() == "union"
            && !from.get("sets").items().is_empty()
            && from
                .get("sets")
                .items()
                .iter()
                .all(|part| is_chosen_name(part.get("where")))
        {
            Some("exiles")
        } else if kind == "modifyPowerToughness" && shrink(node).is_some() {
            Some("shrinks")
        } else if node.get("chosenCreatureTypeFromSource").truthy() {
            Some("pays")
        } else {
            None
        }
    })
}

/// Of these cards, those the card's choice may name ("choose a nonland card name").
pub fn nameable(definition: &Ir, cards: &Map<Sym, Ir>) -> Vec<Sym> {
    let asked = nodes(definition.get("rules"))
        .into_iter()
        .find(|n| n.kind() == "chooseCardName");
    let where_ = asked.as_ref().map_or(&Ir::Null, |n| n.get("where"));
    cards
        .iter()
        .filter(|(_, card)| !where_.truthy() || matches(card, where_))
        .map(|(name, _)| *name)
        .collect()
}

/// The power and toughness a static gives the opponents' creatures of the chosen type.
pub fn shrink(modifier: &Ir) -> Option<(f64, f64)> {
    let objects = modifier.get("objects");
    if objects.get("controller").kind() != "opponentsOf"
        || !nodes(objects.get("where"))
            .iter()
            .any(|n| n.kind() == "chosenCreatureType")
    {
        return None;
    }
    let (power, toughness) = (modifier.get("power"), modifier.get("toughness"));
    if power.kind() != "integer" || toughness.kind() != "integer" {
        return None;
    }
    Some((
        power.get("value").num().unwrap_or(0.0),
        toughness.get("value").num().unwrap_or(0.0),
    ))
}

pub fn faces(name: &str) -> Vec<&str> {
    std::iter::once(name).chain(name.split(" // ")).collect()
}

/// `faces(a) & faces(b)`
pub fn alike(a: &str, b: &str) -> bool {
    let b = faces(b);
    faces(a).iter().any(|face| b.contains(face))
}

/// Whether a card of this list has this name out of play: the whole name, or the front face's of a transforming card
/// (CR 712.8a), as the Engine compares it.
fn bears(tree: &TurnTree, side: Sym, card: &str, name: &str) -> bool {
    let known = tree.cartes[&side].get(&Sym::new(card));
    if known.is_some_and(|known| back_face(known).is_some()) {
        front(card) == name
    } else {
        card == name
    }
}

/// The places of a zone that hold copies of the cards that pass.
fn held(marking: &Marking, zone: &str, side: Sym, is: impl Fn(&str) -> bool) -> Vec<Sym> {
    let head = format!("{zone}:{side}:");
    marking
        .iter()
        .filter(|(p, v)| *v > 0.0 && p.as_str().strip_prefix(head.as_str()).is_some_and(&is))
        .map(|(p, _)| p)
        .collect()
}

/// Whether a card of this name is among those a turn played.
pub fn among(name: &str, cards: &Set<Sym>) -> bool {
    cards.iter().any(|c| !c.is_empty() && alike(c, name))
}

/// The place of this name, as the one `card` of mine chose; None when naming it changes no move (`Builder::chosen_names`:
/// the back face of a transforming card is never cast, and naming it does nothing to its front).
fn named_place(net: &PetriNet, card: Sym, name: &str) -> Option<Sym> {
    let place = sym!("named:me:{card}:{name}");
    net.places.contains_key(&place).then_some(place)
}

/// The name a card that is not in sight is stated by, for a choice that `does` this: the Engine compares it with the name of
/// the card in its zone (a transforming card's front face), or of the face that is cast or in play.
pub fn stated_as(name: Sym, card: &Ir, does: &str) -> Sym {
    if does == "keeps" || back_face(card).is_some() {
        Sym::new(front(name.as_str()))
    } else {
        name
    }
}

/// The places a player's cards are changed from by each name `card` of mine may choose: the hand a taxed spell is cast from,
/// the battlefield a stopped ability is activated on (and the hand its card is still in).
pub struct Reach(Map<Sym, Map<Sym, Set<Sym>>>);

impl Reach {
    pub fn of(net: &PetriNet, card: Sym) -> Self {
        let head = format!("named:me:{card}:");
        let mut out: Map<Sym, Map<Sym, Set<Sym>>> = Map::default();
        for t in net.transitions.values() {
            let (Some(side), Some(acting)) = (t.side, t.card) else {
                continue;
            };
            let mut read: Set<Sym> = t.guards.iter().map(|g| g.place).collect();
            if let Some((_, cost)) = t.generic {
                read.extend(cost.reads());
            }
            read.retain(|p| p.starts_with(&head));
            if read.is_empty() {
                continue;
            }
            let mut from: Set<Sym> = Set::default();
            for (p, _) in t.inputs.iter().chain(&t.reads) {
                let mut parts = p.as_str().splitn(3, ':');
                let (zone, whose, held) = (parts.next(), parts.next(), parts.next());
                let its = held.is_some_and(|held| {
                    let info = net.kinds.get(&(side, Sym::new(held)));
                    let card = info.and_then(|info| info.card).filter(|c| !c.is_empty());
                    alike(held, &acting) || card.is_some_and(|card| alike(&card, &acting))
                });
                if its
                    && whose == Some(side.as_str())
                    && zone.is_some_and(|zone| SHOWN.contains(&zone))
                {
                    from.insert(*p);
                }
            }
            if t.is("activate") && !from.is_empty() {
                from.insert(sym!("hand:{side}:{acting}"));
            }
            for place in read {
                let name = Sym::new(&place.as_str()[head.len()..]);
                out.entry(name)
                    .or_default()
                    .entry(side)
                    .or_default()
                    .extend(from.iter().copied());
            }
        }
        Self(out)
    }

    /// Whether this name changes a move of the opponent's at all.
    pub fn changes(&self, name: Sym) -> bool {
        self.0
            .get(&name)
            .is_some_and(|sides| sides.contains_key(&Sym::new("opponent")))
    }

    /// How many cards of the opponent's this name changes something for in a deal, less mine: in play, in hand, or drawn soon.
    pub fn cards(&self, name: Sym, root: &Marking, deal: &Tirage, turns: usize) -> f64 {
        let Some(sides) = self.0.get(&name) else {
            return 0.0;
        };
        let (cards, order) = deal;
        let mut known = root.clone();
        cards.iter().for_each(|(p, v)| known.set(p, v));
        sides
            .iter()
            .map(|(side, from)| {
                let there: f64 = from.iter().map(|p| known.at(*p)).sum();
                let soon = order.get(side).into_iter().flatten().take(turns + 1);
                let soon = soon
                    .filter(|c| from.contains(&sym!("hand:{side}:{c}")))
                    .count();
                let n = there + soon as f64;
                if *side == *"me" { -n } else { n }
            })
            .sum()
    }
}

/// The position with `name` as the name my `card` chose, if it is still in play.
pub fn with_name(net: &PetriNet, card: Sym, name: &str, marking: &Marking) -> Marking {
    let mut m = marking.clone();
    if SHOWN[..5]
        .iter()
        .any(|zone| m.at(sym!("{zone}:me:{card}")) > 0.0)
    {
        named_place(net, card, name)
            .into_iter()
            .for_each(|place| m.add(place, 1.0));
    }
    m
}

/// The position once `card` of mine has `name` as the name (or the type) it chose.
pub fn applied(
    tree: &TurnTree,
    marking: &Marking,
    order: &Ordre,
    does: &str,
    card: Sym,
    name: &str,
    target: Sym,
    definition: &Ir,
) -> Tirage {
    let (mut m, mut order, net) = (marking.clone(), order.clone(), &tree.net);
    if does == "pays" {
        // (it entered with the type still to choose, which pays for any creature)
        let open = typed_place(Sym::new("me"), card, Sym::new("any"));
        m.set(open, pymax(0.0, m.at(open) - 1.0));
        let told = typed_place(Sym::new("me"), card, Sym::new(name));
        if name != NONE && net.places.contains_key(&told) {
            m.add(told, 1.0);
        }
    }
    if name == NONE {
        return (m, order);
    }
    match does {
        "keeps" => m = with_name(net, card, name, &m),
        "discards" | "exiles" => {
            let discards = does == "discards";
            let (to, zones): (&str, &[&str]) = if discards {
                ("gy", &["hand"])
            } else {
                ("exile", &["gy", "hand", "lib"])
            };
            let counted = sym!("discarded:{target}");
            for zone in zones {
                for place in held(&m, zone, target, |c| bears(tree, target, c, name)) {
                    let n = m.take(place).unwrap_or(0.0);
                    let all = sym!("{zone}:{target}");
                    m.set(all, pymax(0.0, m.at(all) - n));
                    m.add(sym!("{to}:{target}"), n);
                    m.add(
                        sym!(
                            "{to}:{target}:{}",
                            place.as_str().splitn(3, ':').nth(2).unwrap_or("")
                        ),
                        n,
                    );
                    if discards && net.places.contains_key(&counted) {
                        m.add(counted, n);
                    }
                }
            }
            if !discards {
                order[&target].retain(|c| !bears(tree, target, c, name));
            }
        }
        "reveals" => {
            let me = Sym::new("me");
            let cards = order[&me].clone();
            let at = cards
                .iter()
                .position(|c| bears(tree, me, c, name))
                .unwrap_or(cards.len());
            m.add(Sym::new("lifeLost:me"), at as f64);
            for (i, c) in cards.iter().take(at + 1).enumerate() {
                let to = if i == at { "hand" } else { "exile" };
                for (p, step) in [
                    (sym!("lib:me:{c}"), -1.0),
                    (Sym::new("lib:me"), -1.0),
                    (sym!("{to}:me:{c}"), 1.0),
                    (sym!("{to}:me"), 1.0),
                ] {
                    m.set(p, pymax(0.0, m.at(p) + step));
                }
            }
            order.insert(me, cards.get(at + 1..).unwrap_or(&[]).to_vec());
            m = m
                .iter()
                .filter(|(p, _)| *p != *"known:me" && !p.starts_with("top:me:"))
                .collect();
        }
        "shrinks" => {
            let less = nodes(definition.get("rules"))
                .iter()
                .filter(|n| n.kind() == "modifyPowerToughness")
                .find_map(shrink)
                .expect("a static that shrinks");
            for kind in kinds_of(tree, name) {
                m.add(sym!("boost:opponent:{kind}"), less.0);
                m.add(sym!("tough:opponent:{kind}"), less.1);
            }
        }
        _ => {}
    }
    (m, order)
}

/// The opponent's creature kinds of a type, tokens included when their name tells it.
fn kinds_of(tree: &TurnTree, creature_type: &str) -> Vec<Sym> {
    let (opponent, wanted) = (Sym::new("opponent"), creature_type.to_lowercase());
    tree.net
        .kinds
        .iter()
        .filter(|((side, kind), info)| {
            let card = info.card.filter(|c| !c.is_empty()).unwrap_or(*kind);
            let line = tree.cartes[&opponent]
                .get(&card)
                .map_or(&Ir::Null, |c| c.get("typeLine"));
            let line = if line.truthy() {
                line.py_str()
            } else if info.token {
                card.to_string()
            } else {
                String::new()
            };
            *side == opponent
                && line
                    .replace('—', " ")
                    .to_lowercase()
                    .split_whitespace()
                    .any(|word| word == wanted)
        })
        .map(|((_, kind), _)| *kind)
        .collect()
}

/// Whether this card is a creature of this type, by one of its faces.
fn is_creature_of(card: &Ir, creature_type: &str) -> bool {
    let line = card.get("typeLine").py_str();
    line.split(" // ").any(|face| {
        face.split_once('—').is_some_and(|(types, own)| {
            types.contains("Creature") && own.split_whitespace().any(|word| word == creature_type)
        })
    })
}

/// My cards that are creatures of this type.
fn my_creatures(tree: &TurnTree, creature_type: &str) -> Vec<Sym> {
    let mine = tree.cartes[&Sym::new("me")].iter();
    mine.filter(|(_, card)| is_creature_of(card, creature_type))
        .map(|(name, _)| *name)
        .collect()
}

/// How many creatures of this type I have left to cast: in hand, and in my library.
pub fn left_to_cast(tree: &TurnTree, marking: &Marking, creature_type: &str) -> f64 {
    let names = my_creatures(tree, creature_type).into_iter();
    names
        .map(|name| marking.at(sym!("hand:me:{name}")) + marking.at(sym!("lib:me:{name}")))
        .sum()
}

/// How many creatures of this type are in a deck list.
pub fn listed_of_type(deck: &[Ir], creature_type: &str) -> f64 {
    let of_type = deck
        .iter()
        .filter(|card| is_creature_of(card, creature_type));
    of_type
        .map(|card| card.get("quantity").num().unwrap_or(1.0))
        .sum()
}

/// Whether a card this name changes something for is there in this deal: in play, in a hand, a graveyard, or drawn soon.
pub fn meets(
    tree: &TurnTree,
    root: &Marking,
    does: &str,
    card: Sym,
    name: &str,
    target: Sym,
    deal: &Tirage,
    turns: usize,
) -> bool {
    if does == "reveals" {
        return true;
    }
    if does == "keeps" && named_place(&tree.net, card, name).is_none() {
        return false;
    }
    let (cards, order) = deal;
    let mut known = root.clone();
    cards.iter().for_each(|(p, v)| known.set(p, v));
    let soon = |side: &Sym| {
        order[side]
            .iter()
            .take(turns + 1)
            .copied()
            .collect::<Vec<Sym>>()
    };
    let (me, opponent) = (Sym::new("me"), Sym::new("opponent"));
    if does == "shrinks" {
        let kinds = kinds_of(tree, name);
        return SHOWN.iter().any(|zone| {
            kinds
                .iter()
                .any(|k| known.at(sym!("{zone}:opponent:{k}")) > 0.0)
        }) || soon(&opponent).iter().any(|c| kinds.contains(c));
    }
    if does == "pays" {
        let names = my_creatures(tree, name);
        return names.iter().any(|c| {
            let there = ["hand", "gy"].map(|zone| known.at(sym!("{zone}:me:{c}")));
            there.iter().any(|n| *n > 0.0)
        }) || soon(&me).iter().any(|c| names.contains(c));
    }
    if does == "discards" {
        return !held(&known, "hand", target, |c| bears(tree, target, c, name)).is_empty();
    }
    let is = |side: Sym, card: &str| {
        if does == "keeps" {
            alike(card, name)
        } else {
            bears(tree, side, card, name)
        }
    };
    let sides = if does == "keeps" {
        vec![me, opponent]
    } else {
        vec![target]
    };
    SHOWN.iter().any(|zone| {
        sides
            .iter()
            .any(|side| !held(&known, zone, *side, |c| is(*side, c)).is_empty())
    }) || sides
        .iter()
        .any(|side| soon(side).iter().any(|c| is(*side, c)))
}

/// The player a spell that asks a name aims at, as its cast said it: me, or the opponent.
pub fn target_of(raw: &Ir, player_id: Sym, source_id: Sym) -> Sym {
    let said = raw
        .get("events")
        .items()
        .iter()
        .filter(|e| e.kind() == "spellCast" && *e.get("cardInstanceId") == *source_id)
        .next_back();
    let aimed = said.and_then(|e| {
        nodes(e.get("detail").get("targets"))
            .iter()
            .find(|n| n.has("playerId"))
            .map(|n| n.get("playerId").py_str())
    });
    Sym::new(if aimed.is_some_and(|p| p == player_id.as_str()) {
        "me"
    } else {
        "opponent"
    })
}

/// The position with my card on the battlefield, asked for a name as it enters.
pub fn entering(net: &PetriNet, card: Sym, marking: &Marking) -> Marking {
    let mut m = marking.clone();
    let t = net
        .transitions
        .get(sym!("cast:me:{card}"))
        .or_else(|| net.transitions.get(sym!("play:me:{card}")));
    for (place, weight) in t.iter().flat_map(|t| t.outputs.iter()) {
        if !place.starts_with("storm:") {
            m.add(*place, weight.value(marking));
        }
    }
    m
}
