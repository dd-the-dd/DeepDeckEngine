//! Port of `net_adversary.py`: which of the Engine's legal actions a move of the net is, and the choices a played move asks
//! as it resolves (`Planned`).
//!
//! A step is told by its place in the plan (Python's `s is step`).

use crate::agent::decision::{Action, Card, Decision, fold, mapping, text, whole};
use crate::agent::loop_shortcut::{
    LOOP_SHORTCUT_ACCEPTED_ITERATIONS, LOOP_SHORTCUT_BREAKPOINTS, LOOP_SHORTCUT_ITERATIONS,
    PROPOSE_LOOP_SHORTCUT, loop_shortcut_response,
};
use crate::agent::planner::{
    EquipAim, MODEL, Picks, Planner, acting_card, alternative, given_as_cost, is_mine, is_pass,
    is_quiet, meet, names, net_id, or_all, permanent_state, said, same_card, same_face, side_of,
};
use crate::agent::playbook_readers::{puts_hand_on_library_top, target_players};
use crate::agent::wearing::{Wearing, enchanted, wearing, wears};
use crate::search::comparator::{View, definition, hidden, number, observed_view};
use crate::search::seat::Seat;
use crate::search::step::Step;
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::cards::cast_profile::walk;
use deepdeck_net::cards::readers::outside_game;
use deepdeck_net::holdings::Holdings;
use deepdeck_net::{Ir, Kind, Live, Map, Marking, PetriNet, Set, Sym, Transition, ir, sym};
use std::rc::Rc;
use std::sync::Arc;

/// Copies assumed of an opponent card seen but not in my list.
pub const PLAYSET: i64 = 4;
/// Counters on a permanent of mine that one more of hurts.
pub const HARMFUL_COUNTERS: [&str; 3] = ["-1/-1", "stun", "poison"];
pub const LOOP_SHORTCUT_EVENT: &str = "loopShortcutCompleted";
/// The Engine's name for the permanent a flashback cost sacrifices, among the option's targets.
pub const FLASHBACK_COST: &str = "flashbackCost";
/// The zones of a permanent's place on the battlefield (`<zone>:<side>:<kind>`).
pub const BATTLEFIELD_PLACES: [&str; 7] =
    ["bf", "tapped", "new", "atk", "struck", "done", "blocking"];

/// (card, side, +1/+1 counters of a counted kind, the Equipment on it)
pub type Named = (Sym, Sym, Option<i64>, Option<Wearing>);

fn kind_of<'a>(net: &'a PetriNet, side: Sym, kind: Sym) -> Option<&'a Kind> {
    net.kinds.get(&(side, kind))
}

/// `str(info.get("card") or kind)`
fn card_or(info: Option<&Kind>, kind: Sym) -> Sym {
    info.and_then(|i| i.card)
        .filter(|c| !c.is_empty())
        .unwrap_or(kind)
}

fn me() -> Sym {
    Sym::new("me")
}

fn opponent() -> Sym {
    Sym::new("opponent")
}

fn folded_card(net: &PetriNet, t: &Transition) -> Sym {
    fold(&said(acting_card(net, t)))
}

/// `next((q for q in net.players if q != side), "opponent")`
fn foe_of(net: &PetriNet, side: Sym) -> Sym {
    net.players
        .iter()
        .copied()
        .find(|q| *q != side)
        .unwrap_or_else(opponent)
}

fn source_name(decision: &Decision) -> Option<Sym> {
    let raw = decision.raw();
    let name = raw.get("sourceCard").get("definition").get("name");
    name.sym()
}

impl Planner {
    /// The decision's search on this net (`_searcher`, `prune_dead` off).
    pub fn searcher(&self, net: &Rc<Live>) -> Rc<Seat> {
        let id = net_id(net);
        if let Some(held) = self.andor.borrow().get(&id) {
            if Rc::ptr_eq(&held.net, net) {
                return held.clone();
            }
        }
        if self.andor.borrow().len() > 16 {
            self.andor.borrow_mut().clear();
        }
        let made = self.tables(net);
        self.andor.borrow_mut().insert(id, made.clone());
        made
    }

    /// `_tables`, `light`: a search without its compiled relaxations.
    pub fn tables(&self, net: &Rc<Live>) -> Rc<Seat> {
        Rc::new(Seat::new(net.clone(), me(), None, None, None))
    }

    pub fn marking(&self, net: &Live, decision: &Decision) -> Marking {
        let decks: Map<Sym, Vec<Ir>> = [(me(), (*self.my_deck()).clone())].into_iter().collect();
        let read = ir!({"playerId": decision.player_id, "observation": decision.game.raw.clone()});
        net.settle(&marking_from_decision(net, &read, Some(&decks)))
    }

    /// The opponent's hidden cards: None when its hand is shown (full information).
    pub fn holdings(
        &self,
        decision: &Decision,
        net: &PetriNet,
        marking: &Marking,
    ) -> Option<Holdings> {
        let theirs = decision
            .game
            .players()
            .find(|p| p.get("id").py_str() != decision.player_id.as_str())?;
        let hand = theirs.get("hand");
        let hidden = if hand.is_list() {
            hand.items()
                .iter()
                .filter(|c| c.is_map() && hidden(c))
                .count() as f64
        } else {
            number(theirs.get("handCount").or(theirs.get("handSize")))
        };
        if hidden <= 0.0 {
            return None;
        }
        let mut mine: Map<Sym, i64> = Map::default();
        for card in self.my_deck().iter() {
            let name = definition(card)
                .find("name")
                .map_or_else(String::new, Ir::py_str);
            *mine.entry(Sym::from(name)).or_insert(0) += 1;
        }
        let mut seen: Map<Sym, i64> = Map::default();
        for zone in ["battlefield", "graveyard", "exile"] {
            for card in theirs.get(zone).items().iter().filter(|c| c.is_map()) {
                *seen
                    .entry(text(definition(card).get("name").or(card.get("name"))))
                    .or_insert(0) += 1;
            }
        }
        let copies = net
            .cards
            .keys()
            .filter_map(|key| key.as_str().strip_prefix("opponent:"))
            .map(|name| {
                let name = Sym::new(name);
                let held = mine
                    .get(&name)
                    .copied()
                    .filter(|n| *n != 0)
                    .unwrap_or(PLAYSET);
                (
                    name,
                    (held - seen.get(&name).copied().unwrap_or(0)).max(0) as f64,
                )
            });
        Some(Holdings {
            copies: copies.collect(),
            unseen: marking.of("lib:opponent") + hidden,
            hand: hidden,
        })
    }

    /// Whether `decision` shows the Engine's loop-shortcut protocol.
    pub fn note_shortcut(&self, decision: &Decision) {
        if self.shortcut_offered.get() {
            return;
        }
        let asked = decision.choice().get("decisionId").clone();
        let events = decision.game.raw.get("events").items();
        let shown = decision
            .raw()
            .get("options")
            .items()
            .iter()
            .any(|o| o.kind() == PROPOSE_LOOP_SHORTCUT)
            || [
                LOOP_SHORTCUT_ITERATIONS,
                LOOP_SHORTCUT_ACCEPTED_ITERATIONS,
                LOOP_SHORTCUT_BREAKPOINTS,
            ]
            .iter()
            .any(|id| asked == **id)
            || events[events.len().saturating_sub(64)..]
                .iter()
                .any(|e| e.kind() == LOOP_SHORTCUT_EVENT);
        if shown {
            self.shortcut_offered.set(true);
            self.count("loop.shortcutSeen");
        }
    }

    pub fn observed(&self, net: &PetriNet, decision: &Decision, marking: &Marking) -> View {
        observed_view(
            net,
            &decision.game.raw,
            &decision.player_id,
            Some(marking),
            None,
        )
    }

    fn explained(&self, decision: &Decision, choice: Sym, reason: String) {
        self.explain_choice(decision, choice, reason, MODEL);
    }

    /// `_planned_loop_count`: a shortcut the opponent proposes is answered as every agent does.
    pub fn planned_loop_count(&self, decision: &Decision) -> Option<Ir> {
        let asked = decision.choice().get("decisionId").clone();
        if !decision.is("resolutionChoice")
            || !(asked == *LOOP_SHORTCUT_ACCEPTED_ITERATIONS || asked == *LOOP_SHORTCUT_BREAKPOINTS)
        {
            return None;
        }
        let response = loop_shortcut_response(decision, None)?;
        self.count("loop.shortcutAnswered");
        let shown = response
            .get("numberValue")
            .or(response.get("actionId"))
            .py_str();
        self.explained(
            decision,
            Sym::from(shown),
            "The opponent's loop shortcut: accept its count and keep every breakpoint \
            (the Engine asks me again when one fires)."
                .into(),
        );
        Some(response)
    }

    /// The first step the player asks the Engine for, by its place. The mana of a permanent the move takes tapped is made
    /// first, on its own.
    pub fn action_step(net: &PetriNet, steps: &[Step]) -> Option<usize> {
        let mut taps: Vec<(usize, Vec<Sym>)> = vec![];
        for (at, step) in steps.iter().enumerate() {
            let t = net.transitions.need(step.transition);
            if t.is("mana") {
                taps.push((
                    at,
                    t.outputs
                        .iter()
                        .map(|(p, _)| *p)
                        .filter(|p| p.starts_with("tapped:"))
                        .collect(),
                ));
            }
            if !is_quiet(&t) {
                let taken = |p: &Sym| t.inputs.iter().chain(&t.reads).any(|(q, _)| q == p);
                return Some(
                    taps.iter()
                        .find(|(_, places)| places.iter().any(taken))
                        .map_or(at, |(tap, _)| *tap),
                );
            }
        }
        None
    }

    /// Is this root move the Engine action Playbook v2 chose (same kind, same card)?
    pub fn same(
        &self,
        net: &PetriNet,
        steps: &[Step],
        decision: &Decision,
        action: &Action,
    ) -> bool {
        let Some(at) = Self::action_step(net, steps) else {
            return false;
        };
        let t = net.transitions.need(steps[at].transition);
        if action.is("passPriority") {
            return is_pass(&t);
        }
        let kind = match action.kind().as_str() {
            "castSpell" => "cast",
            "playLand" => "land",
            "activateAbility" => "activate",
            _ => return false,
        };
        t.is(kind)
            && is_mine(&t)
            && same_card(acting_card(net, &t), decision.name_for(action))
            && same_face(&t, action)
            && Self::same_sacrifice(net, &t, decision, action)
            && same_player(&t, decision, action)
            && same_pitch(&t, decision, action)
    }

    /// Does the action pay with the permanent the move sacrifices?
    pub fn same_sacrifice(
        net: &PetriNet,
        t: &Transition,
        decision: &Decision,
        action: &Action,
    ) -> bool {
        let keys = sacrifice_keys(decision.card_for(action).as_ref());
        let Some(paid) = given_as_cost(t) else {
            return given_up(action, &keys).is_empty()
                || t.inputs.iter().any(|(p, _)| p.starts_with("offered:"));
        };
        sacrifices(
            decision,
            action,
            &keys,
            card_or(kind_of(net, side_of(t), paid), paid),
        )
    }

    /// The Engine's actions the plan's first move is, None when none is.
    pub fn action_for(
        &self,
        decision: &Decision,
        net: &PetriNet,
        steps: &[Step],
    ) -> Option<Vec<Action>> {
        let at = Self::action_step(net, steps)?;
        let t = net.transitions.need(steps[at].transition);
        if is_pass(&t) {
            return decision.first("passPriority").map(|a| vec![a]);
        }
        {
            let mut planned = self.planned.borrow_mut();
            planned.equip = equip_aim(net, steps, at);
            planned.convoke = convoke_payment(net, steps, at);
            planned.offers = plan_offers(net, steps, at);
            planned.discards = plan_discards(net, steps, at);
            planned.warded = warded(&t);
            planned.put_backs = plan_put_backs(net, steps, at);
            planned.entry = plan_entry(&t);
        }
        Some(self.match_actions(decision, net, &t)).filter(|found| !found.is_empty())
    }

    /// The legal actions for the card, narrowed to what the plan chose, where the Engine's options show it.
    pub fn match_actions(
        &self,
        decision: &Decision,
        net: &PetriNet,
        t: &Arc<Transition>,
    ) -> Vec<Action> {
        if t.is("mana") {
            return mana_actions(decision, t);
        }
        let mut actions = self.card_actions(decision, net, t);
        let planned = {
            let mut held = self.planned.borrow_mut();
            held.aimed = None;
            held.copy = None;
            held.picks = None;
            if let Some(copies) = t.told("copies").sym() {
                held.copy = Some((
                    names(Some(said(acting_card(net, t)))),
                    card_or(kind_of(net, side_of(t), copies), copies),
                ));
            }
            held.clone()
        };
        let costs: Map<Sym, Set<Sym>> = actions
            .iter()
            .map(|a| (a.id(), sacrifice_keys(decision.card_for(a).as_ref())))
            .collect();
        let cost = |a: &Action| costs.get(&a.id()).cloned().unwrap_or_default();
        // the ids an option names besides its costs: its targets
        let aims = |a: &Action| target_ids(&without(a, &cost(a)));
        if let Some(card) = planned
            .sacrifice
            .filter(|c| !c.is_empty() && !actions.is_empty() && given_as_cost(t).is_some())
        {
            // the permanent the plan sacrifices: an option that pays with another one is not the plan
            actions.retain(|a| sacrifices(decision, a, &cost(a), card));
            if actions.is_empty() {
                self.count("line.sacrificeMismatch");
                return vec![];
            }
            if let Some(state) = planned.sacrifice_state {
                // of two copies, the one in the state the plan sacrifices it in
                let fitting: Vec<Action> = actions
                    .iter()
                    .filter(|a| sacrifices_in(decision, a, &cost(a), state))
                    .cloned()
                    .collect();
                if fitting.is_empty() {
                    self.count("line.sacrificeState");
                } else {
                    actions = fitting;
                }
            }
        }
        if let Some(on) = planned.sacrifice_wears.as_ref() {
            // of two copies, the one that wears what the plan's does
            actions = self.wearing_as(decision, actions, |a| {
                given_up(a, &cost(a))
                    .iter()
                    .all(|i| wears(decision, Some(on), *i))
            });
        }
        if !actions.is_empty() && !planned.offers.is_empty() && t.is("cast") {
            actions.retain(|a| {
                tallied(
                    given_up(a, &cost(a))
                        .iter()
                        .map(|i| fold(&said(card_name(decision, *i)))),
                ) == planned.offers
            });
            if actions.is_empty() {
                self.count("line.sacrificeMismatch");
                return vec![];
            }
        }
        if let Some(picked) = t.told("picks").sym() {
            let picks = pick_names(picked);
            if picks.values().sum::<i64>() == 1 {
                // the card the move's trigger chooses as it resolves, on the side whose zone the move takes it from
                let sides: Set<Sym> = t
                    .inputs
                    .iter()
                    .filter_map(|(place, _)| split_place(*place))
                    .filter(|(_, _, kind)| *kind == picked.as_str())
                    .map(|(_, side, _)| Sym::new(side))
                    .collect();
                let theirs = sides.len() == 1 && sides[0] == foe_of(net, side_of(t));
                self.planned.borrow_mut().aimed =
                    Some(([folded_card(net, t)].into_iter().collect(), picked, theirs));
            }
            if is_mine(t) {
                let named: Vec<Action> = actions
                    .iter()
                    .filter(|a| {
                        holds(
                            decision,
                            &card_ids(decision, a.raw().get("decisions")),
                            &picks,
                        )
                    })
                    .cloned()
                    .collect();
                if named.is_empty() {
                    let source = [folded_card(net, t)].into_iter().collect();
                    self.planned.borrow_mut().picks = Some((source, picks, picked));
                } else {
                    actions = named; // the options already name them: no target choice follows
                }
            } else {
                actions = or_all(actions, |a| {
                    target_ids(a.raw().get("decisions"))
                        .iter()
                        .any(|i| same_card(Some(picked), card_name(decision, *i)))
                });
            }
        }
        self.planned.borrow_mut().returns = t
            .told("returns")
            .sym()
            .filter(|_| t.is("land"))
            .map(|land| (folded_card(net, t), land, t.id.ends_with("@tapped")));
        if !actions.is_empty() && t.outputs.iter().any(|(p, _)| p.starts_with("equipReq:")) {
            if let Some(aim) = planned.equip.filter(|aim| aim.equips == t.id) {
                actions = self.equip_options(decision, net, t, &actions, &aim);
                if actions.is_empty() {
                    self.count("line.equipMismatch");
                    return vec![];
                }
            }
        }
        if !actions.is_empty() && t.is("activate") && t.told("grant").truthy() {
            // an ability of the source on itself: the copy that is the move's kind now
            if let Some(info) = t
                .told("kind")
                .sym()
                .and_then(|kind| kind_of(net, side_of(t), kind))
            {
                let wanted: Set<Sym> = info.keywords.iter().map(|k| keyword(&k)).collect();
                let stats = decision.game.raw.get("calculatedStats");
                actions = or_all(actions, |a| {
                    let shown = a.card_instance_id().map_or(&Ir::Null, |id| stats.get(&id));
                    shown
                        .get("keywords")
                        .items()
                        .iter()
                        .map(|k| keyword(&k.py_str()))
                        .collect::<Set<Sym>>()
                        == wanted
                });
            }
        }
        if actions
            .iter()
            .map(|a| modes(a).len())
            .collect::<Set<usize>>()
            .len()
            > 1
        {
            // a modal spell: the modes the move chooses, else one mode at its base cost
            let chosen = Some(t.told("modes")).filter(|m| m.is_list());
            let count = chosen.map_or(1, |m| m.items().len());
            let fits = |a: &&Action| {
                let mut own: Vec<Sym> = modes(a).iter().map(|m| Sym::from(m.py_str())).collect();
                own.sort();
                chosen.is_some_and(|c| {
                    c.items().len() == own.len()
                        && c.items().iter().zip(&own).all(|(c, o)| *c == **o)
                })
            };
            let mut kept: Vec<Action> = actions.iter().filter(fits).cloned().collect();
            if kept.is_empty() {
                kept = actions
                    .iter()
                    .filter(|a| modes(a).len() == count)
                    .cloned()
                    .collect();
            }
            if kept.is_empty() {
                let fewest = actions.iter().map(|a| modes(a).len()).min().unwrap_or(0);
                kept = actions
                    .iter()
                    .filter(|a| modes(a).len() == fewest)
                    .cloned()
                    .collect();
            }
            actions = kept;
        }
        let players = t.told("modePlayers");
        if players.is_map() {
            actions = or_all(actions, |a| mode_players_fit(decision, a, players));
        }
        if t.is("cast") && actions.iter().any(|a| a.decisions().has("delveCardsCount")) {
            let delve = number(t.told("delve")) as i64;
            actions = or_all(actions, |a| {
                number(a.decisions().get("delveCardsCount")) as i64 == delve
            });
        }
        if let Some((creatures, mana)) = planned
            .convoke
            .filter(|_| !actions.is_empty() && t.told("convoke").truthy())
        {
            // the plan's own payment of its convoke cast
            let some = |of: &[Action], keep: &dyn Fn(&Action) -> bool| {
                of.iter().filter(|a| keep(a)).cloned().collect::<Vec<_>>()
            };
            let counted = some(&actions, &|a| {
                number(a.decisions().get("convokeCount")) as i64 == creatures.len() as i64
            });
            if counted.is_empty() {
                self.count("line.convokeMismatch");
            }
            let covering = some(&counted, &|a| convokes(decision, a, &creatures, false));
            if !counted.is_empty() && covering.is_empty() {
                self.count("line.convokeSources"); // the Engine taps other creatures than the plan
            }
            let sick = some(&covering, &|a| convokes(decision, a, &creatures, true));
            let same = if sick.is_empty() { covering } else { sick };
            let paying = some(&same, &|a| pays_with(decision, a, &mana));
            if let Some(kept) = [paying, same, counted]
                .into_iter()
                .find(|found| !found.is_empty())
            {
                actions = kept;
            }
        }
        if let Some(x) = Some(t.told("x"))
            .filter(|x| x.is_number())
            .and_then(Ir::num)
        {
            actions = or_all(actions, |a| a.decisions().get("xValue").num() == Some(x)); // the X the plan pays
        }
        let others = named(net, t);
        if !actions.is_empty() && !others.is_empty() {
            // the other cards the move names, and of copies the one with the counters it names
            let shown = |a: &Action| target_ids(a.raw().get("decisions"));
            let covering: Vec<Action> = actions
                .iter()
                .filter(|a| covers(decision, &others, &shown(a), false))
                .cloned()
                .collect();
            if !covering.is_empty() {
                actions = or_all(covering, |a| covers(decision, &others, &shown(a), true));
            }
        }
        // the card of my hand the plan exiles to pay: another one may be what the plan is about
        actions.retain(|a| same_pitch(t, decision, a));
        let aimed = t.told("targetPlayer");
        if *aimed == "me" || *aimed == "opponent" {
            let mine = *aimed == "me";
            actions = or_all(actions, |a| {
                target_players(a.raw().get("decisions"))
                    .iter()
                    .any(|p| (*p == decision.player_id) == mine)
            });
        }
        if actions.len() > 1 {
            // of copies of one name, the one in the state the move needs
            actions = or_all(actions, |a| {
                in_state(decision, net, t, &target_ids(a.raw().get("decisions")))
            });
        }
        let enchants = t.told("enchants").sym().filter(|_| t.is("cast"));
        if let Some(target) = t
            .told("target")
            .sym()
            .filter(|_| !actions.is_empty() && enchants.is_some())
        {
            // an Aura whose enter trigger aims elsewhere: the trigger's target is chosen later
            self.aim(net, t, target);
        }
        let kind = match enchants {
            Some(kind) => Some(kind),
            None => [
                "target", "enchants", "kind", "granted", "counters", "shield",
            ]
            .iter()
            .map(|key| t.told(key))
            .find(|v| v.truthy())
            .and_then(Ir::sym),
        };
        let Some(kind) = kind.filter(|_| !actions.is_empty()) else {
            return actions;
        };
        let is_enchants = enchants == Some(kind);
        let aiming = !is_enchants && t.told("target").truthy();
        let mut sides = if aiming || *t.told("grant") == "cantBlock" {
            vec![opponent(), me()]
        } else {
            vec![me(), opponent()]
        };
        // counters go on the kind of the side the variant names
        let mut holder = if *t.told("counters") == *kind {
            counters_side(t)
        } else {
            None
        };
        if *t.told("shield") == *kind {
            holder = shield_side(t);
        }
        if aiming {
            holder = target_side(net, t, kind); // the side whose permanent the move reads or takes
        }
        if is_enchants {
            holder = enchants_side(t);
        }
        if let Some(side) = holder {
            sides = vec![side];
        }
        let mut found = sides
            .iter()
            .copied()
            .find(|side| net.kinds.contains_key(&(*side, kind)));
        let info = found.and_then(|side| kind_of(net, side, kind));
        let mut card = info.and_then(|i| i.card).filter(|c| !c.is_empty());
        if card.is_none() && (t.told("target").truthy() || *t.told("enchants") == *kind) {
            // a target that is no creature: its card, on the side whose battlefield holds it
            found = sides
                .iter()
                .copied()
                .find(|side| net.places.contains_key(&sym!("bf:{side}:{kind}")));
            card = found.map(|_| kind).filter(|c| !c.is_empty());
        }
        let Some(card) = card else { return actions };
        if aiming {
            self.planned.borrow_mut().aimed =
                Some((Self::sources(net, t), card, found == Some(opponent())));
        }
        let mine_only = t.told("granted").truthy() || holder == Some(me()); // a creature of mine, not the opponent's
        let theirs_only = holder == Some(opponent());
        let aimed_at = |i: Sym| {
            let target = decision.game.card(Some(i));
            let controller = target.as_ref().map(Card::controller);
            same_card(Some(card), target.as_ref().map(Card::name))
                && (!mine_only || controller == Some(decision.player_id))
                && (!theirs_only || controller.is_some_and(|c| c != decision.player_id))
        };
        let mut narrowed: Vec<Action> = actions
            .iter()
            .filter(|a| aims(a).iter().any(|i| aimed_at(*i)))
            .cloned()
            .collect();
        if narrowed.len() > 1 {
            // copies of the card: the one dressed as the kind is, or bare (the card's own kind)
            let own: Set<Sym> = kind_of(net, found.unwrap_or_else(me), card)
                .map(|k| k.keywords.iter().map(|k| keyword(&k)).collect())
                .unwrap_or_default();
            let derived = kind.contains('+');
            narrowed = or_all(narrowed, |a| {
                aims(a)
                    .iter()
                    .any(|i| aimed_at(*i) && dressed(decision, *i, &own) == derived)
            });
            if let Some(counters) = info.and_then(|i| i.counted) {
                // a counted kind (`X [n]`): the copy with its n +1/+1 counters
                narrowed = or_all(narrowed, |a| {
                    aims(a).iter().any(|i| {
                        aimed_at(*i)
                            && plus_counters(decision.game.card(Some(*i)).as_ref())
                                == counters as f64
                    })
                });
            }
        }
        if let Some(on) = found.and_then(|side| wearing(net, side, kind)) {
            // copies of the card: the one that wears what the plan's does
            narrowed = self.wearing_as(decision, narrowed, |a| {
                aims(a)
                    .iter()
                    .any(|i| aimed_at(*i) && wears(decision, Some(&on), *i))
            });
        }
        let both = t.told("targets");
        let both: &[Ir] = if both.is_list() && both.items().len() > 1 {
            both.items()
        } else {
            &[]
        };
        let theirs = |k: &Ir| {
            let kind = Sym::from(k.py_str());
            card_or(kind_of(net, opponent(), kind), kind)
        };
        if !narrowed.is_empty() && !both.is_empty() {
            // "up to N targets", two taken: the action that names a creature of each kind
            let pair = tallied(both.iter().map(theirs));
            narrowed = or_all(narrowed, |a| {
                let shown: Vec<Option<Sym>> =
                    aims(a).iter().map(|i| card_name(decision, *i)).collect();
                pair.iter().all(|(wanted, count)| {
                    shown
                        .iter()
                        .filter(|name| same_card(Some(*wanted), **name))
                        .count() as i64
                        >= *count
                })
            });
        }
        if is_enchants && holder.is_some() && narrowed.is_empty() {
            // no option enchants the plan's creature on the plan's side
            self.count("follower.enchantMismatch");
        }
        if let Some(slot) = t.told("targetId").sym().filter(|_| !narrowed.is_empty()) {
            let mut known: Set<Sym> = others.iter().map(|(name, ..)| fold(name)).collect();
            known.extend(both.iter().map(|k| fold(&theirs(k))));
            narrowed = self.exact_targets(decision, t, narrowed, slot, &aimed_at, &aims, &known);
            if narrowed.is_empty() {
                return vec![];
            }
        }
        let blocked = t.told("blocked").truthy();
        if narrowed.len() > 1 && (blocked || t.inputs.iter().any(|(p, _)| p.starts_with("atk:"))) {
            // attackers of one name, some blocked: the move is on one of them, or on one nobody blocks
            narrowed = or_all(narrowed, |a| {
                aims(a)
                    .iter()
                    .any(|i| aimed_at(*i) && attacks_as(decision, *i, blocked))
            });
        }
        if narrowed.len() > 1 && *t.told("enchants") == *kind {
            // copies of the card, some tapped: the Aura goes on one in the state the plan's variant names
            let wanted = t.told("enchantsTapped").truthy();
            narrowed = or_all(narrowed, |a| {
                aims(a)
                    .iter()
                    .any(|i| aimed_at(*i) && tapped(decision, *i) == wanted)
            });
        }
        if narrowed.is_empty()
            && (is_enchants || aiming)
            && actions
                .iter()
                .any(|a| aims_shown(decision, a, &cost(a), &others))
        {
            // the plan aims at a card no option aims at, while the options do name their aims: the move is unmapped
            if aiming {
                self.count("follower.targetMismatch");
            }
            return vec![];
        }
        if narrowed.is_empty() {
            actions
        } else {
            narrowed
        }
    }

    /// The options on a creature that wears what the plan's does; all of them, and it is counted, when there is none.
    pub fn wearing_as(
        &self,
        decision: &Decision,
        actions: Vec<Action>,
        keep: impl Fn(&Action) -> bool,
    ) -> Vec<Action> {
        self.wearer_found(decision, actions.is_empty() || actions.iter().any(&keep));
        or_all(actions, keep)
    }

    /// Counts a choice made without a creature that wears what the plan says, or beside an Aura, which no kind tells.
    pub fn wearer_found(&self, decision: &Decision, found: bool) {
        if !found {
            self.count("follower.wearerMismatch");
        }
        if enchanted(decision) {
            self.count("follower.auraNotTold");
        }
    }

    /// The options with the aimed card in the move's own target slot, the fewest other targets the plan does not name first.
    fn exact_targets(
        &self,
        decision: &Decision,
        t: &Transition,
        narrowed: Vec<Action>,
        slot: Sym,
        aimed_at: &dyn Fn(Sym) -> bool,
        aims: &dyn Fn(&Action) -> Set<Sym>,
        known: &Set<Sym>,
    ) -> Vec<Action> {
        let extras = |a: &Action| {
            let own = slot_ids(a, slot);
            aims(a)
                .iter()
                .filter(|i| !own.contains(*i) && !meet(known, &names(card_name(decision, **i))))
                .count()
        };
        let placed: Vec<Action> = if narrowed.iter().any(|a| !slot_ids(a, slot).is_empty()) {
            narrowed
                .iter()
                .filter(|a| slot_ids(a, slot).iter().any(|i| aimed_at(*i)))
                .cloned()
                .collect()
        } else {
            narrowed.clone()
        };
        if t.told("copiesForEach").truthy() {
            let exact: Vec<Action> = placed.into_iter().filter(|a| extras(a) == 0).collect();
            if exact.is_empty() {
                self.count("line.copiesForEachTargets");
            }
            return exact;
        }
        match placed.iter().map(&extras).min() {
            None => narrowed,
            Some(fewest) => placed.into_iter().filter(|a| extras(a) == fewest).collect(),
        }
    }

    /// The equip options whose `equipTarget` is the creature the plan attaches to, or the one it is on when it stays, of the
    /// copy that is where the plan takes it from: of two, one may be attached already.
    pub fn equip_options(
        &self,
        decision: &Decision,
        net: &PetriNet,
        t: &Transition,
        actions: &[Action],
        aim: &EquipAim,
    ) -> Vec<Action> {
        let attach = aim.to;
        let holders = |action: &Action| -> Set<Sym> {
            decision
                .card_for(action)
                .map_or_else(Set::default, |source| {
                    ["attachedTo", "attachedToId"]
                        .iter()
                        .map(|key| source.raw().get(key))
                        .filter(|i| i.truthy())
                        .map(|i| Sym::from(i.py_str()))
                        .collect()
                })
        };
        let target = |action: &Action| {
            let mut out = target_ids(action.targets().get("equipTarget"));
            out.extend(target_ids(action.decisions().get("equipTarget")));
            out
        };
        if attach == *"stays" {
            return actions
                .iter()
                .filter(|a| {
                    let (on, held) = (target(a), holders(a));
                    !on.is_empty() && on.iter().all(|i| held.contains(i))
                })
                .cloned()
                .collect();
        }
        let card_of = |kind: Sym| fold(&card_or(kind_of(net, side_of(t), kind), kind));
        let is_a = |i: Sym, card: Sym| names(card_name(decision, i)).contains(&card);
        let card = card_of(attach);
        // (it goes to the creature it is on: only what is aimed at it counts)
        let again = aim.again;
        let from = aim.from.map(card_of);
        let fitting: Vec<Action> = actions
            .iter()
            .filter(|a| {
                let (on, held) = (target(a), holders(a));
                !on.is_empty()
                    && meet(&on, &held) == again
                    && on.iter().all(|i| is_a(*i, card))
                    && (!aim.held
                        || match from {
                            None => held.is_empty(),
                            Some(from) => held.iter().any(|i| is_a(*i, from)),
                        })
            })
            .cloned()
            .collect();
        // of two creatures of a card, the one that wears what the plan's does
        let left = aim.leaves.and_then(|(q, kind)| wearing(net, q, kind));
        let to = wearing(net, side_of(t), attach);
        let fitting = self.wearing_as(decision, fitting, |a| {
            holders(a)
                .iter()
                .all(|i| wears(decision, left.as_ref(), *i))
                && (again || target(a).iter().all(|i| wears(decision, to.as_ref(), *i)))
        });
        // of two of these, the one in the state the plan's is in
        or_all(fitting, |a| {
            aim.state.is_none_or(|state| {
                target(a)
                    .iter()
                    .all(|i| permanent_state(decision, *i) == Some(state))
            })
        })
    }

    /// The land the plan's land play returns to hand.
    fn planned_return(&self, decision: &Decision) -> Option<Ir> {
        let choice = decision.choice();
        let (source, land, wants_tapped) = self.planned.borrow().returns?;
        if !decision.is("resolutionChoice") || choice.kind() != "cardSelection" {
            return None;
        }
        let raw = decision.raw();
        let from = raw.get("sourceCard");
        if !names(
            from.get("definition")
                .get("name")
                .or(from.get("name"))
                .sym(),
        )
        .contains(&source)
        {
            return None;
        }
        let source_id = from.get("instanceId").sym();
        let named: Vec<Sym> = candidates(&choice)
            .into_iter()
            .filter(|i| same_card(Some(land), card_name(decision, *i)))
            .collect();
        // another copy than the one entering, or itself as it enters
        let itself = fold(&land) == source;
        let named = or_all(named, |i| (Some(*i) == source_id) == itself);
        let first = *named.first()?;
        let chosen = named
            .iter()
            .copied()
            .find(|i| decision.game.card(Some(*i)).is_some_and(|c| c.tapped()) == wants_tapped)
            .unwrap_or(first);
        self.planned.borrow_mut().returns = None;
        self.count("planned.return");
        self.explained(
            decision,
            chosen,
            format!(
                "Return {land}{}: the plan's land play returns it.",
                if wants_tapped { " (tapped)" } else { "" }
            ),
        );
        Some(decision.choose_cards(&[chosen]))
    }

    /// The cards whose trigger may choose the move's target.
    pub fn sources(net: &PetriNet, t: &Transition) -> Set<Sym> {
        let mut out = names(Some(said(acting_card(net, t))));
        for key in ["entered", "picks"] {
            out.extend(names(t.told(key).sym()));
        }
        out
    }

    /// The target the move's trigger chooses as it resolves, when the cast itself is narrowed by something else.
    fn aim(&self, net: &PetriNet, t: &Transition, kind: Sym) {
        let sides =
            target_side(net, t, kind).map_or_else(|| vec![opponent(), me()], |side| vec![side]);
        let Some(found) = sides
            .into_iter()
            .find(|side| net.kinds.contains_key(&(*side, kind)))
        else {
            return;
        };
        if let Some(card) = kind_of(net, found, kind)
            .and_then(|i| i.card)
            .filter(|c| !c.is_empty())
        {
            self.planned.borrow_mut().aimed =
                Some((Self::sources(net, t), card, found == opponent()));
        }
    }

    /// A choice the step being played asks as it resolves. (The choices of Python's proof line, `_colours`, `_trigger_aims`,
    /// `_trigger_players`, `_dredge`, `_delves`, `_rest`, `_copy_aims`, are never set in v5: they always answer None.)
    pub fn planned_sacrifice(&self, decision: &Decision) -> Option<Ir> {
        self.planned_loop_count(decision)
            .or_else(|| self.sacrificed(decision))
            .or_else(|| self.planned_copy(decision))
            .or_else(|| self.planned_return(decision))
            .or_else(|| self.planned_ward(decision))
            .or_else(|| self.planned_discards(decision))
            .or_else(|| self.planned_put_backs(decision))
            .or_else(|| self.planned_proliferate(decision))
            .or_else(|| {
                let aimed = self.planned_aimed(decision)?;
                self.planned.borrow_mut().picks = None; // the trigger's target answered the step's pick
                Some(aimed)
            })
            .or_else(|| self.planned_picks(decision))
    }

    /// The target the plan's step had in mind, when a trigger may still have it. None when it is gone, or was never named.
    pub fn planned_target(&self, decision: &Decision) -> Option<Ir> {
        let (_, card, _) = self.planned.borrow().aimed.clone()?;
        let there = decision.actions().iter().any(|a| {
            chosen_ids(decision, a)
                .iter()
                .any(|i| same_card(Some(card), card_name(decision, *i)))
        });
        there.then(|| self.planned_aimed(decision)).flatten()
    }

    /// The target the planned card's trigger chooses as it resolves.
    fn planned_aimed(&self, decision: &Decision) -> Option<Ir> {
        if !decision.is("resolutionChoice") {
            return None;
        }
        let (sources, card, theirs) = self.planned.borrow().aimed.clone()?;
        let mut on_side: Option<Action> = None;
        for action in decision.actions() {
            if !meet(&sources, &names(decision.name_for(&action))) {
                continue;
            }
            let targets: Vec<Option<Card>> = chosen_ids(decision, &action)
                .iter()
                .map(|i| decision.game.card(Some(*i)))
                .collect();
            let there = |target: &Option<Card>| {
                target
                    .as_ref()
                    .is_some_and(|t| (holder(t) != decision.player_id) == theirs)
            };
            if targets.is_empty() || !targets.iter().all(there) {
                continue;
            }
            if targets
                .iter()
                .flatten()
                .all(|target| same_card(Some(card), Some(target.name())))
            {
                let reason = format!("{}: the plan's step aimed at {card}.", action.name());
                return Some(self.aimed_choice(decision, &action, "planned.target", reason));
            }
            on_side.get_or_insert(action);
        }
        // the planned target left before the trigger resolved: the target stays on the side the plan aimed at
        let action = on_side?;
        let reason = format!(
            "{}: {card}, the plan's target, is gone; a target on the same side instead.",
            action.name()
        );
        Some(self.aimed_choice(decision, &action, "planned.targetGone", reason))
    }

    /// The answer that leads to the card a wish picks, asked before it.
    fn before_the_pick(decision: &Decision, options: &[Action]) -> Option<Action> {
        if options
            .iter()
            .flat_map(|a| card_ids(decision, a.raw().get("decisions")))
            .any(|i| card_name(decision, i).is_some_and(|n| !n.is_empty()))
        {
            return None; // the options name cards: this is the pick
        }
        let accept: Vec<&Action> = options.iter().filter(|a| !declines(a)).collect();
        if options.len() == 2 && accept.len() == 1 {
            return Some(accept[0].clone());
        }
        let raw = decision.raw();
        let outside: Set<Sym> = walk(raw.get("sourceCard").get("definition").get("rules"))
            .into_iter()
            .filter(|node| node.kind() == "chooseOneEffect")
            .flat_map(|node| node.get("options").items())
            .filter(|o| {
                o.get("effects")
                    .items()
                    .iter()
                    .any(|e| e.kind() == "chooseCards" && outside_game(e.get("candidates")))
            })
            .map(|o| fold(&o.get("label").py_str()))
            .collect();
        options
            .iter()
            .find(|a| outside.contains(&asked_for(a)))
            .cloned()
    }

    /// The targets the planned card chooses once it is cast or activated: the cards the plan's step picks by name.
    fn planned_picks(&self, decision: &Decision) -> Option<Ir> {
        if !decision.is("resolutionChoice") {
            return None;
        }
        let (sources, wanted, shown): Picks = self.planned.borrow().picks.clone()?;
        let from = names(source_name(decision));
        let options: Vec<Action> = decision
            .actions()
            .into_iter()
            .filter(|a| meet(&sources, &from) || meet(&sources, &names(decision.name_for(a))))
            .collect();
        let first = options.first()?.clone(); // none: another card's choice, not this step's
        let choice = decision.choice();
        let selects = choice.kind() == "cardSelection";
        if !selects {
            if let Some(action) = Self::before_the_pick(decision, &options) {
                self.explained(
                    decision,
                    action.name(),
                    format!("The plan's step picks {shown}."),
                );
                return Some(decision.choose(&action));
            }
        }
        self.planned.borrow_mut().picks = None;
        let slot = choice.get("decisionId").sym();
        for action in &options {
            let decisions = action.decisions();
            let ids = card_ids(
                decision,
                slot.and_then(|slot| decisions.find(&slot))
                    .unwrap_or(decisions),
            );
            if ids.is_empty() || !exactly(decision, &ids, &wanted) {
                continue;
            }
            self.count("planned.picks");
            self.explained(
                decision,
                action.name(),
                format!("{}: the plan's step picks {shown}.", action.name()),
            );
            return Some(if selects {
                decision.choose_cards(&ids)
            } else {
                decision.choose(action)
            });
        }
        if selects && !first.raw().get("decisions").truthy() {
            // the candidates alone (no option per combination): the plan's cards among them
            let there = candidates(&choice);
            let mut sorted: Vec<(Sym, i64)> = wanted.iter().map(|(n, c)| (*n, *c)).collect();
            sorted.sort();
            let chosen: Vec<Sym> = sorted
                .into_iter()
                .flat_map(|(name, count)| {
                    there
                        .iter()
                        .copied()
                        .filter(|i| names(card_name(decision, *i)).contains(&name))
                        .take(count.max(0) as usize)
                        .collect::<Vec<Sym>>()
                })
                .collect();
            if exactly(decision, &chosen, &wanted)
                && crate::deck::card_sets::admits(&choice, &chosen)
                && within(&choice, chosen.len(), chosen.len())
            {
                self.count("planned.picks");
                self.explained(
                    decision,
                    listed(&chosen),
                    format!("The plan's step picks {shown}."),
                );
                return Some(decision.choose_cards(&chosen));
            }
        }
        // the plan named the cards but no option holds them: say why, then Playbook v2 chooses
        self.count("planned.picksUnmapped");
        self.planned.borrow_mut().picks_miss = Some(format!(
            "The plan's step picks {shown}, but no option of {} holds exactly those \
            cards: Playbook v2 chooses.",
            decision.request_id
        ));
        None
    }

    /// The permanent the plan's "enter as a copy" move copies.
    fn planned_copy(&self, decision: &Decision) -> Option<Ir> {
        if !decision.is("replacementChoice") {
            return None;
        }
        let (sources, card) = self.planned.borrow().copy.clone()?;
        let source = source_name(decision);
        for action in decision.actions() {
            let entering = decision.name_for(&action).or(source);
            let chosen = action.decisions().get("entryCopy");
            if !chosen.is_list() || !meet(&sources, &names(entering)) {
                continue;
            }
            if chosen
                .items()
                .iter()
                .filter_map(Ir::sym)
                .any(|i| same_card(Some(card), card_name(decision, i)))
            {
                self.planned.borrow_mut().copy = None;
                let reason = format!("{}: the plan's move copies {card}.", action.name());
                return Some(self.aimed_choice(decision, &action, "planned.copy", reason));
            }
        }
        None
    }

    /// The payment the plan counted for the ward of its move's target, when the Engine asks for it.
    fn planned_ward(&self, decision: &Decision) -> Option<Ir> {
        if !self.planned.borrow().warded
            || !decision.is("resolutionChoice")
            || !decision.actions().iter().any(declines)
        {
            return None;
        }
        let pays = decision.actions().into_iter().find(|a| !declines(a))?;
        self.planned.borrow_mut().warded = false;
        let reason = format!("{}: the plan pays for its target.", pays.name());
        Some(self.aimed_choice(decision, &pays, "planned.ward", reason))
    }

    /// The discards the plan makes as its move resolves, and its "unless you discard ..." offer.
    fn planned_discards(&self, decision: &Decision) -> Option<Ir> {
        let held = self.planned.borrow().discards.clone();
        if held.is_empty() || !decision.is("resolutionChoice") {
            return None;
        }
        let source = source_name(decision);
        let is_mine = |d: &(Option<Sym>, Sym, bool)| {
            d.0.is_none() || source.is_none() || names(source).contains(&d.0.unwrap())
        };
        if !held.iter().any(is_mine) {
            return None;
        }
        let asks = asked(decision);
        let actions = decision.actions();
        let decline = actions.iter().find(|a| declines(a));
        if asks.contains("trypaycost") || decline.is_some() && !asks.contains("discardcards") {
            let Some(at) = held.iter().position(|d| is_mine(d) && d.2) else {
                let decline = decline?;
                let reason = format!("{}: the plan discards the whole count.", decline.name());
                return Some(self.aimed_choice(
                    decision,
                    decline,
                    "planned.declineInstead",
                    reason,
                ));
            };
            let instead = held[at];
            let pays: Vec<&Action> = actions.iter().filter(|a| !declines(a)).collect();
            let named = pays.iter().find(|a| {
                named_ids(a.raw().get("decisions"), false)
                    .iter()
                    .any(|i| names(card_name(decision, *i)).contains(&instead.1))
            });
            let action = *named.or(pays.first())?;
            // paid: the whole count is gone; the card, when the option does not name it, is chosen next. (Python keeps the
            // one held by identity: the entries of one step, `[x] * n`, are one; two like steps read as one here too)
            let unnamed = named.is_none();
            self.planned.borrow_mut().discards = held
                .iter()
                .filter(|d| unnamed && **d == instead || d.0 != instead.0)
                .map(|d| {
                    if unnamed && *d == instead {
                        (d.0, d.1, false)
                    } else {
                        *d
                    }
                })
                .collect();
            let reason = format!(
                "{}: the plan discards {} instead.",
                action.name(),
                instead.1
            );
            return Some(self.aimed_choice(decision, action, "planned.payInstead", reason));
        }
        if !asks.contains("discard") {
            return None;
        }
        let wanted = tallied(held.iter().filter(|d| is_mine(d) && !d.2).map(|d| d.1));
        if wanted.is_empty() {
            return None;
        }
        let settled = || {
            held.iter()
                .filter(|d| !is_mine(d) || d.2)
                .copied()
                .collect::<Vec<_>>()
        };
        let name = |i: Sym| card_name(decision, i).map_or_else(|| Sym::new(""), |n| fold(&n));
        let choice = decision.choice();
        if choice.kind() == "cardSelection" {
            let (mut left, mut picked) = (wanted.clone(), vec![]);
            for i in candidates(&choice) {
                if let Some(more) = left.get_mut(&name(i)).filter(|n| **n > 0) {
                    *more -= 1;
                    picked.push(i);
                }
            }
            if left.values().any(|n| *n > 0) {
                return None;
            }
            self.planned.borrow_mut().discards = settled();
            self.count("planned.discard");
            let mut shown: Vec<Sym> = wanted
                .iter()
                .flat_map(|(card, n)| std::iter::repeat_n(*card, *n as usize))
                .collect();
            shown.sort();
            self.explained(decision, listed(&shown), "The plan's discards.".into());
            return Some(decision.choose_cards(&picked));
        }
        for action in &actions {
            if tallied(
                named_ids(action.raw().get("decisions"), false)
                    .iter()
                    .map(|i| name(*i)),
            ) == wanted
            {
                self.planned.borrow_mut().discards = settled();
                let reason = format!("{}: the plan's discards.", action.name());
                return Some(self.aimed_choice(decision, action, "planned.discard", reason));
            }
        }
        None
    }

    /// The cards the plan puts back from my hand on top of my library: the selection that holds exactly them, then their order.
    fn planned_put_backs(&self, decision: &Decision) -> Option<Ir> {
        let backs = self.planned.borrow().put_backs.clone();
        let choice = decision.choice();
        let (selects, orders) = (
            choice.kind() == "cardSelection",
            choice.kind() == "cardOrder",
        );
        if backs.is_empty() || !decision.is("resolutionChoice") || !(selects || orders) {
            return None;
        }
        if selects && !puts_hand_on_library_top(decision, &choice) {
            return None;
        }
        let mut left = if selects {
            candidates(&choice)
        } else {
            ids_of(choice.get("cardInstanceIds"))
        };
        let shown = left.len();
        let mut picked = vec![];
        for name in backs.iter().rev() {
            let found = left
                .iter()
                .position(|i| names(card_name(decision, *i)).contains(name))?;
            picked.push(left.remove(found));
        }
        if orders {
            if !left.is_empty() {
                return None;
            }
            self.planned.borrow_mut().put_backs = vec![];
        } else if !within(&choice, picked.len(), shown) {
            return None;
        }
        self.count("planned.putBack");
        let cards: Vec<Sym> = picked
            .iter()
            .map(|i| said(card_name(decision, *i)))
            .collect();
        self.explained(
            decision,
            listed(&cards),
            "The cards the plan puts back.".into(),
        );
        Some(decision.choose_cards(&picked))
    }

    /// A proliferate choice as the net proliferates.
    fn planned_proliferate(&self, decision: &Decision) -> Option<Ir> {
        if !decision.is("resolutionChoice") || !asked(decision).contains("proliferat") {
            return None;
        }
        let (wanted, unwanted) = proliferated(decision);
        let choice = decision.choice();
        if choice.kind() == "cardSelection" {
            let there = candidates(&choice);
            let picked: Vec<Sym> = there
                .iter()
                .copied()
                .filter(|i| wanted.contains(i))
                .collect();
            if !within(&choice, picked.len(), there.len()) {
                return None;
            }
            self.count("planned.proliferate");
            let shown = if picked.is_empty() {
                Sym::new("none")
            } else {
                listed(&picked)
            };
            self.explained(
                decision,
                shown,
                "Proliferate what helps me, as the net does.".into(),
            );
            return Some(decision.choose_cards(&picked));
        }
        let mut best: Option<((usize, isize), Action)> = None;
        for action in decision.actions() {
            let ids = named_ids(action.raw().get("decisions"), true);
            if meet(&ids, &unwanted) {
                continue;
            }
            let good = ids.iter().filter(|i| wanted.contains(*i)).count();
            let score = (good, -((ids.len() - good) as isize));
            if best.as_ref().is_none_or(|(held, _)| score > *held) {
                best = Some((score, action));
            }
        }
        let (_, action) = best?;
        let reason = format!(
            "{}: proliferate what helps me, as the net does.",
            action.name()
        );
        Some(self.aimed_choice(decision, &action, "planned.proliferate", reason))
    }

    fn aimed_choice(
        &self,
        decision: &Decision,
        action: &Action,
        counter: &str,
        reason: String,
    ) -> Ir {
        self.planned.borrow_mut().aimed = None;
        self.count(counter);
        self.explained(decision, action.name(), reason);
        if decision.choice().kind() == "cardSelection" {
            let mut ids: Vec<Sym> = chosen_ids(decision, action).into_iter().collect();
            ids.sort();
            return decision.choose_cards(&ids); // answered with its cards
        }
        decision.choose(action)
    }
}

/// `Counter(items)`
pub fn tallied(items: impl IntoIterator<Item = Sym>) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    for item in items {
        *out.entry(item).or_insert(0) += 1;
    }
    out
}

fn listed(cards: &[Sym]) -> Sym {
    Sym::from(
        cards
            .iter()
            .map(|c| c.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn ids_of(value: &Ir) -> Vec<Sym> {
    value
        .items()
        .iter()
        .map(|i| Sym::from(i.py_str()))
        .collect()
}

pub fn candidates(choice: &Ir) -> Vec<Sym> {
    ids_of(choice.get("candidateCardInstanceIds"))
}

/// `int(choice.get("minimum", 0)) <= count <= int(choice.get("maximum", most))`
fn within(choice: &Ir, count: usize, most: usize) -> bool {
    let bound = |key: &str, default: i64| {
        choice
            .find(key)
            .map_or(default, |v| whole(v).expect("a bound is a number"))
    };
    bound("minimum", 0) <= count as i64 && count as i64 <= bound("maximum", most as i64)
}

/// (zone, side, kind) of a place with two colons.
fn split_place(place: Sym) -> Option<(&'static str, &'static str, &'static str)> {
    let mut parts = place.as_str().splitn(3, ':');
    Some((parts.next()?, parts.next()?, parts.next()?))
}

/// The card a tap is of: its own, or the one of the first place it takes that is no mana.
fn tapped_card(t: &Transition) -> Option<Sym> {
    t.card.filter(|c| !c.is_empty()).or_else(|| {
        t.inputs
            .iter()
            .find(|(p, _)| !p.starts_with("mana:"))
            .map(|(p, _)| Sym::new(p.as_str().splitn(3, ':').last().unwrap_or("")))
    })
}

/// The Engine's name for the mana an ability used from the hand makes.
const FROM_A_ZONE: &str = "offBattlefieldManaProduced";

/// The mana an ability the Engine offers makes, one symbol each.
pub fn mana_made(action: &Action) -> Vec<Sym> {
    let chosen = action.decisions();
    let made = Some(chosen.get("manaProduced"))
        .filter(|made| made.truthy())
        .unwrap_or_else(|| chosen.get(FROM_A_ZONE));
    made.items().iter().map(|c| Sym::from(c.py_str())).collect()
}

/// The Engine's mana abilities that are the net's tap `t`.
pub fn mana_actions(decision: &Decision, t: &Transition) -> Vec<Action> {
    let source = names(tapped_card(t));
    let prefix = format!("mana:{}:", said(t.side));
    let colours: Set<Sym> = t
        .outputs
        .iter()
        .filter(|(p, _)| p.starts_with(&prefix))
        .map(|(p, _)| Sym::new(p.as_str().rsplit(':').next().unwrap_or("")))
        .collect();
    decision
        .actions_of("activateAbility")
        .into_iter()
        .filter(|action| {
            let chosen = action.decisions();
            let made = mana_made(action);
            // (from another zone than the battlefield, a card exiled from the hand, it has a name of its own)
            (chosen.get("manaAbility").truthy() || chosen.get(FROM_A_ZONE).truthy())
                && colours.iter().all(|c| made.contains(c))
                && meet(&source, &names(decision.name_for(action)))
        })
        .collect()
}

/// The permanents an option names under `keys` (`sacrifice_keys`).
pub fn given_up(action: &Action, keys: &Set<Sym>) -> Set<Sym> {
    let decisions = action.decisions();
    let mut out: Set<Sym> = keys
        .iter()
        .flat_map(|k| target_ids(decisions.get(k)))
        .collect();
    for (key, value) in mapping(action.targets()).entries() {
        if key.as_str().trim_end_matches(|c: char| c.is_ascii_digit()) == FLASHBACK_COST {
            out.extend(target_ids(value));
        }
    }
    out
}

/// The decision ids under which a card's cast or activation names the permanents it gives up as a cost.
pub fn sacrifice_keys(card: Option<&Card>) -> Set<Sym> {
    let mut keys: Set<Sym> = [Sym::new(FLASHBACK_COST)].into_iter().collect();
    for rule in card.map_or(&[][..], Card::rules) {
        for cost in rule
            .get("costs")
            .items()
            .iter()
            .chain(rule.get("declaration").get("additionalCosts").items())
        {
            let chosen = cost.get("permanent");
            if matches!(
                cost.kind(),
                "sacrificePermanent" | "returnPermanentToOwnersHand"
            ) && chosen.kind() == "chosenObject"
                && chosen.get("id").truthy()
            {
                keys.insert(Sym::from(chosen.get("id").py_str()));
            }
        }
    }
    keys
}

/// An action's decisions without the ones its costs choose (what is left names its targets).
pub fn without(action: &Action, keys: &Set<Sym>) -> Ir {
    let decisions = action.raw().get("decisions");
    if keys.is_empty() || !decisions.is_map() {
        return decisions.clone();
    }
    decisions.without(&keys.iter().map(|k| k.as_str()).collect::<Vec<&str>>())
}

/// Does the option name its aim: a permanent among its decisions that no cost chooses?
pub fn aims_shown(decision: &Decision, action: &Action, keys: &Set<Sym>, others: &[Named]) -> bool {
    let named: Set<Sym> = others.iter().map(|(name, ..)| fold(name)).collect();
    let mut keys = keys.clone();
    keys.insert(Sym::new("convokeSources"));
    target_ids(&without(action, &keys)).iter().any(|i| {
        decision
            .game
            .permanent(Some(*i))
            .is_some_and(|permanent| !meet(&names(Some(permanent.name())), &named))
    })
}

/// Does the option sacrifice `card` (one of mine)? One that does not name the permanent cannot be told apart: it stays.
pub fn sacrifices(decision: &Decision, action: &Action, keys: &Set<Sym>, card: Sym) -> bool {
    given_up(action, keys).iter().all(|i| {
        let permanent = decision.game.card(Some(*i));
        permanent.is_some_and(|p| {
            same_card(Some(card), Some(p.name())) && p.controller() == decision.player_id
        })
    })
}

/// Does the option sacrifice permanents in `state` as the Engine shows them?
pub fn sacrifices_in(decision: &Decision, action: &Action, keys: &Set<Sym>, state: &str) -> bool {
    given_up(action, keys)
        .iter()
        .all(|i| permanent_state(decision, *i) == Some(state))
}

/// How the plan pays a convoke cast with the taps before it: the creatures (card, zone), and the mana it taps for the
/// rest, (card, colour) once per mana. None for another move.
pub fn convoke_payment(
    net: &PetriNet,
    plan: &[Step],
    at: usize,
) -> Option<(Vec<(Sym, Sym)>, Vec<(Sym, Sym)>)> {
    if !net
        .transitions
        .need(plan[at].transition)
        .told("convoke")
        .truthy()
    {
        return None;
    }
    let (mut creatures, mut paid) = (vec![], vec![]);
    for step in &plan[..at] {
        let t = net.transitions.need(step.transition);
        if !t.is("mana") || !is_mine(&t) {
            continue;
        }
        let times = step.times.max(1);
        if t.told("convoke").truthy() {
            let zone = t
                .inputs
                .first()
                .map_or("bf", |(p, _)| p.as_str().split(':').next().unwrap_or(""));
            creatures.extend(std::iter::repeat_n(
                (said(t.card), Sym::new(zone)),
                times as usize,
            ));
            continue;
        }
        let (card, side) = (said(tapped_card(&t)), side_of(&t));
        for (place, weight) in &t.outputs {
            let parts: Vec<&str> = place.as_str().split(':').collect();
            if let [zone, of, colour] = parts[..] {
                if zone == "mana" && of == side.as_str() {
                    let made = (weight.constant().filter(|w| *w != 0.0).unwrap_or(1.0) as i64)
                        .max(1)
                        * times;
                    paid.extend(std::iter::repeat_n((card, Sym::new(colour)), made as usize));
                }
            }
        }
    }
    Some((creatures, paid))
}

fn sorted_ids(ids: &Set<Sym>) -> Vec<Sym> {
    let mut out: Vec<Sym> = ids.iter().copied().collect();
    out.sort();
    out
}

/// Does the option tap for convoke the plan's creatures; with `sick`, summoning-sick exactly where the plan taps one?
pub fn convokes(
    decision: &Decision,
    action: &Action,
    creatures: &[(Sym, Sym)],
    sick: bool,
) -> bool {
    let ids: Set<Sym> = action
        .decisions()
        .get("convokeSources")
        .items()
        .iter()
        .filter_map(Ir::sym)
        .collect();
    if !sick {
        let named: Vec<Named> = creatures
            .iter()
            .map(|(card, _)| (*card, me(), None, None))
            .collect();
        return covers(decision, &named, &ids, false);
    }
    let mut left = sorted_ids(&ids);
    creatures.iter().all(|(card, zone)| {
        let hit = left.iter().position(|i| {
            decision.game.card(Some(*i)).is_some_and(|c| {
                names(Some(c.name())).contains(&fold(card))
                    && c.raw().get("summoningSick").truthy() == (*zone == *"new")
            })
        });
        hit.map(|k| left.remove(k)).is_some()
    })
}

/// Does the option's own payment make the mana the plan taps for the rest of the cost, nothing more?
pub fn pays_with(decision: &Decision, action: &Action, paid: &[(Sym, Sym)]) -> bool {
    let mut made: Vec<(Set<Sym>, Sym)> = vec![];
    for entry in action
        .decisions()
        .get("manaPayment")
        .items()
        .iter()
        .filter(|e| e.is_map())
    {
        let of = names(card_name(
            decision,
            Sym::from(entry.get("sourceId").py_str()),
        ));
        made.extend(
            entry
                .get("mana")
                .items()
                .iter()
                .map(|colour| (of.clone(), Sym::from(colour.py_str()))),
        );
    }
    paid.iter().all(|(card, colour)| {
        let hit = made
            .iter()
            .position(|(names, c)| c == colour && names.contains(&fold(card)));
        hit.map(|k| made.remove(k)).is_some()
    }) && made.is_empty()
}

/// The steps right after `at`, before the plan's next move.
fn following(net: &PetriNet, plan: &[Step], at: usize) -> Vec<(Arc<Transition>, i64)> {
    plan[at + 1..]
        .iter()
        .map(|s| (net.transitions.need(s.transition), s.times))
        .take_while(|(t, _)| is_quiet(t))
        .collect()
}

/// For an equip activation: the creature kind the Equipment moves to, or `stays`, and where the plan takes it from.
pub fn equip_aim(net: &PetriNet, plan: &[Step], at: usize) -> Option<EquipAim> {
    let t = net.transitions.need(plan[at].transition);
    if !t.is("activate") || !t.outputs.iter().any(|(p, _)| p.starts_with("equipReq:")) {
        return None;
    }
    let moves = following(net, plan, at);
    let (u, to) = moves
        .iter()
        .filter(|(u, _)| u.is("attach") && u.card == t.card)
        .find_map(|(u, _)| Some((u, u.told("attach").sym()?)))?;
    let places = || u.inputs.iter().chain(&u.reads).map(|(p, _)| p.as_str());
    let (side, card) = (side_of(&t), t.card?);
    let (loose, carried) = (
        format!("loose:{side}:{card}"),
        format!("carry:{side}:{card}:"),
    );
    let from = places().find_map(|p| p.strip_prefix(carried.as_str()));
    Some(EquipAim {
        equips: t.id,
        to,
        from: from.map(Sym::new),
        held: from.is_some() || places().any(|p| p == loose),
        again: from == Some(to.as_str())
            && u.reads.iter().any(|(p, _)| p.starts_with(carried.as_str())),
        leaves: {
            let on = |p: &str| {
                let mut parts = p.splitn(3, ':');
                let (zone, q, kind) = (parts.next()?, parts.next()?, parts.next()?);
                let there = ["bf", "tapped", "new"].contains(&zone);
                there.then(|| (Sym::new(q), Sym::new(kind)))
            };
            // (both may be of one kind, in one zone: that place is taken twice)
            let mut creatures: Vec<(Sym, Sym)> = places().filter_map(on).collect();
            if let Some(at) = creatures.iter().position(|c| *c == (side, to)) {
                creatures.remove(at);
            }
            creatures.first().copied()
        },
        state: ["bf", "tapped", "new"]
            .into_iter()
            .find(|zone| places().any(|p| p == format!("{zone}:{side}:{to}"))),
    })
}

/// The +1/+1 counters on a permanent as the Engine shows it.
pub fn plus_counters(card: Option<&Card>) -> f64 {
    card.map(|c| c.raw().get("counters").get("+1/+1"))
        .filter(|v| v.is_number())
        .and_then(Ir::num)
        .unwrap_or(0.0)
}

/// Who holds a card: its controller, else its owner.
pub fn holder(card: &Card) -> Sym {
    let controller = card.controller();
    if controller.is_empty() {
        card.owner()
    } else {
        controller
    }
}

/// Whether the move pays mana or life for the ward of what it targets.
pub fn warded(t: &Transition) -> bool {
    ["payMana", "payLife", "costSequence"]
        .iter()
        .any(|w| *t.told("warded") == **w)
}

/// My discards right after the step: (the card whose effect asks it, None for any; the card; instead of the whole count).
pub fn plan_discards(net: &PetriNet, plan: &[Step], at: usize) -> Vec<(Option<Sym>, Sym, bool)> {
    let mut out: Vec<(Option<Sym>, Sym, bool)> = vec![];
    let moved = net.transitions.need(plan[at].transition);
    if *moved.told("discardNamed") == "me" {
        if let Some(card) = moved.told("discards").sym() {
            // (named by the move itself)
            out.push((
                Some(acting_card(net, &moved).map_or_else(|| Sym::new(""), |c| fold(&c))),
                fold(&card),
                moved.told("entryPaid").truthy(),
            ));
        }
    }
    for (t, times) in following(net, plan, at) {
        let Some(card) = t
            .told("discards")
            .sym()
            .filter(|_| t.is("discard") && t.side == Some(me()))
        else {
            continue;
        };
        let request = text(t.told("request"));
        let source = request
            .as_str()
            .strip_prefix("discardUnless:")
            .map(|rest| fold(rest.split('@').next().unwrap_or("")));
        // (offered as a payment, the first one asked)
        let ward = out.is_empty() && *moved.told("warded") == "discardCard";
        let one = (source, fold(&card), t.told("instead").truthy() || ward);
        out.extend(std::iter::repeat_n(one, times.max(1) as usize));
    }
    out
}

/// The creatures the plan gives up one by one before the step, for its cast, by card.
pub fn plan_offers(net: &PetriNet, plan: &[Step], at: usize) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    for step in &plan[..at] {
        let t = net.transitions.need(step.transition);
        if t.is("offer") && t.side == Some(me()) {
            *out.entry(fold(&t.told("offers").py_str())).or_insert(0) += step.times.max(1);
        }
    }
    out
}

/// The land the move puts into play whose controller may pay life for it to enter untapped, and the plan's answer.
pub fn plan_entry(t: &Transition) -> Option<(Sym, bool)> {
    t.told("untapped")
        .sym()
        .map(|land| (land, true))
        .or_else(|| t.told("tapped").sym().map(|land| (land, false)))
}

/// The cards I put back on top of my library right after the step, in order; none when the plan does not name one.
pub fn plan_put_backs(net: &PetriNet, plan: &[Step], at: usize) -> Vec<Sym> {
    let mut out = vec![];
    for (t, times) in following(net, plan, at) {
        if !t.is("putBack") || t.side != Some(me()) || *t.told("putsBack") != "top" {
            continue;
        }
        let Some(card) = t.told("puts").sym() else {
            return vec![];
        };
        out.extend(std::iter::repeat_n(fold(&card), times.max(1) as usize));
    }
    out
}

/// The instance ids an option names in one target slot (its decision id).
pub fn slot_ids(action: &Action, slot: Sym) -> Set<Sym> {
    let decisions = action.decisions();
    let mut out = target_ids(decisions.get(&slot));
    out.extend(target_ids(
        decisions
            .get("__deepdeckTargetBattlefieldIdentitiesV1")
            .get(&slot),
    ));
    out
}

/// Does each mode's target player the option names match the player the plan aims that mode at?
pub fn mode_players_fit(decision: &Decision, action: &Action, players: &Ir) -> bool {
    action.decisions().entries().iter().all(|(key, value)| {
        let (mode, slot) = key.as_str().split_once(':').unwrap_or((key.as_str(), ""));
        let aimed = players.get(mode);
        if !slot.ends_with("TargetPlayer") || !(*aimed == "me" || *aimed == "opponent") {
            return true;
        }
        let chosen = target_players(value);
        !chosen.is_empty()
            && chosen
                .iter()
                .all(|p| (*p == decision.player_id) == (*aimed == "me"))
    })
}

pub fn tapped(decision: &Decision, id: Sym) -> bool {
    decision.game.card(Some(id)).is_some_and(|c| c.tapped())
}

/// What a choice asks, folded: its request's id, its choice's id and its options' decision keys.
pub fn asked(decision: &Decision) -> Sym {
    let mut parts = vec![decision.request_id, text(decision.choice().get("id"))];
    for action in decision.actions() {
        parts.extend(action.decisions().entries().iter().map(|(k, _)| *k));
    }
    fold(
        &parts
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// `(action.label or "").casefold().removeprefix("choose ")`
fn asked_for(action: &Action) -> Sym {
    let label = fold(&action.label());
    label
        .as_str()
        .strip_prefix("choose ")
        .map_or(label, Sym::new)
}

pub fn declines(action: &Action) -> bool {
    let asked = asked_for(action);
    action.is("declinePayment")
        || ["decline", "don't", "do not"]
            .iter()
            .any(|start| asked.starts_with(start))
}

/// The instance ids (and player ids, with `players`) an option's decisions name, as objects or as bare ids in a list.
pub fn named_ids(value: &Ir, players: bool) -> Set<Sym> {
    let mut out = Set::default();
    fn walk(value: &Ir, players: bool, out: &mut Set<Sym>) {
        for (key, item) in value.entries() {
            match item
                .sym()
                .filter(|_| *key == *"instanceId" || players && *key == *"playerId")
            {
                Some(id) => {
                    out.insert(id);
                }
                None if *key != *"manaPayment" => walk(item, players, out),
                None => {}
            }
        }
        if value.is_list() {
            for item in value.items() {
                match item.sym() {
                    Some(id) => {
                        out.insert(id);
                    }
                    None => walk(item, players, out),
                }
            }
        }
    }
    walk(value, players, &mut out);
    out
}

/// (what to proliferate, what never to)
pub fn proliferated(decision: &Decision) -> (Set<Sym>, Set<Sym>) {
    let (mut wanted, mut unwanted): (Set<Sym>, Set<Sym>) = Default::default();
    for player in decision.game.players() {
        let pid = Sym::from(player.get("id").py_str());
        let counters = mapping(player.get("counters"));
        let mine = pid == decision.player_id;
        let poisoned = number(counters.get("poison")) > 0.0;
        let good =
            mine != poisoned && (!mine || counters.entries().iter().any(|(_, v)| number(v) > 0.0));
        if good { &mut wanted } else { &mut unwanted }.insert(pid);
        for card in player
            .get("battlefield")
            .items()
            .iter()
            .filter(|c| c.is_map())
        {
            let Some(id) = card.get("instanceId").sym() else {
                continue;
            };
            let on: Vec<Sym> = mapping(card.get("counters"))
                .entries()
                .iter()
                .filter(|(_, v)| number(v) > 0.0)
                .map(|(k, _)| *k)
                .collect();
            if on.is_empty() {
                continue;
            }
            let shrinks = on.iter().any(|k| *k == *"-1/-1");
            let controller = text(card.get("controller"));
            let held = if controller.is_empty() {
                pid
            } else {
                controller
            } == decision.player_id;
            let good = if held {
                !on.iter().any(|k| HARMFUL_COUNTERS.contains(&k.as_str()))
            } else {
                shrinks
            };
            if good { &mut wanted } else { &mut unwanted }.insert(id);
        }
    }
    (wanted, unwanted)
}

fn a_side(side: &str) -> Option<Sym> {
    ["me", "opponent"].contains(&side).then(|| Sym::new(side))
}

/// The side whose creature a regeneration-shield variant (`<move>#shield:<side>:<kind>`) shields.
pub fn shield_side(t: &Transition) -> Option<Sym> {
    a_side(t.id.as_str().rsplit_once("#shield:")?.1.split(':').next()?)
}

/// The side whose creature a counters variant (`<move>#<side>:<kind>`) puts counters on.
pub fn counters_side(t: &Transition) -> Option<Sym> {
    a_side(t.id.as_str().rsplit_once('#')?.1.split(':').next()?)
}

/// The side whose permanent an Aura's cast enchants; None when it makes no link place, or two.
pub fn enchants_side(t: &Transition) -> Option<Sym> {
    let sides: Set<&str> = t
        .outputs
        .iter()
        .map(|(p, _)| p.as_str())
        .filter(|p| p.starts_with("enchants:") && p.matches(':').count() >= 4)
        .filter_map(|p| {
            // (the name of a kind may have a `:`)
            let kind = t.told("enchants").sym();
            match kind.and_then(|kind| p.strip_suffix(kind.as_str())?.strip_suffix(':')) {
                Some(front) => front.rsplit(':').next(),
                None => p.rsplit(':').nth(1),
            }
        })
        .collect();
    if sides.len() == 1 {
        a_side(sides[0])
    } else {
        None
    }
}

/// The side of the move's target; None when it names none, or both.
pub fn target_side(net: &PetriNet, t: &Transition, kind: Sym) -> Option<Sym> {
    let sides: Set<Sym> = t
        .inputs
        .iter()
        .chain(&t.reads)
        .filter_map(|(place, _)| split_place(*place))
        .filter(|(zone, _, of)| *of == kind.as_str() && BATTLEFIELD_PLACES.contains(zone))
        .map(|(_, side, _)| Sym::new(side))
        .collect();
    sides
        .first()
        .copied()
        .filter(|side| sides.len() == 1 && net.players.contains(side))
}

/// Each card the move names besides its target: the two creatures that fight, the card it discards, the permanent it untaps
/// or attaches to, the permanents it taps for its cost.
pub fn named(net: &PetriNet, t: &Transition) -> Vec<Named> {
    let side = side_of(t);
    let card = |q: Sym, kind: &Ir| {
        let kind = Sym::from(kind.py_str());
        let info = kind_of(net, q, kind);
        let counters = info.and_then(|i| i.counted);
        (card_or(info, kind), q, counters, wearing(net, q, kind))
    };
    let mut out = vec![];
    if let [mine, theirs] = t.told("fight").items() {
        out.push(card(side, mine));
        out.push(card(foe_of(net, side), theirs));
    }
    out.extend(
        ["untaps", "attachTo"]
            .iter()
            .map(|key| t.told(key))
            .filter(|v| v.is_str())
            .map(|v| card(side, v)),
    );
    if let Some(discarded) = t.told("discards").sym() {
        out.push((discarded, side, None, None));
    }
    if t.told("tapped").is_list() {
        out.extend(t.told("tapped").items().iter().map(|k| card(side, k)));
    }
    out
}

/// How a move of the net agrees with the targets of an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Each target is one the move names, in the state it names it in.
    Exact,
    /// The cards and their sides only.
    ByName,
    No,
}

/// Whether the move `t` of a trigger does what it does to the targets of `action`: every target is one it names, and it names
/// no other. A player it does not name is the other one.
pub fn fits_targets(decision: &Decision, net: &PetriNet, t: &Transition, action: &Action) -> Fit {
    let ids = named_ids(action.targets(), true);
    let (cards, players): (Vec<Sym>, Vec<Sym>) = ids
        .into_iter()
        .partition(|id| decision.game.card(Some(*id)).is_some());
    let modes = action.decisions().get("chosenModes");
    if modes.truthy() && t.told("mode").truthy() {
        let mut asked: Vec<String> = modes.items().iter().map(Ir::py_str).collect();
        let told = t.told("mode").py_str();
        let mut told: Vec<&str> = told.split('+').collect();
        asked.sort();
        told.sort_unstable();
        if asked != told {
            return Fit::No;
        }
    }
    // the players
    let aimed = t.provenance.get("targetPlayer");
    let wanted = if *aimed == *"me" { me() } else { opponent() };
    let side_of_player = |id: Sym| {
        if id == decision.player_id {
            me()
        } else {
            opponent()
        }
    };
    if players.iter().any(|id| side_of_player(*id) != wanted)
        || players.is_empty() && aimed.truthy()
    {
        return Fit::No;
    }
    // the cards
    let mut named: Vec<(Sym, Option<Sym>, Option<i64>, Option<Wearing>)> = vec![];
    let creature = |side: Option<Sym>, kind: Sym| {
        let sides = side.map_or_else(|| vec![opponent(), me()], |side| vec![side]);
        let found = sides
            .into_iter()
            .find_map(|q| Some((q, kind_of(net, q, kind)?)));
        let on = found.and_then(|(q, _)| wearing(net, q, kind));
        let found = found.map(|(_, info)| info);
        (
            card_or(found, kind),
            side,
            found.and_then(|i| i.counted),
            on,
        )
    };
    if let Some(picked) = t.told("picks").sym() {
        for (name, count) in pick_names(picked) {
            named.extend((0..count).map(|_| (name, None, None, None)));
        }
    }
    let both = t.told("targets");
    if !named.is_empty() && named.len() == cards.len() {
        // (the cards it takes are the whole choice: what else it tells is its own source)
    } else if both.is_list() && both.items().len() > 1 {
        let kinds = both.items().iter().map(|k| Sym::from(k.py_str()));
        named.extend(kinds.map(|kind| creature(Some(opponent()), kind)));
    } else {
        let kind = [
            "target", "enchants", "kind", "granted", "counters", "shield",
        ]
        .iter()
        .find_map(|key| {
            t.told(key)
                .sym()
                .filter(|k| !k.is_empty())
                .map(|k| (*key, k))
        });
        if let Some((key, kind)) = kind {
            let side = match key {
                "counters" => counters_side(t),
                "shield" => shield_side(t),
                "enchants" => enchants_side(t),
                "target" => target_side(net, t, kind),
                _ => None,
            };
            named.push(creature(side, kind));
        }
    }
    if named.len() != cards.len() {
        return Fit::No;
    }
    let mut left = cards;
    let mut exact = true;
    for (name, side, counters, on) in named {
        let called = |id: &Sym| {
            decision.game.card(Some(*id)).is_some_and(|card| {
                same_card(Some(name), Some(card.name()))
                    && side.is_none_or(|q| side_of_player(holder(&card)) == q)
            })
        };
        let dressed = |id: &Sym| called(id) && wears(decision, on.as_ref(), *id);
        let hit = left.iter().position(dressed);
        exact &= hit.is_some();
        let Some(hit) = hit.or_else(|| left.iter().position(called)) else {
            return Fit::No;
        };
        let card = decision.game.card(Some(left.remove(hit)));
        exact &= counters.unwrap_or(0) as f64 == plus_counters(card.as_ref());
    }
    if exact { Fit::Exact } else { Fit::ByName }
}

/// Each named card is a distinct one of these instances, on its side; with `counted`, one with the counters of its kind and
/// what it wears.
pub fn covers(decision: &Decision, named: &[Named], ids: &Set<Sym>, counted: bool) -> bool {
    let mut left = sorted_ids(ids);
    named.iter().all(|(name, q, counters, on)| {
        let hit = left.iter().position(|i| {
            decision.game.card(Some(*i)).is_some_and(|target| {
                let held = holder(&target);
                same_card(Some(*name), Some(target.name()))
                    && (!counted
                        || counters.is_none_or(|n| plus_counters(Some(&target)) == n as f64)
                            && wears(decision, on.as_ref(), *i))
                    && (held.is_empty() || (held == decision.player_id) == (*q == *"me"))
            })
        });
        hit.map(|k| left.remove(k)).is_some()
    })
}

/// A permanent something is attached to, or that has a keyword its card does not (`own`), as the Engine shows it.
pub fn dressed(decision: &Decision, id: Sym, own: &Set<Sym>) -> bool {
    let attached = |card: &Ir| {
        card.is_map() && (*card.get("attachedTo") == *id || *card.get("attachedToId") == *id)
    };
    decision
        .game
        .players()
        .any(|p| p.get("battlefield").items().iter().any(attached))
        || decision
            .game
            .raw
            .get("calculatedStats")
            .get(&id)
            .get("keywords")
            .items()
            .iter()
            .any(|k| !own.contains(&keyword(&k.py_str())))
}

/// The permanents the move names whose tapped state matters are among these instances in that state, one apiece.
pub fn in_state(decision: &Decision, net: &PetriNet, t: &Transition, ids: &Set<Sym>) -> bool {
    let mut left = sorted_ids(ids);
    [("untaps", true), ("attachTo", false)]
        .iter()
        .all(|(key, wanted)| {
            let Some(kind) = t.told(key).sym() else {
                return true;
            };
            let name = fold(&card_or(kind_of(net, side_of(t), kind), kind));
            let hit = left.iter().position(|i| {
                names(card_name(decision, *i)).contains(&name) && tapped(decision, *i) == *wanted
            });
            hit.map(|k| left.remove(k)).is_some()
        })
}

/// Whether this permanent is an attacker, blocked or not as asked.
pub fn attacks_as(decision: &Decision, id: Sym, blocked: bool) -> bool {
    let combat = decision.game.raw.get("combat");
    let names = |key: &str| {
        let mut entries = combat.get(key).items().iter();
        entries.any(|e| e.is_map() && *e.get("attackerId") == *id)
    };
    names("attackers") && names("blockers") == blocked
}

pub fn card_name(decision: &Decision, id: Sym) -> Option<Sym> {
    decision.game.card(Some(id)).map(|c| c.name())
}

/// A keyword compared across the net and the Engine ("double strike", "doubleStrike").
pub fn keyword(name: &str) -> Sym {
    Sym::from(
        fold(name)
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect::<String>(),
    )
}

pub fn modes(action: &Action) -> Vec<Ir> {
    let modes = action.decisions().get("chosenModes");
    if modes.is_list() {
        modes.items().to_vec()
    } else {
        vec![]
    }
}

/// The instance ids an option chooses: its targets, and the cards of a card selection.
pub fn chosen_ids(decision: &Decision, action: &Action) -> Set<Sym> {
    let decisions = action.decisions();
    let mut chosen = target_ids(decisions);
    let choice = decision.choice();
    if choice.kind() == "cardSelection" {
        if let Some(slot) = choice.get("decisionId").sym() {
            let selected = decisions.get(&slot);
            if selected.is_list() {
                chosen.extend(selected.items().iter().filter_map(Ir::sym));
            }
        }
    }
    chosen
}

/// The instance ids an action's decisions name (its chosen targets); mana payments name their sources under another key.
pub fn target_ids(value: &Ir) -> Set<Sym> {
    let mut out = Set::default();
    fn walk(value: &Ir, out: &mut Set<Sym>) {
        for (key, item) in value.entries() {
            match item.sym().filter(|_| *key == *"instanceId") {
                Some(id) => {
                    out.insert(id);
                }
                None if *key != *"manaPayment" => walk(item, out),
                None => {}
            }
        }
        if value.is_list() {
            value.items().iter().for_each(|item| walk(item, out));
        }
    }
    walk(value, &mut out);
    out
}

/// Is the player the action targets the one the move is aimed at? One that names none fits any move.
pub fn same_player(t: &Transition, decision: &Decision, action: &Action) -> bool {
    let aimed = t.told("targetPlayer");
    let named = target_players(action.raw().get("decisions"));
    !(*aimed == "me" || *aimed == "opponent")
        || named.is_empty()
        || named
            .iter()
            .any(|p| (*p == decision.player_id) == (*aimed == "me"))
}

/// Does the action exile from my hand the card the move pays with? One that names none fits any move.
pub fn same_pitch(t: &Transition, decision: &Decision, action: &Action) -> bool {
    let decisions = action.decisions();
    match (
        t.told("pitches").sym(),
        decisions.get("alternativeExileCard").sym(),
    ) {
        (wanted, None) => {
            wanted.is_none() || !matches!(decisions.get("useAlternativeCost"), Ir::Bool(false))
        }
        (None, Some(_)) => !t.is("cast") || alternative(&t.id), // (a cast for its mana exiles nothing)
        (Some(wanted), Some(paid)) => same_card(Some(wanted), card_name(decision, paid)),
    }
}

/// The cards a move picks by name (`Name`, or `A+2xB` for X cards), folded, with their counts.
pub fn pick_names(label: Sym) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    for part in label.as_str().split('+') {
        let counted = part
            .split_once('x')
            .filter(|(_, name)| !name.is_empty())
            .and_then(|(count, name)| {
                Some((
                    count
                        .parse::<u32>()
                        .ok()
                        .filter(|_| !count.starts_with('+'))?,
                    name,
                ))
            });
        let (count, name) = counted.map_or((1, part), |(count, name)| (i64::from(count), name));
        *out.entry(fold(name)).or_insert(0) += count;
    }
    out
}

/// The cards an option's decisions name, in order, once each: an `instanceId` or a bare id in a list.
pub fn card_ids(decision: &Decision, value: &Ir) -> Vec<Sym> {
    fn walk(decision: &Decision, item: &Ir, listed: bool, out: &mut Vec<Sym>) {
        if item.is_map() {
            for (key, sub) in item.entries() {
                if *key == *"instanceId" && sub.is_str() {
                    walk(decision, sub, true, out);
                } else if *key != *"manaPayment" {
                    walk(decision, sub, false, out);
                }
            }
        } else if item.is_list() {
            item.items()
                .iter()
                .for_each(|sub| walk(decision, sub, true, out));
        } else if let Some(id) = item.sym().filter(|_| listed) {
            if !out.contains(&id) && decision.game.card(Some(id)).is_some() {
                out.push(id);
            }
        }
    }
    let mut out = vec![];
    walk(decision, value, false, &mut out);
    out
}

/// The cards `ids` are the cards of `wanted`, no more, no fewer.
pub fn exactly(decision: &Decision, ids: &[Sym], wanted: &Map<Sym, i64>) -> bool {
    ids.len() as i64 == wanted.values().sum::<i64>() && holds(decision, ids, wanted)
}

/// The cards `ids` include every card of `wanted` (a face's name counts for its card).
pub fn holds(decision: &Decision, ids: &[Sym], wanted: &Map<Sym, i64>) -> bool {
    let got = tallied(ids.iter().flat_map(|i| names(card_name(decision, *i))));
    wanted
        .iter()
        .all(|(name, count)| got.get(name).copied().unwrap_or(0) >= *count)
}

// Not used by v5, not ported: AdversarialPlannerAgent._pruned_net (`prune_dead` is off), _prepare, _mean_draw, _search, _pay, _first_action,
// _search_plan, _prove_here, _loop_budget, _parallel_prover, _record_workers, _split_verification, _adoptable, _verify_on, _ban_refused,
// _ban_refused_moves, _hidden_risk, _record, _as_search, _line_plan, _follow, _loop_cursor, _cursor_plan, _follow_loop, _loop_shortcut,
// _shortcut_cycle, _hand_finishes, _settle_shortcut, _held_line, _spared, _overrides, _passes, _reason, _explain, _proof_verified, summary,
// _misplay; never set in v5: _planned_colour, _planned_trigger_target, _planned_trigger_player, _planned_dredge, _planned_delve,
// _planned_trigger_order, _planned_copy_target; proof_approximations, _trigger_colours, _dredge_after, _trigger_aims, _trigger_players,
// _plan_delves, _copy_aims, _spends, _blocks, _observed_blocks, _time_left_ms, _step, _drawn_as_shown, _after, _unseen, _unseen_changes, _blind,
// _unplayed, _unexplained, _proof_paths, _transitions, _flat_plan, _last_sequence, _shortcut_event, _pct, _feared, _resolves, _option_ids, _adds,
// _them
