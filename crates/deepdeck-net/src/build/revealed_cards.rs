//! "Reveal the top card of your library. You may cast it without paying its mana cost if it's a spell with lesser mana
//! value. If you don't cast it, put it into your hand" (CR 701.20, 608.2g): the card on top is named by chance, offered
//! when it may be cast, and goes where the ability says otherwise.

use super::core::Builder;
use super::tools::{none_in, one, parts, some_in, tok, waits_for};
use crate::cards::readers::{
    Exiled, Give, OPTIONAL_EFFECTS, controller_of_self, gives, mana_value, number,
};
use crate::moves::OPEN;
use crate::{Guard, Ir, Map, Set, Sym, Transition, constant, ir, least, sym};

/// The mana value of the spell whose cast made the ability trigger, while its reveal is asked for.
fn value_of(request: Sym) -> Sym {
    sym!("value:{request}")
}

/// The name `of` a trigger's place, or of a move that resolves it, for a triggering spell: its mana value without X, its
/// X symbols, X.
fn by_value(of: Sym, (own, _, paid): (i64, i64, Option<i64>)) -> Sym {
    paid.map_or_else(|| sym!("{of}@{own}"), |x| sym!("{of}@{own}:x{x}"))
}

/// Whether the net reads every test of a filter of cards: one it does not read passes for false (`matches`).
fn filter_read(where_: &Ir) -> bool {
    let number = |value: &Ir| {
        value.kind() == "integer"
            || matches!(value.kind(), "manaValueOf" | "powerOf" | "toughnessOf")
                && value.get("object").kind() == "candidate"
    };
    match where_.kind() {
        "and" | "or" => where_.get("operands").items().iter().all(filter_read),
        "not" => filter_read(where_.get("operand")),
        "compare" => number(where_.get("left")) && number(where_.get("right")),
        "any" | "isPermanentCard" | "colorContains" | "cardTypeContains" | "typeLineContains"
        | "subtypeContains" | "nameEquals" | "isLegendary" => true,
        _ => !where_.truthy(),
    }
}

/// The limit a spell's mana value must meet against the triggering spell's, and what the rest of the filter asks.
fn limited(where_: &Ir) -> Option<(Option<Sym>, Ir)> {
    let against = |test: &Ir| {
        (test.kind() == "compare"
            && test.get("left").kind() == "manaValueOf"
            && test.get("left").get("object").kind() == "candidate"
            && test.get("right").kind() == "triggeringSpellManaValue"
            && matches!(test.get("operator").text(), "<" | "<=" | "=="))
        .then(|| Sym::new(test.get("operator").text()))
    };
    if let Some(limit) = against(where_) {
        return Some((Some(limit), Ir::Null));
    }
    if where_.kind() == "and" {
        let (limits, rest): (Vec<&Ir>, Vec<&Ir>) = where_
            .get("operands")
            .items()
            .iter()
            .partition(|test| against(test).is_some());
        if let [limit] = limits[..] {
            let rest = ir!({"kind": "and", "operands": Ir::list(rest.into_iter().cloned())});
            return (!rest.repr().contains("triggeringSpell")).then(|| (against(limit), rest));
        }
    }
    (!where_.repr().contains("triggeringSpell")).then(|| (None, where_.clone()))
}

/// The card on top of its controller's library, revealed, that an ability lets them cast for free (`gives`): `cast`, the
/// effect that lets it be cast, and what `named` names.
pub fn top_card(nodes: &[Ir], cast: &Ir, named: Sym) -> Option<Give> {
    let is_named = |value: &Ir| value.sym() == Some(named);
    let seen = nodes
        .iter()
        .find(|e| e.kind() == "bind" && is_named(e.get("id")))?;
    let (value, most) = (seen.get("value"), cast.get("maximum"));
    let count = value.get("count");
    if value.kind() != "libraryTopCards"
        || !controller_of_self(value.get("zone").get("player"))
        || count.kind() != "integer"
        || number(count.get("value")) != 1.0
        || most.kind() == "integer" && number(most.get("value")) < 1.0
        || cast.get("exileInsteadOfGraveyard").truthy()
    {
        return None;
    }
    let shown = nodes
        .iter()
        .find(|e| e.kind() == "revealCards" && is_named(e.get("cards").get("binding")))?;
    let mut done: Set<usize> = Set::from_iter([cast.ident(), seen.ident(), shown.ident()]);
    let moved: Vec<&Ir> = nodes
        .iter()
        .filter(|e| e.kind() == "moveCards" && is_named(e.get("cards").get("binding")))
        .collect();
    let declined = match moved[..] {
        [] => "library",
        [put] if put.get("to").kind() == "hand" => "hand",
        _ => return None,
    };
    done.extend(moved.iter().map(|e| e.ident()));
    let (limit, where_) = limited(cast.get("spellWhere"))?;
    Some(Give {
        declined: declined.into(),
        cast: cast.ident(),
        nodes: done,
        limit,
        ..Give::new("top", where_)
    })
}

/// When a card of mana value `n` meets the limit against the value held in `held`, and each way it does not.
fn against(limit: Option<Sym>, held: Sym, n: f64) -> (Vec<Guard>, Vec<Guard>) {
    let over = |n: f64| Guard::ge(held, constant(n));
    let under = |n: f64| Guard::le(held, constant(n));
    match limit.map(|limit| limit.as_str()) {
        Some("<") => (vec![over(n + 1.0)], vec![under(n)]),
        Some("<=") => (vec![over(n)], vec![under(n - 1.0)]),
        Some(_) if n == 0.0 => (vec![under(0.0)], vec![over(1.0)]),
        Some(_) => (vec![over(n), under(n)], vec![under(n - 1.0), over(n + 1.0)]),
        None => (vec![], vec![]),
    }
}

impl Builder {
    /// The moves that reveal the card on top for `request`: one per card, by chance, or the known one. A card that may be
    /// cast waits for its answer (`given_casts`); another goes to the hand, or stays there, known.
    pub fn top_revealed(&mut self, request: Sym, side: Sym, name: Sym, give: &Give) {
        self.now_reading(side, name, -1);
        let zone = give.zone();
        let library = sym!("lib:{side}");
        let (held, known) = (
            self.rule_place(value_of(request), side),
            self.rule_place(sym!("known:{side}"), side),
        );
        let wait = waits_for(sym!("{zone}:{side}"));
        let short = &request.as_str()["giveReq:".len()..];
        let told = ir!({"card": name, "exiles": request});
        let castable: Set<Sym> = self.given_by(request).into_iter().collect();
        let stays = give.declined == "library";
        if !filter_read(&give.where_) {
            self.said(sym!("gives:top:where:{}", give.where_.kind()));
        }
        for (card, definition) in self.sorted_definitions(side) {
            let origin = sym!("{library}:{card}");
            if !self.net.has(origin) {
                continue;
            }
            let base = |id: String, label: Sym, tests: &[Guard]| Transition {
                inputs: vec![(request, one()), (held, tok(held))],
                guards: std::iter::once(wait).chain(tests.iter().copied()).collect(),
                provenance: told.with("given", card),
                ..Transition::new(Sym::from(id), "draw", Some(side), Some(card), label)
            };
            let (meets, fails) = against(give.limit, held, mana_value(&definition));
            let taken = [(library, one()), (origin, one())];
            let may = castable.contains(&card);
            if may {
                let mut t = base(
                    format!("reveal:{short}:{card}"),
                    sym!("{name} reveals {card}, that may be cast"),
                    &meets,
                );
                t.inputs.extend(taken);
                t.outputs = vec![
                    (sym!("exile:{side}"), one()),
                    (sym!("libOut:{side}"), one()),
                    (sym!("{zone}:{side}"), one()),
                    (sym!("{zone}:{side}:{card}"), one()),
                ];
                if stays {
                    t.outputs.push((sym!("onTop:{side}"), one()));
                }
                self.net.add(t);
            } else if !crate::cards::readers::is_type(&definition, "Land".into())
                && (!give.where_.truthy() || self.matches(&definition, &give.where_))
            {
                self.said("gives:top:card"); // it could be cast, in a way the net does not write
            }
            // each way it may not be cast: any time, or one way the limit fails
            let ways: Vec<Vec<Guard>> = if !may {
                vec![vec![]]
            } else {
                fails.iter().map(|guard| vec![*guard]).collect()
            };
            for (n, tests) in ways.into_iter().enumerate() {
                let id = format!("reveal:{short}:{card}:not{n}");
                let label = sym!("{name} reveals {card}");
                let mut t = base(id.clone(), label, &tests);
                if !stays {
                    t.inputs.extend(taken);
                    t.outputs = vec![
                        (sym!("libOut:{side}"), one()),
                        (sym!("hand:{side}"), one()),
                        (sym!("hand:{side}:{card}"), one()),
                    ];
                    self.net.add(t);
                    continue;
                }
                // it stays on top of the library, known from now on (`known_library_order`)
                let top = self.rule_place(sym!("top:{side}:1:{card}"), side);
                let mut again = base(format!("{id}@known"), label, &tests);
                again.guards.push(some_in(top));
                again.reads.push((origin, one()));
                again.tell("knownTop", true);
                self.net.add(again);
                t.inputs.extend(taken);
                t.outputs = taken.to_vec();
                t.guards.push(none_in(known));
                t.tell("toTop", card);
                self.net.add(t);
            }
        }
        self.net.add(Transition {
            urgent: true,
            inputs: vec![(request, tok(request)), (held, tok(held))],
            guards: vec![some_in(request), none_in(library)],
            provenance: ir!({"card": name}),
            ..Transition::new(
                sym!("reveal:{short}:none"),
                "clear",
                Some(side),
                Some(name),
                sym!("{name} finds no card"),
            )
        });
        if self.net.has("exiledThisTurn".into()) {
            self.said("gives:top:exiledThisTurn"); // it waits among the cards in exile, and was never exiled
        }
        self.reading = None;
    }

    /// A card revealed on top of the library and offered there (`onTop:`) goes back when it is not cast. Run once the moves
    /// of every card given are built.
    pub fn put_back_on_top(&mut self) {
        for side in self.net.players.clone() {
            let there = sym!("onTop:{side}");
            if !self.net.has(there) {
                continue;
            }
            for t in self.net.transitions.all() {
                let given = t.inputs.iter().map(|(p, _)| *p).find(|p| {
                    let (zone, q, card) = parts(*p);
                    zone == "given" && side == *q && !card.is_empty()
                });
                let Some(given) = given else { continue };
                if t.is("cast") {
                    self.at(t.id).inputs.push((there, least(one(), tok(there))));
                    continue;
                }
                if !t.id.starts_with("leave:") {
                    continue;
                }
                self.at(t.id).guards.push(none_in(there));
                let card = Sym::new(parts(given).2);
                let library = sym!("lib:{side}");
                let out = sym!("libOut:{side}");
                let exile = sym!("exile:{side}");
                let mut back = (*t).clone();
                back.id = sym!("{}@top", t.id);
                back.inputs.extend([
                    (there, one()),
                    (exile, least(one(), tok(exile))),
                    (out, least(one(), tok(out))),
                ]);
                back.outputs = vec![(library, one()), (sym!("{library}:{card}"), one())];
                back.tell("toTop", card);
                self.net.add(back);
            }
        }
    }

    /// A trigger that reads the mana value of the spell that made it trigger (CR 202.3): one place per value
    /// (`trig:...@v`, `trig:...@v:xN` for a spell cast with X = N, that grows with N), so that several of them on the
    /// stack keep each its own. A trigger that holds another value of its event (`event_amount`) keeps its place, and is
    /// told. Run once every cast is built, after the passes that look for a trigger by its place.
    pub fn triggers_by_value(&mut self) {
        let mut asked: Map<Sym, Sym> = self
            .gives
            .iter()
            .filter(|(_, (_, _, give))| give.source == "top" && give.limit.is_some())
            .map(|(request, _)| {
                let short = &request.as_str()["giveReq:".len()..];
                (sym!("trig:{short}"), *request)
            })
            .collect();
        for place in asked.keys().copied().collect::<Vec<_>>() {
            let front = format!("{place}:");
            let mut held = self.net.places.keys();
            if held.any(|p| p.starts_with(&front) && p.ends_with(":amount")) {
                self.said("gives:top:amount");
                asked.shift_remove(&place);
            }
        }
        if asked.is_empty() {
            return;
        }
        // the trigger a place holds: its own, or that of one player's spells (`trig:side:card:index:player`)
        let players = self.net.players.clone();
        let whose = |place: Sym| {
            asked.get(&place).copied().or_else(|| {
                let (own, q) = place.as_str().rsplit_once(':')?;
                let by_player = players.iter().any(|p| *p == *q);
                by_player.then(|| asked.get(&Sym::new(own)).copied())?
            })
        };
        let mut values: Map<Sym, Vec<(i64, i64, Option<i64>)>> = Map::default(); // the value, its X symbols, X
        for t in self.net.transitions.all() {
            let fed: Vec<Sym> = t
                .outputs
                .iter()
                .map(|(p, _)| *p)
                .filter(|p| whose(*p).is_some())
                .collect();
            if fed.is_empty() {
                continue;
            }
            let definition = self.card_of_move(&t);
            let cost = definition.get("manaCost").py_str();
            let own = cost.split("//").next().unwrap_or_default();
            let signs = own.matches("{X}").count() as i64;
            let paid = t.told("x").num().map(|x| x as i64).filter(|_| signs > 0);
            let value = (mana_value(&definition) as i64, signs, paid);
            for place in fed {
                let (label, side) = (self.net.places[&place].label, self.net.places[&place].side);
                let split = self
                    .net
                    .place_as(by_value(place, value), "event", side, &label, true);
                let held = values.entry(place).or_default();
                if !held.contains(&value) {
                    held.push(value);
                }
                let outputs = self.at(t.id).outputs.iter_mut();
                outputs
                    .filter(|(p, _)| *p == place)
                    .for_each(|arc| arc.0 = split);
            }
        }
        for t in self.net.transitions.all() {
            let waits = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| whose(*p).is_some());
            let Some((place, request)) = waits.and_then(|p| Some((p, whose(p)?))) else {
                continue;
            };
            self.net.transitions.remove(t.id);
            let mut each = values.get(&place).cloned().unwrap_or_default();
            each.sort_unstable();
            for value in each {
                let mut made = (*t).clone();
                made.id = by_value(t.id, value);
                made.inputs
                    .iter_mut()
                    .filter(|(p, _)| *p == place)
                    .for_each(|arc| arc.0 = by_value(place, value));
                let (own, signs, paid) = value;
                let whole = own + signs * paid.unwrap_or(0);
                if let Some(x) = paid {
                    // it goes on with X, past the numbers written (`Numbers`)
                    made.tell("x", x);
                    made.tell(OPEN, "x");
                }
                if t.outputs.iter().any(|(p, _)| *p == request) {
                    made.outputs
                        .push((value_of(request), constant(whole as f64)));
                }
                self.net.add(made);
            }
        }
    }

    /// "Exile the top card of your library. Until your next turn, you may cast it if it's an instant or sorcery spell"
    /// (CR 611.2a, 601.3b): what the ability asks as it resolves.
    pub fn exile_filtered(&mut self, side: Sym, name: Sym, index: i64, exiled: &Exiled) -> Sym {
        let request = self.rule_place(sym!("exileReq:{side}:{name}:{index}"), side);
        self.filtered_exiles.insert(request, (side, exiled.clone()));
        request
    }

    /// The moves of those requests: the card on top, named by chance, goes to exile, and may be played from there
    /// (`play_exiled`) when the permission's filter accepts it.
    pub fn filtered_exiles(&mut self) {
        let mut asked: Vec<(Sym, (Sym, Exiled))> = self
            .filtered_exiles
            .iter()
            .map(|(request, how)| (*request, how.clone()))
            .collect();
        asked.sort_by_key(|(request, _)| *request);
        for (request, (side, exiled)) in asked {
            let library = sym!("lib:{side}");
            let told = ir!({"exiles": request});
            if !filter_read(&exiled.where_) {
                self.said(sym!("exiledToPlay:where:{}", exiled.where_.kind()));
            }
            for (card, definition) in self.sorted_definitions(side) {
                let origin = sym!("{library}:{card}");
                if !self.net.has(origin) {
                    continue;
                }
                let land = crate::cards::readers::is_type(&definition, "Land".into());
                let may = !(exiled.spells && land)
                    && (!exiled.where_.truthy() || self.matches(&definition, &exiled.where_));
                let mut outputs = vec![
                    (sym!("exile:{side}"), one()),
                    (sym!("libOut:{side}"), one()),
                ];
                if may && !self.net.has(sym!("playable:{side}:{card}")) {
                    self.now_reading(side, card, -1);
                    self.said("exiledToPlay:card"); // (a face of it: `play_exiled` writes no such cast)
                    self.reading = None;
                } else if may {
                    let mut zones = vec!["playable"];
                    if exiled.lasts {
                        zones.push("playableNext");
                    }
                    if exiled.until_turn {
                        zones.push("playableSoon");
                    }
                    for zone in zones {
                        let place = self.rule_place(sym!("{zone}:{side}:{card}"), side);
                        outputs.push((place, one()));
                    }
                }
                self.net.add(Transition {
                    inputs: vec![(request, one()), (library, one()), (origin, one())],
                    outputs,
                    provenance: told.clone(),
                    ..Transition::new(
                        sym!("exile:{request}:{card}"),
                        "draw",
                        Some(side),
                        Some(card),
                        sym!("{side} exiles {card} from the top of the library"),
                    )
                });
            }
            self.net.add(Transition {
                urgent: true,
                inputs: vec![(request, tok(request))],
                guards: vec![some_in(request), none_in(library)],
                provenance: told,
                ..Transition::new(
                    sym!("exile:{request}:none"),
                    "clear",
                    Some(side),
                    None,
                    sym!("{side} has no card left to exile"),
                )
            });
        }
    }
}

/// Whether the only choice of an ability is to cast the card it reveals: it is revealed all the same, and the choice comes
/// after (CR 608.2c).
pub fn reveals_always(rule: &Ir) -> bool {
    let Some(give) = gives(rule).filter(|give| give.source == "top") else {
        return false;
    };
    rule.get("effects")
        .items()
        .iter()
        .filter(|e| e.kind() == "optionalEffects" || OPTIONAL_EFFECTS.contains(&e.kind()))
        .all(|e| e.get("action").ident() == give.cast)
}
