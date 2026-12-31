//! Port of `petri_marking.py`: a marking of the net from a live Engine decision.
//!
//! Owns `marking_from_decision` (where every card, creature, counter and combat step of an observed game stands in the net's
//! places) and `known_library_depth`.

use crate::build::attack_declarations::DECLARED;
use crate::build::chosen_types::ANY_TYPE;
use crate::build::combat_moves::strike_steps;
use crate::build::copied_spells::copies_owed;
use crate::build::core::str_or;
use crate::build::countered_spells::mana_owed;
use crate::build::event_counts::{CAST_FROM_HAND, cast_from_hand};
use crate::build::mana::typed_place;
use crate::build::mana_colors::{CHOSEN_COLOR, color_place};
use crate::build::statics::WEAKENED;
use crate::build::step_mana::main_phase_marks;
use crate::build::tapped_arrivals::tapped_newcomers;
use crate::build::tools::{parts, text_of, text_or};
use crate::build::turn::set_phase;
use crate::cards::cast_profile::matches;
use crate::cards::readers::{
    PROTECTED, RETURNED_AS, definition, impending_name, keywords, main_deck, no_creature, node_at,
    number, weakened_by,
};
use crate::kinds::{
    Body, COLORLESS, EARTH, STILLED, UNKNOWN_KIND, UNKNOWN_TOKEN, animated_kinds, color_word,
    keyword_kind, land_aura_kind, lineage, protection_keyword, same_kind, toughness_left,
};
use crate::net::{BIG_GUARD, count};
use crate::pynum::floor_div_f;
use crate::zones::{BATTLEFIELD_ZONES, COLORS, KNOWN_DEPTH, KNOWN_DEPTH_CAP, STEPS, engine_step};
use crate::{Arcs, Guard, Ir, Map, Marking, PetriNet, Set, Sym, ir, sym};

/// The ids of the Engine's once-per-turn activation limits (CR 602.5b, 606.3, 702.142a): a permanent whose ability with such a
/// limit was activated this turn carries the flag `<id>:turn:<turn>`.
const ONCE_PER_TURN_FLAGS: [&str; 3] = ["activationRestriction", "loyaltyAbility", "boast"];

/// (Aura's side, Aura, creature's side, kind) -> the derived kind.
type AuraKinds = Map<(Sym, Sym, Sym, Sym), Sym>;
/// The (side, kind) of each permanent, by its instance.
type Placed = Map<Sym, (Sym, Sym)>;

/// The parts of a unit an average is read in: a power of two.
const GRID: f64 = 1_048_576.0;

/// The maps of a list.
fn maps<'a>(owner: &'a Ir, key: &str) -> impl DoubleEndedIterator<Item = &'a Ir> + Clone {
    owner.get(key).items().iter().filter(|x| x.is_map())
}
/// `sides.get(side, {})`.
fn player_of<'a>(sides: &'a Map<Sym, Ir>, side: Sym) -> &'a Ir {
    sides.get(&side).unwrap_or(&Ir::Null)
}
/// `_number(counters.get(name))` when the card's counters are a map.
fn counter_on(card: &Ir, name: &str) -> f64 {
    number(card.get("counters").get(name))
}
/// The cards known from the top of a library down: the Engine lists it in order, its top last.
fn known_top(library: &[Ir]) -> usize {
    library
        .iter()
        .rev()
        .take_while(|card| card.is_map() && !hidden_card(card))
        .count()
}
fn step_index(step: &str) -> Option<usize> {
    STEPS.iter().position(|s| *s == step)
}
fn truth(holds: bool) -> f64 {
    if holds { 1.0 } else { 0.0 }
}

/// Whether this text is somewhere in a value.
fn says(value: &Ir, text: Sym) -> bool {
    value.sym() == Some(text)
        || value.items().iter().any(|each| says(each, text))
        || value.entries().iter().any(|(_, each)| says(each, text))
}

/// (Aura's side, Aura, creature's side, kind) -> the derived kind the Aura's cast moves a creature of that kind to, read
/// from the casts themselves (a creature leaves `bf:q:kind` for `bf:q:derived`, the Aura enchanting the derived kind).
pub fn aura_kinds(net: &PetriNet) -> AuraKinds {
    let mut out = AuraKinds::default();
    let here = |arcs: &Arcs| -> Vec<(Sym, Sym)> {
        arcs.iter()
            .filter(|(p, _)| p.starts_with("bf:") && p.matches(':').count() >= 2)
            .map(|(p, _)| {
                let (_, q, kind) = parts(*p);
                (q.into(), kind.into())
            })
            .collect()
    };
    for t in net.transitions.values().filter(|t| t.is("cast")) {
        let (Some(side), Some(card)) = (t.side, t.card.filter(|card| !card.is_empty())) else {
            continue;
        };
        let entered: Set<Sym> = here(&t.outputs).into_iter().map(|(_, kind)| kind).collect(); // set order
        for (q, kind) in here(&t.inputs) {
            for derived in &entered {
                if *derived != kind
                    && net.has(sym!("enchants:{side}:{card}:{q}:{derived}"))
                    && net
                        .kinds
                        .get(&(q, *derived))
                        .is_some_and(|info| info.parents.contains(&kind))
                {
                    out.insert((side, card, q, kind), *derived);
                }
            }
        }
    }
    out
}

/// The kind on `side` of a stolen creature that wears Auras: an Aura's cast derives its owner's kind (`aura_kinds`), so the
/// kind is read on the owner's side, then the equal stolen kind on `side` (the same card, keywords and body:
/// `stolen_kind`). None when there is none.
pub fn stolen_aura_kind(
    net: &PetriNet,
    sides: &Map<Sym, Ir>,
    side: Sym,
    owner: Sym,
    name: Sym,
    worn_by: &[(Sym, Sym)],
    derived_by: &AuraKinds,
) -> Option<Sym> {
    let owner_side = net
        .players
        .iter()
        .copied()
        .find(|q| text_of(player_of(sides, *q).get("id")) == owner)?;
    if !net.kinds.contains_key(&(owner_side, name)) {
        return None;
    }
    let kind = worn_by.iter().fold(name, |kind, (aura_side, aura)| {
        derived_by
            .get(&(*aura_side, *aura, owner_side, kind))
            .copied()
            .unwrap_or(kind)
    });
    if kind == name {
        return None;
    }
    let info = &net.kinds[&(owner_side, kind)];
    same_kind(
        net,
        side,
        &Body {
            card: info.card,
            token: info.token,
            stolen: true,
            keywords: info.keywords.clone(),
            power: info.power,
            toughness: info.toughness,
            pumped: false,
            colors_set: info.colors_set.clone(),
        },
    )
}

/// Whether an effect set the permanent's card types, `without` not among them (the Engine's `cardTypeSetModification` in
/// its rules, the latest one).
pub fn types_set(definition: &Ir, without: &str) -> bool {
    maps(definition, "rules")
        .rfind(|r| r.kind() == "cardTypeSetModification")
        .is_some_and(|set| {
            !set.get("cardTypes")
                .items()
                .iter()
                .any(|t| t.text() == without)
        })
}

/// The card name a permanent chose as it entered: the Engine keeps it with its rules, and tells it in its events; "" when it
/// chose none.
pub fn chosen_name(card: &Ir, definition: &Ir, observation: &Ir) -> Sym {
    let names = |value: &&Ir| value.get("decisionId").text() == "chosenCardName";
    let kept = maps(definition, "rules")
        .filter(|r| r.kind() == "storedDecisionValue")
        .find(names)
        .or_else(|| maps(card, "chosenValues").find(names));
    if let Some(value) = kept {
        return text_or(value.get("value"));
    }
    let told = maps(observation, "events").rfind(|e| {
        e.kind() == "cardNameChosen" && e.get("cardInstanceId") == card.get("instanceId")
    });
    told.map_or_else(|| "".into(), |e| text_or(e.get("detail").get("name")))
}

/// The creature type a permanent keeps ("as this land enters, choose a creature type"). None: not told.
fn chosen_type(card: &Ir, definition: &Ir) -> Option<Sym> {
    let types = |value: &&Ir| value.get("decisionId").text() == "chosenCreatureType";
    let kept = maps(definition, "rules")
        .filter(|r| r.kind() == "storedDecisionValue")
        .find(types)
        .or_else(|| maps(card, "chosenValues").find(types))?;
    Some(text_or(kept.get("value"))).filter(|kind| !kind.is_empty())
}

/// The colour a permanent keeps ("as this land enters, choose a color"). None: not told, and it makes no mana of it.
fn chosen_color(card: &Ir, definition: &Ir) -> Option<Sym> {
    let colors = |value: &&Ir| value.get("decisionId").text() == CHOSEN_COLOR;
    let kept = maps(definition, "rules")
        .filter(|r| r.kind() == "storedDecisionValue")
        .find(colors)
        .or_else(|| maps(card, "chosenValues").find(colors))?;
    Some(text_or(kept.get("value")))
}

/// The marking of the visible state of one Engine decision, as an agent receives it: `{"playerId", "observation", ...}`
/// (the observation is `Decision.game.raw`). My library is my list less what is visible; the opponent's hand and library are
/// counts. Thresholds are set from now: life lost 0 against the current life, cards removed 0 against the current library. A
/// pruned net (`prune::pruned`) is read through the net it was pruned from: the reader learns from moves the position can
/// never make (an Aura's casts give the kind it holds its creature in), and the places are shared.
///
/// Python also declares in the net the place of a permanent it has none for; here the net is only read, and such a place is
/// in the marking alone (`marking_declared` declares it too).
pub fn marking_from_decision(
    net: &PetriNet,
    decision: &Ir,
    decks: Option<&Map<Sym, Vec<Ir>>>,
) -> Marking {
    read_decision(net, decision, decks).0
}

/// `marking_from_decision`, and as Python does the place of each permanent the net had none for is declared in it.
pub fn marking_declared(
    net: &mut PetriNet,
    decision: &Ir,
    decks: Option<&Map<Sym, Vec<Ir>>>,
) -> Marking {
    let (marking, missing) = read_decision(net, decision, decks);
    for (place, side) in missing {
        net.place(place, "card", Some(side));
    }
    marking
}

/// The marking, and the places of permanents the net does not have, with their side.
fn read_decision(
    net: &PetriNet,
    decision: &Ir,
    decks: Option<&Map<Sym, Vec<Ir>>>,
) -> (Marking, Map<Sym, Sym>) {
    let mut missing: Map<Sym, Sym> = Map::default();
    let net = net.full.as_deref().unwrap_or(net);
    let observation = decision.get("observation").or(decision.get("game"));
    let me = Sym::from("me");
    let me_id = text_or(decision.get("playerId").or(decision.get("player_id")));
    let instance_of = |x: &Ir| text_of(x.get("cardInstanceId"));
    let permitted = |holds: &dyn Fn(&Ir) -> bool| -> Set<Sym> {
        maps(observation, "permissions")
            .filter(|p| holds(p))
            .map(instance_of)
            .collect()
    };
    let to_cast = |p: &Ir| p.get("action").text() == "cast";
    // a card on an adventure is one the Engine lets its player cast from exile as its creature (CR 715.3d): an
    // `adventureCastPermission` naming it. The Engine omits an empty list.
    let on_adventure = permitted(&|p| p.kind() == "adventureCastPermission");
    let castable_from_exile = permitted(&|p| to_cast(p) && p.get("whileInZone").text() == "exile");
    // the cards an effect gave flashback to (`granted_flashbacks`): a cast of their own cost, exiled as it leaves the stack
    let flashing = permitted(&|p| {
        to_cast(p) && p.get("alternativeManaCost").truthy() && p.get("exileOnLeaveStack").truthy()
    });
    // those an effect lets be cast as they are, this turn: exiled after, or not
    let this_turn: Map<Sym, &str> = maps(observation, "permissions")
        .filter(|p| {
            to_cast(p)
                && p.get("normalCostsApply").truthy()
                && p.get("normalTimingApplies").truthy()
                && !p.get("alternativeManaCost").truthy()
                && p.get("expiresAfterTurn") == observation.get("turnNumber")
        })
        .map(|p| {
            (
                instance_of(p),
                if p.get("exileInsteadOfGraveyard").truthy() {
                    "flash"
                } else {
                    "mayCast"
                },
            )
        })
        .collect();
    // the cards a spell exiled, by the player who may play them (`play_exiled`), and the last turn they may be played
    // (and the filter the card must pass: "you may cast it if it's an instant or sorcery spell")
    let playable: Map<(Sym, Sym), (f64, &Ir)> = maps(observation, "permissions")
        .filter(|p| {
            matches!(p.get("action").text(), "play" | "cast")
                && !p.get("expiresAfterTurn").is_null()
                && number(p.get("startsOnTurn")) <= number(observation.get("turnNumber"))
                && !matches!(p.get("normalCostsApply"), Ir::Bool(false))
                && !p.get("alternativeManaCost").truthy()
        })
        .map(|p| {
            let last = number(p.get("expiresAfterTurn")).trunc();
            let whose = (instance_of(p), text_of(p.get("playerId")));
            (whose, (last, p.get("where")))
        })
        .collect();
    let players: Vec<&Ir> = maps(observation, "players").collect();
    let sides: Map<Sym, Ir> = players
        .iter()
        .map(|player| {
            (
                Sym::from(if text_of(player.get("id")) == me_id {
                    "me"
                } else {
                    "opponent"
                }),
                (*player).clone(),
            )
        })
        .collect();
    let mut marking = Marking::new();
    let lost = sides.values().filter(|p| p.get("hasLost").truthy()).count();
    let turn_of = number(observation.get("activePlayer")) as i64;
    let active_now = usize::try_from(turn_of)
        .ok()
        .and_then(|at| players.get(at))
        .map_or(me_id, |player| text_of(player.get("id")));
    let blocks_now = engine_step(&text_or(observation.get("step"))) == Some("declareBlockers");
    let combat = observation.get("combat");
    let stats = observation.get("calculatedStats");
    let attacking: Set<Sym> = maps(combat, "attackers")
        .map(|a| text_of(a.get("attackerId")))
        .collect();
    let blocking: Set<Sym> = maps(combat, "blockers")
        .map(|b| text_of(b.get("blockerId")))
        .collect();
    let mut placed = Placed::default();
    let mut permanents = Placed::default(); // every permanent's, a land an Aura is on too
    let mut zones: Map<Sym, &str> = Map::default();
    let mut attachments: Vec<(Sym, Sym, Sym)> = Vec::new();
    let mut auras: Vec<(Sym, Sym, Sym)> = Vec::new();
    let turn = observation.get("turnNumber");
    let turn_number = number(turn);
    let turn_events: Vec<&Ir> = maps(observation, "events")
        .filter(|e| e.get("turnNumber") == turn)
        .collect();
    let by = |e: &Ir| text_of(e.get("playerId"));
    let id_of = |side: Sym| text_of(player_of(&sides, side).get("id"));
    // the life each player lost this turn before this read: life paid or lost, and damage to the player (not to a permanent;
    // infect gives poison instead)
    let mut lost_this_turn: Map<Sym, f64> = Map::default();
    let (mut attackers_this_turn, mut died_this_turn): (Map<Sym, i64>, Map<Sym, i64>) =
        Default::default();
    for e in &turn_events {
        let detail = e.get("detail");
        match e.kind() {
            "attackerDeclared" => count(&mut attackers_this_turn, by(e)),
            "permanentDied" if detail.get("wasCreature").truthy() => {
                count(&mut died_this_turn, by(e))
            }
            _ => {}
        }
        if e.kind() == "lifeLost"
            || e.kind() == "damageDealt"
                && !e.get("cardInstanceId").truthy()
                && !detail.get("infect").truthy()
        {
            *lost_this_turn.entry(by(e)).or_insert(0.0) += number(detail.get("amount"));
        }
    }
    // a card with two faces on the battlefield shows the face it was put there with; the net names its card ("Front //
    // Back") unless that face is a kind of its own
    let mut faces: Map<Sym, Sym> = Map::default();
    for name in net
        .cards
        .keys()
        .filter_map(|key| key.as_str().split_once(':'))
        .map(|(_, name)| name)
    {
        if name.contains(" // ") {
            faces.extend(
                name.split(" // ")
                    .filter(|face| !net.players.iter().any(|s| net.has(sym!("bf:{s}:{face}"))))
                    .map(|face| (Sym::from(face), Sym::from(name))),
            );
        }
    }
    // a token the net itself calls "Orc Army Token" (`amasses`): `card_name` leaves the last word out
    for (_, kind) in net.kinds.keys() {
        if let Some(bare) = kind.as_str().strip_suffix(" Token").map(Sym::from)
            && !net
                .players
                .iter()
                .any(|s| net.kinds.contains_key(&(*s, bare)))
        {
            faces.insert(bare, *kind);
        }
    }
    let named_as = |card: &Ir| {
        let name = card_name(card);
        faces.get(&name).copied().unwrap_or(name)
    };
    let holder_of = |card: &Ir| text_of(card.get("attachedTo"));
    // an Aura that gives keywords holds its creature in a derived kind (`attach_variants`): the Auras on each creature, and
    // the kind each Aura's cast moves a creature of a kind to
    let mut auras_on: Map<Sym, Vec<(Sym, Sym)>> = Map::default();
    // the keywords an Equipment gives move with it (`equipment_moves`): the creature it is on is in its kind with them,
    // whether the Engine shows them or not
    let mut worn: Map<Sym, Vec<Sym>> = Map::default();
    let mut hasted: Set<Sym> = Set::default(); // the creatures an Equipment gives haste
    for side in net.players.iter().copied() {
        for card in maps(player_of(&sides, side), "battlefield") {
            let name = named_as(card);
            if card.get("attachedTo").truthy() {
                if str_or(definition(card).get("typeLine")).contains("Aura") {
                    auras_on
                        .entry(holder_of(card))
                        .or_default()
                        .push((side, name));
                }
                if let Some(gear) = net.equipment.get(&(side, name)) {
                    if !gear.keywords.is_empty() {
                        worn.entry(holder_of(card))
                            .or_default()
                            .extend(&gear.keywords);
                    }
                    if gear.hasty {
                        hasted.insert(holder_of(card));
                    }
                }
            }
            // a keyword it has while an opponent is poisoned enough (the Engine may not show it)
            if let Some((from, kept)) = net
                .poison_keywords
                .get(&(side, name))
                .filter(|(_, kept)| !kept.is_empty())
                && net
                    .players
                    .iter()
                    .any(|q| *q != side && counter_on(player_of(&sides, *q), "poison") >= *from)
            {
                worn.entry(text_or(card.get("instanceId")))
                    .or_default()
                    .extend(kept);
            }
        }
    }
    let derived_by = if auras_on.is_empty() {
        AuraKinds::default()
    } else {
        aura_kinds(net)
    };
    let mut named_by: Map<(Sym, Sym), Vec<Sym>> = Map::default();
    for p in net.places.keys().filter(|p| p.starts_with("named:")) {
        let mut said = p.as_str().splitn(4, ':').skip(1);
        let key = (
            said.next().unwrap_or_default().into(),
            said.next().unwrap_or_default().into(),
        );
        named_by.entry(key).or_default().push(*p);
    }
    for side in net.players.iter().copied() {
        // every life first: a static's condition may read another player's
        let player = player_of(&sides, side);
        marking.set(
            sym!("startLife:{side}"),
            player.find("life").map_or(20.0, number),
        );
        if let Some(gone) = lost_this_turn
            .get(&text_of(player.get("id")))
            .filter(|gone| **gone != 0.0)
        {
            marking.set(sym!("lostAtTurn:{side}"), -gone);
        }
        let total = sym!("startTotal:{side}");
        if net.has(total) {
            let life = player
                .find("startingLife")
                .or_else(|| player.find("startingLifeTotal"));
            marking.set(total, life.map_or(20.0, number));
        }
    }
    let attacked_now: Set<Sym> = turn_events
        .iter()
        .filter(|e| e.kind() == "attackerDeclared")
        .map(|e| text_of(e.get("cardInstanceId")))
        .collect();
    let exiled = Sym::from("exiledThisTurn");
    if net.has(exiled) {
        marking.set(
            exiled,
            turn_events
                .iter()
                .filter(|e| e.kind() == "cardEnteredExile")
                .count() as f64,
        );
    }
    for side in net.players.iter().copied() {
        let whose = id_of(side);
        let damaged = sym!("damaged:{side}");
        if net.has(damaged)
            && turn_events
                .iter()
                .any(|e| e.kind() == "damageDealt" && by(e) == whose)
        {
            // the events do not say how much: the life lost this turn, most of it from damage
            marking.set(damaged, lost_this_turn.get(&whose).copied().unwrap_or(0.0));
        }
        let drawn = sym!("drawnThisTurn:{side}");
        if net.has(drawn) {
            marking.set(
                drawn,
                turn_events
                    .iter()
                    .filter(|e| e.kind() == "cardDrawn" && by(e) == whose)
                    .fold(0.0, |sum, e| {
                        sum + e.get("detail").find("count").map_or(1.0, number)
                    }),
            );
        }
    }
    // the cards shown anywhere, by instance
    let mut named: Map<Sym, Sym> = Map::default();
    if !net.cast_counts.is_empty()
        || !net.fired_once.is_empty()
        || net.places.keys().any(|p| p.starts_with("installed:"))
    {
        let shown = maps(observation, "stack")
            .map(|item| item.get("card"))
            .chain(
                players
                    .iter()
                    .flat_map(|p| p.entries())
                    .filter(|(_, zone)| zone.is_list())
                    .flat_map(|(_, zone)| zone.items()),
            );
        named.extend(
            shown
                .filter(|card| {
                    card.is_map() && card.get("instanceId").truthy() && !hidden_card(card)
                })
                .map(|card| (text_of(card.get("instanceId")), named_as(card))),
        );
    }
    for (place, (side, name)) in &net.fired_once {
        let whose = id_of(*side);
        marking.set(
            *place,
            turn_events
                .iter()
                .filter(|e| {
                    e.kind() == "triggeredAbilityResolved"
                        && named.get(&instance_of(e)) == Some(name)
                        && by(e) == whose
                })
                .count() as f64,
        );
    }
    for side in net.players.iter().copied() {
        let player = player_of(&sides, side);
        let whose = text_of(player.get("id"));
        let cast: Vec<&Ir> = maps(observation, "events")
            .filter(|e| e.kind() == "spellCast" && by(e) == whose)
            .collect();
        marking.set(
            sym!("storm:{side}"),
            cast.iter().filter(|e| e.get("turnNumber") == turn).count() as f64,
        );
        for (place, (_, game, names)) in net
            .cast_counts
            .iter()
            .filter(|(_, (caster, _, _))| *caster == side)
        {
            marking.set(
                *place,
                cast.iter()
                    .filter(|e| {
                        (*game || e.get("turnNumber") == turn)
                            && names.as_ref().is_none_or(|names| {
                                named
                                    .get(&instance_of(e))
                                    .is_some_and(|name| names.contains(name))
                            })
                    })
                    .count() as f64,
            );
        }
        let own_events: Vec<&Ir> = turn_events
            .iter()
            .copied()
            .filter(|e| by(e) == whose)
            .collect();
        let events = |kind: &str| own_events.iter().filter(|e| e.kind() == kind).count() as f64;
        // what an effect installed for the turn ("whenever you cast a creature spell this turn"): once per time it resolved
        let front = format!("installed:{side}:");
        for place in net.places.keys().filter(|p| p.starts_with(&front)) {
            marking.set(
                *place,
                own_events
                    .iter()
                    .filter(|e| {
                        matches!(e.kind(), "spellResolved" | "activatedAbilityResolved") && {
                            let name = named
                                .get(&instance_of(e))
                                .map_or("None", |name| name.as_str());
                            place.starts_with(&format!("{front}{name}:"))
                        }
                    })
                    .count() as f64,
            );
        }
        // what an effect lets happen, or forbids, for a time (`lasting_statics`): those still in force
        let front = format!("lasting:{side}:");
        let weakens = format!("{front}{WEAKENED}:next:");
        for (source, _) in weakening(observation, whose) {
            let of = |place: &&Sym| {
                place.as_str().strip_prefix(&weakens).is_some_and(|rest| {
                    source_named(&source, rest.split(":rules[").next().unwrap_or(""))
                })
            };
            // (a card and its face are two names of one source: one place)
            if let Some(place) = net.places.keys().filter(of).min() {
                marking.add(*place, 1.0);
            }
        }
        for place in net
            .places
            .keys()
            .filter(|p| p.starts_with(&front) && !p.starts_with(&weakens))
        {
            let mut said = place.as_str().splitn(5, ':').skip(2);
            let (kind, _, of) = (said.next(), said.next(), said.next().unwrap_or(""));
            let n = maps(observation, "events")
                .filter(|e| {
                    by(e) == whose
                        && in_force(e, turn)
                        && e.get("detail")
                            .get("modifiers")
                            .items()
                            .iter()
                            .any(|m| Some(m.kind()) == kind)
                        && source_named(e, of.split(":rules[").next().unwrap_or(""))
                })
                .count();
            marking.set(*place, n as f64);
        }
        let gone = events("permanentLeftBattlefield");
        if gone != 0.0 {
            marking.set(sym!("leftThisTurn:{side}"), gone);
        }
        for (zone, counted) in [
            ("attacked", &attackers_this_turn),
            ("creaturesDied", &died_this_turn),
        ] {
            if let Some(n) = counted.get(&whose) {
                marking.set(sym!("{zone}:{side}"), *n as f64);
            }
        }
        let gained = sym!("gainedAtTurn:{side}");
        if net.has(gained) {
            // life gained so far this turn (below the counter's 0)
            marking.set(
                gained,
                -own_events
                    .iter()
                    .filter(|e| e.kind() == "lifeGained")
                    .fold(0.0, |sum, e| sum + number(e.get("detail").get("amount"))),
            );
        }
        let discarded = sym!("discardedAtTurn:{side}");
        if net.has(discarded) {
            marking.set(discarded, -events("cardDiscarded")); // (below the counter's 0 too)
        }
        let from_hand = sym!("{CAST_FROM_HAND}{side}");
        if net.has(from_hand) {
            let casts = own_events.iter().filter(|e| e.kind() == "spellCast");
            marking.set(
                from_hand,
                casts.filter(|e| cast_from_hand(e)).count() as f64,
            );
        }
        let searched = sym!("searched:{side}");
        if net.has(searched) {
            marking.set(searched, events("librarySearched"));
        }
        let arrived = sym!("gyArrived:{side}");
        if net.has(arrived) {
            // the cards put into its graveyard, however many at once
            let cards = own_events
                .iter()
                .filter(|e| e.kind() == "cardsEnteredGraveyard")
                .map(|e| e.get("detail").get("cardIds").items().len() as f64);
            marking.set(arrived, cards.sum());
        }
        let front = format!("counteredSpells:{side}:");
        for place in net.places.keys().filter(|p| p.starts_with(&front)) {
            // its spells of that type another player countered
            let kind = Sym::new(&place.as_str()[front.len()..]);
            let countered = turn_events.iter().filter(|e| {
                let detail = e.get("detail");
                e.kind() == "spellCountered"
                    && detail.get("casterId").sym() == Some(whose)
                    && detail.get("counterSourceControllerId").truthy()
                    && detail.get("counterSourceControllerId").sym() != Some(whose)
                    && detail.get("typeLine").text().contains(kind.as_str())
            });
            marking.set(*place, countered.count() as f64);
        }
        let left = sym!("creaturesLeft:{side}");
        if net.has(left) {
            marking.set(
                left,
                own_events
                    .iter()
                    .filter(|e| {
                        e.kind() == "permanentLeftBattlefield"
                            && e.get("detail").get("wasCreature").truthy()
                    })
                    .count() as f64,
            );
        }
        if player.get("hasLost").truthy() {
            marking.set(sym!("Lost:{side}"), 1.0);
        } else {
            marking.set(sym!("Alive:{side}"), 1.0 + lost as f64);
        }
        let library = player.get("library");
        let size = if library.is_list() {
            library.items().len() as f64
        } else {
            number(player.get("libraryCount").or(player.get("librarySize")))
        };
        marking.set(sym!("libSize:{side}"), size);
        marking.set(sym!("lib:{side}"), size);
        let seen_top = sym!("libSeen:{side}");
        if library.is_list() && net.has(seen_top) {
            // each card the player does not know is hidden in its place: the cards known from the top down are seen
            let top = known_top(library.items());
            if top != 0 {
                marking.set(seen_top, top as f64);
            }
            // the known cards in order, from the top down, as deep as the net keeps them
            let mut depth = 0;
            for card in library.items().iter().rev().take(top) {
                let place = sym!("top:{side}:{}:{}", depth + 1, card_name(card));
                if depth >= KNOWN_DEPTH_CAP || !net.has(place) {
                    break;
                }
                marking.set(place, 1.0);
                depth += 1;
            }
            if depth != 0 {
                marking.set(sym!("known:{side}"), depth as f64);
            }
        }
        let shown_cards = |zone: &Ir| {
            let mut shown: Map<Sym, i64> = Map::default();
            for card in zone
                .items()
                .iter()
                .filter(|c| c.is_map() && !hidden_card(c))
            {
                count(&mut shown, named_as(card));
            }
            shown
        };
        if library.is_list() {
            // the cards of a library the reader is shown (the opponent's too, when it is known to me): its copies by name,
            // which a draw by name takes (the known top card's `@top`, `known_library_order`); a library seen whole leaves
            // no draw `@unseen`, so without them its player could not draw. My list's count below replaces mine.
            for (name, copies) in shown_cards(library) {
                let place = sym!("lib:{side}:{name}");
                if net.has(place) {
                    marking.set(place, copies as f64);
                }
            }
        }
        let front = format!("side:{side}:");
        if net.wished.keys().any(|p| p.starts_with(&front)) {
            // the cards left outside the game: those shown (my own sideboard), else those of the list
            let outside = player.get("sideboard");
            let shown = outside.is_list().then(|| shown_cards(outside));
            for (place, listed) in net.wished.iter().filter(|(p, _)| p.starts_with(&front)) {
                let name = Sym::from(parts(*place).2);
                marking.set(
                    *place,
                    shown.as_ref().map_or(*listed, |shown| {
                        shown.get(&name).copied().unwrap_or(0) as f64
                    }),
                );
            }
        }
        let limit = player.find("maxHandSize");
        // "you get an emblem with \"You have no maximum hand size.\"": its rule lasts as long as the game
        let emblem = maps(observation, "ruleModifiers")
            .any(|m| m.kind() == "noMaximumHandSize" && m.get("playerId") == player.get("id"));
        if emblem || limit.is_some_and(Ir::is_null) {
            let endless = sym!("noMaxHand:{side}");
            marking.set(
                endless,
                if marking.at(endless) >= 1.0 {
                    marking.at(endless)
                } else {
                    1.0
                },
            );
        }
        marking.set(
            sym!("handLimit:{side}"),
            limit.filter(|limit| !limit.is_null()).map_or(7.0, number),
        );
        let counters = player.get("counters");
        if counters.is_map() || !counters.truthy() {
            marking.set(sym!("poison:{side}"), number(counters.get("poison")));
            // the player's other counters (energy, ...) pay `payPlayerCounters` costs from the side's counter pool (a
            // planeswalker's loyalty is its own, `loyalty:side:name`)
            marking.set(
                sym!("counters:{side}"),
                counters
                    .entries()
                    .iter()
                    .filter(|(k, _)| !["poison", super::speed::SPEED].contains(&k.as_str()))
                    .fold(0.0, |sum, (_, v)| sum + number(v)),
            );
        }
        let hand = player.get("hand");
        marking.set(
            sym!("hand:{side}"),
            if hand.is_list() {
                maps(player, "hand").count() as f64
            } else {
                number(player.get("handCount").or(player.get("handSize")))
            },
        );
        let mut seen: Map<Sym, i64> = Map::default();
        for card in maps(player, "hand") {
            let name = named_as(card);
            let place = sym!("hand:{side}:{name}");
            if !name.is_empty() && net.has(place) {
                marking.add(place, 1.0);
            }
            count(&mut seen, name);
        }
        for card in maps(observation, "stack")
            .map(|item| item.get("card"))
            .filter(|card| card.is_map())
        {
            // a spell of the player's on the stack is a card out of its library too
            if text_of(card.get("owner").or(card.get("controller"))) == whose {
                count(&mut seen, named_as(card));
            }
        }
        for card in maps(player, "commandZone") {
            count(&mut seen, named_as(card));
        }
        super::commanders::read_commanders(net, &mut marking, observation, side, player, &|id| {
            Sym::from(if text_of(id) == me_id {
                "me"
            } else {
                "opponent"
            })
        });
        for card_zone in ["graveyard", "exile"] {
            let buried = card_zone == "graveyard";
            marking.set(
                sym!("{}:{side}", if buried { "gy" } else { "exile" }),
                maps(player, card_zone).count() as f64,
            );
            for card in maps(player, card_zone) {
                let name = named_as(card);
                let instance = text_of(card.get("instanceId"));
                count(&mut seen, name);
                // one more in the place `zone` has for the card, when the net has one
                let mut one_more = |zone: &str| {
                    let place = sym!("{zone}:{side}:{name}");
                    let known = net.has(place);
                    if known {
                        marking.add(place, 1.0);
                    }
                    known
                };
                if buried {
                    one_more("gy");
                    if flashing.contains(&instance) {
                        one_more("flash");
                    }
                    if let Some(way) = this_turn.get(&instance) {
                        one_more(way);
                    }
                    continue;
                }
                one_more("exiled"); // (a card that may be cast from there: `exiled_by_name`)
                let permitted = playable.get(&(instance, whose));
                let accepts = |where_: &Ir| matches(card.get("definition"), where_);
                let permitted = permitted.filter(|(_, where_)| accepts(where_));
                let last = permitted.map_or(0.0, |(last, _)| *last);
                let may_play = last >= turn_number && turn_number > 0.0 && one_more("playable");
                if castable_from_exile.contains(&instance) {
                    one_more("recast"); // its owner may cast it from there (`recast_casts`)
                }
                // an adventurer exiled on an adventure (castable from there), not one exiled otherwise
                let adventurer = on_adventure.contains(&instance) && one_more("adventure");
                let soon = sym!("playableSoon:{side}:{name}");
                if may_play && last == turn_number + 1.0 && active_now == whose && net.has(soon) {
                    marking.add(soon, 1.0); // through the other player's turn alone
                }
                if may_play {
                    marking.add(
                        sym!("playableNext:{side}:{name}"),
                        truth(last > turn_number),
                    );
                }
                if adventurer {
                    marking.add(sym!("adventure:{side}"), 1.0);
                }
                if card.get("flags").get("suspended").truthy() && card.get("counters").is_map() {
                    let timed = sym!(
                        "suspended:{side}:{name}:{}",
                        number(card.get("counters").get("time"))
                    );
                    if net.has(timed) {
                        marking.add(timed, 1.0);
                    }
                }
            }
        }
        count_types(net, &mut marking, side); // before a static on the battlefield reads their count
        let mut boosts: Map<Sym, Vec<f64>> = Map::default();
        let mut toughs: Map<Sym, Vec<f64>> = Map::default();
        let mut gated: Vec<&(Sym, Guard, Arcs)> = Vec::new(); // what the statics with a condition add while it holds
        let mut live_kinds: Set<Sym> = Set::default(); // kinds read from the Engine's live stats, the anthem included
        let mut damaged: Map<Sym, Vec<f64>> = Map::default(); // the damage marked on each creature of a kind
        let is_kind = |kind: Sym| net.kinds.contains_key(&(side, kind));
        for card in maps(player, "battlefield") {
            let mut name = named_as(card);
            count(&mut seen, name);
            let attacked = sym!("attackedThisTurn:{side}:{name}");
            if attacked_now.contains(&text_of(card.get("instanceId"))) && net.has(attacked) {
                marking.add(attacked, 1.0); // it is still there (`own_attacks_counted`)
            }
            let definition = definition(card);
            let types = str_or(definition.get("typeLine"));
            let mut creature = types.contains("Creature");
            if creature
                && net.has(sym!("bf:{side}:{name}{RETURNED_AS}"))
                && types_set(&definition, "Creature")
            {
                (name, creature) = (sym!("{name}{RETURNED_AS}"), false); // returned as no creature (`returned_as`)
            }
            let time = number(card.get("counters").get("time")) as i64;
            if creature
                && time > 0
                && flags(card).any(|(flag, on)| on && flag == *"impendingCostPaid")
            {
                (name, creature) = (impending_name(name, time), false); // no creature yet (CR 702.176)
            }
            let earth = sym!("{name}{EARTH}");
            let lively = if is_kind(name) {
                vec![]
            } else {
                animated_kinds(net, side, name)
            };
            // a land or an artifact turned into a creature: the Engine writes "Creature" in its type line, but no kind has
            // its bare name (`Forest+earth`, `animated_variants`); it is read below, not as an unknown one
            let turned = creature && !is_kind(name) && (is_kind(earth) || !lively.is_empty());
            creature = creature && !turned;
            let owner = text_or(card.get("owner"));
            let taken = sym!("stolen:{name}");
            let controller = card.get("controller");
            let stolen = !owner.is_empty()
                && controller.truthy()
                && owner != text_of(controller)
                && is_kind(taken);
            let mut kind: Sym = if stolen {
                taken
            } else if is_kind(name) || !creature {
                name
            } else if card.get("isToken").truthy() || types.split_whitespace().any(|t| t == "Token")
            {
                UNKNOWN_TOKEN.into()
            } else {
                UNKNOWN_KIND.into()
            };
            let instance = text_or(card.get("instanceId"));
            let worn_by = auras_on.get(&instance).map_or(&[][..], Vec::as_slice);
            for (aura_side, aura) in worn_by {
                kind = derived_by
                    .get(&(*aura_side, *aura, side, kind))
                    .copied()
                    .unwrap_or(kind);
            }
            if stolen && !worn_by.is_empty() && kind == taken {
                kind = stolen_aura_kind(net, &sides, side, owner, name, worn_by, &derived_by)
                    .unwrap_or(kind);
            }
            let (plus, minus) = (counter_on(card, "+1/+1"), counter_on(card, "-1/-1"));
            let entered = sym!("{kind} [{}]", plus as i64);
            let returned = sym!("{kind} [-1]");
            if creature && plus != 0.0 && is_kind(entered) {
                kind = entered; // entered with its counters (`counted_kind`)
            } else if creature && minus == 1.0 && plus == 0.0 && is_kind(returned) {
                kind = returned; // returned with its -1/-1 counter (persist)
            }
            let live = stats.get(&instance);
            // a noncreature permanent the Engine shows with a power is a creature now (`_animation`)
            let animated = !creature && !lively.is_empty() && (turned || live.has("currentPower"));
            let earthbent = !creature && is_kind(earth) && (plus != 0.0 || turned && !animated);
            let arrived =
                card.get("summoningSick").truthy() || card.get("summoningSickness").truthy();
            let fresh = sym!("fresh:{side}:{name}");
            if earthbent {
                (kind, creature) = (earth, true); // an earthbent land, whatever counters it has left
            } else if animated {
                // by which ability: one whose source is there, as far as the position shows
                let made_by = |kind: &Sym| {
                    let makers = &net.kinds[&(side, *kind)].animators;
                    makers.is_empty()
                        || makers.iter().any(|(q, maker)| {
                            let theirs =
                                players.iter().filter(|p| id_of(*q) == text_of(p.get("id")));
                            theirs
                                .flat_map(|p| maps(p, "battlefield"))
                                .any(|c| named_as(c) == *maker)
                        })
                };
                let awake = lively.iter().copied().find(made_by).unwrap_or(lively[0]);
                (kind, creature) = (awake, true);
            } else if !creature && net.has(fresh) && arrived {
                marking.add(fresh, 1.0); // it entered this turn (`animated_variants`)
            }
            let keywords_on: Vec<Sym> = live
                .get("keywords")
                .items()
                .iter()
                .map(text_of)
                .chain(worn.get(&instance).into_iter().flatten().copied())
                .chain(protections_given(observation, card, instance))
                .chain(
                    (creature
                        && stopped(observation, instance)
                        && !(attacking.contains(&instance) && card.get("tapped").truthy()))
                    .then(|| STILLED.into()),
                )
                .collect();
            if creature && !keywords_on.is_empty() && is_kind(kind) {
                // a keyword the Engine shows on it (granted this turn), or its Equipment gives: the kind derived for it
                kind = keyword_kind(net, side, kind, keywords_on);
            }
            // summoning sickness holds back a creature only, and not one with haste (CR 302.6, 702.10): a land or an
            // artifact that entered this turn taps at once; the haste of its kind, of its Equipment, or of the card as the
            // Engine shows it (a haste granted this turn); as blocks are declared, the defending player's creatures block,
            // sick or not (CR 302.6)
            let info = net.kinds.get(&(side, kind));
            let sick = arrived
                && creature
                && !(blocks_now && (side == me) != (active_now == me_id))
                && !info.is_some_and(|info| info.keywords.has("haste"))
                && !hasted.contains(&instance)
                && !card.get("flags").get("suspendedCastHaste").truthy() // (CR 702.62a)
                && !keywords(&definition).iter().any(|k| *k == "haste");
            let mut zone = if card.get("tapped").truthy() {
                "tapped"
            } else if sick {
                "new"
            } else {
                "bf"
            };
            let newcomers = tapped_newcomers(side, name);
            if sick && zone == "tapped" && net.has(newcomers) {
                marking.add(newcomers, 1.0); // untapped this turn, it can't attack yet (`tapped_arrivals`)
            }
            permanents.insert(instance, (side, kind));
            zones.insert(instance, zone);
            if creature && attacking.contains(&instance) {
                zone = "atk";
            } else if creature && blocking.contains(&instance) {
                zone = "blocking";
            }
            if let Some(info) = info.filter(|_| creature) {
                placed.insert(instance, (side, kind));
                let bigger = sym!("ctr:{side}:{kind}");
                if plus != 0.0 && net.has(bigger) {
                    marking.add(bigger, plus);
                }
                // the counters in a counted kind's body (`counted_kind`) are not counted again
                let minus = minus - (-(info.counted.unwrap_or(0) as f64)).max(0.0);
                let smaller = sym!("mctr:{side}:{kind}");
                if minus > 0.0 && net.has(smaller) {
                    marking.add(smaller, minus);
                }
            }
            let counters = card.get("counters");
            let loyalty = sym!("loyalty:{side}:{name}");
            if net.has(loyalty) && counters.has("loyalty") {
                marking.add(loyalty, number(counters.get("loyalty")));
                marking.set(sym!("loyaltyKnown:{side}:{name}"), 1.0); // `walkers_die`
            }
            let bare = sym!("lock:{side}:{name}:0");
            if counters.entries().is_empty() && net.has(bare) {
                marking.add(bare, 1.0); // (without a counter, it counters what costs nothing)
            }
            for (counter, amount) in counters.entries() {
                let amount = number(amount);
                let lock = sym!("lock:{side}:{name}:{}", amount as i64);
                if net.has(lock) {
                    marking.add(lock, 1.0); // the mana value it counters (`counter_locks`)
                }
                let own = sym!("pctr:{side}:{name}:{counter}");
                if net.has(own) {
                    marking.add(own, amount); // its own (`own_counter`)
                }
            }
            let lore = number(counters.get("lore"));
            let chapter = sym!("lore:{side}:{name}:{}", lore as i64);
            if lore != 0.0 && net.has(chapter) {
                marking.add(chapter, 1.0); // a Saga's chapter (`sagas`)
            }
            if net.equipment.contains_key(&(side, name)) {
                attachments.push((side, name, text_or(card.get("attachedTo"))));
            } else if types.contains("Aura") && card.get("attachedTo").truthy() {
                auras.push((side, name, holder_of(card)));
            }
            let marked = number(card.get("damageMarked"));
            if creature && net.has(sym!("dmgEach:{side}:{kind}")) {
                damaged.entry(kind).or_default().push(marked);
            } else if creature && marked > 0.0 {
                marking.add(sym!("dmg:{side}:{kind}"), marked);
            }
            if let Some(info) = info.filter(|_| creature) {
                // the live power and toughness the Engine computes (an Aura on it, a static, a pump) when it shows them;
                // else the printed ones with modifiers and counters
                let (power, toughness) = if live.has("currentPower") && live.has("currentToughness")
                {
                    live_kinds.insert(kind);
                    (
                        number(live.get("currentPower")),
                        number(live.get("currentToughness")),
                    )
                } else {
                    (
                        live_stat(card, &definition, "power"),
                        live_stat(card, &definition, "toughness"),
                    )
                };
                // (what its attack took off is not its kind's: `attack_power` counts it)
                let taken = if attacking.contains(&instance) {
                    taken_by_attack(observation, &turn_events, instance, whose)
                } else {
                    0.0
                };
                let own = power + taken - info.power;
                boosts.entry(kind).or_default().push(own);
                toughs
                    .entry(kind)
                    .or_default()
                    .push(toughness - info.toughness);
            }
            let place = sym!("{zone}:{side}:{kind}");
            if !net.has(place) {
                missing.insert(place, side);
            }
            marking.add(place, 1.0);
            marking.add(sym!("perms:{side}"), 1.0);
            let line = str_or(definition.get("typeLine").or(card.get("typeLine")));
            for (card_type, counted) in [
                ("Land", "lands"),
                ("Creature", "creatures"),
                ("Artifact", "artifacts"),
            ] {
                if line.contains(card_type) && !(card_type == "Creature" && no_creature(&name)) {
                    marking.add(sym!("{counted}:{side}"), 1.0);
                }
            }
            if creature && (animated || earthbent) && !turned {
                marking.add(sym!("creatures:{side}"), 1.0); // its type line does not say it
            }
            if net.has(typed_place(side, name, "any".into())) {
                // (a type no card of the list has pays for none of them)
                let kind = chosen_type(card, &definition).unwrap_or("any".into());
                let told = typed_place(side, name, kind);
                if net.has(told) {
                    marking.add(told, 1.0);
                }
            }
            if net.has(color_place(side, name, "any".into()))
                && let Some(color) = chosen_color(card, &definition)
            {
                let told = color_place(side, name, color);
                if net.has(told) {
                    marking.add(told, 1.0);
                }
            }
            if let Some((counter, pools)) = net.chosen_types.get(&(side, name)) {
                // the counters of the type it chose (`typed_counters`)
                let chosen = chosen_type(card, &definition);
                let pool = chosen
                    .and_then(|kind| pools.get(&kind))
                    .or_else(|| pools.get(&Sym::from(ANY_TYPE)));
                if let Some(pool) = pool {
                    marking.add(*pool, number(counters.get(counter.as_str())));
                }
            }
            if let Some(places) = named_by.get(&(side, name)) {
                let chosen = chosen_name(card, &definition, observation);
                let told = places
                    .iter()
                    .find(|p| p.as_str().splitn(4, ':').nth(3) == Some(chosen.as_str()));
                if let Some(told) = told {
                    marking.add(*told, 1.0); // the card name it chose (`chosen_names`)
                }
            }
            if let Some(known) = net.cards.get(&sym!("{side}:{name}")) {
                for (target, weight) in known
                    .presence
                    .iter()
                    .filter(|(target, _)| !target.starts_with("landDrops:"))
                {
                    // (the land drops left are read from the observation)
                    let more = weight.value(&marking);
                    marking.add(*target, more);
                }
                gated.extend(&known.gated);
            }
        }
        for (on, holds, arcs) in gated {
            // a static whose condition holds adds its arcs, read once the side's permanents are all there
            if holds.holds(&marking) {
                marking.add(*on, 1.0);
                for (target, weight) in arcs {
                    let more = weight.value(&marking);
                    marking.add(*target, more);
                }
            }
        }
        let here = format!("{side}:");
        for (_, card) in net.cards.iter().filter(|(key, _)| key.starts_with(&here)) {
            for (on, holds, arcs) in &card.own_size {
                if holds.holds(&marking) {
                    marking.set(*on, 1.0); // (on the kind, not once per copy)
                    for (target, weight) in arcs {
                        let more = weight.value(&marking);
                        marking.add(*target, more);
                    }
                }
            }
        }
        // (a third has no exact float: three times it would fall short of the whole, and an exact attack of the life left. On
        // this grid sums are exact: a power is rounded up and a toughness down, so what is reached together counts as reached)
        let mean =
            |values: &[f64]| GRID * values.iter().fold(0.0, |sum, v| sum + v) / values.len() as f64;
        for (kind, values) in &boosts {
            // one kind, one power: the creatures' live power differs from the kind's by its average; the side's anthem, which
            // the net adds itself, is out of a live power
            let anthem = if live_kinds.contains(kind) {
                marking.at(sym!("anthem:{side}"))
            } else {
                0.0
            };
            let bonus = mean(values).ceil() / GRID - anthem;
            // the live value replaces what a static's presence put on the kind (an anthem whose condition does not hold now
            // adds nothing), a zero too
            let place = sym!("boost:{side}:{kind}");
            if bonus != 0.0 || marking.at(place) != 0.0 {
                marking.set(place, bonus);
            }
        }
        for (kind, values) in &damaged {
            // the kind's damage is on one creature (`dmg`), on top of what each has (`dmgEach`): what the least damaged one
            // has is on each, the most damaged one carries the rest. Bounded: a third creature's damage between the two is
            // read as the least
            let each = if values.len() > 1 {
                values.iter().copied().fold(f64::INFINITY, f64::min)
            } else {
                0.0
            };
            let worst = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if each > 0.0 {
                marking.add(sym!("dmgEach:{side}:{kind}"), each);
            }
            if worst > each {
                marking.add(sym!("dmg:{side}:{kind}"), worst - each);
            }
        }
        for (kind, values) in &toughs {
            let place = sym!("tough:{side}:{kind}");
            if values.iter().any(|v| *v != 0.0) || marking.at(place) != 0.0 {
                marking.set(place, mean(values).floor() / GRID);
            }
        }
        for kind in boosts.keys() {
            // a derived kind's power also reads its parents' lasting bonuses (`lineage`): its own place holds what the live
            // value adds to them (set order; `toughs` has the same kinds)
            let line = lineage(*kind, &net.kinds[&(side, *kind)]);
            for zone in ["boost", "tough"] {
                let place = sym!("{zone}:{side}:{kind}");
                let parents = line[1..]
                    .iter()
                    .fold(0.0, |sum, k| sum + marking.at(sym!("{zone}:{side}:{k}")));
                if parents != 0.0 && marking.has(place) {
                    marking.add(place, -parents);
                }
            }
        }
        if let Some(deck) = decks
            .and_then(|decks| decks.get(&me))
            .filter(|deck| side == me && !deck.is_empty())
        {
            let mut known: Map<Sym, i64> = Map::default();
            for card in main_deck(deck) {
                count(
                    &mut known,
                    definition(&card)
                        .find("name")
                        .map_or_else(|| "".into(), text_of),
                );
            }
            for (name, copies) in known {
                let left = copies - seen.get(&name).copied().unwrap_or(0);
                let place = sym!("lib:me:{name}");
                if left > 0 && net.has(place) {
                    marking.set(place, left as f64);
                }
            }
        }
        let pool = player.get("manaPool");
        for unit in if pool.is_list() { pool.items() } else { &[] } {
            // a unit of the pool, as the Engine shows it: {"symbol": "W"} (or a bare symbol)
            let symbol = if unit.is_map() {
                unit.get("symbol").or(unit.get("color"))
            } else {
                unit
            };
            let symbol = if symbol.truthy() {
                symbol.py_str()
            } else {
                "C".to_owned()
            };
            let color: String = symbol
                .trim_matches(['{', '}'])
                .chars()
                .take(1)
                .flat_map(char::to_uppercase)
                .collect();
            let color = if COLORS.contains(&color) {
                color.as_str()
            } else {
                "C"
            };
            marking.add(sym!("mana:{side}:{color}"), 1.0);
            marking.add(sym!("mana:{side}"), 1.0);
        }
    }
    let active = if active_now == me_id {
        me
    } else {
        "opponent".into()
    };
    let step = observation.get("step");
    let mut step = if step.truthy() {
        engine_step(&text_of(step)).unwrap_or("main1")
    } else {
        "main1"
    };
    if step == "combatDamage" && first_strikes_only(net, observation, combat, &placed) {
        step = "firstStrikeDamage";
    }
    set_phase(&mut marking, &net.players, active, step.into());
    combat_progress(net, &mut marking, combat, &placed, step);
    for modifier in
        maps(observation, "ruleModifiers").filter(|m| m.kind() == "protectionFromEverything")
    {
        // a player with protection from everything until their next turn (The One Ring)
        let held = if by(modifier) == me_id {
            "me"
        } else {
            "opponent"
        };
        for place in net
            .players
            .iter()
            .map(|source| sym!("prevent:{held}:{source}:{PROTECTED}"))
            .filter(|p| net.has(*p))
        {
            marking.set(place, BIG_GUARD);
        }
    }
    for modifier in
        maps(observation, "ruleModifiers").filter(|m| m.kind() == "delayedSpellCastTrigger")
    {
        let mine = text_of(modifier.get("playerId")) == me_id;
        let side = if mine { "me" } else { "opponent" };
        copies_owed(net, &mut marking, side.into(), modifier);
    }
    // a delayed trigger that waits for its step and stands on its own (`later_triggers`)
    for modifier in maps(observation, "ruleModifiers").filter(|m| m.kind() == "delayedStepTrigger")
    {
        let side = if text_of(modifier.get("controllerId")) == me_id {
            "me"
        } else {
            "opponent"
        };
        mana_owed(net, &mut marking, side.into(), modifier); // (a countered spell's)
        let source = modifier.get("sourceCard").get("definition");
        let name = text_of(source.get("name"));
        let name = faces.get(&name).copied().unwrap_or(name);
        let front = format!("later:{side}:{name}:");
        let place = net.places.keys().find(|p| {
            p.strip_prefix(&front).is_some_and(|path| {
                let installed = node_at(source.get("rules"), path.into());
                installed.get("effects").truthy()
                    && installed.get("effects") == modifier.get("effects")
            })
        });
        if let Some(place) = place {
            marking.add(*place, 1.0);
        }
    }
    // the creatures a delayed trigger will sacrifice or exile (CR 603.7c): the very ones it named as it was made
    // (`delayed_exile_moves`)
    for modifier in maps(observation, "ruleModifiers").filter(|m| m.kind() == "delayedStepTrigger")
    {
        let leaves = |e: &&Ir| match e.kind() {
            "sacrificePermanents" | "sacrificePermanent" | "exilePermanent" => true,
            "moveCards" => e.get("to").kind() == "exile",
            _ => false,
        };
        let owed = modifier.get("effects").walk().iter().any(leaves);
        let Some(step) = engine_step(modifier.get("step").text()).filter(|_| owed) else {
            continue;
        };
        let side = if text_of(modifier.get("controllerId")) == me_id {
            "me"
        } else {
            "opponent"
        };
        let named = ["capturedBindings", "effects"].map(|key| modifier.get(key));
        for (instance, (_, kind)) in &placed {
            let place = sym!("delayed:{side}:{kind}:{step}");
            if net.has(place) && named.iter().any(|held| says(held, *instance)) {
                marking.add(place, 1.0);
            }
        }
    }
    // a regeneration shield on a creature (CR 701.15a): on its kind, when the net reads shields
    for modifier in maps(observation, "ruleModifiers").filter(|m| m.kind() == "regenerationShield")
    {
        if let Some((side, kind)) = placed.get(&instance_of(modifier)) {
            let shield = sym!("shield:{side}:{kind}");
            if net.has(shield) {
                marking.add(shield, 1.0);
            }
        }
    }
    for (side, name, holder) in attachments {
        // an Equipment is attached to a creature of a kind, or to nothing
        let carrier = placed.get(&holder).copied();
        let mut place = match carrier {
            Some((q, kind)) if q == side => sym!("carry:{side}:{name}:{kind}"),
            _ => sym!("loose:{side}:{name}"),
        };
        if let Some(carrier) = carrier.filter(|_| !net.has(place))
            && let Some(info) = net.kinds.get(&carrier)
        {
            // on a creature in the kind its keywords made: carried by its own kind
            let line = lineage(carrier.1, info);
            place = sym!("carry:{side}:{name}:{}", line[line.len() - 1]);
        }
        if net.has(place) {
            marking.add(place, 1.0);
        }
        // its bonus is on the kind that wears it (`equipment_moves`): one derived from that kind until end of turn reads it
        // there, and leaves it there. Not when another creature is in that kind: it would have it too
        if let Some((_, kind)) = carrier.filter(|(q, _)| *q == side)
            && let (Some(info), Some(gear)) = (
                net.kinds.get(&(side, kind)),
                net.equipment.get(&(side, name)),
            )
            && let Some(ends) = info.base.filter(|b| !b.is_empty() && *b != kind)
            && info.parents.contains(&ends)
            && !placed.values().any(|held| *held == (side, ends))
        {
            for (zone, more) in [("boost", gear.power), ("tough", gear.toughness)] {
                if more != 0.0 {
                    marking.add(sym!("{zone}:{side}:{ends}"), more);
                    marking.add(sym!("{zone}:{side}:{kind}"), -more);
                }
            }
        }
    }
    for (side, name, holder) in auras {
        // an Aura on a creature of a kind (`auras_fall` sends it to the graveyard with it), or on a land by name
        // (`land_attach_variants`)
        let Some((q, mut kind)) = placed
            .get(&holder)
            .or_else(|| permanents.get(&holder))
            .copied()
        else {
            continue;
        };
        if !placed.contains_key(&holder) {
            // a land: it is the land `land+Aura`, in the zone it is in
            let enchanted = land_aura_kind(&kind, &name);
            let zone = zones.get(&holder).copied().unwrap_or("bf");
            let (was, now) = (sym!("{zone}:{q}:{kind}"), sym!("{zone}:{q}:{enchanted}"));
            if net.has(now) && marking.at(was) >= 1.0 {
                marking.add(was, -1.0);
                marking.add(now, 1.0);
                kind = enchanted;
            }
        }
        let place = sym!("enchants:{side}:{name}:{q}:{kind}");
        if net.has(place) {
            marking.add(place, 1.0);
        }
    }
    mark_granted_abilities(net, &mut marking, observation, &placed);
    main_phase_marks(net, &mut marking, &turn_events, &|event| {
        permanents.get(&instance_of(event)).copied()
    });
    super::speed::speed_marks(net, &mut marking, &turn_events, active, &sides);
    let active_player = player_of(&sides, active);
    let remaining = active_player.get("landPlaysRemaining");
    let drops = if matches!(remaining, Ir::Int(_) | Ir::Float(_) | Ir::Bool(_)) {
        number(remaining)
    } else {
        1.0 + marking.at(sym!("extraLand:{active}"))
    };
    marking.set(sym!("landDrops:{active}"), drops);
    if step == "declareAttackers" {
        // attackers are being declared: every creature not declared yet may still be (the pass into the step fills this; the
        // Engine may show the declarations one by one)
        let declared = maps(active_player, "battlefield")
            .filter(|c| attacking.contains(&text_or(c.get("instanceId"))))
            .count();
        let attacks = sym!("attacks:{active}");
        if turn_events.iter().any(|e| e.kind() == "attackDeclared") {
            // the declaration is done (`attacks_declared_first`): priority in the step, no attack left
            marking.set(attacks, 0.0);
        } else {
            let left = marking.at(sym!("creatures:{active}")) - declared as f64;
            marking.set(attacks, if left > 0.0 { left } else { 0.0 });
            // not finished yet: the attack triggers of the creatures declared so far are still to come (the Engine puts them
            // on the stack once the declaration is done, CR 508.3a)
            let mut declared: Vec<Sym> = attacking.iter().copied().collect();
            declared.sort();
            // (in turn: what counts the attackers already there reads those declared before)
            let holders: Vec<_> = declared
                .iter()
                .filter_map(|instance| placed.get(instance))
                .collect();
            let mut before = marking.clone();
            for (side, kind) in &holders {
                before.set(sym!("atk:{side}:{kind}"), 0.0);
            }
            for (side, kind) in holders {
                let Some(attack) = net.transitions.get(sym!("attack:{side}:{kind}")) else {
                    continue;
                };
                for (place, weight) in attack
                    .outputs
                    .iter()
                    .filter(|(place, _)| place.starts_with("trig:") || place.starts_with(DECLARED))
                {
                    let more = weight.value(&before);
                    marking.add(*place, more);
                }
                before.add(sym!("atk:{side}:{kind}"), 1.0);
            }
        }
    }
    let used = used_this_turn(active_player, turn);
    let front = format!("once:{active}:");
    for place in net.places.keys().filter(|p| p.starts_with(&front)) {
        marking.set(*place, truth(!used.contains(&Sym::from(parts(*place).2))));
    }
    held_links(net, &mut marking, &sides);
    count_types(net, &mut marking, "any".into());
    for (counted_place, counted) in &net.counted {
        // the count bonuses are in the bonuses the Engine shows; a kind with none out keeps its own
        let mut whole = counted.value(&marking);
        if let Some(per) = net.counted_per.get(counted_place) {
            whole = floor_div_f(whole, *per);
        }
        marking.set(*counted_place, whole);
    }
    let there = |marking: &Marking, holder: &str| {
        BATTLEFIELD_ZONES
            .iter()
            .any(|zone| marking.at(sym!("{zone}:{holder}")) != 0.0)
    };
    for (counted_place, holder, bonus_place, unit) in &net.count_unborn {
        if there(&marking, holder) {
            continue;
        }
        let added = unit * marking.at(*counted_place);
        marking.add(*bonus_place, added);
        // a creature of a kind derived from it (an Aura's keywords) reads this bonus through its lineage: its own place, set
        // from its live power, gives it back
        let (side, kind) = holder.as_str().split_once(':').unwrap_or_default();
        let stat = parts(*bonus_place).0;
        for ((q, derived), _) in net.kinds.iter().filter(|((q, derived), info)| {
            *q == *side && *derived != *kind && info.parents.iter().any(|parent| *parent == *kind)
        }) {
            if there(&marking, &format!("{q}:{derived}")) {
                marking.add(sym!("{stat}:{q}:{derived}"), -added);
            }
        }
    }
    for q in net.players.iter().copied() {
        let names = sym!("landNames:{q}");
        if net.has(names) {
            // (`land_names` keeps it from here on)
            let lands: Set<Sym> = net
                .transitions
                .values()
                .filter(|t| t.is("land") && t.side == Some(q))
                .filter_map(|t| t.card)
                .collect();
            marking.set(
                names,
                lands
                    .iter()
                    .filter(|name| {
                        ["bf", "tapped"]
                            .iter()
                            .any(|zone| marking.at(sym!("{zone}:{q}:{name}")) >= 1.0)
                    })
                    .count() as f64,
            );
        }
    }
    // a graveyard replaced by exile for the turn (`graveyard_stays`): the cards there now were there before
    for (q, player) in &sides {
        let mark = sym!("gyExileEot:{q}");
        if !net.has(mark) {
            continue;
        }
        let owner = text_of(player.get("id"));
        let turn = number(observation.get("turnNumber"));
        let installed = maps(observation, "ruleModifiers").filter(|m| {
            let (replacement, by) = (m.get("replacement"), text_of(m.get("controllerId")));
            m.kind() == "createdGraveyardDestinationReplacement"
                && !m.has("objectIds")
                && number(m.get("expiresAfterTurn")) >= turn
                && replacement.get("to").kind() == "exile"
                && match replacement.get("graveyardOwners").kind() {
                    "controllerOf" => by == owner,
                    "opponentsOf" => by != owner,
                    _ => true,
                }
        });
        let installed = installed.count() as f64;
        marking.set(mark, installed);
        let front = format!("stays:{q}:");
        for place in net.places.keys().filter(|p| p.starts_with(&front)) {
            let there = marking.at(sym!("gy:{q}:{}", &place.as_str()[front.len()..]));
            marking.set(*place, if installed >= 1.0 { there } else { 0.0 });
        }
    }
    // replaced for as long as a permanent stays: whatever is there now was there before it came
    for (q, _) in &sides {
        let front = format!("keeps:{q}:");
        let replaced = marking.at(sym!("gyExile:{q}")) >= 1.0;
        for place in net.places.keys().filter(|p| p.starts_with(&front)) {
            let there = marking.at(sym!("gy:{q}:{}", &place.as_str()[front.len()..]));
            marking.set(*place, if replaced { there } else { 0.0 });
        }
    }
    for (product, (casts, there)) in &net.per_cast {
        let copies: f64 = there.iter().fold(0.0, |sum, p| sum + marking.at(*p));
        marking.set(*product, marking.at(*casts) * copies);
    }
    (marking.compact(), missing)
}

/// The card types in a player's graveyard, or in every graveyard (`any`), as `graveyard_types` counts them.
pub fn count_types(net: &PetriNet, marking: &mut Marking, whose: Sym) {
    if !net.has(sym!("gyTypes:{whose}")) {
        return;
    }
    for start in [format!("gyType:{whose}:"), format!("gyTypesFrom:{whose}:")] {
        for t in net
            .transitions
            .values()
            .filter(|t| t.id.starts_with(&start) && t.id.ends_with(":gains"))
        {
            if t.guards.iter().all(|g| g.holds(&*marking)) {
                for (place, weight) in &t.outputs {
                    let more = weight.value(&*marking);
                    marking.add(*place, more);
                }
            }
        }
    }
}

/// An activated ability granted this turn (an `abilityGranted` event) to a creature on the battlefield: a `granted` token on
/// its kind, for the piece whose rule is that ability; one the creature has activated since is used up (only for a creature
/// with no activated ability of its own, whose activations can be told apart).
pub fn mark_granted_abilities(
    net: &PetriNet,
    marking: &mut Marking,
    observation: &Ir,
    placed: &Placed,
) {
    let turn = observation.get("turnNumber");
    let events: Vec<&Ir> = maps(observation, "events")
        .filter(|e| e.get("turnNumber") == turn)
        .collect();
    for event in events.iter().filter(|e| e.kind() == "abilityGranted") {
        let ability = event.get("detail").get("ability");
        let Some((side, kind)) = placed
            .get(&text_or(event.get("cardInstanceId")))
            .filter(|_| ability.is_map())
        else {
            continue;
        };
        let rule = ability.without(&["temporaryUntilTurn"]);
        let front = format!("{side}:");
        let piece = net.cards.iter().find(|(key, card)| {
            key.starts_with(&front)
                && key.contains(":granted:")
                && card.rules.first() == Some(&rule)
        });
        let Some(piece) = piece.map(|(key, _)| &key.as_str()[front.len()..]) else {
            continue;
        };
        let place = sym!("granted:{side}:{piece}:{kind}");
        if !net.has(place) {
            continue;
        }
        let own = net
            .cards
            .get(&sym!("{side}:{kind}"))
            .map_or(&[][..], |card| card.rules.as_slice());
        let used = !own.iter().any(|r| r.kind() == "activatedAbility")
            && events.iter().any(|e| {
                e.kind() == "activatedAbilityPutOnStack"
                    && e.get("cardInstanceId") == event.get("cardInstanceId")
                    && number(e.get("sequence")) > number(event.get("sequence"))
            });
        if !used {
            marking.add(place, 1.0);
        }
    }
}

/// Is a combat damage step the Engine names `combatDamage` the first-strike one (CR 510.4)? Since the attackers were
/// declared (the events going back that far), a first or double striker among the combatants has dealt damage and no other
/// combatant has.
pub fn first_strikes_only(net: &PetriNet, observation: &Ir, combat: &Ir, placed: &Placed) -> bool {
    let events: Vec<&Ir> = maps(observation, "events").collect();
    let Some(start) = events
        .iter()
        .rposition(|e| matches!(e.kind(), "attackDeclared" | "attackerDeclared"))
    else {
        return false;
    };
    let dealt: Set<Sym> = events[start..]
        .iter()
        .filter(|e| e.kind() == "damageDealt")
        .map(|e| text_of(e.get("detail").get("source")))
        .collect();
    let combatants: Set<Sym> = [("attackerId", "attackers"), ("blockerId", "blockers")]
        .into_iter()
        .flat_map(|(key, group)| maps(combat, group).map(move |e| text_of(e.get(key))))
        .collect();
    let early = |c: &Sym| {
        placed.get(c).is_some_and(|holder| {
            let keywords = &net.kinds[holder].keywords;
            keywords.has("firstStrike") || keywords.has("doubleStrike")
        })
    };
    let (quick, slow): (Vec<Sym>, Vec<Sym>) = combatants.into_iter().partition(early);
    quick.iter().any(|c| dealt.contains(c)) && !slow.iter().any(|c| dealt.contains(c))
}

/// Where an attacker stands in the combat. A blocked attacker stays blocked (CR 509.1h): it sits in its BlockedBy pair place,
/// not in `atk`, where it would hit the player. Damage is dealt as its step begins (CR 510.2), so the strikes of the steps up
/// to the current one are dealt: an unblocked attacker has moved on to `struck` or `done`, and a pair owes only the later
/// ones.
pub fn combat_progress(
    net: &PetriNet,
    marking: &mut Marking,
    combat: &Ir,
    placed: &Placed,
    step: &str,
) {
    let Some(now) = step_index(step) else { return };
    let owed = |holder: (Sym, Sym)| {
        strike_steps(&net.kinds[&holder].keywords)
            .iter()
            .filter(|s| step_index(s).is_some_and(|at| at > now))
            .count()
    };
    let mut blockers_of: Map<Sym, Vec<Sym>> = Map::default();
    for entry in maps(combat, "blockers") {
        blockers_of
            .entry(text_of(entry.get("attackerId")))
            .or_default()
            .push(text_of(entry.get("blockerId")));
    }
    for entry in maps(combat, "attackers") {
        let attacker = text_of(entry.get("attackerId"));
        let Some((p, a)) = placed.get(&attacker).copied() else {
            continue;
        };
        let free = sym!("atk:{p}:{a}");
        if marking.at(free) < 1.0 {
            continue;
        }
        let info = &net.kinds[&(p, a)];
        let due = owed((p, a));
        let Some(blocked_by) = blockers_of.get(&attacker) else {
            if due < strike_steps(&info.keywords).len() && !info.keywords.has(STILLED) {
                marking.add(free, -1.0);
                marking.add(
                    sym!("{}:{p}:{a}", if due != 0 { "struck" } else { "done" }),
                    1.0,
                );
            }
            continue;
        };
        // blocked by what the net has no pair for: it still does not hit the player (CR 509.1h)
        let stays_blocked = |marking: &mut Marking| {
            let done = sym!("done:{p}:{a}");
            if net.has(done) {
                marking.add(free, -1.0);
                marking.add(done, 1.0);
            }
        };
        let blockers: Vec<(Sym, Sym)> = blocked_by
            .iter()
            .filter_map(|b| placed.get(b))
            .copied()
            .collect();
        if blockers.len() != blocked_by.len() || blockers.iter().any(|(q, _)| *q != blockers[0].0) {
            stays_blocked(marking); // a blocker no kind names
            continue;
        }
        let q = blockers[0].0;
        let names: Vec<Sym> = blockers.iter().map(|(_, b)| *b).collect();
        // the first blocker (two with menace) in the pair, the others helping; the division of the damage is still to assign
        let pairs = (0..names.len()).flat_map(|i| {
            (0..names.len())
                .filter(move |j| *j != i)
                .map(move |j| (i, j))
        });
        let mut heads = names
            .iter()
            .map(|x| vec![*x])
            .chain(pairs.map(|(i, j)| vec![names[i], names[j]]));
        let label = |order: &[Sym]| {
            order
                .iter()
                .map(|b| b.as_str())
                .collect::<Vec<_>>()
                .join("+")
        };
        let Some(order) = heads.find(|o| net.has(sym!("pair:{p}:{a}:{q}:{}", label(o)))) else {
            stays_blocked(marking);
            continue;
        };
        let mut helpers = names.clone();
        for b in &order {
            if let Some(at) = helpers.iter().position(|h| h == b) {
                helpers.remove(at);
            }
        }
        if helpers
            .iter()
            .any(|b| !net.has(sym!("help:{p}:{a}:{q}:{b}")))
        {
            stays_blocked(marking);
            continue;
        }
        let label = label(&order);
        marking.add(free, -1.0);
        marking.add(sym!("pair:{p}:{a}:{q}:{label}"), 1.0);
        marking.add(sym!("blockedKind:{p}:{a}"), 1.0);
        marking.add(sym!("owedA:{p}:{a}:{q}:{label}"), due as f64);
        for b in order {
            marking.add(sym!("owedB:{p}:{a}:{q}:{label}:{b}"), owed((q, b)) as f64);
            marking.add(sym!("firstB:{p}:{a}:{q}:{b}"), 1.0);
        }
        for b in helpers {
            marking.add(sym!("help:{p}:{a}:{q}:{b}"), 1.0);
            marking.add(sym!("helped:{p}:{a}"), 1.0);
            if info.keywords.has("trample") {
                let deadly = info.keywords.has("deathtouch");
                let toughness = if deadly {
                    1.0
                } else {
                    toughness_left(q, b, &net.kinds[&(q, b)]).value(&*marking)
                };
                marking.add(sym!("helpTough:{p}:{a}"), toughness);
            }
            marking.add(sym!("owedH:{p}:{a}:{q}:{b}"), owed((q, b)) as f64);
        }
    }
}

/// A creature's live `stat` ("power" or "toughness"): the printed one, its modifier and +1/+1 and -1/-1 counters, as the
/// SDK's `Card.power`.
pub fn live_stat(card: &Ir, definition: &Ir, stat: &str) -> f64 {
    let printed = str_or(definition.get(stat));
    let digits = printed.trim_start_matches('-');
    let plain = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    let base: f64 = if plain {
        printed.parse().expect("a printed number")
    } else {
        0.0
    };
    base + number(card.get(&format!("{stat}Modifier"))) + counter_on(card, "+1/+1")
        - counter_on(card, "-1/-1")
}

/// The depth of the known cards on top of a library a net needs for this observation (the `observation` of a decision): the
/// most known top cards of a player (the reader's `libSeen`), and one more for a card put on top of them, so it does not push
/// the last known one out; `KNOWN_DEPTH` at least, `KNOWN_DEPTH_CAP` at most.
pub fn known_library_depth(observation: &Ir) -> usize {
    let known = maps(observation, "players")
        .map(|p| known_top(p.get("library").items()))
        .max()
        .unwrap_or(0);
    (known + 1).clamp(KNOWN_DEPTH, KNOWN_DEPTH_CAP)
}

/// A card the Engine shows face down to the viewer: hidden in its zone, or with no name.
pub fn hidden_card(card: &Ir) -> bool {
    text_of(card.get("instanceId")).starts_with("hidden:")
        || matches!(card_name(card).as_str(), "" | "Hidden card")
}

/// The colour of a protection's quality: a printed one is a word, one chosen as the ability resolves a test of the source.
fn quality_color(quality: &Ir) -> Option<char> {
    // colourless, when chosen: "it has no colours"
    if quality.kind() == "compare"
        && quality.get("operator").text() == "=="
        && quality.get("left").kind() == "colorCountOf"
        && number(quality.get("right").get("value")) == 0.0
    {
        return Some(COLORLESS);
    }
    let chosen = quality.kind() == "colorContains";
    let word = if chosen {
        quality.get("value")
    } else {
        quality
    };
    color_word(&word.text().to_lowercase())
}

/// The protections from a colour this creature has now (CR 702.16): the Engine shows that it has protection among its
/// keywords, and keeps what it is from with the effect, or among the card's rules when the ability is given to it.
fn protections_given<'a>(
    observation: &'a Ir,
    card: &'a Ir,
    instance: Sym,
) -> impl Iterator<Item = Sym> + 'a {
    let turn = number(observation.get("turnNumber"));
    maps(observation, "ruleModifiers")
        .filter(move |m| {
            m.kind() == "temporaryProtection" && text_of(m.get("cardInstanceId")) == instance
        })
        // (a permanent that left and came back is a new one, CR 400.7)
        .filter(move |m| {
            let bound = m.get("zoneIdentity");
            let mut held = flags(card).filter_map(|(flag, on)| {
                on.then(|| flag.as_str().strip_prefix("trackedZoneObject:"))?
            });
            !m.has("zoneIdentity") || held.next().unwrap_or("") == bound.text()
        })
        .filter(move |m| {
            m.get("expiresAfterTurn").is_null() || number(m.get("expiresAfterTurn")) >= turn
        })
        .flat_map(|m| m.get("from").items())
        .chain(
            card.get("definition")
                .get("rules")
                .items()
                .iter()
                .flat_map(|rule| {
                    let alone = (rule.kind() == "keywordAbility").then(|| rule.get("ability"));
                    let group = rule.get("abilities").items().iter();
                    let held = alone.into_iter().chain(group);
                    held.filter(|a| a.kind() == "protection")
                        .flat_map(|a| a.get("from").items())
                }),
        )
        .filter_map(quality_color)
        .map(|color| protection_keyword([color]))
}

/// Whether all the combat damage dealt to this creature and by it is prevented this turn (`stopped_attackers`): the Engine
/// keeps one shield for each.
fn stopped(observation: &Ir, instance: Sym) -> bool {
    let turn = number(observation.get("turnNumber"));
    let whole = |m: &&Ir| {
        m.kind() == "damagePreventionShield"
            && m.get("combatOnly").truthy()
            && m.get("remaining").is_null()
            && !m.get("nextTimeOnly").truthy()
            && (m.get("expiresAfterTurn").is_null() || number(m.get("expiresAfterTurn")) >= turn)
    };
    let (mut to, mut by) = (false, false);
    for shield in maps(observation, "ruleModifiers").filter(whole) {
        let (recipient, source) = (shield.get("recipient"), shield.get("sourcePermanentId"));
        let aimed = *recipient.get("permanentId") == *instance;
        let dealt = *source == *instance;
        to |= aimed && (source.is_null() || dealt);
        by |= dealt && (recipient.is_null() || aimed);
    }
    to && by
}

/// The flags of a card, set or not.
fn flags(card: &Ir) -> impl Iterator<Item = (Sym, bool)> + '_ {
    let flags = card.get("flags");
    flags
        .entries()
        .iter()
        .map(|(f, v)| (*f, v.truthy()))
        .chain(flags.items().iter().map(|f| (text_of(f), true)))
}

/// The Engine's incarnation number of a card where it is (a new one each time it changes zone), from its
/// `trackedZoneObject:object:incarnation:<n>:...` flag.
pub fn incarnation(card: &Ir) -> Option<i64> {
    flags(card).find_map(|(flag, _)| {
        let (number, _) = flag
            .as_str()
            .strip_prefix("trackedZoneObject:object:incarnation:")?
            .split_once(':')?;
        number
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| number.parse().ok())?
    })
}

/// The names of `player`'s permanents whose once-per-turn ability is used this turn (every copy of the name: one copy still
/// free keeps the name's `once:` place).
pub fn used_this_turn(player: &Ir, turn: &Ir) -> Set<Sym> {
    if turn.is_null() {
        return Set::default();
    }
    let marks = ONCE_PER_TURN_FLAGS.map(|kind| sym!("{kind}:turn:{}", turn.py_str()));
    let (mut used, mut free): (Set<Sym>, Set<Sym>) = Default::default();
    for card in maps(player, "battlefield") {
        let spent = flags(card).any(|(flag, on)| on && marks.contains(&flag));
        (if spent { &mut used } else { &mut free }).insert(card_name(card));
    }
    used.retain(|name| !free.contains(name));
    used
}

/// A card held in exile by a permanent on the battlefield until it leaves (`held:`, read by its leave trigger): the Engine
/// does not list the link, so each such source takes the exiled permanent card that changed zone first after it entered (the
/// next incarnation number), one card per source.
pub fn held_links(net: &PetriNet, marking: &mut Marking, sides: &Map<Sym, Ir>) {
    let (mut sources, mut exiled): (Vec<(i64, Sym, Sym)>, Vec<(i64, Sym, Sym)>) =
        Default::default();
    for side in net.players.iter().copied() {
        let player = player_of(sides, side);
        let numbered = |zone: &str| -> Vec<(i64, Sym, Sym)> {
            maps(player, zone)
                .filter_map(|card| Some((incarnation(card)?, side, card_name(card))))
                .collect()
        };
        sources.extend(numbered("battlefield").into_iter().filter(|(_, _, name)| {
            let front = format!("held:{side}:{name}:");
            net.places.keys().any(|p| p.starts_with(&front))
        }));
        exiled.extend(numbered("exile")); // in its owner's exile
    }
    sources.sort();
    exiled.sort();
    let mut taken: Set<i64> = Set::default();
    for (number, side, name) in sources {
        for (later, owner, card) in &exiled {
            let place = sym!("held:{side}:{name}:{owner}:{card}");
            if *later > number && !taken.contains(later) && net.has(place) {
                marking.add(place, 1.0);
                taken.insert(*later);
                break;
            }
        }
    }
}

pub fn card_name(card: &Ir) -> Sym {
    let own = definition(card);
    let name = text_or(own.get("name").or(card.get("name")));
    match name.as_str().strip_suffix(" Token") {
        Some(plain) if own.get("isToken").truthy() => plain.into(), // a token set up by a position: "Saproling Token"
        _ => name,
    }
}

/// An effect that changes the rules for a time, installed and not over yet (the Engine says when it ends).
fn in_force(event: &Ir, turn: &Ir) -> bool {
    let detail = event.get("detail");
    let (last, before) = (detail.get("expiresAfterTurn"), detail.get("endsBeforeTurn"));
    event.kind() == "temporaryStaticModifiersInstalled"
        && (last.is_null() || number(turn) <= number(last))
        && (before.is_null() || number(turn) < number(before))
}
/// The triggers this player installed that weaken attackers and still wait for their turn (`weakens_attackers`): each
/// source, as `source_named` reads it, and the power lost.
fn weakening(observation: &Ir, player: Sym) -> Vec<(Ir, f64)> {
    maps(observation, "ruleModifiers")
        .filter(|m| {
            m.kind() == "delayedTriggeredAbility"
                && m.get("event").kind() == "permanentAttacks"
                && text_of(m.get("controllerId")) == player
        })
        .filter_map(|m| {
            let [effect] = m.get("effects").items() else {
                return None;
            };
            Some((ir!({"detail": m.clone()}), weakened_by(effect)?))
        })
        .collect()
}
/// The power such triggers of the other player already took off this attacker this turn: as many as resolved.
fn taken_by_attack(observation: &Ir, events: &[&Ir], attacker: Sym, controller: Sym) -> f64 {
    let players = maps(observation, "players").map(|p| text_of(p.get("id")));
    let mut losses: Vec<f64> = players
        .filter(|p| *p != controller)
        .flat_map(|p| weakening(observation, p))
        .map(|(_, less)| less)
        .collect();
    let mut taken = 0.0;
    for event in events {
        let detail = event.get("detail");
        if event.kind() != "powerToughnessModified"
            || text_of(event.get("cardInstanceId")) != attacker
            || text_of(event.get("playerId")) == controller
            || number(detail.get("toughness")) != 0.0
        {
            continue;
        }
        let less = -number(detail.get("power"));
        if let Some(at) = losses.iter().position(|loss| *loss == less) {
            taken += losses.swap_remove(at);
        }
    }
    taken
}
/// Is the card an effect came from called `name` in the net: by its own name, its whole card's or a face's?
fn source_named(event: &Ir, name: &str) -> bool {
    let source = event.get("detail").get("sourceCard");
    let held = [
        source.get("definition").get("name").text(),
        source.get("name").text(),
    ];
    held.iter()
        .any(|own| *own == name || own.split(" // ").any(|face| face == name))
        || name.split(" // ").any(|face| held.contains(&face))
}
