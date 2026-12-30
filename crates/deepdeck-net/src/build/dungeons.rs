//! Dungeons (CR 309), "venture into the dungeon" (CR 701.49) and the initiative (CR 720).
//!
//! A dungeon is a piece of each player whose cards may put them in it (`Builder::piece`): its rooms are triggered abilities
//! of its own, read as a card's are, so that each does in the net what its text says. Where a player is, is one token in
//! `room:<player>:<dungeon>:<rule>`; `dungeon:<player>` holds one while they are in any.
//!
//! An effect that ventures leaves a request (`trig:<player>:venture`), which one transition per room it may lead to answers:
//! its provenance names the `dungeon` and the `room`. Entering the last room completes the dungeon at once (its ability still
//! resolves): `completed:<player>:<dungeon>` and `completedDungeons:<player>` count them. "Venture into Undercity" is a request
//! of its own, an ordinary one for a player already in a dungeon.

use super::combat_moves::{one, tok};
use super::core::{Builder, name_of};
use super::tools::{none_in, parts, some_in, text_of, waits_for};
use super::until_next_turn::as_change;
use crate::cards::graph::other;
use crate::cards::readers::{effect_paths, threshold_guards};
use crate::kinds::owner_of;
use crate::zones::{IDLE_ZONES, IN_PLAY_ZONES, phase_place};
use crate::{Arcs, Expr, Guard, Ir, Map, Sym, Transition, ir, least, lin, sym, unless};
use std::sync::LazyLock;

/// The dungeon only the initiative leads into.
pub const UNDERCITY: &str = "Undercity";
const VENTURE: &str = "ventureDungeon";
const INITIATIVE: &str = "takeInitiative";
/// The effects `dungeon_arcs` reads.
pub const VENTURES: [&str; 2] = [VENTURE, INITIATIVE];

/// The Engine's own definitions, as it compiles them.
static DUNGEONS: LazyLock<Vec<Ir>> = LazyLock::new(|| {
    let data = Ir::parse(include_str!("../cards/dungeons.json")).expect("the dungeons");
    data.items().to_vec()
});

/// The dungeons, as the Engine defines them.
pub fn dungeons() -> &'static [Ir] {
    &DUNGEONS
}
/// The place of the room that is the rule `index` of a dungeon.
pub fn room_place(side: Sym, dungeon: Sym, index: usize) -> Sym {
    sym!("room:{side}:{dungeon}:{index}")
}
/// The rule of a dungeon that is this room.
pub fn room_index(dungeon: &Ir, room: &str) -> Option<usize> {
    dungeon
        .get("rules")
        .items()
        .iter()
        .position(|r| r.kind() == "dungeonRoom" && r.get("room").text() == room)
}
fn is_undercity(dungeon: &Ir) -> bool {
    dungeon.get("name").text() == UNDERCITY
}

/// The dungeon as a piece: each room a triggered ability under its own number, and with the Undercity the abilities of the
/// initiative (CR 720.2), after the rooms.
pub fn dungeon_piece(dungeon: &Ir) -> Ir {
    let mine = ir!({"kind": "controllerOf", "object": ir!({"kind": "self"})});
    let mut rules: Vec<Ir> = dungeon
        .get("rules")
        .items()
        .iter()
        .map(|rule| {
            if rule.kind() != "dungeonRoom" {
                // who may enter it (`venture_moves`)
                return ir!({"kind": "rulesMarker", "marker": "dungeonEntry"});
            }
            let effects = rule.get("effects").items().iter().map(as_change);
            let rule = rule.with("effects", Ir::list(effects));
            rule.with("kind", "triggeredAbility").with(
                "event",
                ir!({"kind": "dungeonRoomEntered", "room": rule.get("room")}),
            )
        })
        .collect();
    if is_undercity(dungeon) {
        let ability = |event: &str, effect: Ir| {
            ir!({
                "kind": "triggeredAbility", "event": ir!({"kind": event}), "effects": Ir::list([effect.with("player", mine.clone())])
            })
        };
        rules.push(ability(
            "initiativeVentures",
            ir!({"kind": VENTURE, "procedure": "venture into Undercity"}),
        ));
        rules.push(ability("initiativeStruck", ir!({"kind": INITIATIVE})));
    }
    dungeon.with("rules", rules)
}

/// The events of the rules of a dungeon, and of the cards that watch them, with their trigger label.
pub fn dungeon_event(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "dungeonRoomEntered" => "a room entered",
        "initiativeVentures" => "the initiative",
        "initiativeStruck" => "combat damage to who has the initiative",
        "dungeonCompleted" => "a dungeon completed",
        _ => return None,
    })
}

/// Whether some effect of the cards ventures (`VENTURE`) or takes the initiative.
fn does(cards: &[Ir], effect: &str) -> bool {
    cards
        .iter()
        .any(|d| d.get("rules").walk().iter().any(|n| n.kind() == effect))
}

/// The dungeons each player may be led into by the cards of both lists. The initiative passes to who hits its holder: the
/// Undercity is then both players'.
pub fn dungeons_of(decks: &Map<Sym, Vec<Ir>>) -> Vec<(Sym, Ir)> {
    let initiative = decks.values().any(|deck| does(deck, INITIATIVE));
    decks
        .iter()
        .flat_map(|(side, deck)| {
            let ventures = does(deck, VENTURE);
            DUNGEONS
                .iter()
                .filter(move |d| {
                    if is_undercity(d) {
                        initiative
                    } else {
                        ventures
                    }
                })
                .map(|d| (*side, dungeon_piece(d)))
        })
        .collect()
}

/// Whether the rule is one of the dungeons': it ventures, takes the initiative, or asks for a dungeon completed.
pub fn of_dungeons(rule: &Ir) -> bool {
    rule.walk()
        .iter()
        .any(|n| VENTURES.contains(&n.kind()) || n.kind() == "completedDungeon")
}
/// Whether the rule is a room's (`dungeon_piece`).
fn is_room(rule: &Ir) -> bool {
    rule.get("event").kind() == "dungeonRoomEntered"
}
/// What a room does that no card's edge tells: a creature found that enters with counters (not read, and said).
fn enters_changed(node: &Ir) -> bool {
    node.kind() == "moveCards" && node.get("to").get("enterWithCounters").truthy()
}
fn returns_self(node: &Ir) -> bool {
    node.kind() == "returnToOwnersHand" && node.get("object").kind() == "self"
}

/// "Each player (each opponent) does this unless they pay": a cost offered to each of them, and what it costs not to pay.
#[derive(Clone, Debug)]
pub struct Unless {
    /// The path of the whole effect.
    pub path: Sym,
    pub players: Ir,
    pub cost: Ir,
    /// The name of the player it is offered to, in what follows.
    pub bind: Sym,
    /// The path of what follows when it is not paid.
    pub then: Sym,
}
/// Those of a rule, a `forEachPlayer` of a `tryPayCost` then a conditional on it not paid.
pub fn offers_unless(rules: &Ir, index: i64) -> Vec<Unless> {
    let front = format!("rules[{index}].");
    effect_paths(rules, "rules".into())
        .into_iter()
        .filter(|(path, node)| path.starts_with(&front) && node.kind() == "forEachPlayer")
        .filter_map(|(path, node)| {
            let [offer, test] = node.get("effects").items() else {
                return None;
            };
            let condition = test.get("condition");
            (offer.kind() == "tryPayCost"
                && test.kind() == "conditional"
                && condition.kind() == "costWasPaid"
                && condition.get("decisionId") == offer.get("id")
                && matches!(condition.get("value"), Ir::Bool(false))
                && !test.get("else").truthy())
            .then(|| Unless {
                path,
                players: node.get("players").clone(),
                cost: offer.get("cost").clone(),
                bind: text_of(node.get("bind")),
                then: sym!("{path}.effects[1].then"),
            })
        })
        .collect()
}

impl Builder {
    /// Whether the card has to do with dungeons, a dungeon itself too: the only cards this file reads anything of.
    pub fn of_a_dungeon(&self, side: Sym, name: Sym) -> bool {
        self.definitions
            .get(&side)
            .and_then(|cards| cards.get(&name))
            .is_some_and(|d| {
                d.get("typeLine").text().starts_with("Dungeon")
                    || d.get("rules").items().iter().any(of_dungeons)
            })
    }

    /// The request of a player who ventures; `undercity`: as the initiative says.
    fn venture_request(&mut self, side: Sym, undercity: bool) -> Sym {
        let what = if undercity { "undercity" } else { "venture" };
        self.net.place_as(
            sym!("trig:{side}:{what}"),
            "event",
            Some(side),
            "ventures",
            true,
        )
    }

    /// What `dungeon_arcs` or `unless_arcs` reads of a rule, and no edge does.
    pub fn read_with_dungeons(&self, rule: &Ir, effect: &Ir) -> bool {
        VENTURES.contains(&effect.kind())
            || returns_self(effect) && of_dungeons(rule)
            || is_room(rule) && (effect.kind() == "sacrificePermanents" || enters_changed(effect))
    }

    /// What the rule `index` of a card does with dungeons: requests to venture, to take the initiative, and to go back to
    /// the hand (the permanent just arrived ventures, and is not there any more).
    pub fn dungeon_arcs(&mut self, side: Sym, card: &Ir, index: i64) -> Arcs {
        let (rules, front) = (card.get("rules"), format!("rules[{index}]."));
        let rule = rules
            .items()
            .get(index as usize)
            .cloned()
            .unwrap_or_default();
        let mut out = vec![];
        if !of_dungeons(&rule) && !is_room(&rule) {
            return out;
        }
        for (path, node) in effect_paths(rules, "rules".into()) {
            if !path.starts_with(&front)
                || !self.read_with_dungeons(&rule, &node)
                || self.other_mode(card, path)
            {
                continue;
            }
            if enters_changed(&node) {
                self.said(sym!("room:{}", rule.get("event").get("room").text()));
                continue;
            }
            if node.kind() == "sacrificePermanents" {
                // one of each kind it names, which one is the player's choice
                let owed = self.edict_place(side, node.get("where"));
                out.push((owed, self.quantity(node.get("count"), side)));
                continue;
            }
            let place = if returns_self(&node) {
                self.rule_place(sym!("returnReq:{side}:{}", name_of(card)), side)
            } else {
                let who = node.get("player");
                if !matches!(who.kind(), "controllerOf" | "you" | "opponentsOf") {
                    self.said(sym!("{}:{}", node.kind(), who.kind()));
                    continue;
                }
                let player = self.player_side(who, side);
                if node.kind() == VENTURE {
                    self.venture_request(player, node.get("procedure").truthy())
                } else {
                    self.rule_place(sym!("initiativeReq:{player}"), player)
                }
            };
            let gate = self.branch_taken(card, path, side);
            out.push((place, gate.map_or(one(), |gate| least(one(), gate))));
        }
        out
    }

    /// `offers_unless`: the players a rule asks each get a token of their own, which paying or not answers.
    pub fn unless_arcs(&mut self, side: Sym, name: Sym, card: &Ir, index: i64) -> Arcs {
        let mut out = vec![];
        for (k, offer) in offers_unless(card.get("rules"), index)
            .into_iter()
            .enumerate()
        {
            let players: Vec<Sym> = match offer.players.kind() {
                "eachPlayer" => vec![side, other(side)],
                "opponentsOf" => vec![other(side)],
                other => {
                    self.said(sym!("unless:{other}"));
                    continue;
                }
            };
            for payer in players {
                let place = self.net.place_as(
                    sym!("trig:{payer}:{name}:{index}:unless{k}:{side}"),
                    "event",
                    Some(payer),
                    "may pay",
                    true,
                );
                out.push((place, one()));
                self.unpaid(side, name, index, &offer, payer, place);
            }
        }
        out
    }

    /// A payer's answers: the cost paid, or what follows.
    fn unpaid(&mut self, side: Sym, name: Sym, index: i64, offer: &Unless, payer: Sym, place: Sym) {
        let id = place.as_str().replacen("trig:", "unless:", 1);
        if self.net.transitions.contains(sym!("{id}:unpaid")) {
            return;
        }
        let answer = |how: &str, label: Sym| Transition {
            inputs: vec![(place, one())],
            provenance: ir!({"card": name, "ability": index, "path": offer.path, "choice": true, "unless": how}),
            ..Transition::new(
                sym!("{id}:{how}"),
                "trigger",
                Some(payer),
                Some(name),
                label,
            )
        };
        let mut unpaid = answer("unpaid", sym!("{payer} does not pay for {name}"));
        let card = self.card_def(side, name);
        let then = crate::cards::readers::node_at(card.get("rules"), offer.then);
        for effect in then.items() {
            match effect.kind() {
                "loseLife"
                    if effect.get("player").kind() == "boundValue"
                        && text_of(effect.get("player").get("id")) == offer.bind =>
                {
                    let amount = self.quantity(effect.get("amount"), payer);
                    unpaid.outputs.push((sym!("lifeLost:{payer}"), amount));
                }
                "createTokens" => {
                    let outer = self.only_path.replace(offer.then);
                    let (_, made, _) = self.effect_arcs_effects(side, name, index);
                    self.only_path = outer;
                    unpaid.outputs.extend(made);
                }
                kind => self.said(sym!("unless:{kind}")),
            }
        }
        self.net.add(unpaid);
        self.offers.push((
            answer("paid", sym!("{payer} pays for {name}")),
            offer.cost.clone(),
        ));
    }

    /// The offers paid (`unless_arcs`), once every kind of permanent is known.
    pub fn offers_of_unless(&mut self) {
        for (mut paid, cost) in std::mem::take(&mut self.offers) {
            let payer = paid.side.expect("a payer");
            match cost.kind() {
                "discardCard" if !cost.get("where").truthy() => {
                    paid.guards.push(some_in(sym!("hand:{payer}")));
                    let asked = self.rule_place(sym!("discardReq:{payer}"), payer);
                    paid.outputs.push((asked, one()));
                }
                "sacrificePermanent" => {
                    let where_ = cost.get("where");
                    let mut there: Vec<Sym> = vec![];
                    for ((q, kind), info) in self.sorted_kinds() {
                        let definition = self.definition_of(q, kind, &info);
                        if q == payer
                            && (definition.is_null()
                                || self.kind_accepts(Some(&definition), &info, where_))
                        {
                            there.extend(
                                IDLE_ZONES
                                    .iter()
                                    .chain(["atk"].iter())
                                    .map(|zone| sym!("{zone}:{payer}:{kind}")),
                            );
                        }
                    }
                    for (card, definition) in self.sorted_definitions(payer) {
                        if !self.net.kinds.contains_key(&(payer, card))
                            && self.matches(&definition, where_)
                        {
                            there
                                .extend(["bf", "tapped"].map(|zone| sym!("{zone}:{payer}:{card}")));
                        }
                    }
                    there.retain(|p| self.net.has(*p));
                    let Some((first, rest)) = there.split_first() else {
                        continue; // (nothing it could give)
                    };
                    paid.guards.push(Guard::ge(
                        *first,
                        lin(1.0, rest.iter().map(|p| (-1.0, *p, false)), -1e9),
                    ));
                    let owed = self.edict_place(payer, where_);
                    paid.outputs.push((owed, one()));
                }
                kind => {
                    self.said(sym!("unlessCost:{kind}"));
                    continue;
                }
            }
            self.net.add(paid);
        }
    }

    /// `returnReq:`: a permanent an ability of its own returns to its owner's hand, wherever it is by then: the one just
    /// arrived first. None left, nothing happens.
    pub fn own_returns(&mut self) {
        for place in self.net.places_from("returnReq:") {
            let (_, side, name) = parts(place);
            let (side, name) = (Sym::new(side), Sym::new(name));
            let creature = self.net.kinds.contains_key(&(side, name));
            let zones: Vec<&str> = if creature {
                ["new", "bf", "tapped"]
                    .into_iter()
                    .chain(
                        IN_PLAY_ZONES
                            .iter()
                            .copied()
                            .filter(|z| !IDLE_ZONES.contains(z)),
                    )
                    .collect()
            } else {
                vec!["bf", "tapped"]
            };
            let (owner, token) = (owner_of(side, name), self.is_piece(side, name));
            let base = |id: Sym, label: Sym, before: &[Guard]| Transition {
                urgent: true,
                inputs: vec![(place, one())],
                guards: before.to_vec(),
                provenance: ir!({"card": name, "request": place}),
                ..Transition::new(id, "trigger", Some(side), Some(name), label)
            };
            let mut before: Vec<Guard> = vec![];
            for zone in zones {
                let here = sym!("{zone}:{side}:{name}");
                let mut t = base(
                    sym!("return:{side}:{name}@{zone}"),
                    sym!("{name} returns to its owner's hand"),
                    &before,
                );
                t.inputs
                    .extend([(here, one()), (sym!("perms:{side}"), one())]);
                if creature {
                    t.inputs.push((sym!("creatures:{side}"), one()));
                }
                if !token {
                    t.outputs = vec![
                        (sym!("hand:{owner}:{name}"), one()),
                        (sym!("hand:{owner}"), one()),
                    ];
                }
                t.tell("from", zone);
                self.net.add(t);
                before.push(none_in(here));
            }
            self.net.add(base(
                sym!("return:{side}:{name}@none"),
                sym!("{name} is no longer there"),
                &before,
            ));
        }
    }

    /// The guards that hold while `player` has completed the dungeon a condition names (any, when it names none), and those
    /// while they have not.
    pub fn dungeon_completed(
        &mut self,
        condition: &Ir,
        side: Sym,
    ) -> Option<(Vec<Guard>, Vec<Guard>)> {
        if condition.kind() == "not" {
            return self
                .dungeon_completed(condition.get("operand"), side)
                .map(|(holds, fails)| (fails, holds));
        }
        let place = self.completions(condition, side)?;
        threshold_guards(place, &">=".into(), 1.0)
    }
    /// 1 while it does (`holds`), or does not.
    pub fn dungeon_completed_weight(
        &mut self,
        condition: &Ir,
        side: Sym,
        holds: bool,
    ) -> Option<Expr> {
        let place = self.completions(condition, side)?;
        Some(if holds {
            least(one(), tok(place))
        } else {
            unless(place, one())
        })
    }
    fn completions(&mut self, condition: &Ir, side: Sym) -> Option<Sym> {
        if condition.kind() != "completedDungeon" {
            return None;
        }
        let player = self.player_side(condition.get("player"), side);
        let named = condition.get("name");
        let place = if named.truthy() {
            sym!("completed:{player}:{}", named.text())
        } else {
            sym!("completedDungeons:{player}")
        };
        Some(self.passing_place(place, player))
    }

    /// "Whenever you complete a dungeon": the trigger place, fed for each copy of the card where its trigger works.
    pub fn watch_completions(&mut self, place: Sym, side: Sym, name: Sym, whose: Sym, rule: &Ir) {
        let copies = if rule.get("triggerZone").text() == "graveyard" {
            tok(sym!("gy:{side}:{name}"))
        } else {
            self.on_battlefield(side, name)
        };
        self.completion_watchers.push((place, whose, copies));
    }

    /// The moves of the dungeons, once every other is made: where each request to venture leads, who takes the initiative
    /// and what it brings. A player chooses a room as the ability resolves: nobody has priority and no step ends before.
    pub fn dungeon_moves(&mut self) {
        let mut waits = vec![];
        for side in self.net.players.clone() {
            let theirs: Vec<&'static Ir> = DUNGEONS
                .iter()
                .filter(|d| self.is_piece(side, name_of(d)))
                .collect();
            if theirs.is_empty() {
                continue;
            }
            self.venture_moves(side, &theirs);
            waits.push(waits_for(sym!("trig:{side}:venture")));
            if theirs.iter().any(|d| is_undercity(d)) {
                self.initiative(side);
                waits.push(waits_for(sym!("trig:{side}:undercity")));
                waits.push(waits_for(sym!("initiativeReq:{side}")));
            }
        }
        waits.extend(self.room_discards());
        waits.extend(
            self.net
                .places_from("trig:")
                .into_iter()
                .filter(|p| p.contains(":unless"))
                .map(waits_for),
        );
        self.nobody_before(&waits);
    }

    /// The card a room makes its player discard is that player's choice: no such move goes off by itself. What waits for it.
    fn room_discards(&mut self) -> Vec<Guard> {
        let mut waits = vec![];
        for t in self.net.transitions.all() {
            let of_a_room = t.told("discards").truthy()
                && t.urgent
                && DUNGEONS.iter().any(|d| t.card == Some(name_of(d)));
            let Some(asked) = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with("trig:"))
            else {
                continue;
            };
            if of_a_room {
                self.at(t.id).urgent = false;
                if !waits.contains(&asked) {
                    waits.push(asked);
                }
            }
        }
        waits.into_iter().map(waits_for).collect()
    }

    fn venture_moves(&mut self, side: Sym, theirs: &[&'static Ir]) {
        let request = self.venture_request(side, false);
        let inside = self.rule_place(sym!("dungeon:{side}"), side);
        let ability = |d: &Ir, index: usize| sym!("trig:{side}:{}:{index}", name_of(d));
        let rooms = |d: &'static Ir| {
            d.get("rules")
                .items()
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind() == "dungeonRoom")
        };
        let last = |rule: &Ir| rule.get("nextRooms").items().is_empty();
        // the ability of the room entered before resolves first: it was put on the stack after what ventures now
        let ended: Vec<Guard> = theirs
            .iter()
            .flat_map(|d| {
                rooms(d)
                    .filter(|(_, r)| last(r))
                    .map(|(index, _)| waits_for(ability(d, index)))
            })
            .collect();
        let entered = |this: &mut Self, d: &'static Ir, index: usize, from: Option<usize>| {
            let (dungeon, rule) = (name_of(d), &d.get("rules").items()[index]);
            let room = text_of(rule.get("room"));
            let start = from.map_or(String::new(), |from| format!("{from}>"));
            let mut t = Transition::new(
                sym!("venture:{side}:{dungeon}:{start}{index}"),
                "trigger",
                Some(side),
                Some(dungeon),
                sym!("{side} ventures: {room} ({dungeon})"),
            );
            t.provenance = ir!({
                "card": dungeon, "dungeon": dungeon, "room": room, "path": format!("rules[{index}]"), "choice": true
            });
            t.outputs.push((ability(d, index), one()));
            if let Some(from) = from {
                t.inputs.push((room_place(side, dungeon, from), one()));
                t.guards.push(waits_for(ability(d, from)));
            } else {
                t.guards.push(none_in(inside));
                t.guards.extend(ended.iter().copied());
            }
            if last(rule) {
                if from.is_some() {
                    t.inputs.push((inside, one()));
                }
                for place in [
                    sym!("completed:{side}:{dungeon}"),
                    sym!("completedDungeons:{side}"),
                ] {
                    t.outputs.push((this.passing_place(place, side), one()));
                }
                for (place, whose, copies) in &this.completion_watchers {
                    if *whose == side {
                        t.outputs.push((*place, *copies));
                    }
                }
            } else {
                let place = this.rule_place(room_place(side, dungeon, index), side);
                t.outputs.push((place, one()));
                if from.is_none() {
                    t.outputs.push((inside, one()));
                }
            }
            t
        };
        let entries: Vec<&'static Ir> = theirs
            .iter()
            .copied()
            .filter(|d| !is_undercity(d))
            .collect();
        for d in &entries {
            if let Some((first, _)) = rooms(d).next() {
                let mut t = entered(self, d, first, None);
                t.inputs.push((request, one()));
                t.urgent = entries.len() == 1;
                self.net.add(t);
            }
        }
        for d in theirs {
            for (from, rule) in rooms(d) {
                let next = rule.get("nextRooms").items();
                for room in next {
                    let Some(index) = room_index(d, room.text()) else {
                        self.said(sym!("dungeonRoom:{}", room.text()));
                        continue;
                    };
                    let mut t = entered(self, d, index, Some(from));
                    t.inputs.push((request, one()));
                    t.urgent = next.len() == 1;
                    self.net.add(t);
                }
            }
            if is_undercity(d) {
                // "venture into Undercity" (CR 701.49d): on, for a player in a dungeon; else into that one
                let asked = self.venture_request(side, true);
                if let Some((first, _)) = rooms(d).next() {
                    let mut t = entered(self, d, first, None);
                    t.inputs.push((asked, one()));
                    t.urgent = true;
                    self.net.add(t);
                }
                self.net.add(Transition {
                    inputs: vec![(asked, one())],
                    guards: vec![some_in(inside)],
                    outputs: vec![(request, one())],
                    urgent: true,
                    provenance: ir!({"card": UNDERCITY, "choice": true}),
                    ..Transition::new(
                        sym!("venture:{side}:{UNDERCITY}:on"),
                        "trigger",
                        Some(side),
                        Some(UNDERCITY.into()),
                        sym!("{side} ventures on"),
                    )
                });
            }
        }
    }

    /// The initiative (CR 720): its holder ventures into Undercity as they take it, and at their upkeep; a player whose
    /// creatures deal combat damage to its holder takes it.
    fn initiative(&mut self, side: Sym) {
        let rules = self.card_def(side, UNDERCITY.into());
        let of = |event: &str| {
            let at = rules
                .get("rules")
                .items()
                .iter()
                .position(|r| r.get("event").kind() == event)
                .expect("the initiative's own ability");
            sym!("trig:{side}:{UNDERCITY}:{at}")
        };
        let (ventures, struck) = (of("initiativeVentures"), of("initiativeStruck"));
        let (request, foe) = (
            self.rule_place(sym!("initiativeReq:{side}"), side),
            other(side),
        );
        let held = [side, foe].map(|q| self.passing_place(sym!("initiative:{q}"), q));
        self.net.add(Transition {
            inputs: vec![(request, one())],
            resets: held.to_vec(),
            outputs: vec![(held[0], one()), (ventures, one())],
            urgent: true,
            provenance: ir!({"card": UNDERCITY}),
            ..Transition::new(
                sym!("initiative:{side}"),
                "trigger",
                Some(side),
                Some(UNDERCITY.into()),
                sym!("{side} takes the initiative"),
            )
        });
        let upkeep = phase_place(&side, "upkeep");
        for t in self.net.transitions.all() {
            if t.is("pass") && t.outputs.iter().any(|(p, _)| *p == upkeep) {
                self.at(t.id).outputs.push((ventures, tok(held[0])));
                continue;
            }
            if t.side != Some(side)
                || !(t.is("hit") && t.id.starts_with(&format!("hit:{side}:")) || t.is("strike"))
            {
                continue;
            }
            // once per damage step, however many of its creatures connect (CR 720.3)
            let dealt = t
                .outputs
                .iter()
                .find(|(p, _)| *p == sym!("lifeLost:{foe}"))
                .map(|(_, w)| *w);
            if let Some(dealt) = dealt {
                let first = unless(struck, least(tok(held[1]), least(one(), dealt)));
                self.at(t.id).outputs.push((struck, first));
            }
        }
    }
}

/// Where the player `side` is in the dungeons, and what they completed, as the Engine shows it.
pub fn dungeon_marks(
    net: &crate::PetriNet,
    marking: &mut crate::Marking,
    observation: &Ir,
    side_of: &dyn Fn(&Ir) -> Sym,
) {
    let modifiers = observation.get("ruleModifiers").items();
    if !net.has("dungeon:me".into())
        && !net.has("dungeon:opponent".into())
        && net.places_from("completed").is_empty()
    {
        return;
    }
    for modifier in modifiers {
        let side = side_of(modifier);
        if modifier.kind() == "initiative" {
            let place = sym!("initiative:{side}");
            if net.has(place) {
                marking.set(place, 1.0);
            }
        }
        if modifier.kind() != "dungeonPosition" {
            continue;
        }
        let found = DUNGEONS
            .iter()
            .find(|d| d.get("id") == modifier.get("dungeonId"))
            .and_then(|d| Some((d, room_index(d, modifier.get("room").text())?)));
        if let Some((dungeon, index)) = found {
            let place = room_place(side, name_of(dungeon), index);
            if net.has(place) {
                marking.set(place, 1.0);
                marking.set(sym!("dungeon:{side}"), 1.0);
            }
        }
    }
    let entered =
        observation.get("events").items().iter().filter(|e| {
            e.kind() == "dungeonRoomEntered" && e.get("detail").get("completed").truthy()
        });
    for event in entered {
        let side = side_of(event);
        for place in [
            sym!(
                "completed:{side}:{}",
                event.get("detail").get("dungeon").text()
            ),
            sym!("completedDungeons:{side}"),
        ] {
            if net.has(place) {
                marking.add(place, 1.0);
            }
        }
    }
}
