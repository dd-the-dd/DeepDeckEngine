//! Port of `walker.py`: walk one card's canonical IR (`rules`) into effect-graph nodes and edges.
//!
//! Cards move through bindings (`bind`, `chooseCards`, `chooseOrder`, the casting declaration's `chooseTargets`,
//! `revealFromTopUntilCount`), so the walker carries those ids from a choice to the `moveCards` that uses it. Any IR
//! node it does not know is recorded as unmapped with its path.

use crate::build::copied_spells::copies_next;
use crate::build::counters::exiled_cards;
use crate::build::mass_returns::mass_return;
use crate::build::time_counters::{counters_of, in_set_aside};
use crate::cards::card_fields::{is_digits, symbols};
use crate::cards::cast_profile::{TURNS_AHEAD, entering_options};
use crate::cards::face_down::turned_down;
use crate::cards::game_pieces::game_piece;
use crate::cards::graph::{Extra, GraphBuilder, integer, other};
use crate::cards::quantities::land_filter;
use crate::cards::readers::number;
use crate::ir::NULL;
use crate::{Ir, Map, Set, Sym, ir, sym};

/// The IR's references to the object a trigger's event names ("that creature"); an enter trigger may name it through
/// the event it observes (`observedEventObject`).
pub const TRIGGERING_OBJECTS: [&str; 3] = [
    "triggeringPermanent",
    "triggeringObject",
    "observedEventObject",
];
pub const BASIC_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

const STRUCTURAL: [&str; 26] = [
    "chooseOrder",
    "chooseCardName",
    "chooseColor",
    "revealCards",
    "revealHand",
    "shuffleZone",
    "recordLibrarySearch",
    "storeDecision",
    "emitAbilitySignal",
    "tryPayCost",
    "setEnteringState",
    "putEnteringCounters",
    "grantKeyword",
    "addCardType",
    "attachPermanent",
    "bind",
    "chooseCards",
    "chooseOption",
    "replaceEntryDestination",
    "addSubtypeToPermanent",
    "modifySubtypeSet",
    "setColors",
    "setPrepared",
    "choosePlayers",
    "chooseNumber",
    "unattachPermanent",
];
const STATIC_NEUTRAL: [&str; 24] = [
    "blockRestriction", // (the build tells those it does not read: `CombatRule`)
    "retainUnspentMana",
    "grantKeyword",
    "additionalCastingCost",
    "prohibitActivation",
    "attackEachCombatIfAble",
    "setBasePowerToughness",
    "addSubtype",
    "addCardType",
    "grantFlashCasting",
    "unpreventableDamage",
    "modifySubtypeSet",
    "loseKeywords",
    "optionalUntap",
    "setColor",
    "skipDrawStep",
    "maximumHandSize",
    "castAsThoughFlash",
    "activateAsThoughInstant",
    "legendRuleDoesNotApply",
    "increaseOwnCastingCost",
    "convertUnspentMana",
    "multiplyManaProduction",
    "attackAlone",
];
const COUNT_KINDS: [&str; 6] = [
    "countObjects",
    "countCards",
    "countPermanents",
    "countDistinctCardTypes",
    "countDistinctPermanentNames",
    "countCounters",
];
const ZONES: [&str; 7] = [
    "hand",
    "library",
    "graveyard",
    "exile",
    "battlefield",
    "anyGraveyard",
    "outsideGame",
];
/// Keywords whose rules move resources; the walker gives them an ability node and edges.
const KEYWORD_EDGES: [&str; 10] = [
    "cascade",
    "storm",
    "prowess",
    "flashback",
    "escape",
    "jumpStart",
    "retrace",
    "unearth",
    "dredge",
    "cycling",
];

fn trigger_label(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "spellAbility" => "Spell",
        "activatedAbility" => "Activated ability",
        "triggeredAbility" => "Triggered ability",
        "staticAbility" => "Static ability",
        "manaAbility" => "Mana ability",
        "replacementEffect" => "Replacement",
        _ => return None,
    })
}
fn spells() -> Ir {
    ir!({"kind": "or", "operands": ir!([
        ir!({"kind": "cardTypeContains", "value": "Instant"}), ir!({"kind": "cardTypeContains", "value": "Sorcery"})
    ])})
}
/// "Controller of this card".
fn own_controller() -> Ir {
    ir!({"kind": "controllerOf", "object": ir!({"kind": "self"})})
}
fn opponents() -> Ir {
    ir!({"kind": "opponentsOf", "player": own_controller()})
}
fn each_player() -> Ir {
    ir!({"kind": "eachPlayer"})
}
fn all_hand() -> Ir {
    ir!({"kind": "all", "of": "hand"})
}
fn one() -> Ir {
    integer(1)
}
/// `str(node.get(key, ""))`.
fn text(node: &Ir, key: &str) -> Sym {
    node.find(key)
        .map_or_else(|| "".into(), |v| v.py_str().into())
}
/// `True if held else None`.
fn yes(held: bool) -> Ir {
    if held { Ir::Bool(true) } else { Ir::Null }
}
/// A quantity, or `int(count or 1)` as one.
fn counted(count: &Ir) -> Ir {
    if count.is_map() {
        count.clone()
    } else {
        integer(if count.truthy() {
            number(count) as i64
        } else {
            1
        })
    }
}
/// The extra fields of an edge or a node.
macro_rules! x {
    ($($key:literal: $value:expr),* $(,)?) => { vec![$(($key, Ir::from($value))),*] };
}

/// Card types a filter asks for; a negated type ("nonland") is not one of them.
pub fn types_in(where_: &Ir) -> Set<Sym> {
    fn visit(value: &Ir, found: &mut Set<Sym>) {
        match value {
            Ir::Map(entries) => {
                match value.kind() {
                    "not" => return,
                    "cardTypeContains" => {
                        found.insert(value.get("value").py_str().into());
                    }
                    "subtypeContains" if BASIC_TYPES.contains(&value.get("value").text()) => {
                        found.insert("Land".into());
                    }
                    _ => {}
                }
                entries.iter().for_each(|(_, item)| visit(item, found));
            }
            Ir::List(items) => items.iter().for_each(|item| visit(item, found)),
            _ => {}
        }
    }
    let mut found = Set::default();
    visit(where_, &mut found);
    found
}

/// How much mana an `addMana` adds: its symbols ("{R}{R}{R}" is 3, "{2}" is 2), a chosen-color amount, or a counted
/// amount kept as the IR's quantity.
pub fn mana_amount(effect: &Ir) -> Ir {
    let mana = effect.get("mana");
    if mana.is_str() {
        let total: i64 = symbols(mana.text())
            .iter()
            .map(|s| {
                if is_digits(s) {
                    s.parse().unwrap_or(0)
                } else {
                    1
                }
            })
            .sum();
        return integer(total.max(1));
    }
    match mana.get("amount") {
        Ir::Int(n) => integer(*n),
        amount @ Ir::Map(_) => amount.clone(),
        _ => one(),
    }
}

pub fn battlefield_resource(where_: &Ir) -> &'static str {
    let types = types_in(where_);
    match types.first().map(|t| t.as_str()) {
        Some("Land") if types.len() == 1 => "lands",
        Some("Creature") if types.len() == 1 => "creatures",
        Some("Artifact") if types.len() == 1 => "artifacts",
        _ => "permanents",
    }
}

pub fn describe(condition: &Ir) -> String {
    let (left, right) = (condition.get("left"), condition.get("right"));
    let where_ = left.get("where").or(left.get("zone").get("kind"));
    let detail = if where_.is_map() {
        let mut types: Vec<&str> = types_in(where_).iter().map(|t| t.as_str()).collect();
        types.sort_unstable();
        types.join(",")
    } else if where_.truthy() {
        where_.py_str()
    } else {
        String::new()
    };
    let kind = left.find("kind").map_or("value".into(), |k| k.py_str());
    let value = right.find("value").map_or("?".into(), |v| v.py_str());
    format!("{kind}({detail}) {} {value}", text(condition, "operator"))
}

/// An end of an edge: a node by its id, the ability being walked, or a side's resource.
#[derive(Clone, Copy)]
pub enum End<'a> {
    Id(Sym),
    Ability,
    Res(Sym, &'a str),
}
use End::{Ability, Id, Res};

pub struct CardWalker<'a> {
    pub b: &'a mut GraphBuilder,
    pub side: Sym,
    pub definition: Ir,
    pub name: Sym,
    pub type_line: Sym,
    /// Where the ability being read is activated from.
    pub zone: Sym,
    pub card: Sym,
    pub bindings: Map<Sym, Ir>,
    pub options: Map<Sym, Vec<Sym>>,
    pub values: Map<Sym, Ir>,
    /// Values a cost binds for the whole card (a sacrificed creature's power), across its rules.
    pub card_values: Map<Sym, Ir>,
    pub players: Map<Sym, Ir>,
    /// The event of the trigger being walked: whose permanent it is, for "that creature's controller".
    pub event: Ir,
    /// The effect being walked is done to the player an event either may cause names (`event_controlled`).
    pub either: bool,
    pub ability: Sym,
    pub index: Option<i64>,
    /// The player who picks the cards a `moveCards` moves, when it is not the card's controller: kept on its `moves` edges.
    pub chooser: Option<Sym>,
}

impl<'a> CardWalker<'a> {
    pub fn new(builder: &'a mut GraphBuilder, side: Sym, definition: &Ir) -> Self {
        let name = text(definition, "name");
        Self {
            b: builder,
            side,
            definition: definition.clone(),
            name,
            type_line: text(definition, "typeLine"),
            zone: "battlefield".into(),
            card: sym!("card:{side}:{name}"),
            bindings: Map::default(),
            options: Map::default(),
            values: Map::default(),
            card_values: Map::default(),
            players: Map::default(),
            event: Ir::empty(),
            either: false,
            ability: "".into(),
            index: None,
            chooser: None,
        }
    }

    // -- helpers --------------------------------------------------------------

    pub fn origin(&self, path: &str) -> Ir {
        ir!({"card": self.name, "ability": self.index, "path": path})
    }
    fn foe(&self) -> Sym {
        other(self.side)
    }
    fn both(&self) -> Vec<Sym> {
        vec![self.side, self.foe()]
    }
    /// `self.bindings.get(str(node.get(key, "")), {})`.
    fn binding(&self, node: &Ir, key: &str) -> Ir {
        self.bindings
            .get(&text(node, key))
            .cloned()
            .unwrap_or_default()
    }
    fn bind(&mut self, id: Sym, value: Ir) {
        self.bindings.insert(id, value);
    }
    /// The parts of the event being walked.
    fn events(&self) -> Vec<Ir> {
        if self.event.kind() == "oneOf" {
            self.event.get("events").items().to_vec()
        } else {
            vec![self.event.clone()]
        }
    }

    pub fn sides(&self, player: &Ir) -> Vec<Sym> {
        if !player.is_map() {
            return vec![self.side];
        }
        let kind = player.kind();
        if kind == "boundValue"
            && let Some(bound) = self.players.get(&text(player, "id"))
        {
            return self.sides(bound);
        }
        match kind {
            "filterPlayers" => return self.sides(player.get("players")),
            "opponentsOf" | "opponent" => return vec![self.foe()],
            "chosenTarget" => {
                // a target player: its candidates may say whose ("target opponent")
                let chosen = self.binding(player, "id");
                let where_ = chosen.get("where");
                let own = matches!(where_.get("player").kind(), "controllerOf" | "you");
                return if chosen.get("targets").text() == "players"
                    && where_.kind() == "isOpponentOf"
                    && own
                {
                    vec![self.foe()]
                } else {
                    self.both()
                };
            }
            "eachPlayer" => return self.both(),
            "triggeringPlayer" => return self.event_players(),
            _ => {}
        }
        let (target, owned) = (
            player.get("object"),
            matches!(kind, "ownerOf" | "controllerOf"),
        );
        if owned && TRIGGERING_OBJECTS.contains(&target.kind()) && self.event.get("player").is_map()
        {
            // the controller of the permanent the event names: whose the event says
            return self.sides(self.event.get("player"));
        }
        if owned && target.kind() == "combatCounterpart" {
            // the other creature of a block: an opponent's, when the event's own combatant is this permanent (CR 509.1a)
            let events = self.events();
            let own = !events.is_empty()
                && events.iter().all(|e| {
                    e.get("lemma").text() == "block"
                        && e.get("subject").get("object").kind() == "self"
                });
            return if own { vec![self.foe()] } else { self.both() };
        }
        if self.event_controlled(player) {
            // a permanent entering under anyone's control: either player, the net splits the trigger per side
            return self.both();
        }
        if owned && matches!(target.kind(), "chosenTarget" | "target") {
            // The chosen card may belong to either player unless its candidates say otherwise.
            let bound = self.binding(target, "id");
            let holder = bound.get("zone").get("player");
            return if holder.truthy() {
                self.sides(holder)
            } else {
                self.both()
            };
        }
        vec![self.side]
    }

    /// The player the trigger's event names ("that player"); both when it may be either.
    pub fn event_players(&self) -> Vec<Sym> {
        let mut found: Set<Sym> = Set::default();
        for event in self.events().iter().filter(|e| e.is_map()) {
            let owner = event.get("subject").get("object").get("owner");
            if event.get("opponentOfSourceController").truthy()
                || event.kind() == "opponentDestroyedControlledPermanent"
            {
                // (the second: who controls what destroyed it, not whose it was)
                found.insert(self.foe());
            } else if event.get("anyPlayer").truthy() {
                found.extend(self.both());
            } else if event.get("player").is_map() {
                found.extend(self.sides(event.get("player")));
            } else if matches!(
                event.kind(),
                "combatDamageToPlayer" | "declaredAttacker" | "permanentBecameBlocked"
            ) {
                // the player its attack is aimed at: an opponent (CR 508.1, 509.1a)
                found.insert(self.foe());
            } else if owner.is_map() {
                found.extend(self.sides(owner));
            } else {
                found.insert(self.side);
            }
        }
        let mut out: Vec<Sym> = found.into_iter().collect();
        out.sort_by_key(|s| *s != self.side);
        if out.is_empty() { vec![self.side] } else { out }
    }

    /// `player` is the controller (or owner) of the object an event under anyone's control names (`anyController`), or
    /// the player an event either may cause names: either player, depending on whose event it is.
    pub fn event_controlled(&self, player: &Ir) -> bool {
        if player.kind() == "triggeringPlayer" {
            return self.event_players().len() > 1;
        }
        matches!(player.kind(), "ownerOf" | "controllerOf")
            && TRIGGERING_OBJECTS.contains(&player.get("object").kind())
            && self.event.get("anyController").truthy()
            && !self.event.get("player").is_map()
    }

    pub fn zone_resources(&mut self, zone: &Ir, where_: &Ir) -> Vec<Sym> {
        let kind = zone.kind();
        if !ZONES.contains(&kind) {
            return vec![];
        }
        let (sides, name) = match kind {
            "anyGraveyard" => (self.both(), "graveyard"),
            "battlefield" => (self.sides(zone.get("player")), battlefield_resource(where_)),
            "outsideGame" => (self.sides(zone.get("player")), "sideboard"),
            _ => (self.sides(zone.get("player")), kind),
        };
        sides
            .into_iter()
            .map(|s| self.b.resource(s, name))
            .collect()
    }

    fn end(&mut self, end: End) -> Sym {
        match end {
            Id(id) => id,
            Ability => self.ability,
            Res(side, name) => self.b.resource(side, name),
        }
    }
    pub fn emit(&mut self, kind: &str, source: End, target: End, path: &str, mut extra: Extra) {
        let (source, target) = (self.end(source), self.end(target));
        if self.either && !extra.iter().any(|(key, _)| *key == "eventController") {
            extra.push(("eventController", true.into()));
        }
        let origin = self.origin(path);
        self.b.edge(kind, source, target, self.side, &origin, extra);
    }
    pub fn missing(&mut self, kind: &str, path: &str) {
        let origin = self.origin(path);
        self.b.missing(self.side, &origin, kind);
    }

    /// Count expressions read a resource: link it to the ability (or condition).
    pub fn reads(&mut self, expression: &Ir, path: &str, target: Option<Sym>) {
        if expression.is_list() {
            for (i, item) in expression.items().iter().enumerate() {
                self.reads(item, &format!("{path}[{i}]"), target);
            }
            return;
        }
        let Ir::Map(entries) = expression else { return };
        let kind = expression.kind();
        let objects = expression.get("objects").or(expression);
        let to = target.map_or(Ability, Id);
        if kind == "countCounters" && expression.get("object").kind() == "self" {
            // Counters on the card itself (Dark Depths' ice): the card's own counters resource.
            self.emit(
                "reads",
                Res(self.side, "counters"),
                to,
                path,
                x! {"expression": kind, "counter": expression.get("counter")},
            );
            return;
        }
        if COUNT_KINDS.contains(&kind) {
            if matches!(
                objects.kind(),
                "boundObjects" | "decisionResult" | "chosenTargets"
            ) {
                return; // counts cards this ability already chose: no outside resource
            }
            let zone = objects.get("zone").or(expression.get("zone"));
            let resources = if matches!(kind, "countPermanents" | "countDistinctPermanentNames")
                || zone.is_null()
            {
                let name = battlefield_resource(expression.get("where"));
                self.sides(expression.get("player"))
                    .into_iter()
                    .map(|s| self.b.resource(s, name))
                    .collect()
            } else {
                self.zone_resources(zone, objects.get("where"))
            };
            let facet = (kind == "countDistinctPermanentNames").then_some("distinctNames");
            for resource in resources {
                self.emit(
                    "reads",
                    Id(resource),
                    to,
                    path,
                    x! {"facet": facet, "expression": kind},
                );
            }
        }
        for (key, value) in entries.iter() {
            if *key != "where" {
                self.reads(value, &format!("{path}.{key}"), target);
            }
        }
    }

    // -- walk -----------------------------------------------------------------

    pub fn run(&mut self) {
        let definition = self.definition.clone();
        let rules = definition.get("rules").items();
        let line = self.type_line;
        let intrinsic = rules.is_empty()
            && line.contains("Land")
            && BASIC_TYPES.iter().any(|t| line.contains(t));
        let bare = rules.is_empty() && !intrinsic;
        self.b.node(
            self.card,
            "card",
            &self.name,
            self.side,
            x! {"typeLine": line, "noRules": bare},
        );
        if intrinsic {
            self.ability_node(-1, "manaAbility", "typeLine", vec![]);
            self.emit(
                "produces",
                Ability,
                Res(self.side, "mana"),
                "typeLine (basic land type)",
                vec![],
            );
        }
        if line.contains("Creature") && !line.contains("Token") {
            let power = definition.get("power");
            self.ability_node(-2, "resolve", "permanent", vec![]);
            let printed: Option<i64> = Some(power)
                .filter(|p| p.truthy())
                .map(|p| p.py_str())
                .filter(|p| is_digits(p))
                .and_then(|p| p.parse().ok());
            let mut extra = x! {"power": printed.map(integer)};
            let entering = entering_options(&definition, TURNS_AHEAD);
            if let Some(printed) = printed
                && !entering.is_empty()
            {
                // It enters with counters: the clock is the creature as it enters, at its best X.
                let added = |o: &Ir| o.get("power").num().unwrap_or(0.0);
                let mut best = &entering[0];
                for option in &entering[1..] {
                    if added(option) > added(best) {
                        best = option;
                    }
                }
                let enters = Ir::map(
                    ["counters", "tapped", "x"].map(|k| (Sym::from(k), best.get(k).clone())),
                );
                let quantity = integer((printed + added(best) as i64).max(0));
                extra = x! {"power": quantity, "printedPower": integer(printed), "enters": enters};
            }
            self.emit(
                "produces",
                Ability,
                Res(self.side, "creatures"),
                "typeLine (creature)",
                extra,
            );
        }
        for (i, rule) in rules.iter().enumerate().filter(|(_, r)| r.is_map()) {
            self.rule(i as i64, rule);
        }
    }

    pub fn ability_node(&mut self, index: i64, kind: &str, trigger: &str, extra: Extra) {
        self.index = Some(index);
        self.ability = sym!("ability:{}:{}:{index}", self.side, self.name);
        let label = format!("{} · {}", self.name, trigger_label(kind).unwrap_or(kind));
        let mut fields =
            x! {"card": self.name, "abilityType": kind, "trigger": trigger, "index": index};
        fields.extend(extra);
        self.b
            .node(self.ability, "ability", &label, self.side, fields);
        let origin = self.origin(&format!("rules[{index}]"));
        self.b
            .edge("has", self.card, self.ability, self.side, &origin, vec![]);
    }

    pub fn rule(&mut self, i: i64, rule: &Ir) {
        let kind = rule.kind();
        let path = format!("rules[{i}]");
        if kind == "keywordAbility" && rule.get("ability").is_map() {
            return self.keyword(i, rule.get("ability"), &path);
        }
        if matches!(
            kind,
            "keywordAbility"
                | "keywordAbilityGroup"
                | "rulesMarker"
                | "adventureSpell"
                | "characteristicsOutsideBattlefield" // (`off_battlefield`)
        ) {
            return; // (an adventure is a card of its own in the build: `Builder::adventures`)
        }
        if trigger_label(kind).is_none() {
            self.index = Some(i);
            return self.missing(&format!("rule:{kind}"), &path);
        }
        self.bindings.clear();
        let zone = rule.get("activationZone");
        self.zone = if zone.truthy() {
            zone.py_str().into()
        } else {
            "battlefield".into()
        };
        let triggered = kind == "triggeredAbility";
        self.event = if triggered && rule.get("event").truthy() {
            rule.get("event").clone()
        } else {
            Ir::empty()
        };
        let mut extra = Extra::new();
        if self.event.get("entryState").get("tapped") == &Ir::Bool(false) {
            extra.push(("entersUntapped", true.into())); // "When it enters untapped" (Mystic Sanctuary)
        }
        if self.event.kind() == "enterBattlefield" && self.event.get("object").kind() == "self" {
            extra.push(("ownEntry", true.into()));
        }
        self.ability_node(i, kind, kind, extra);
        if triggered {
            self.trigger(rule.get("event"), &format!("{path}.event"));
        }
        if rule.get("condition").is_map() {
            self.condition(rule.get("condition"), &format!("{path}.condition"));
        }
        let declaration = rule.get("declaration");
        for decision in declaration.get("decisions").items() {
            let candidates = decision.get("candidates");
            let most = decision.find("maximum").cloned().unwrap_or(Ir::Int(1));
            self.bind(text(decision, "id"), ir!({
                "zone": candidates.get("zone"), "where": candidates.get("where"), "targets": candidates.get("kind"),
                "sets": candidates.get("sets"), "controller": candidates.get("controller"), "owner": candidates.get("owner"),
                "count": ir!({"kind": "integer", "value": most}), "chosen": true
            }));
        }
        for (c, cost) in rule.get("costs").items().iter().enumerate() {
            if kind == "activatedAbility" && exiled_cards(rule, cost).is_some() {
                continue; // (each card it may take: `exile_variants`)
            }
            self.cost(cost, &format!("{path}.costs[{c}]"));
        }
        for (c, cost) in declaration
            .get("additionalCosts")
            .items()
            .iter()
            .enumerate()
        {
            self.additional_cost(cost, &format!("{path}.declaration.additionalCosts[{c}]"));
        }
        if kind == "staticAbility" {
            for (m, modifier) in rule.get("modifiers").items().iter().enumerate() {
                self.modifier(modifier, &format!("{path}.modifiers[{m}]"));
            }
            return;
        }
        let key = if kind == "replacementEffect" {
            "replacement"
        } else {
            "effects"
        };
        self.effects(rule.get(key), &format!("{path}.{key}"), false);
        if triggered {
            self.rider(rule);
        }
    }

    /// Keywords that move resources (CR 702): the keyword kind is the IR node, its rules give the edges. Evasion and
    /// combat keywords move nothing.
    pub fn keyword(&mut self, i: i64, ability: &Ir, path: &str) {
        let (kind, me) = (ability.kind(), self.side);
        let path = &format!("{path}.ability");
        if kind == "openingHandAction" {
            // (CR 103.6: before the first turn, where no marking of the net starts)
            return self.missing("keyword:openingHandAction", path);
        }
        if kind == "foretell" {
            // (CR 702.143: exiled face down for {2}, cast from there on a later turn: no move of the net does it)
            return self.missing("keyword:foretell", path);
        }
        if !KEYWORD_EDGES.contains(&kind) {
            return;
        }
        self.bindings.clear();
        self.ability_node(i, "keywordAbility", kind, x! {"keyword": kind});
        let count = ability.get("count");
        match kind {
            // CR 702.85: on cast, exile from the top until a cheaper nonland card, cast it free.
            "cascade" => {
                let nonland = ir!({"kind": "not", "operand": ir!({"kind": "cardTypeContains", "value": "Land"})});
                self.emit("moves", Res(me, "library"), Res(me, "stack"), path,
                    x!{"via": self.ability, "quantity": one(), "free": true, "filter": nonland, "keyword": kind});
            }
            // CR 702.40: a copy for each spell cast before it this turn.
            "storm" => {
                self.emit(
                    "reads",
                    Res(me, "stack"),
                    Ability,
                    path,
                    x! {"expression": "spellsCastThisTurn", "keyword": kind},
                );
                self.emit("produces", Ability, Res(me, "stack"), path,
                    x!{"effect": "copyStackItem", "keyword": kind, "quantity": ir!({"kind": "spellsCastThisTurn"})});
            }
            // CR 702.108: +1/+1 until end of turn per noncreature spell its controller casts.
            "prowess" => {
                self.emit(
                    "reads",
                    Res(me, "stack"),
                    Ability,
                    path,
                    x! {"expression": "noncreatureSpellsCast", "keyword": kind},
                );
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "creatures"),
                    path,
                    x! {"power": one(), "untilEndOfTurn": true, "keyword": kind},
                );
            }
            // Cast from the graveyard (CR 702.34 flashback, 702.138 escape), or put back from it.
            "flashback" | "escape" | "jumpStart" | "retrace" | "unearth" => {
                let to = if kind == "unearth" {
                    "creatures"
                } else {
                    "stack"
                };
                self.emit(
                    "moves",
                    Res(me, "graveyard"),
                    Res(me, to),
                    path,
                    x! {"via": self.ability, "quantity": one(), "keyword": kind},
                );
            }
            // CR 702.52: instead of a draw, mill N and return this card to hand.
            "dredge" => {
                let quantity = if count.truthy() { count.clone() } else { one() };
                self.emit(
                    "moves",
                    Res(me, "library"),
                    Res(me, "graveyard"),
                    path,
                    x! {"via": self.ability, "quantity": quantity, "keyword": kind},
                );
                let hand = self.b.resource(me, "hand");
                self.emit(
                    "recurs",
                    Ability,
                    Res(me, "graveyard"),
                    path,
                    x! {"to": hand, "keyword": kind},
                );
            }
            // Discard it from hand, then its effects (a draw, a land search...).
            _ => {
                self.emit(
                    "moves",
                    Res(me, "hand"),
                    Res(me, "graveyard"),
                    path,
                    x! {"via": self.ability, "quantity": one(), "keyword": kind},
                );
                self.effects(ability.get("effects"), &format!("{path}.effects"), false);
            }
        }
    }

    /// "As an additional cost, sacrifice a creature": the creature's power is bound for the effects that scale on it.
    pub fn additional_cost(&mut self, cost: &Ir, path: &str) {
        if cost.kind() != "sacrificePermanent" {
            return self.cost(cost, path);
        }
        for (key, stat) in [("bindPowerAs", "power"), ("bindToughnessAs", "toughness")] {
            if cost.get(key).truthy() {
                let value =
                    ir!({"kind": "powerOf", "object": ir!({"kind": "sacrificed"}), "stat": stat});
                self.card_values.insert(text(cost, key), value);
            }
        }
        self.emit(
            "consumes",
            Res(self.side, "creatures"),
            Ability,
            path,
            x! {"additionalCost": true, "sacrifice": true},
        );
    }

    /// A quantity read from a creature's power: (the quantity, which creature) or (it, None).
    pub fn scaled(&self, quantity: &Ir) -> (Ir, Option<Sym>) {
        if quantity.kind() == "decisionResult"
            && let Some(value) = self.card_values.get(&text(quantity, "decisionId"))
        {
            return (
                value.clone(),
                (value.get("stat").text() == "power").then(|| "sacrificed".into()),
            );
        }
        (quantity.clone(), None)
    }

    /// A drawback on the card itself: it is sacrificed or exiled when it enters or each upkeep, unless a cost is paid.
    /// The card is no clock by itself then.
    pub fn rider(&mut self, rule: &Ir) {
        fn visit(effects: &Ir, unless: &mut Vec<Ir>) -> bool {
            effects.items().iter().any(|effect| {
                if effect.kind() == "tryPayCost" {
                    unless.push(effect.get("cost").clone());
                }
                matches!(effect.kind(), "sacrificePermanent" | "exilePermanent")
                    && effect.get("permanent").kind() == "self"
                    || matches!(effect.kind(), "conditional" | "conditionalEffect")
                        && visit(effect.get("then"), unless)
            })
        }
        let event = rule.get("event");
        let when = if event.kind() == "enterBattlefield" && event.get("object").kind() == "self" {
            "enters"
        } else if event.kind() == "stepBegan" && event.get("step").text() == "upkeep" {
            "upkeep"
        } else {
            return;
        };
        let mut unless = Vec::new();
        if visit(rule.get("effects"), &mut unless) {
            let rider =
                ir!({"kind": "loseSelf", "when": when, "unless": unless.into_iter().next()});
            if let Some(node) = self.b.nodes.get_mut(&self.ability) {
                *node = node.with("rider", rider);
            }
            self.emit(
                "consumes",
                Res(self.side, "creatures"),
                Ability,
                "rider",
                x! {"rider": when, "selfLoss": true},
            );
        }
    }

    pub fn trigger(&mut self, event: &Ir, path: &str) {
        let several = event.kind() == "oneOf";
        let events = if several {
            event.get("events").items().to_vec()
        } else {
            vec![event.clone()]
        };
        for (e, item) in events.iter().enumerate() {
            let (kind, where_) = (item.kind(), item.get("where"));
            let sub = &if several {
                format!("{path}.events[{e}]")
            } else {
                path.to_string()
            };
            let shared = if kind == "landPlayed"
                || kind == "permanentEntered" && types_in(where_).contains(&Sym::from("Land"))
            {
                Some(("landEnters", "A land enters"))
            } else if kind == "permanentEntered"
                && types_in(where_).contains(&Sym::from("Creature"))
            {
                Some(("creatureEnters", "A creature enters"))
            } else if kind == "spellCast" {
                Some(("spellCast", "A spell is cast"))
            } else {
                None
            };
            if kind == "eventPattern"
                && item.get("lemma").text() == "move"
                && item.get("to").text() == "graveyard"
            {
                // "Whenever cards are put into your graveyard": the ability reads that graveyard.
                let moved = item.get("subject").get("object");
                let owner = moved.get("owner");
                for s in if owner.truthy() {
                    self.sides(owner)
                } else {
                    self.both()
                } {
                    self.emit(
                        "reads",
                        Res(s, "graveyard"),
                        Ability,
                        sub,
                        x! {"expression": "cardsPutInto", "filter": moved.get("where")},
                    );
                }
            }
            if let Some((name, label)) = shared {
                for s in self.sides(item.get("player")) {
                    let node = self.b.node(
                        sym!("event:{s}:{name}"),
                        "event",
                        label,
                        s,
                        x! {"event": name},
                    );
                    // the event's own filter guards the trigger (a spell whose mana value equals its counters)
                    let guard = if where_.is_map() {
                        x! {"guard": where_}
                    } else {
                        vec![]
                    };
                    self.emit("triggersOn", Id(node), Ability, sub, guard);
                }
                continue;
            }
            let mut label = item.get("kind").py_str();
            if kind == "stateConditionMet" && item.get("condition").is_map() {
                // A state trigger (Dark Depths with no ice counter): its condition gates the ability.
                self.condition(item.get("condition"), &format!("{sub}.condition"));
            }
            if kind == "stepBegan" {
                label = format!("step:{}", text(item, "step"));
            }
            let own = kind == "enterBattlefield" && item.get("object").kind() == "self";
            if own {
                label = "selfEnters".into();
            }
            let id = if own {
                sym!("event:{}:{label}:{}", self.side, self.name)
            } else {
                sym!("event:{}:{label}", self.side)
            };
            let node = self
                .b
                .node(id, "event", &label, self.side, x! {"event": label.as_str()});
            self.emit("triggersOn", Id(node), Ability, sub, vec![]);
        }
    }

    pub fn condition(&mut self, condition: &Ir, path: &str) {
        if condition.kind() != "compare" {
            return;
        }
        let id = sym!(
            "cond:{}:{}:{}",
            self.side,
            self.name,
            Ir::from(self.index).py_str()
        );
        let node = self.b.node(
            id,
            "condition",
            &describe(condition),
            self.side,
            x! {"card": self.name, "expression": condition},
        );
        self.reads(condition, path, Some(node));
        self.emit("requires", Id(node), Ability, path, vec![]);
    }

    pub fn cost(&mut self, cost: &Ir, path: &str) {
        let (kind, me) = (cost.kind(), self.side);
        let count = cost.get("count");
        match kind {
            "sacrificePermanent" if cost.get("permanent").kind() == "self" => {} // the source pays for itself
            "payLife" | "payMana" | "sacrificePermanent" => {
                let resource = match kind {
                    "payLife" => "life",
                    "payMana" => "mana",
                    _ => "permanents",
                };
                self.emit(
                    "consumes",
                    Res(me, resource),
                    Ability,
                    path,
                    if kind == "payLife" {
                        x! {"manaCost": cost.get("manaCost"), "quantity": cost.get("amount")}
                    } else {
                        x! {"manaCost": cost.get("manaCost")}
                    },
                );
            }
            "discardCard" => self.emit(
                "moves",
                Res(me, "hand"),
                Res(me, "graveyard"),
                path,
                x! {"via": self.ability},
            ),
            // Mill as a cost (CR 701.13): the top cards of your library go to your graveyard.
            "millCards" => {
                self.emit(
                    "moves",
                    Res(me, "library"),
                    Res(me, "graveyard"),
                    path,
                    x! {"via": self.ability, "quantity": count},
                );
            }
            "tapPermanentsWithTotalPower" => {
                self.emit("reads", Res(me, "creatures"), Ability, path, vec![])
            }
            "payLoyalty" => {
                // A planeswalker ability: a minus spends loyalty, a plus adds it.
                let amount = number(cost.get("amount").get("value")) as i64;
                let (edge, from, to) = if amount > 0 {
                    ("produces", Ability, Res(me, "counters"))
                } else {
                    ("consumes", Res(me, "counters"), Ability)
                };
                self.emit(edge, from, to, path, x!{"counter": "loyalty", "selfTarget": true, "quantity": integer(amount.abs())});
            }
            "conditional" => {
                // An optional extra cost (buyback, kicker paid as a mode): its costs, as an option.
                for (c, inner) in cost
                    .get("then")
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.is_map())
                {
                    self.cost(inner, &format!("{path}.then[{c}]"));
                }
            }
            "returnPermanentToOwnersHand" => {
                // Bounce one of yours as a cost (Deprive, the karoo lands).
                let origin =
                    battlefield_resource(self.binding(cost.get("permanent"), "id").get("where"));
                self.emit(
                    "moves",
                    Res(me, origin),
                    Res(me, "hand"),
                    path,
                    x! {"via": self.ability, "quantity": one()},
                );
            }
            "exileObject" => {
                let id = text(cost.get("object"), "id");
                let head: Sym = id.as_str().split(':').next().unwrap_or("").into();
                let chosen = self
                    .bindings
                    .get(&head)
                    .or_else(|| self.bindings.get(&id))
                    .cloned()
                    .unwrap_or_default();
                let origins = self.zone_resources(chosen.get("zone"), &NULL);
                if origins.is_empty() {
                    self.missing("cost:exileObject", path);
                }
                for origin in origins {
                    self.emit(
                        "moves",
                        Id(origin),
                        Res(me, "exile"),
                        path,
                        x! {"via": self.ability, "quantity": one()},
                    );
                }
            }
            "removeCounters" | "payPlayerCounters" => {
                self.emit(
                    "consumes",
                    Res(me, "counters"),
                    Ability,
                    path,
                    x! {"quantity": count, "counter": cost.get("counter")},
                );
            }
            "exileCard" => {
                let zone = cost.get("zone").or(cost.get("cards").get("zone"));
                let zone = if zone.is_map() && zone.truthy() {
                    zone.clone()
                } else {
                    ir!({"kind": if zone.truthy() { zone.py_str() } else { "hand".to_string() }})
                };
                for origin in self.zone_resources(&zone, &NULL) {
                    self.emit(
                        "moves",
                        Id(origin),
                        Res(me, "exile"),
                        path,
                        x! {"via": self.ability, "quantity": count},
                    );
                }
            }
            // (tapped artifacts and creatures help to pay it: `costs`, `waterbend_taps` of the build)
            "payWaterbend" if cost.get("amount").kind() == "integer" => {}
            // (one move per creature exiled: `exile_for_mana` of the build)
            "chosenObjectsCost" if crate::cards::readers::exiled_for_mana(cost) => {}
            // Tap X untapped creatures (convoke-like): reads the board.
            "chosenObjectsCost" if cost.get("action").text() == "tap" => {
                self.emit("reads", Res(me, "creatures"), Ability, path, vec![]);
            }
            // Discard the whole hand as a cost (Lion's Eye Diamond).
            "discardHand" => {
                self.emit(
                    "moves",
                    Res(me, "hand"),
                    Res(me, "graveyard"),
                    path,
                    x! {"via": self.ability, "quantity": all_hand()},
                );
            }
            "tap" | "exileSource" | "revealCard" => {}
            _ => self.missing(&format!("cost:{}", cost.get("kind").py_str()), path),
        }
    }

    /// `targets` for the opponent's resource, `affects` for its own.
    fn hoser(&self, side: Sym) -> &'static str {
        if side == self.side {
            "affects"
        } else {
            "targets"
        }
    }

    pub fn modifier(&mut self, modifier: &Ir, path: &str) {
        let (kind, me, foe) = (modifier.kind(), self.side, self.foe());
        let (where_, objects) = (modifier.get("where"), modifier.get("objects"));
        let everyone = each_player();
        match kind {
            "noMaximumHandSize" => {
                let perm = self.b.node(
                    sym!("perm:{me}:noMaximumHandSize"),
                    "permission",
                    "No maximum hand size",
                    me,
                    vec![],
                );
                self.emit("enables", Ability, Id(perm), path, vec![]);
                self.emit(
                    "affects",
                    Id(perm),
                    Id(sym!("rule:{me}:handSizeCap")),
                    path,
                    vec![],
                );
            }
            "castingPermission" => {
                let free = modifier.get("withoutPayingManaCost").truthy();
                let (key, label) = if free {
                    ("withoutPayingManaCost", "cast for free")
                } else {
                    ("castingPermission", "casting permission")
                };
                for s in self.sides(modifier.get("players")) {
                    // Only this permission is a cast route (`routes.cheat_routes`): `casts` marks it.
                    let perm = self.b.node(
                        sym!("perm:{s}:{key}:{}", self.name),
                        "permission",
                        &format!("{}: {label}", self.name),
                        s,
                        x! {"filter": where_, "casts": true, "free": free},
                    );
                    self.emit("enables", Ability, Id(perm), path, vec![]);
                    self.emit("affects", Id(perm), Res(s, "mana"), path, vec![]);
                }
            }
            // Generic mana off each matching spell (Ruby Medallion): mana per spell, not a pool.
            "reduceCastingCost" | "reduceOwnGenericCastingCost" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "mana"),
                    path,
                    x! {
                        "quantity": modifier.get("amount"), "costReduction": true, "filter": where_,
                        "own": yes(kind == "reduceOwnGenericCastingCost"),
                    },
                );
            }
            "modifyPowerToughness" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "creatures"),
                    path,
                    x! {"power": modifier.get("power")},
                );
            }
            "additionalLandPlay" => self.land_plays(modifier.get("count"), path, true),
            "playLandsFromGraveyard" => {
                // The land drop may come from the graveyard (Crucible of Worlds).
                let perm = self.b.node(
                    sym!("perm:{me}:playLandsFromGraveyard"),
                    "permission",
                    "Play lands from the graveyard",
                    me,
                    vec![],
                );
                self.emit("enables", Ability, Id(perm), path, vec![]);
                self.emit("moves", Res(me, "graveyard"), Res(me, "lands"), path,
                    x!{"via": self.ability, "filter": land_filter(), "quantity": one(), "landDrop": true});
            }
            "cantBeCountered" => {
                let itself = ir!({"kind": "self"});
                self.protection("cantBeCountered", where_.or(&itself), path, "stack");
            }
            // A hoser: nothing enters or is cast from these zones (Grafdigger's Cage).
            "prohibitEnterBattlefieldFromZones" | "prohibitCastFromZones" => {
                for zone in modifier
                    .get("zones")
                    .items()
                    .iter()
                    .map(Ir::text)
                    .filter(|z| ZONES.contains(z))
                {
                    self.emit(
                        "targets",
                        Ability,
                        Res(foe, zone),
                        path,
                        x! {"effect": kind, "filter": where_},
                    );
                }
            }
            "suppressTriggerCreation" if modifier.get("causedBy").kind() == "enterBattlefield" => {
                // "Creatures entering don't cause abilities to trigger" (Torpor Orb): it stops enter triggers on both
                // sides, a drawback rider of the side's own creatures included.
                let entering = modifier.get("causedBy").get("object").get("where");
                for s in [me, foe] {
                    let perm = self.b.node(
                        sym!("perm:{s}:stopsEnterTriggers"),
                        "permission",
                        "Entering triggers nothing",
                        s,
                        x! {"stops": "enterTriggers", "filter": entering},
                    );
                    self.emit(
                        "enables",
                        Ability,
                        Id(perm),
                        path,
                        x! {"stops": "enterTriggers"},
                    );
                }
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, "permanents"),
                    path,
                    x! {"effect": kind},
                );
            }
            // (a copy token's: `Builder::copy_kind`)
            "removeSupertype" if objects.kind() == "self" => {}
            // (its own entry, not another permanent's)
            "permanentsEnterTapped" if objects.kind() == "self" => {}
            // Hosers on the opponent: their triggers (Torpor Orb), their spells, their lands.
            "suppressTriggerCreation"
            | "prohibitCast"
            | "castLimitPerTurn"
            | "permanentsEnterTapped" => {
                let resource = match kind {
                    "suppressTriggerCreation" => "permanents",
                    "permanentsEnterTapped" => "lands",
                    _ => "stack",
                };
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, resource),
                    path,
                    x! {"effect": kind},
                );
            }
            "grantTriggeredAbility" | "grantActivatedAbility" => {
                let resource = battlefield_resource(objects.get("where"));
                for s in self.sides(objects.get("controller").or(&everyone)) {
                    self.emit(
                        "affects",
                        Ability,
                        Res(s, resource),
                        path,
                        x! {"effect": kind},
                    );
                }
            }
            "grantWard" => self.protection("ward", objects.get("where"), path, "creatures"),
            // Cards bound for these graveyards are exiled instead: a hoser on the opponent's, a drawback on one's own.
            "replaceGraveyardDestination" => {
                for s in self.sides(modifier.get("graveyardOwners").or(&everyone)) {
                    self.emit(self.hoser(s), Ability, Res(s, "graveyard"), path,
                        x!{"effect": kind, "filter": where_, "destination": modifier.get("to").get("kind")});
                }
            }
            // Lands become a basic type and lose their abilities (Blood Moon): the matching lands of both sides.
            "setLandSubtype" => {
                for (edge, s) in [("targets", foe), ("affects", me)] {
                    self.emit(edge, Ability, Res(s, "lands"), path,
                        x!{"effect": kind, "filter": objects.get("where"), "subtype": modifier.get("subtype")});
                }
            }
            // Lands tapped for mana make another one (Damping Sphere): whoever taps them.
            "replaceLandManaType" => {
                for (edge, s) in [("targets", foe), ("affects", me)] {
                    self.emit(
                        edge,
                        Ability,
                        Res(s, "lands"),
                        path,
                        x! {"effect": kind, "filter": objects.get("where")},
                    );
                }
            }
            // A player may not do something (gain life, draw extra): a hoser on what it names.
            "prohibitPlayerAction" | "prohibitDraw" => {
                let action = modifier
                    .find("action")
                    .map_or(if kind == "prohibitDraw" { "draw" } else { "" }, Ir::text);
                let resource = match action {
                    "gainLife" => "life",
                    "draw" => "hand",
                    "search" => "library",
                    _ => "permanents",
                };
                for s in self.sides(modifier.get("players").or(&everyone)) {
                    self.emit(
                        self.hoser(s),
                        Ability,
                        Res(s, resource),
                        path,
                        x! {"effect": kind, "action": modifier.get("action")},
                    );
                }
            }
            // Matching permanents skip their untap (Choke on Islands).
            "doesNotUntap" => {
                let where_ = objects.get("where");
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, battlefield_resource(where_)),
                    path,
                    x! {"effect": kind, "filter": where_},
                );
            }
            // An opponent's extra draws become something else (Hullbreacher): a hoser on their hand, and the
            // replacement's effects for its controller.
            "replaceDraw" => {
                for s in self.sides(modifier.get("player")) {
                    self.emit("targets", Ability, Res(s, "hand"), path,
                        x!{"effect": kind, "exceptFirstInDrawStep": modifier.get("exceptFirstInDrawStep")});
                }
                self.effects(modifier.get("effects"), &format!("{path}.effects"), false);
            }
            // A floor on what spells cost (Trinisphere): a tax on cheap spells, whoever casts them.
            "minimumCastingMana" => {
                for s in self.sides(modifier.get("players").or(&everyone)) {
                    self.emit(
                        self.hoser(s),
                        Ability,
                        Res(s, "stack"),
                        path,
                        x! {"effect": kind, "amount": modifier.get("amount"), "filter": where_},
                    );
                }
            }
            // Every matching permanent is blanked (Dress Down) or turned into another type: a hoser on the opponent's
            // matching permanents, a cost on mine.
            "loseAllAbilities" | "setCardTypes" if objects.kind() != "self" => {
                let where_ = objects.get("where");
                for (edge, s) in [("targets", foe), ("affects", me)] {
                    self.emit(
                        edge,
                        Ability,
                        Res(s, battlefield_resource(where_)),
                        path,
                        x! {"effect": kind, "filter": where_},
                    );
                }
            }
            // The card itself becomes a creature (Kaito on my turn): a body of its printed power.
            "setCardTypes" => {
                if modifier
                    .get("cardTypes")
                    .items()
                    .iter()
                    .any(|t| *t == "Creature")
                {
                    let power = self.definition.get("power").clone();
                    self.emit(
                        "produces",
                        Ability,
                        Res(me, "creatures"),
                        path,
                        x! {"effect": kind, "power": power},
                    );
                }
            }
            // Players (Leyline of Sanctity) or my graveyard cards (Dennick) can't be targeted.
            "playerHexproof" | "cardsCantBeTargeted" => {
                let target = if kind == "playerHexproof" {
                    "life"
                } else {
                    "graveyard"
                };
                self.emit(
                    "protects",
                    Ability,
                    Res(me, target),
                    path,
                    x! {"protection": kind},
                );
            }
            // Creatures can't attack me, or only for a tax (Elephant Grass, Ghostly Prison).
            "attackTax" | "cantAttackSourceController" => {
                self.emit(
                    "protects",
                    Ability,
                    Res(me, "life"),
                    path,
                    x! {"protection": kind},
                );
            }
            "lookAtTopLibrary" | "revealLibraryTop" => {
                self.emit(
                    "reads",
                    Res(me, "library"),
                    Ability,
                    path,
                    x! {"expression": kind},
                );
            }
            // Play the top card (Future Sight): the library is a second hand.
            "playCardsFromTopLibrary" => {
                self.emit(
                    "moves",
                    Res(me, "library"),
                    Res(me, "stack"),
                    path,
                    x! {"via": self.ability, "filter": where_, "quantity": one()},
                );
            }
            // A hoser on the opponent: no instant-speed spells (Teferi), one draw a turn (Narset), no creatures put onto
            // the battlefield without casting (Containment Priest), taxed abilities.
            "castOnlyAtSorceryTiming"
            | "drawLimitPerTurn"
            | "prohibitUncastBattlefieldEntry"
            | "modifyActivationCost" => {
                let resource = match kind {
                    "castOnlyAtSorceryTiming" => "stack",
                    "drawLimitPerTurn" => "hand",
                    "prohibitUncastBattlefieldEntry" => "creatures",
                    _ => "permanents",
                };
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, resource),
                    path,
                    x! {"effect": kind, "filter": where_},
                );
            }
            "increaseDrawReplacementCount" => {
                let amount = modifier.get("amount");
                let more = if amount.truthy() {
                    number(amount) as i64
                } else {
                    1
                };
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "hand"),
                    path,
                    x! {"effect": kind, "quantity": integer(more)},
                );
            }
            // Players untap only so many lands (Winter Moon): a hoser on the opponent's lands.
            "untapLimitPerUntapStep" => self.emit(
                "targets",
                Ability,
                Res(foe, "lands"),
                path,
                x! {"effect": kind},
            ),
            // More of the tokens made for a player (Anointed Procession): a change to what every token maker gives.
            "replaceEventQuantity" if modifier.get("event").kind() == "tokenCreation" => {
                for s in self.sides(modifier.get("event").get("player")) {
                    self.emit(
                        "affects",
                        Ability,
                        Res(s, "creatures"),
                        path,
                        x! {"effect": kind, "quantity": modifier.get("quantity")},
                    );
                }
            }
            // A power counted from the board (Super-Adaptoid): the body it gives while it is there.
            "setPower" => {
                self.emit(
                    "affects",
                    Ability,
                    Res(me, "creatures"),
                    path,
                    x! {"effect": kind, "power": modifier.get("power")},
                );
            }
            _ if STATIC_NEUTRAL.contains(&kind) => {}
            _ => self.missing(&format!("modifier:{kind}"), path),
        }
    }

    /// Extra land drops (Exploration each turn, Summer Bloom this turn): the landDrops resource.
    pub fn land_plays(&mut self, count: &Ir, path: &str, per_turn: bool) {
        let me = self.side;
        let perm = self.b.node(
            sym!("perm:{me}:additionalLandPlay"),
            "permission",
            "Extra land drops",
            me,
            vec![],
        );
        self.emit("enables", Ability, Id(perm), path, vec![]);
        self.emit(
            "affects",
            Id(perm),
            Id(sym!("rule:{me}:landDrop")),
            path,
            vec![],
        );
        self.emit(
            "produces",
            Ability,
            Res(me, "landDrops"),
            path,
            x! {"quantity": counted(count), "perTurn": per_turn},
        );
    }

    /// A permission that keeps the side's spells or permanents from the opponent's answers.
    pub fn protection(&mut self, kind: &str, where_: &Ir, path: &str, target: &str) {
        let label = if kind == "ward" {
            "Protection (ward)"
        } else {
            "Can't be countered"
        };
        let id = sym!("perm:{}:{kind}:{}", self.side, self.name);
        let perm = self.b.node(
            id,
            "permission",
            &format!("{}: {label}", self.name),
            self.side,
            x! {"protection": kind, "filter": where_},
        );
        self.emit("enables", Ability, Id(perm), path, vec![]);
        self.emit(
            "protects",
            Id(perm),
            Res(self.side, target),
            path,
            x! {"protection": kind, "filter": where_},
        );
    }

    pub fn effects(&mut self, effects: &Ir, path: &str, optional: bool) {
        if let Some(all) = mass_return(effects) {
            let exile = ir!({"kind": "exile"});
            self.bind(all.binding, ir!({"zone": exile, "where": all.where_}));
        }
        for (e, effect) in effects
            .items()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_map())
        {
            self.effect(effect, &format!("{path}[{e}]"), optional);
        }
    }

    /// An effect another player performs (the `performer` a `forEachPlayer` binds): its "you" is that player. Chosen
    /// target players are read as the opponents: a controller who would also aim at itself is left out.
    pub fn performed(&self, effect: &Ir) -> Ir {
        let performer = effect.get("performer");
        let each = if performer.kind() == "boundValue" {
            self.players.get(&text(performer, "id"))
        } else {
            None
        };
        let Some(each) = each.filter(|e| !e.is_null()) else {
            return effect.clone();
        };
        let kind = effect.kind();
        if !matches!(kind, "discardCards" | "mill" | "loseLife" | "drawCards") {
            return effect.clone();
        }
        if each.kind() == "chosenTargets" {
            return effect.without(&["performer"]).with("player", opponents());
        }
        if kind == "loseLife" {
            effect.clone()
        } else {
            effect.with("player", performer.clone())
        }
    }

    /// "Reveals the top card of a library. If it's a land card, ...": the card as each branch finds it, one the condition's
    /// filter accepts, or one it does not.
    fn top_card_sorted(&self, condition: &Ir) -> [Option<(Sym, Ir)>; 2] {
        let (object, where_) = (condition.get("object"), condition.get("where"));
        let id = text(object, "binding");
        let bound = self.bindings.get(&id).filter(|b| {
            condition.kind() == "objectMatchesFilter"
                && object.kind() == "singleBoundObject"
                && where_.is_map()
                && *b.get("look") == one()
        });
        let Some(bound) = bound else {
            return [None, None];
        };
        let top = bound.without(&["look"]);
        let other = ir!({"kind": "not", "operand": where_});
        [where_.clone(), other].map(|w| Some((id, top.with("where", w))))
    }

    pub fn effect(&mut self, effect: &Ir, path: &str, optional: bool) {
        // an action whose subject is the player the event names: "you" inside it is that player (the Engine's
        // `effect_performer`)
        let performer = effect.get("performer");
        let theirs;
        let effect = if performer.kind() == "triggeringPlayer" && !self.event_controlled(performer)
        {
            theirs = as_player(&effect.without(&["performer"]), performer);
            &theirs
        } else {
            effect
        };
        let outer = self.either;
        self.either = ["player", "recipient", "performer"].iter().any(|who| {
            effect.get(who).kind() == "triggeringPlayer" && self.event_controlled(effect.get(who))
        });
        self.effect_walker(effect, path, optional);
        self.either = outer;
    }

    /// `_effect`.
    pub fn effect_walker(&mut self, effect: &Ir, path: &str, optional: bool) {
        let effect = &self.performed(effect);
        let (kind, me, foe) = (effect.kind(), self.side, self.foe());
        let opt = yes(optional);
        let (count, where_) = (effect.get("count"), effect.get("where"));
        let temporary = yes(effect.get("duration").truthy());
        // what `permanent` (or `object`) aims at, by its decision
        let aimed_at =
            |walker: &Self| walker.binding(effect.get("permanent").or(effect.get("object")), "id");
        match kind {
            "optionalAction" | "optionalEffects" => {
                let key = if effect.has("actions") {
                    "actions"
                } else {
                    "effects"
                };
                self.effects(effect.get(key), &format!("{path}.{key}"), true);
                if effect.get("action").is_map() {
                    // One optional action ("you may mill X"): walked like the list form.
                    self.effect(effect.get("action"), &format!("{path}.action"), true);
                }
                self.effects(
                    effect.get("onPerformed"),
                    &format!("{path}.onPerformed"),
                    true,
                );
            }
            // (a process is done once at least; whether it is done again is not read)
            "repeatableProcess"
            | "simultaneous"
            | "forEachObject"
            | "installDelayedStepTrigger"
            | "installDelayedZoneChangeTrigger" => {
                self.effects(effect.get("effects"), &format!("{path}.effects"), optional);
            }
            "conditional" | "conditionalEffect" => {
                if kind == "conditional" && effect.get("condition").is_map() {
                    self.condition(effect.get("condition"), &format!("{path}.condition"));
                }
                let sorted = self.top_card_sorted(effect.get("condition"));
                for (branch, narrowed) in ["then", "else"].into_iter().zip(sorted) {
                    let kept = narrowed.map(|(id, bound)| (id, self.bindings.insert(id, bound)));
                    self.effects(effect.get(branch), &format!("{path}.{branch}"), optional);
                    if let Some((id, Some(bound))) = kept {
                        self.bind(id, bound);
                    }
                }
            }
            "chooseOneEffect" => {
                // Modal: each option may be the one chosen (Pestermite: tap or untap).
                let mut named: Map<Sym, Vec<Ir>> = Map::default();
                for (o, option) in effect
                    .get("options")
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| o.is_map())
                {
                    self.effects(
                        option.get("effects"),
                        &format!("{path}.options[{o}].effects"),
                        true,
                    );
                    for inner in option
                        .get("effects")
                        .items()
                        .iter()
                        .filter(|i| i.kind() == "chooseCards")
                    {
                        let id: Sym = inner.get("id").py_str().into();
                        if let Some(bound) =
                            self.bindings.get(&id).filter(|b| b.get("zone").truthy())
                        {
                            named.entry(id).or_default().push(bound.clone());
                        }
                    }
                }
                for (name, ways) in named.into_iter().filter(|(_, ways)| ways.len() > 1) {
                    // "from outside the game or in exile" (Karn): one choice, each option its own zone
                    let wheres: Vec<Ir> = ways
                        .iter()
                        .map(|w| w.get("where"))
                        .filter(|w| w.truthy())
                        .cloned()
                        .collect();
                    let all = if wheres.len() == ways.len() {
                        ir!({"kind": "or", "operands": wheres})
                    } else {
                        Ir::Null
                    };
                    let zones = Ir::list(
                        ways.iter()
                            .map(|w| ir!({"zone": w.get("zone"), "where": w.get("where")})),
                    );
                    self.bind(name, ways[0].with("zones", zones).with("where", all));
                }
            }
            "forEachPlayer" => {
                self.players
                    .insert(text(effect, "bind"), effect.get("players").clone());
                self.effects(effect.get("effects"), &format!("{path}.effects"), optional);
                self.each_player_picks(effect, path, optional);
            }
            "drawCards" => {
                let (count, power_of) = self.scaled(count);
                for s in self.sides(effect.get("player")) {
                    let edge = if s == me { "produces" } else { "targets" };
                    self.emit(
                        "consumes",
                        Res(s, "library"),
                        Ability,
                        path,
                        x! {"quantity": &count},
                    );
                    self.emit(
                        edge,
                        Ability,
                        Res(s, "hand"),
                        path,
                        x! {"quantity": &count, "optional": &opt, "powerOf": power_of},
                    );
                }
            }
            "revealFromTopUntilCount" => {
                let most = count.find("value").map_or(1, |v| number(v) as i64);
                let reveal = ir!({"kind": "revealUntil", "count": most, "stop": where_});
                self.bind(
                    text(effect, "bind"),
                    ir!({"reveal": reveal, "zone": effect.get("zone")}),
                );
            }
            "bind" => {
                let (value, id) = (effect.get("value"), text(effect, "id"));
                match value.kind() {
                    "libraryTopCards" => {
                        // Look at / reveal the top N (Mulch, Winding Way): what is taken depends on the library.
                        let seen = value.get("count");
                        self.bind(
                            id,
                            ir!({"zone": value.get("zone"), "count": seen, "look": seen}),
                        );
                        self.emit(
                            "reads",
                            Res(me, "library"),
                            Ability,
                            path,
                            x! {"expression": "libraryTopCards", "quantity": seen},
                        );
                    }
                    "powerOf" => {
                        self.values.insert(id, value.clone());
                    }
                    // ("its controller", named before it leaves)
                    "controllerOf" | "ownerOf" if value.get("object").kind() == "chosenTarget" => {
                        self.players.insert(id, value.clone());
                    }
                    _ => {
                        if let Some(bound) = self.bound(value) {
                            self.bind(id, bound);
                        }
                    }
                }
            }
            "chooseOption" => {
                let options = effect
                    .get("options")
                    .items()
                    .iter()
                    .map(|o| o.py_str().into())
                    .collect();
                self.options.insert(text(effect, "id"), options);
            }
            "choosePermanents" => {
                let candidates = effect.get("candidates");
                let zone = ir!({"kind": "battlefield", "player": candidates.get("controller")});
                self.bind(text(effect, "id"), ir!({
                    "zone": zone, "where": candidates.get("where"), "count": effect.get("maximum"), "chosen": true
                }));
            }
            "installCreatedTrigger" => {
                // A triggered ability the effect creates for a while (CR 603.7): its effects are walked under its own
                // event, which names the card or permanent they act on.
                let event = effect.get("event");
                let event = if event.truthy() {
                    event.clone()
                } else {
                    Ir::empty()
                };
                let outer = std::mem::replace(&mut self.event, event);
                self.effects(effect.get("effects"), &format!("{path}.effects"), optional);
                self.event = outer;
            }
            "optionalPayCostPerformEffects" => {
                if effect.get("cost").is_map() {
                    self.cost(effect.get("cost"), &format!("{path}.cost"));
                }
                self.effects(effect.get("effects"), &format!("{path}.effects"), true);
            }
            "performAction" => {
                // "Do X. If you do, Y" (Dark Depths: sacrifice it, then create Marit Lage).
                if effect.get("action").is_map() {
                    self.effect(effect.get("action"), &format!("{path}.action"), optional);
                }
                self.effects(
                    effect.get("onPerformed"),
                    &format!("{path}.onPerformed"),
                    optional,
                );
            }
            "grantAdditionalLandPlays" => self.land_plays(count, path, false),
            // A player's counters (poison: Vraska's Fall) go to that player, often the opponent.
            "addPlayerCounters" => {
                for s in self.sides(effect.get("player")) {
                    self.emit(
                        "produces",
                        Ability,
                        Res(s, "counters"),
                        path,
                        x! {"counter": effect.get("counter"), "quantity": counted(count)},
                    );
                }
            }
            "removeCounters" | "proliferate" => {
                let (edge, from, to) = if kind == "removeCounters" {
                    ("consumes", Res(me, "counters"), Ability)
                } else {
                    ("produces", Ability, Res(me, "counters"))
                };
                let own = yes(effect.get("permanent").kind() == "self");
                self.emit(edge, from, to, path, x!{"counter": effect.get("counter"), "selfTarget": own, "quantity": counted(count)});
            }
            "becomeCopyOfPermanent" | "copyEnteringPermanent" => {
                // A permanent that becomes a copy does not enter: entering replacements (counters) skip it.
                let entering = kind == "copyEnteringPermanent";
                let copied = if entering {
                    Ir::Null
                } else {
                    self.binding(effect.get("copy"), "id")
                };
                let mut filter = copied.get("where").clone();
                for rule in self.definition.get("rules").items() {
                    for decision in rule.get("decisions").items() {
                        if decision.get("id") == effect.get("decisionId") {
                            filter = decision.get("where").clone();
                        }
                    }
                }
                self.emit(
                    "copies",
                    Ability,
                    Res(me, battlefield_resource(&filter)),
                    path,
                    // (the zone of a copied card that is not in play: "a copy of target permanent card in your graveyard")
                    x! {"entering": entering, "filter": filter, "zone": copied.get("zone")},
                );
            }
            "untapPermanent" | "untapPermanents" => self.emit(
                "produces",
                Ability,
                Res(me, "mana"),
                path,
                x! {"effect": kind},
            ),
            "tapPermanent" => {
                let aimed = effect.get("permanent").or(effect.get("object"));
                let bound = (aimed.kind() == "decisionResult").then(|| self.bound(aimed));
                let chosen = bound
                    .flatten()
                    .filter(Ir::truthy)
                    .unwrap_or_else(|| self.binding(aimed, "id"));
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, "permanents"),
                    path,
                    x! {"effect": kind, "filter": chosen.get("where")},
                );
            }
            "becomeCreature" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "creatures"),
                    path,
                    x! {"power": effect.get("basePower")},
                );
            }
            // the spell that fired the trigger, exiled with time counters: its cast does it (`spells_set_aside`)
            "installDelayedSpellCastTrigger" if copies_next(effect).is_some() => {} // (`next_spells_copied`)
            "suspendStackItem" if in_set_aside(&self.definition, path) => {}
            "copyStackItem" | "copyResolvingStackObject" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "stack"),
                    path,
                    x! {"effect": kind},
                );
            }
            // The permanent turns into its other face: the back face's stats are not in the IR, only the change is recorded.
            "transformPermanent" => {
                let own = yes(effect.get("object").kind() == "self");
                self.emit(
                    "affects",
                    Ability,
                    Res(me, "permanents"),
                    path,
                    x! {"effect": kind, "selfTarget": own},
                );
            }
            // A land or artifact that becomes a creature (Mutavault): a body of that power.
            "setBasePowerToughness" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "creatures"),
                    path,
                    x! {"power": effect.get("power"), "untilEndOfTurn": temporary, "effect": kind},
                );
            }
            "winGame" | "grantExtraTurn" => {
                let resource = if kind == "winGame" { "win" } else { "turns" };
                for s in self.sides(effect.get("player")) {
                    self.emit(
                        "produces",
                        Ability,
                        Res(s, resource),
                        path,
                        x! {"effect": kind},
                    );
                }
            }
            "dealDividedDamage" => {
                // Damage split among targets (Fury): the targets' kinds from the declaration.
                let target = self.binding(effect, "targetsDecisionId");
                let filter = target.get("where");
                let name = if target.get("targets").text() == "permanents" {
                    battlefield_resource(filter)
                } else {
                    "creatures"
                };
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, name),
                    path,
                    x! {"effect": "dealDamage", "filter": filter, "divided": true},
                );
            }
            // Tuck (Vanish from Sight), blank (Merfolk Trickster) or steal (Threaten) a permanent.
            "putPermanentOnOwnerLibrary" | "installLoseAllAbilities" | "gainControlPermanent" => {
                let target = if kind == "gainControlPermanent" {
                    self.binding(effect.get("permanent"), "id")
                } else {
                    aimed_at(self)
                };
                let filter = target.get("where");
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, battlefield_resource(filter)),
                    path,
                    x! {"effect": kind, "filter": filter, "temporary": temporary},
                );
            }
            // "As this enters, discard any number of <filter> cards" (Indominus Rex)
            "discardEntryChoices" => {
                let quantity =
                    ir!({"kind": "decisionResult", "decisionId": effect.get("decisionId")});
                self.emit(
                    "moves",
                    Res(me, "hand"),
                    Res(me, "graveyard"),
                    path,
                    x! {"via": self.ability, "quantity": quantity, "optional": true},
                );
            }
            "grantPermission" if effect.get("action").kind() == "cast" => {
                // Cast a chosen card from where it is (Emry: an artifact card from the graveyard).
                let source = self
                    .bound(effect.get("action").get("card"))
                    .unwrap_or_default();
                let (zone, filter) = (source.get("zone"), source.get("where"));
                let mut origins = self.zone_resources(zone, filter);
                if zone.kind() == "exile" && effect.get("player").kind() == "ownerOf" {
                    // The owner of the permanent just exiled may cast it again (Airbender Ascension).
                    for s in [foe, me] {
                        self.emit(
                            "affects",
                            Ability,
                            Res(s, battlefield_resource(filter)),
                            path,
                            x! {"effect": "castFromExile", "filter": filter},
                        );
                    }
                    origins.clear();
                } else if origins.is_empty() {
                    self.missing("grantPermission:cast", path);
                }
                for origin in origins {
                    self.emit("moves", Id(origin), Res(me, "stack"), path,
                        x!{"via": self.ability, "quantity": one(), "filter": filter, "optional": &opt});
                }
            }
            "castAnyNumber" => {
                let from = effect.get("sourceZone");
                let from = if from.truthy() {
                    from.py_str()
                } else {
                    "hand".into()
                };
                let zone = ir!({"kind": from, "player": effect.get("player")});
                for origin in self.zone_resources(&zone, where_) {
                    self.emit("moves", Id(origin), Res(me, "stack"), path, x!{
                        "via": self.ability, "quantity": effect.get("maximum"), "filter": effect.get("spellWhere"),
                        "free": yes(effect.get("withoutPayingManaCost").truthy()), "optional": &opt,
                    });
                }
            }
            "installOneShotModifier" => {
                let applied = effect.get("apply");
                let first = if applied.is_list() {
                    applied.items().iter().find(|a| a.is_map()).unwrap_or(&NULL)
                } else {
                    applied
                };
                let modifier = first.get("modifier");
                if modifier.kind() == "cantBeCountered" {
                    let spells = spells();
                    self.protection(
                        "cantBeCountered",
                        effect.get("match").get("where").or(&spells),
                        path,
                        "stack",
                    );
                } else {
                    self.missing(
                        &format!("installOneShotModifier:{}", modifier.get("kind").py_str()),
                        path,
                    );
                }
            }
            "installTemporaryStaticModifiers" => {
                for (m, modifier) in effect.get("modifiers").items().iter().enumerate() {
                    self.modifier(modifier, &format!("{path}.modifiers[{m}]"));
                }
            }
            "preventDamage" => self.emit(
                "protects",
                Ability,
                Res(me, "life"),
                path,
                x! {"protection": kind},
            ),
            "makesTrigger" => {} // an ability of its own (`reflexes_apart`)
            "createReflexiveTrigger" => {
                self.effects(
                    effect.get("ability").get("effects"),
                    &format!("{path}.ability.effects"),
                    optional,
                );
            }
            "moveTriggeringCard" if effect.get("to").text() == "battlefield" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "permanents"),
                    path,
                    x! {"effect": kind, "optional": &opt},
                );
            }
            "grantPermission" if effect.get("action").kind() == "play" => {
                // Play the cards looked at (impulse draw): the bound cards of the library become playable.
                let looked = self
                    .bound(effect.get("action").get("card"))
                    .unwrap_or_default();
                let seen = looked.get("count");
                let amount = if seen.kind() == "integer" {
                    seen.clone()
                } else {
                    one()
                };
                self.emit(
                    "consumes",
                    Res(me, "library"),
                    Ability,
                    path,
                    x! {"quantity": &amount},
                );
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "hand"),
                    path,
                    x! {"quantity": amount, "impulse": true, "optional": &opt},
                );
            }
            "grantAbility" => {} // a granted keyword or ability changes no resource
            "chooseCards" => {
                let raw = effect.get("from").or(effect.get("candidates"));
                let source = self.bound(raw).unwrap_or_else(Ir::empty);
                let mut count = count
                    .or(effect.get("maximum"))
                    .or(source.get("count"))
                    .clone();
                if matches!(count, Ir::Int(_) | Ir::Bool(_)) {
                    count = ir!({"kind": "integer", "value": count});
                }
                // Picking any matching card of a zone (a search, a hand choice) versus picking among cards already
                // looked at (surveil, Brainstorm).
                let chosen = if matches!(raw.kind(), "cards" | "cardsInZone") {
                    true.into()
                } else {
                    source.get("chosen").clone()
                };
                let mut binding = source.with("count", count.clone()).with("chosen", chosen);
                if source.has("look") {
                    // Picking among the cards looked at (Malevolent Rumble: a permanent card).
                    let any = ir!({"kind": "any"});
                    binding = binding
                        .with("take", where_.or(&any).clone())
                        .with("takeCount", count);
                }
                self.bind(text(effect, "id"), binding);
            }
            "chooseOrder" => {
                if let Some(bound) = self.bound(effect.get("objects")) {
                    self.bind(text(effect, "id"), bound);
                }
            }
            "lookAtTopCards" => {
                self.bind(
                    text(effect, "bind"),
                    ir!({"zone": effect.get("zone"), "count": count}),
                );
                self.emit(
                    "reads",
                    Res(me, "library"),
                    Ability,
                    path,
                    x! {"expression": "lookAtTopCards", "quantity": count},
                );
            }
            "moveCards" => self.move_(effect, path, &opt),
            "discardHand" => {
                for s in self.sides(effect.get("player")) {
                    self.emit(
                        "moves",
                        Res(s, "hand"),
                        Res(s, "graveyard"),
                        path,
                        x! {"via": self.ability, "quantity": all_hand(), "optional": &opt},
                    );
                }
            }
            "discardCards" => {
                for s in self.sides(effect.get("player")) {
                    if s == me {
                        self.emit(
                            "moves",
                            Res(s, "hand"),
                            Res(s, "graveyard"),
                            path,
                            x! {"via": self.ability, "quantity": count},
                        );
                    } else {
                        self.emit(
                            "targets",
                            Ability,
                            Res(s, "hand"),
                            path,
                            x! {"quantity": count, "effect": "discardCards"},
                        );
                    }
                }
            }
            "createTokens" => {
                let token = effect.get("token");
                let is = |card_type: &str| {
                    if token.kind() == "namedToken" {
                        // a predefined token (Clue, Treasure, ...): its types are the Engine's definition's
                        game_piece(text(token, "name"))
                            .is_some_and(|piece| piece.get("typeLine").text().contains(card_type))
                    } else {
                        token.get("types").items().iter().any(|t| *t == card_type)
                    }
                };
                let name = if is("Creature") {
                    "creatures"
                } else if is("Artifact") {
                    "artifacts"
                } else {
                    "permanents"
                };
                for s in self.sides(effect.get("controller")) {
                    self.emit("produces", Ability, Res(s, name), path, x!{
                        "quantity": effect.get("quantity"), "power": token.get("power"), "token": true, "optional": &opt,
                        "tokenName": token.get("name"),
                    });
                }
            }
            "addMana" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "mana"),
                    path,
                    x! {"quantity": mana_amount(effect)},
                );
                let restriction = effect.get("spendRestriction");
                if restriction.get("cantBeCountered").truthy() {
                    // Mana that makes the spell it pays for uncounterable (Boseiju, Who Shelters All).
                    self.protection(
                        "cantBeCountered",
                        restriction.get("cantBeCounteredSpells"),
                        path,
                        "stack",
                    );
                }
            }
            "dealDamage" => self.damage(effect, path),
            "sacrificePermanents"
                if effect.get("player").kind() == "controllerOf"
                    && effect.get("player").get("object").kind() == "self" =>
            {
                // Its controller sacrifices its own permanents (Voice of Victory's tokens at the end step).
                let own = self.bound(effect.get("objects")).unwrap_or_default();
                let passing = yes(effect.get("objects").kind() == "boundObjects");
                self.emit(
                    "consumes",
                    Res(me, battlefield_resource(own.get("where"))),
                    Ability,
                    path,
                    x! {"effect": kind, "temporary": passing},
                );
            }
            "destroyPermanent"
            | "exilePermanent"
            | "returnToOwnersHand"
            | "suspendPermanent"
            | "sacrificePermanents" => {
                // exiled with time counters (CR 702.62): an exile, and where the card waits (`exiled_with_time`)
                let time = effect.get("timeCounters");
                let kind = if kind == "suspendPermanent" {
                    if counters_of(time).is_none() {
                        self.missing(kind, path);
                    }
                    "exilePermanent"
                } else {
                    kind
                };
                let aimed = effect.get("permanent").or(effect.get("object"));
                let chosen = if aimed.kind() == "decisionResult" {
                    self.bound(aimed)
                } else {
                    None
                };
                let chosen = chosen
                    .filter(Ir::truthy)
                    .unwrap_or_else(|| self.binding(aimed, "id"));
                let filter = chosen.get("where");
                if effect.get("bind").truthy() && kind == "exilePermanent" {
                    // The exiled permanent may come back (a blink: Eldrazi Confluence, Ephemerate).
                    let zone = ir!({"kind": "exile"});
                    self.bind(
                        text(effect, "bind"),
                        ir!({"zone": zone, "where": filter, "count": one()}),
                    );
                }
                let owners = if chosen.get("chosen").truthy() {
                    chosen.get("zone").get("player")
                } else {
                    &NULL
                };
                let sides = if owners.truthy() {
                    self.sides(owners)
                } else if chosen.truthy() {
                    vec![foe, me]
                } else {
                    vec![foe]
                };
                for s in sides {
                    let mut said = x! {"effect": kind, "filter": filter};
                    if time.truthy() {
                        said.push(("timeCounters", time.clone()));
                    }
                    self.emit(
                        "targets",
                        Ability,
                        Res(s, battlefield_resource(filter)),
                        path,
                        said,
                    );
                }
            }
            // An answer to a spell: countered, or redirected (Misdirection).
            "counterSpell"
            | "counterStackObject"
            | "counterStackObjectUnlessPays"
            | "changeTargets" => {
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, "stack"),
                    path,
                    x! {"effect": kind},
                );
            }
            "exileTargetCards" => {
                for resource in self.zone_resources(&ir!({"kind": "anyGraveyard"}), &NULL) {
                    self.emit("targets", Ability, Id(resource), path, x! {"effect": kind});
                }
            }
            "gainLife" => self.emit(
                "produces",
                Ability,
                Res(me, "life"),
                path,
                x! {"quantity": effect.get("amount")},
            ),
            "loseLife" => {
                // "each opponent (who ...) loses": the player bound by `forEachPlayer`, its filter kept
                let performer = effect.get("performer");
                let each = if performer.kind() == "boundValue" {
                    self.players.get(&text(performer, "id"))
                } else {
                    None
                };
                let each = each.filter(|e| !e.is_null());
                let loser = if each.is_some() {
                    performer
                } else {
                    effect.get("player")
                };
                let mut extra = x! {"quantity": effect.get("amount")};
                if let Some(each) =
                    each.filter(|e| e.kind() == "filterPlayers" && e.get("where").truthy())
                {
                    extra.push(("playerWhere", each.get("where").clone()));
                }
                if self.event_controlled(loser) {
                    extra.push(("eventController", true.into()));
                }
                for s in self.sides(loser) {
                    if s == me {
                        self.emit("consumes", Res(s, "life"), Ability, path, extra.clone());
                    } else {
                        self.emit("targets", Ability, Res(s, "life"), path, extra.clone());
                    }
                }
            }
            "mill" => {
                for s in self.sides(effect.get("player")) {
                    self.emit(
                        "moves",
                        Res(s, "library"),
                        Res(s, "graveyard"),
                        path,
                        x! {"via": self.ability, "quantity": count},
                    );
                    if effect.get("bind").truthy() && s == me {
                        // The milled cards, for a pick among them (Barrowgoyf, Leyline Dowser).
                        let zone = ir!({"kind": "graveyard", "player": effect.get("player")});
                        self.bind(
                            text(effect, "bind"),
                            ir!({"zone": zone, "where": Ir::Null, "count": count}),
                        );
                    }
                }
            }
            "exileFromTopUntil" => {
                // Exile from the top until a matching card (the Hidden lands, discover, cascade-likes): the found card
                // is bound for a cast or a move to hand.
                let stop = effect.get("stopWhere");
                let quantity = ir!({"kind": "untilFound", "where": stop});
                for s in self.sides(effect.get("zone").get("player")) {
                    self.emit(
                        "moves",
                        Res(s, "library"),
                        Res(s, "exile"),
                        path,
                        x! {"via": self.ability, "quantity": &quantity, "optional": &opt},
                    );
                }
                let zone = ir!({"kind": "exile"});
                if effect.get("stopCardBind").truthy() {
                    self.bind(
                        text(effect, "stopCardBind"),
                        ir!({"zone": &zone, "where": stop, "count": one()}),
                    );
                }
                if effect.get("bind").truthy() {
                    self.bind(
                        text(effect, "bind"),
                        ir!({"zone": zone, "where": Ir::Null, "count": Ir::Null}),
                    );
                }
            }
            "castOneCard" => {
                // Cast one of the bound cards (the found card), free unless normal costs apply.
                let from = effect.get("sourceZone");
                let from = if from.truthy() {
                    from.py_str()
                } else {
                    "exile".into()
                };
                let source = self
                    .bound(effect.get("cards"))
                    .filter(Ir::truthy)
                    .unwrap_or_else(|| ir!({"zone": ir!({"kind": from})}));
                let exile = ir!({"kind": "exile"});
                let mut origins =
                    self.zone_resources(source.get("zone").or(&exile), source.get("where"));
                if origins.is_empty() {
                    origins.push(self.b.resource(me, "exile"));
                }
                for origin in origins {
                    self.emit("moves", Id(origin), Res(me, "stack"), path, x!{
                        "via": self.ability, "quantity": one(), "filter": effect.get("spellWhere").or(source.get("where")),
                        "free": yes(*effect.get("normalCostsApply") == Ir::Bool(false)),
                        "optional": yes(effect.get("optional").truthy() || optional),
                    });
                }
            }
            // Shuffle the bound cards into their owners' libraries (Stream of Thought, Shape Anew).
            "shuffleLibrariesHolding" => {
                let to = ir!({"kind": "library", "player": own_controller()});
                self.move_(&ir!({"cards": effect.get("cards"), "to": to}), path, &opt);
            }
            // The monarch draws a card each end step until a creature hits them.
            "becomeMonarch" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "hand"),
                    path,
                    x! {"quantity": one(), "perTurn": true, "effect": kind},
                );
            }
            // The initiative ventures into the Undercity each upkeep: value each turn while kept.
            "takeInitiative" => {
                self.emit(
                    "produces",
                    Ability,
                    Res(me, "permanents"),
                    path,
                    x! {"perTurn": true, "effect": kind},
                );
            }
            // "it loses 'enchant creature card in a graveyard'": the Aura is on that card already (CR 303.4)
            "removeAbility"
                if effect.get("object").kind() == "self"
                    && effect.get("ability").get("ability").kind() == "enchant" => {}
            // attackers weakened until my next turn (`Builder::lasting_statics`)
            "installDelayedTriggeredAbility"
                if crate::cards::readers::weakens_attackers(effect).is_some() => {}
            "createEmblem" => {
                // An emblem's abilities are permanent static rules for its owner.
                for (a, ability) in effect
                    .get("abilities")
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| a.is_map())
                {
                    for (m, modifier) in ability.get("modifiers").items().iter().enumerate() {
                        self.modifier(modifier, &format!("{path}.abilities[{a}].modifiers[{m}]"));
                    }
                    self.effects(
                        ability.get("effects"),
                        &format!("{path}.abilities[{a}].effects"),
                        false,
                    );
                }
            }
            // End the turn (Sundial, Time Stop): what is on the stack is exiled, triggers fizzle.
            "endTurn" => self.emit(
                "affects",
                Ability,
                Res(foe, "stack"),
                path,
                x! {"effect": kind},
            ),
            "installUntapRestriction" | "phaseOutPermanent" => {
                let target = aimed_at(self);
                let filter = target.get("where");
                let name = battlefield_resource(filter);
                if kind == "phaseOutPermanent" {
                    // Phase out a permanent (Talon Gates): out of reach of answers until my next turn.
                    self.emit(
                        "protects",
                        Ability,
                        Res(me, name),
                        path,
                        x! {"protection": kind},
                    );
                } else {
                    // Keep a permanent tapped (Ice Floe): a lock on an opponent's attacker.
                    self.emit(
                        "targets",
                        Ability,
                        Res(foe, name),
                        path,
                        x! {"effect": kind, "filter": filter},
                    );
                }
            }
            "moveAbilitySourceToBattlefield" => {
                // Ninjutsu-likes: the card goes from where it is (hand) onto the battlefield.
                let from = effect.get("from");
                let from = if from.truthy() && ZONES.contains(&from.text()) {
                    from.text()
                } else {
                    "hand"
                };
                self.emit("moves", Res(me, from), Res(me, "creatures"), path,
                    x!{"via": self.ability, "quantity": one(), "tapped": yes(effect.get("tapped").truthy())});
            }
            "payCost" if effect.get("cost").is_map() => {
                self.cost(effect.get("cost"), &format!("{path}.cost"))
            }
            // The target can't cast spells (Orim's Chant) or activate abilities this turn.
            "restrictPlayerActions" => {
                let resource = if effect.get("castSpells").truthy() {
                    "stack"
                } else {
                    "permanents"
                };
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, resource),
                    path,
                    x! {"effect": kind, "temporary": temporary},
                );
            }
            // Remove every counter from a permanent (Vampire Hexmage): turns on a counter gate (Dark Depths) or kills a
            // planeswalker.
            "removeAllCounters" => {
                self.emit(
                    "consumes",
                    Res(me, "counters"),
                    Ability,
                    path,
                    x! {"effect": kind, "counter": "any"},
                );
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, "permanents"),
                    path,
                    x! {"effect": kind},
                );
            }
            "installGraveyardDestinationReplacement" => {
                self.modifier(effect.get("replacement"), &format!("{path}.replacement"));
            }
            // Fight (Polukranos), shrink by switching (Twisted Image), strip protection (Shadowspear).
            "fightPermanents" | "switchPowerToughness" | "removeKeywordsFromPermanents" => {
                self.emit(
                    "targets",
                    Ability,
                    Res(foe, "creatures"),
                    path,
                    x! {"effect": kind, "temporary": temporary},
                );
            }
            "lookAtHand" => self.emit(
                "reads",
                Res(foe, "hand"),
                Ability,
                path,
                x! {"expression": kind},
            ),
            // Protection from everything (The One Ring): no damage, no targets until my next turn.
            "grantPlayerProtection" => {
                let from = effect.get("from").items();
                let everything = from.len() == 1
                    && from[0] == "everything"
                    && effect.get("duration").kind() == "untilNextTurn";
                self.emit(
                    "protects",
                    Ability,
                    Res(me, "life"),
                    path,
                    x! {"protection": kind, "everything": yes(everything)},
                );
            }
            // Hexproof for a player (Veil of Summer).
            "grantPlayerKeyword" => {
                let keyword = effect.get("keyword");
                let keyword = if keyword.truthy() {
                    keyword.py_str()
                } else {
                    kind.into()
                };
                self.emit(
                    "protects",
                    Ability,
                    Res(me, "life"),
                    path,
                    x! {"protection": keyword},
                );
            }
            "putCounters" => self.emit(
                "produces",
                Ability,
                Res(me, "counters"),
                path,
                x! {"quantity": count},
            ),
            // a pump: more power on a creature (no new body), for the turn when it has a duration
            "modifyPowerToughness" => {
                self.emit("produces", Ability, Res(me, "creatures"), path,
                    x!{"quantity": effect.get("power"), "effect": kind, "untilEndOfTurn": temporary});
            }
            "sacrificePermanent" => {
                self.emit("consumes", Res(me, "permanents"), Ability, path, vec![])
            }
            // What an effect puts back is another kind of permanent (Enduring Innocence returns as an enchantment, no
            // creature): its cards keep their abilities, not their body.
            "setCardTypes" => {
                let types = Ir::list(effect.get("cardTypes").items().iter().cloned());
                self.emit(
                    "affects",
                    Ability,
                    Res(me, "permanents"),
                    path,
                    x! {"effect": kind, "cardTypes": types},
                );
            }
            // "That land becomes an Island in addition to its other types" (CR 305.7): the mana it can now make is not read
            "modifySubtypeSet" if effect.get("subtypeClass").text() == "land" => {
                self.missing(kind, path)
            }
            _ if STRUCTURAL.contains(&kind) => {}
            _ => self.missing(kind, path),
        }
        for key in ["count", "amount", "quantity", "maximum"] {
            if effect.get(key).is_map() {
                self.reads(effect.get(key), &format!("{path}.{key}"), None);
            }
        }
    }

    pub fn damage(&mut self, effect: &Ir, path: &str) {
        let (me, foe) = (self.side, self.foe());
        let (recipient, dealt) = (effect.get("recipient"), effect.get("amount"));
        let (mut amount, mut power_of) = self.scaled(dealt);
        if amount.kind() == "boundValue"
            && let Some(value) = self.values.get(&text(&amount, "id"))
        {
            amount = value.clone();
        }
        if amount.kind() == "powerOf" {
            let source = amount.get("object");
            let bound = self.binding(source, "id");
            let controller = bound.get("controller");
            if source.kind() == "triggeringPermanent" {
                power_of = Some("triggering".into()); // a creature of yours that died (Stalking Vengeance)
            } else if source.kind() == "self" {
                power_of = Some("self".into()); // its own power as it dies (Heartfire Hero, Cacophony Scamp)
            } else if controller.truthy() && self.sides(controller) == [me] {
                power_of = Some("ownCreature".into()); // fling one of yours (Self-Destruct)
            }
        }
        let quantity = if amount.truthy() { amount } else { Ir::Null };
        let aimed = if recipient.kind() == "controllerOf" {
            recipient.get("object")
        } else {
            &NULL
        };
        let measured = dealt.get("object");
        if aimed.kind() == "chosenTarget"
            && dealt.kind() == "powerOf"
            && measured.kind() == "chosenTarget"
            && measured.get("id") == aimed.get("id")
        {
            // a target creature deals damage equal to its power to its controller (`damageByPower`): an edge to the
            // creatures it may be, the net weighs it with the chosen kind's power
            let bound = self.binding(aimed, "id");
            let controller = bound.get("controller");
            for s in if controller.truthy() {
                self.sides(controller)
            } else {
                vec![foe, me]
            } {
                self.emit(
                    "targets",
                    Ability,
                    Res(s, "creatures"),
                    path,
                    x! {"effect": "damageByPower"},
                );
            }
            return;
        }
        if matches!(
            recipient.kind(),
            "boundValue" | "controllerOf" | "opponentsOf" | "eachPlayer" | "triggeringPlayer"
        ) {
            let either = yes(self.event_controlled(recipient));
            for s in self.sides(recipient) {
                let mut extra = x! {"quantity": &quantity};
                if s != me {
                    extra.extend(x! {"effect": "dealDamage", "powerOf": power_of});
                }
                if either.truthy() {
                    extra.push(("eventController", either.clone()));
                }
                if s == me {
                    self.emit("consumes", Res(s, "life"), Ability, path, extra);
                } else {
                    self.emit("targets", Ability, Res(s, "life"), path, extra);
                }
            }
            return;
        }
        if recipient.kind() == "eachPermanent" {
            // damage to each permanent of a filter (a sweep): permanents, never a player's life. Each creature of a
            // filter, with no controller named: an edge to each side's creatures, with the filter (`dealDamageEach`)
            let where_ = recipient.get("where");
            let creatures = where_
                .walk()
                .iter()
                .any(|n| n.kind() == "cardTypeContains" && n.get("value").text() == "Creature");
            if !creatures
                || recipient.get("controller").truthy()
                || recipient.get("excludeSource").truthy()
            {
                return self.missing("dealDamage:eachPermanent", path);
            }
            // a player named ("each creature target opponent controls"): that player's only
            let player = recipient.get("player");
            for s in if player.is_map() {
                self.sides(player)
            } else {
                self.both()
            } {
                self.emit(
                    "targets",
                    Ability,
                    Res(s, "creatures"),
                    path,
                    x! {"quantity": &quantity, "effect": "dealDamageEach", "filter": where_},
                );
            }
            return;
        }
        let target = self.binding(recipient, "id");
        let candidates = target.get("targets");
        fn table(kind: &str) -> Option<&'static [&'static str]> {
            Some(match kind {
                "anyTarget" => &["life", "creatures"],
                "players" | "opponents" => &["life"],
                "creatures" | "permanents" => &["creatures"],
                _ => return None,
            })
        }
        let part_resources = |kind: &str, where_: &Ir| -> &'static [&'static str] {
            // permanents a filter keeps to planeswalkers or battles: no creature among them, so no creature edge
            let types = types_in(where_);
            if kind == "permanents"
                && !types.is_empty()
                && types
                    .iter()
                    .all(|t| matches!(t.as_str(), "Planeswalker" | "Battle"))
            {
                return &[];
            }
            table(kind).unwrap_or(&[])
        };
        let mut resources: Vec<&str> = if candidates.text() == "union" {
            let parts = target.get("sets").items().iter().filter(|p| p.is_map());
            parts
                .flat_map(|p| part_resources(p.kind(), p.get("where")).iter().copied())
                .collect()
        } else if table(candidates.text()).is_some() {
            part_resources(candidates.text(), target.get("where")).to_vec()
        } else if recipient.kind() != "chosenTarget" {
            vec!["life"]
        } else {
            vec![]
        };
        if candidates.text() == "union" {
            resources.sort_unstable();
            resources.dedup();
        }
        if resources.is_empty() {
            self.missing(&format!("dealDamage:{}", candidates.py_str()), path);
        }
        for name in resources {
            self.emit(
                "targets",
                Ability,
                Res(foe, name),
                path,
                x! {"quantity": &quantity, "effect": "dealDamage", "powerOf": power_of},
            );
        }
    }

    pub fn bound(&self, cards: &Ir) -> Option<Ir> {
        let (zone, where_) = (cards.get("zone"), cards.get("where"));
        match cards.kind() {
            "boundObjects" | "boundObject" => self.bindings.get(&text(cards, "binding")).cloned(),
            "decisionResult" => self.bindings.get(&text(cards, "decisionId")).cloned(),
            "chosenTargets" => self.bindings.get(&text(cards, "id")).cloned(),
            "cardsInZone" => Some(ir!({"zone": zone, "where": where_})),
            // "The top creature card of your graveyard" (Shallow Grave): one of those the filter keeps. The order of a
            // graveyard is not a resource: which one is said (`endOf`), not held.
            "graveyardEndCards" => Some(
                ir!({"zone": zone, "where": where_, "count": cards.get("count"), "endOf": cards.get("end")}),
            ),
            "triggeringCard" => self.event_card(),
            // What this card exiled (Oblivion Ring): it comes back when the card leaves.
            "cardsExiledWithSource" => Some(
                ir!({"zone": ir!({"kind": "exile"}), "where": Ir::Null, "exiledWithSource": true}),
            ),
            // The card itself, from wherever it is (a spell going back to the library, a dredger). An ability activated
            // from the graveyard moves it from there (Blessed Ghoul).
            "self" => {
                let line = self.type_line;
                let buried = line.contains("Instant")
                    || line.contains("Sorcery")
                    || self.zone == "graveyard";
                let zone = ir!({"kind": if buried { "graveyard" } else { "battlefield" }});
                Some(ir!({"zone": zone, "where": Ir::Null, "count": one()}))
            }
            "attachedObject" if cards.get("attachment").kind() == "self" => self.enchanted_card(),
            "setDifference" => self
                .bound(cards.get("left"))
                .map(|left| left.without(&["count"])),
            "union" => {
                let parts: Option<Vec<Ir>> = cards
                    .get("sets")
                    .items()
                    .iter()
                    .filter(|p| p.is_map())
                    .map(|part| self.bound(part))
                    .collect();
                let parts = parts.filter(|p| !p.is_empty())?;
                Some(
                    ir!({"zones": Ir::list(parts.into_iter().filter(Ir::truthy)), "where": Ir::Null}),
                )
            }
            kind @ ("filterObjects" | "cards") => {
                let inner = if kind == "cards" {
                    ir!({"zone": zone})
                } else {
                    self.bound(cards.get("objects"))?
                };
                let kept = where_.or(inner.get("where")).clone();
                Some(inner.with("where", kept))
            }
            _ => None,
        }
    }

    /// The card this Aura is attached to when it enchants a card in a graveyard (Animate Dead): the zone and the filter
    /// are its enchant ability's (CR 303.4a), and it is chosen as the Aura is cast. None for an Aura on a permanent.
    pub fn enchanted_card(&self) -> Option<Ir> {
        let rules = self.definition.get("rules").items();
        rules.iter().map(|r| r.get("ability")).find(|a| {
            a.kind() == "enchant" && matches!(a.get("zone").kind(), "graveyard" | "anyGraveyard")
        }).map(|a| ir!({"zone": a.get("zone"), "where": a.get("where"), "count": one(), "chosen": true}))
    }

    /// The card the trigger's event names (`triggeringCard`): a permanent that died is in its owner's graveyard, one put
    /// into exile is in exile (CR 400.7). One binding per zone the event may put it in; None for another event.
    pub fn event_card(&self) -> Option<Ir> {
        let mut zones: Vec<Ir> = Vec::new();
        for item in self.events() {
            let kind = item.kind();
            let moved = if kind == "eventPattern" {
                item.get("subject").get("object")
            } else {
                &NULL
            };
            let to = match kind {
                "permanentDied" | "attachedPermanentDied" => "graveyard",
                "eventPattern"
                    if item.get("lemma").text() == "move"
                        && matches!(item.get("to").text(), "graveyard" | "exile") =>
                {
                    item.get("to").text()
                }
                _ => continue,
            };
            let player = if kind == "permanentDied" {
                item.get("player")
            } else {
                moved.get("owner")
            };
            let mut zone = ir!({"kind": to});
            if player.is_map() {
                zone = zone.with("player", player.clone());
            }
            zones.push(ir!({"zone": zone, "where": item.get("where").or(moved.get("where"))}));
        }
        match &zones[..] {
            [] => None,
            [only] => Some(only.with("count", one()).with("eventCard", true)),
            _ => Some(ir!({"zones": zones, "where": Ir::Null, "count": one(), "eventCard": true})),
        }
    }

    /// A card its controller finds in their library and puts on top of it (Personal Tutor): the one move within a zone
    /// that changes something, the next draw.
    pub fn searched_to_top(&mut self, origin: Sym, to: &Ir, source: &Ir) -> bool {
        let library = self.b.resource(self.side, "library");
        let index = self.index.and_then(|i| usize::try_from(i).ok());
        let rule = index.and_then(|i| self.definition.get("rules").items().get(i));
        origin == library
            && to.get("position").text() == "top"
            && source.get("chosen").truthy()
            && rule.is_some_and(|r| r.json(false).contains("recordLibrarySearch"))
    }

    /// "Each player returns a creature card from their graveyard": a `chooseCards` and a `moveCards` that the player
    /// bound by `forEachPlayer` performs. Walked once as mine (`effects`), then once more as the opponent's: their
    /// zones, their pick (`chooser`).
    pub fn each_player_picks(&mut self, effect: &Ir, path: &str, optional: bool) {
        let bind = text(effect, "bind");
        let sides = self.sides(effect.get("players"));
        if !sides.contains(&self.foe()) || !sides.contains(&self.side) {
            return;
        }
        let theirs = opponents();
        for (e, inner) in effect.get("effects").items().iter().enumerate() {
            let performer = inner.get("performer");
            if performer.kind() != "boundValue"
                || text(performer, "id") != bind
                || !matches!(inner.kind(), "chooseCards" | "moveCards")
            {
                continue;
            }
            self.chooser = Some(self.foe());
            let mut done = as_player(inner, &theirs);
            if done.get("to").get("player").get("object").kind() == "candidate" {
                let to = done.get("to").with("player", theirs.clone());
                done = done.with("to", to); // (its owner's: that player's own cards)
            }
            self.effect(&done, &format!("{path}.effects[{e}]"), optional);
            self.chooser = None;
        }
    }

    /// `optional`: `Bool(true)` or Null.
    pub fn move_(&mut self, effect: &Ir, path: &str, optional: &Ir) {
        let me = self.side;
        let mut cards = effect.get("cards");
        let mut where_ = Ir::Null;
        if cards.kind() == "filterObjects" {
            where_ = cards.get("where").clone();
            cards = cards.get("objects");
        }
        let to = effect.get("to");
        if turned_down(effect) {
            let via = self.ability;
            self.emit(
                "moves",
                Res(me, "library"),
                Res(me, "creatures"),
                path,
                x! {"via": via, "quantity": cards.get("count"), "optional": optional, "faceDown": true},
            );
            return;
        }
        let source = match self.bound(cards) {
            Some(source) if ZONES.contains(&to.kind()) => source,
            _ => return self.missing(&format!("moveCards:{}", cards.get("kind").py_str()), path),
        };
        if effect.get("bind").truthy() && cards.kind() == "self" {
            // The card moves itself and is named again (Ajani exiles itself, then returns transformed).
            self.bind(
                text(effect, "bind"),
                ir!({"zone": to, "where": Ir::Null, "count": one(), "self": true}),
            );
        }
        if source.get("self").truthy()
            && to.kind() == "battlefield"
            && to.get("faceChange").kind() == "transformFace"
        {
            // It comes back as its other face: a flip (a creature turning into a planeswalker).
            self.emit(
                "produces",
                Ability,
                Res(me, "permanents"),
                path,
                x! {"effect": "transform", "selfTarget": true, "flip": true, "optional": optional},
            );
            return;
        }
        if where_.kind() == "chosenCardType" {
            // "Choose creature or land" (Winding Way): any of the offered types.
            let options = self
                .options
                .get(&text(&where_, "decisionId"))
                .cloned()
                .unwrap_or_default();
            let types = Ir::list(
                options
                    .into_iter()
                    .map(|o| ir!({"kind": "cardTypeContains", "value": o})),
            );
            where_ = ir!({"kind": "or", "operands": types, "chosen": true});
        }
        let filter = where_.or(source.get("where")).clone();
        if source.get("exiledWithSource").truthy() {
            // The exile was temporary: the opponent's permanent returns when this card leaves.
            self.emit(
                "affects",
                Ability,
                Res(self.foe(), "permanents"),
                path,
                x! {"effect": "returnExiledWithSource"},
            );
            return;
        }
        let targets = self.zone_resources(to, &filter);
        if source.has("look") {
            // Top N cards looked at: the matching ones are taken (Mulch), the rest go elsewhere.
            let (look, take) = (source.get("look"), where_.or(source.get("take")));
            let taken = cards.kind() != "setDifference" && !take.is_null();
            for target in targets {
                if taken {
                    let mut quantity = ir!({"kind": "revealTake", "count": look, "take": take});
                    if source.get("takeCount").truthy() {
                        quantity = quantity.with("atMost", source.get("takeCount").clone());
                    }
                    self.emit(
                        "consumes",
                        Res(me, "library"),
                        Ability,
                        path,
                        x! {"quantity": &quantity},
                    );
                    self.emit(
                        "produces",
                        Ability,
                        Id(target),
                        path,
                        x! {"quantity": quantity, "filter": take, "optional": optional},
                    );
                } else {
                    let rest = ir!({"kind": "revealRest", "count": look});
                    self.emit(
                        "moves",
                        Res(me, "library"),
                        Id(target),
                        path,
                        x! {"via": self.ability, "quantity": rest, "optional": optional},
                    );
                }
            }
            return;
        }
        if source.has("reveal") {
            let quantity = source.get("reveal");
            for target in targets {
                self.emit(
                    "consumes",
                    Res(me, "library"),
                    Ability,
                    path,
                    x! {"quantity": quantity},
                );
                self.emit(
                    "produces",
                    Ability,
                    Id(target),
                    path,
                    x! {"quantity": quantity, "optional": optional},
                );
                if target.ends_with(":hand") {
                    let lands = quantity.with("track", land_filter());
                    self.emit(
                        "produces",
                        Ability,
                        Id(target),
                        path,
                        x! {"quantity": lands, "filter": land_filter(), "optional": optional},
                    );
                }
            }
            return;
        }
        let mut origins: Vec<Sym> = Vec::new();
        if source.has("zones") {
            for part in source.get("zones").items() {
                origins.extend(self.zone_resources(part.get("zone"), part.get("where")));
            }
        } else {
            origins = self.zone_resources(source.get("zone"), &filter);
            if source.get("owner").truthy() && source.get("zone").kind() == "anyGraveyard" {
                // cards an owner owns, in any graveyard: that owner's graveyard
                let owners = self.sides(source.get("owner"));
                origins.retain(|o| {
                    o.as_str()
                        .split(':')
                        .nth(1)
                        .is_some_and(|side| owners.iter().any(|s| *s == *side))
                });
            }
        }
        if origins.is_empty() {
            return self.missing("moveCards:zone", path);
        }
        let last = |id: Sym| -> &'static str { id.as_str().rsplit(':').next().unwrap_or("") };
        let all = ir!({"kind": "all", "of": last(origins[0])});
        let quantity = source.get("count").or(&all);
        for origin in origins {
            for &target in &targets {
                if origin == target && !self.searched_to_top(origin, to, &source) {
                    continue;
                }
                let mut extra = x! {
                    "via": self.ability, "quantity": quantity, "filter": &filter, "optional": optional, "chosen": source.get("chosen"),
                    "endOf": source.get("endOf"), "position": to.get("position"), "eventCard": source.get("eventCard"),
                };
                if let Some(chooser) = self.chooser {
                    extra.push(("chooser", chooser.into()));
                }
                self.emit("moves", Id(origin), Id(target), path, extra);
                let own = origin == self.b.resource(me, "graveyard");
                if own && matches!(last(target), "library" | "hand") {
                    // Getting cards back from the graveyard: resilience against discard and counters.
                    self.emit(
                        "recurs",
                        Ability,
                        Id(origin),
                        path,
                        x! {"to": target, "filter": &filter, "position": to.get("position")},
                    );
                }
            }
        }
    }
}

/// `node` with each "controllerOf self" read as `player` (an effect a bound player performs).
pub fn as_player(node: &Ir, player: &Ir) -> Ir {
    match node {
        Ir::Map(_) if node.kind() == "controllerOf" && node.get("object").kind() == "self" => {
            player.clone()
        }
        Ir::Map(entries) => Ir::map(
            entries
                .iter()
                .map(|(key, value)| (*key, as_player(value, player))),
        ),
        Ir::List(items) => Ir::list(items.iter().map(|value| as_player(value, player))),
        _ => node.clone(),
    }
}

pub fn walk_card(builder: &mut GraphBuilder, side: Sym, definition: &Ir) {
    CardWalker::new(builder, side, definition).run();
}
