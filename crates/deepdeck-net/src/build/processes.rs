//! Port of `petri_build_processes.py`: the passes of a process that may start over, after its first one
//! (`repeated_process`).
//!
//! The first pass is in the effect itself (`effects`). Then `againReq:` waits, before anyone acts:
//!
//! - `again:...:all`: a card that gives every card of a library one more colour is on the battlefield, and every card of
//!   that library then passes the test: the process goes on until the library is empty. Certain, one move.
//! - `again:...:all` too when the test asks each card milled to be of a kind every card of that library is of: no land in
//!   the deck, for "until they reveal a land card".
//! - `again:...:yes` and `again:...:no`: otherwise it depends on the cards milled. `turn_tree` reads them in the order of
//!   the library it plays; a chance node weighs both by the library left, a proof answers both.

use crate::build::combat_moves::{one, tok};
use crate::build::core::{Builder, str_or};
use crate::build::tools::{none_in, some_in, waits_for};
use crate::cards::cast_profile::card_colors;
use crate::cards::readers::number;
use crate::cards::repeated_process::{Process, colours_every_card, processes, read_process};
use crate::{Arcs, Guard, Ir, Map, Set, Sym, Transition, constant, ir, least, sym};

impl Builder {
    /// Each move that does a first pass asks for the next one (`againReq:side:card:ability:library`). Run once every variant
    /// of the moves is built, before the library's cards are named (`milled_names`).
    pub fn repeated_processes(&mut self) {
        let mut waits: Vec<Guard> = Vec::new();
        let players = self.net.players.clone();
        for side in players.iter().copied() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, whole) in processes(&definition) {
                    let Some(process) = read_process(&whole) else {
                        continue;
                    }; // (reported where the effect is read)
                    // (what a permanent does as it enters is done by the move that casts it)
                    let rule = definition.get("rules").items().get(index as usize);
                    let enters = rule.is_some_and(|rule| {
                        let event = rule.get("event");
                        event.kind() == "enterBattlefield" && event.get("object").kind() == "self"
                    });
                    for q in players.iter().copied() {
                        let (library, graveyard) = (sym!("lib:{q}"), sym!("gy:{q}"));
                        let first: Vec<Sym> = self
                            .net
                            .transitions
                            .values()
                            .filter(|t| {
                                t.side == Some(side)
                                    && t.card == Some(name)
                                    && (*t.told("ability") == Ir::Int(index)
                                        || enters && t.is("cast"))
                                    && t.inputs.iter().any(|(p, _)| *p == library)
                                    && t.outputs.iter().any(|(p, _)| *p == graveyard)
                            })
                            .map(|t| t.id)
                            .collect();
                        if first.is_empty() {
                            continue;
                        }
                        let request = self.net.place(
                            sym!("againReq:{side}:{name}:{index}:{q}"),
                            "rule",
                            Some(side),
                        );
                        for id in first {
                            self.at(id).outputs.push((request, one()));
                        }
                        waits.push(waits_for(request));
                        self.passes(side, name, index, q, &process, request);
                    }
                }
            }
        }
        self.nobody_before(&waits);
    }

    /// What the test of a process reads on each card of `q`'s it may count.
    pub fn traits(&self, process: &Process, q: Sym) -> Map<Sym, Vec<Sym>> {
        self.definitions[&q]
            .iter()
            .filter(|(_, definition)| {
                !process.where_.truthy() || self.matches(definition, &process.where_)
            })
            .map(|(card, definition)| {
                let held = match process.trait_.map_or("", |t| t.as_str()) {
                    "colors" => {
                        let mut colors: Vec<Sym> = card_colors(definition).into_iter().collect();
                        colors.sort();
                        colors
                    }
                    "cardTypes" => {
                        let line = str_or(definition.get("typeLine"));
                        line.split('—')
                            .next()
                            .unwrap_or_default()
                            .split_whitespace()
                            .filter(|w| !["Basic", "Legendary", "Snow", "World"].contains(w))
                            .map(Sym::from)
                            .collect()
                    }
                    _ => vec!["accepted".into()],
                };
                (*card, held)
            })
            .collect()
    }

    pub fn passes(
        &mut self,
        side: Sym,
        name: Sym,
        index: i64,
        q: Sym,
        process: &Process,
        request: Sym,
    ) {
        let (library, base) = (
            sym!("lib:{q}"),
            request.as_str().replacen("againReq:", "again:", 1),
        );
        let traits = self.traits(process, q);
        let some = some_in(request);
        self.net.add(Transition {
            urgent: true,
            inputs: vec![(request, tok(request))],
            guards: vec![some, none_in(library)],
            provenance: ir!({"card": name}),
            ..Transition::new(
                sym!("{base}:empty"),
                "clear",
                Some(side),
                Some(name),
                sym!("{q} has no card left to mill ({name})"),
            )
        });
        // what a pass does besides the mill, and what a pass that passed the test adds
        self.only_path = Some(sym!("rules[{index}].effects"));
        let (_, outputs, picks) = self.effect_arcs(side, name, index);
        self.only_path = None;
        // (the mill, whoever it aims at)
        let zones: Set<Sym> = self
            .net
            .players
            .iter()
            .flat_map(|p| ["lib", "libOut", "gy", "libSeen"].map(|zone| sym!("{zone}:{p}")))
            .collect();
        let mut extra: Arcs = outputs
            .into_iter()
            .filter(|(p, _)| !zones.contains(p))
            .collect();
        for effect in &process.then {
            let count = effect.get("count");
            if effect.kind() == "putCounters"
                && effect.get("counter").text() == "loyalty"
                && *effect.get("permanent") == ir!({"kind": "self"})
                && count.kind() == "integer"
            {
                let loyalty = self
                    .net
                    .place(sym!("loyalty:{side}:{name}"), "counter", Some(side));
                extra.push((loyalty, constant(number(count.get("value")))));
            } else {
                self.said(sym!("repeatProcess:then:{}", effect.get("kind").py_str()));
            }
        }
        if !picks.is_empty() {
            self.said("repeatProcess:choice");
        }
        // every card shares the colour given to all: only a card the test leaves out could stop it
        let certain = process.trait_.is_some_and(|t| t == "colors")
            && process.common <= process.count
            && extra.is_empty()
            && traits.len() == self.definitions[&q].len();
        let whole: Set<(Sym, Sym)> = if certain {
            self.statics
                .iter()
                .filter(|(_, _, rule)| colours_every_card(rule))
                .map(|(owner, source, _)| (*owner, *source))
                .collect()
        } else {
            Set::default()
        };
        let everything = tok(library);
        let named = self.net.places_from(&format!("{library}:"));
        let path = sym!("rules[{index}]");
        for (owner, source) in &whole {
            let there = self.presence_guard(*owner, *source, true);
            let mut outputs: Arcs = vec![
                (sym!("libOut:{q}"), everything),
                (sym!("gy:{q}"), everything),
            ];
            for p in &named {
                outputs.push((
                    self.net
                        .place(sym!("gy:{}", &p.as_str()[4..]), "card", Some(q)),
                    tok(*p),
                ));
            }
            self.net.add(Transition {
                urgent: true,
                guards: vec![some, there],
                outputs,
                provenance: ir!({"card": name, "path": path}),
                inputs: [(request, one()), (library, everything)]
                    .into_iter()
                    .chain(named.iter().map(|p| (*p, tok(*p))))
                    .collect(),
                ..Transition::new(
                    sym!("{base}:all:{owner}:{source}"),
                    "clear",
                    Some(side),
                    Some(name),
                    sym!("{name} mills the whole library of {q}: every card shares a colour"),
                )
            });
        }
        // no card of this library can stop it, whatever is on the battlefield
        let always = process.trait_.is_none()
            && process.where_.truthy()
            && process.common <= process.count
            && extra.is_empty()
            && traits.len() == self.definitions[&q].len();
        if always {
            let mut outputs: Arcs = vec![
                (sym!("libOut:{q}"), everything),
                (sym!("gy:{q}"), everything),
            ];
            for p in &named {
                let buried = sym!("gy:{}", &p.as_str()[4..]);
                outputs.push((self.net.place(buried, "card", Some(q)), tok(*p)));
            }
            self.net.add(Transition {
                urgent: true,
                guards: vec![some, some_in(library)],
                outputs,
                provenance: ir!({"card": name, "path": path}),
                inputs: [(request, tok(request)), (library, everything)]
                    .into_iter()
                    .chain(named.iter().map(|p| (*p, tok(*p))))
                    .collect(),
                ..Transition::new(
                    sym!("{base}:all"),
                    "clear",
                    Some(side),
                    Some(name),
                    sym!("{name} mills the whole library of {q}: no card of it ends that"),
                )
            });
            return;
        }
        let free: Vec<Guard> = whole
            .iter()
            .map(|(owner, source)| self.presence_guard(*owner, *source, false))
            .collect();
        let milled = least(constant(process.count as f64), everything);
        let traits = Ir::map(
            traits
                .into_iter()
                .map(|(card, held)| (card, Ir::tuple(held))),
        );
        let again = ir!({"request": request, "of": q, "count": process.count, "common": process.common, "traits": traits});
        let told = ir!({"card": name, "path": path, "again": again});
        self.net.add(Transition {
            inputs: vec![(request, one())],
            guards: free.clone(),
            provenance: told.with("passes", false),
            ..Transition::new(
                sym!("{base}:no"),
                "draw",
                Some(side),
                Some(name),
                sym!("{name}: the process stops"),
            )
        });
        self.net.add(Transition {
            inputs: vec![(library, milled)],
            reads: vec![(request, one()), (library, one())],
            guards: free,
            outputs: [(sym!("libOut:{q}"), milled), (sym!("gy:{q}"), milled)]
                .into_iter()
                .chain(extra)
                .collect(),
            provenance: told.with("passes", true),
            ..Transition::new(
                sym!("{base}:yes"),
                "draw",
                Some(side),
                Some(name),
                sym!("{name}: the process starts over"),
            )
        });
    }
}
