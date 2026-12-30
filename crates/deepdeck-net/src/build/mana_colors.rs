//! Mana whose colour the ability does not name: of the commanders' colour identity (CR 903.4), of a type that lands in play
//! could produce (CR 106.7), of the colour chosen as the permanent entered (CR 607.2d), of each colour among permanents.
//!
//! `mana_of_colors` writes one move per colour the ability may give; `mana_colors`, once every kind and every mana ability
//! is there, keeps the move of a colour only while a land that could give it is in play, tapped or not.
//!
//! What two players' lands could produce is the smallest set the rule allows. For a type and a player, a land of theirs
//! that gives it by itself is enough. A land that asks what its controller's own lands could produce adds nothing to
//! them. One that asks what the other player's lands could produce adds what those give by themselves, and what it could
//! get back from this player's own lands is there already: one step across the table says everything.

use super::combat_moves::one;
use super::core::{Builder, card_of};
use super::statics::{IN_PLAY, READY};
use super::tools::{none_in, parts, some_in, text_of, who};
use crate::cards::card_fields::symbols;
use crate::cards::cast_profile::{land_color_of, mana_units, subtypes};
use crate::cards::graph::{definition, other};
use crate::cards::readers::{controller_of_self, is_type, land_color, split_faces};
use crate::{Arcs, Guard, Ir, Map, Op, Set, Sym, Transition, constant, ir, least, lin, sym};

const OF_MY_LANDS: &str = "manaTypesLandsYouControlCouldProduce";
const OF_THEIR_LANDS: &str = "manaColorsLandsOpponentsControlCouldProduce";
const OF_COMMANDERS: &str = "chooseCommanderColor";
const OF_PERMANENTS: &str = "eachColorAmongPermanents";
const CHOSEN: &str = "storedColor";
/// The mana whose colours are read here, in a mana ability.
pub const READ_COLORS: [&str; 5] = [
    OF_MY_LANDS,
    OF_THEIR_LANDS,
    OF_COMMANDERS,
    OF_PERMANENTS,
    CHOSEN,
];
/// The name the Engine gives the colour a permanent keeps.
pub const CHOSEN_COLOR: &str = "chosenColor";

const FIVE: [&str; 5] = ["W", "U", "B", "R", "G"];
const FIVE_NAMES: [(&str, &str); 5] = [
    ("W", "White"),
    ("U", "Blue"),
    ("B", "Black"),
    ("R", "Red"),
    ("G", "Green"),
];

/// The statics that change what a land is or makes: what it could produce is not read through them.
const LAND_CHANGES: [&str; 4] = [
    "setLandSubtype",
    "setSubtypes",
    "addAllBasicLandTypes",
    "replaceLandManaType",
];
const COLOR_CHANGES: [&str; 5] = [
    "addColor",
    "addCardColors",
    "setColor",
    "setAllColors",
    "setCardColors",
];

/// One way to use an ability: the mana it adds.
pub struct Colored {
    pub choice: Option<Sym>,
    pub units: Map<Sym, i64>,
    /// For the colour its permanent keeps, the place of the copies that chose it; whether they had chosen already.
    pub kept: Option<(Sym, bool)>,
}
impl Colored {
    fn plain(color: Sym, n: i64) -> Self {
        Self {
            choice: Some(color),
            units: Map::from_iter([(color, n)]),
            kept: None,
        }
    }
}

/// The copies of `name` that chose this colour as they entered; `any`: those that entered in this reading, whose player has
/// not said yet which.
pub fn color_place(side: Sym, name: Sym, color: Sym) -> Sym {
    sym!("dyed:{side}:{name}:{color}")
}

/// Something that is so or not in a position.
#[derive(Clone, PartialEq)]
enum Fact {
    /// This player has a permanent the filter accepts.
    There(Sym, Ir),
    /// This place is marked.
    Marked(Sym),
    /// The condition of a static holds (`LandColors::gates`).
    Holds(usize),
}
/// What must be so together.
type Way = Vec<Fact>;

/// What the lands of each player could produce by themselves.
#[derive(Default)]
struct LandColors {
    ways: Map<(Sym, Sym), Vec<Way>>,
    /// The lands of a player that ask what the other player's could produce.
    asking: Map<Sym, Vec<Sym>>,
    gates: Vec<(Guard, Guard)>,
    /// What is not read of a player's lands.
    unread: Map<Sym, Set<Sym>>,
}

/// The colour identities of the commanders a list marks, together (CR 903.4); None when it marks none, or one whose
/// identity it does not tell.
pub fn commander_colors(deck: &[Ir]) -> Option<Vec<Sym>> {
    let mut colors: Set<Sym> = Set::default();
    let mut found = false;
    for card in deck {
        let body = definition(card);
        let markers = || {
            let rules = body.get("rules").items().iter();
            rules.filter(|r| r.kind() == "rulesMarker")
        };
        let marked = body.get("isCommander").truthy()
            || card.get("isCommander").truthy()
            || card.get("section").text() == "commander"
            || markers().any(|r| r.get("text").text() == "Commander");
        if !marked {
            continue;
        }
        found = true;
        let told = markers()
            .map(|r| r.get("colorIdentity"))
            .chain([body.get("colorIdentity"), card.get("colorIdentity")])
            .find(|identity| identity.is_list())?;
        colors.extend(told.items().iter().map(text_of));
    }
    found.then(|| {
        let kept = FIVE.map(Sym::from).into_iter();
        kept.filter(|c| colors.contains(c)).collect()
    })
}

/// A number of mana that never changes.
fn fixed(amount: &Ir) -> Option<i64> {
    let value = if amount.kind() == "integer" {
        amount.get("value")
    } else {
        amount
    };
    match value {
        Ir::Null => Some(1),
        Ir::Int(n) if *n > 0 => Some(*n),
        _ => None,
    }
}
/// The mana the effects of a rule add, those inside another effect left out.
fn added(rule: &Ir) -> Vec<&Ir> {
    let effects = rule.get("effects").items().iter();
    effects
        .filter(|e| e.kind() == "addMana")
        .map(|e| e.get("mana"))
        .collect()
}
fn adds_mana(rule: &Ir) -> usize {
    let nodes = rule.walk();
    nodes.iter().filter(|n| n.kind() == "addMana").count()
}
/// Has this card a mana ability of this kind?
fn asks(card: &Ir, kind: &str) -> bool {
    let mut rules = card.get("rules").items().iter();
    rules.any(|r| r.kind() == "manaAbility" && added(r).iter().any(|m| m.kind() == kind))
}
/// Has this card a static that does one of these?
fn changes(card: &Ir, kinds: &[&str]) -> bool {
    let rules = card.get("rules").items().iter();
    rules
        .flat_map(|r| r.get("modifiers").items())
        .any(|m| kinds.contains(&m.kind()))
}
/// "Enchanted land has '{T}: Add ...'".
fn gives_enchanted_land_mana(card: &Ir) -> bool {
    let rules = card.get("rules").items();
    let on_land = rules.iter().any(|r| {
        let ability = r.get("ability");
        ability.kind() == "enchant"
            && ability
                .walk()
                .iter()
                .any(|n| n.get("value").text() == "Land")
    });
    on_land
        && rules
            .iter()
            .flat_map(|r| r.get("modifiers").items())
            .any(|m| m.get("ability").kind() == "manaAbility")
}
/// The filter "one of these cards".
fn named(cards: &[Sym]) -> Ir {
    let each = cards
        .iter()
        .map(|card| ir!({"kind": "nameEquals", "value": *card}));
    ir!({"kind": "or", "operands": Ir::list(each)})
}

/// The same alternative with no two ways that hold together: in each, what is so and what is not.
fn apart(ways: &[Way]) -> Vec<Vec<(Fact, bool)>> {
    if ways.iter().any(Vec::is_empty) {
        return vec![vec![]];
    }
    let Some(fact) = ways.iter().min_by_key(|way| way.len()).map(|way| &way[0]) else {
        return vec![];
    };
    let so: Vec<Way> = ways
        .iter()
        .map(|way| way.iter().filter(|f| *f != fact).cloned().collect())
        .collect();
    let not: Vec<Way> = ways
        .iter()
        .filter(|way| !way.contains(fact))
        .cloned()
        .collect();
    let mut out = vec![];
    for (holds, left) in [(true, so), (false, not)] {
        for mut path in apart(&left) {
            path.insert(0, (fact.clone(), holds));
            out.push(path);
        }
    }
    out
}

impl Builder {
    /// The ways to use a mana ability whose colours are read here; None for any other one.
    pub fn mana_of_colors(
        &mut self,
        side: Sym,
        name: Sym,
        rule: &Ir,
        definition: &Ir,
    ) -> Option<Vec<Colored>> {
        let made = added(rule);
        let options = |mana: &Ir| -> Vec<Ir> {
            if mana.kind() == "chooseOne" {
                mana.get("options").items().to_vec()
            } else {
                vec![mana.clone()]
            }
        };
        let read = |mana: &Ir| {
            options(mana)
                .iter()
                .any(|o| READ_COLORS.contains(&o.kind()))
        };
        let nodes = rule.get("effects").walk();
        if !nodes
            .iter()
            .any(|n| n.kind() == "addMana" && read(n.get("mana")))
        {
            return None;
        }
        let mut out: Vec<Colored> = vec![];
        if made.len() != 1 || adds_mana(rule) != 1 {
            self.said("manaColors:several");
            return Some(out);
        }
        for option in options(made[0]) {
            let kind = option.kind();
            let Some(n) = fixed(option.get("amount")) else {
                self.said("manaColors:amount");
                continue;
            };
            match kind {
                OF_COMMANDERS => match self.commander_colors.get(&side).cloned().flatten() {
                    // (no commander, or colourless ones: no mana, CR 903.4f)
                    Some(colors) => out.extend(colors.into_iter().map(|c| Colored::plain(c, n))),
                    None => self.said("manaColors:commander"),
                },
                OF_MY_LANDS | OF_THEIR_LANDS => {
                    let colors = FIVE.into_iter().chain((kind == OF_MY_LANDS).then_some("C"));
                    out.extend(colors.map(|c| Colored::plain(c.into(), n)));
                }
                OF_PERMANENTS => {
                    let player = option.get("player");
                    if n != 1 || !(player.is_null() || controller_of_self(player)) {
                        self.said("manaColors:permanents");
                        continue;
                    }
                    // (`each_color` writes what it makes)
                    out.push(Colored {
                        choice: None,
                        units: Map::from_iter([("C".into(), 1)]),
                        kept: None,
                    });
                }
                CHOSEN => out.extend(self.chosen_ways(side, name, &option, definition, n)),
                _ => {
                    let units = mana_units(&option);
                    match units.first() {
                        Some(color)
                            if units.iter().all(|u| u == color)
                                && (FIVE.contains(&color.as_str()) || *color == *"C") =>
                        {
                            out.push(Colored::plain(*color, units.len() as i64));
                        }
                        _ => self.said("manaColors:options"),
                    }
                }
            }
        }
        Some(out)
    }

    /// "One mana of the chosen color": the colour a copy told as it entered, or the one its player says now for a copy that
    /// entered in this reading (nothing else asks for it before). Copies that chose different colours are not told apart.
    fn chosen_ways(
        &mut self,
        side: Sym,
        name: Sym,
        mana: &Ir,
        definition: &Ir,
        n: i64,
    ) -> Vec<Colored> {
        let decided = mana.get("decisionId");
        let rules = definition.get("rules").items().iter();
        let colors: Vec<Sym> = rules
            .filter(|r| r.kind() == "replacementEffect")
            .flat_map(|r| r.get("decisions").items())
            .find(|d| d.kind() == "chooseColor" && d.get("id") == decided)
            .map_or(vec![], |d| {
                d.get("options").items().iter().map(text_of).collect()
            });
        if decided.text() != CHOSEN_COLOR || colors.is_empty() {
            self.said("manaColors:chosen");
            return vec![];
        }
        let copies = self.counts.get(&side).and_then(|held| held.get(&name));
        if copies.is_some_and(|n| *n > 1) {
            self.said("manaColors:chosen:copies");
        }
        self.rule_place(color_place(side, name, "any".into()), side);
        let mut out = vec![];
        for color in &colors {
            let place = self.rule_place(color_place(side, name, *color), side);
            for already in [true, false] {
                out.push(Colored {
                    kept: Some((place, already)),
                    ..Colored::plain(*color, n)
                });
            }
        }
        self.dyed.insert((side, name), colors);
        out
    }

    /// The move of `mana_ability` for a colour its permanent keeps.
    pub fn of_the_kept_color(
        t: &mut Transition,
        side: Sym,
        name: Sym,
        (place, already): (Sym, bool),
    ) {
        if already {
            t.id = sym!("{}:kept", t.id);
            t.guards.push(some_in(place));
        } else {
            t.id = sym!("{}:choosing", t.id);
            let any = color_place(side, name, "any".into());
            t.guards.push(some_in(any));
            t.inputs.push((any, one()));
            t.outputs.push((place, one()));
        }
    }

    /// The copies of a card one move takes from the battlefield and puts back there: (those that left, those that entered).
    /// The one that is back is a new object (CR 400.7), which `enters` and `leaving` do not see: they compare the
    /// battlefield before and after. A permanent exiled and returned at once is both; one that enters from a graveyard in
    /// place of a sacrificed one of its name has entered, and `leaving` tells the other.
    fn renewed(&self, t: &Transition, side: Sym, name: Sym) -> (f64, f64) {
        let there = |p: Sym| p.on_battlefield() && parts(p).1 == side.as_str();
        let taken = t.inputs.iter().any(|(p, _)| {
            let kind = Sym::from(parts(*p).2);
            let info = self.net.kinds.get(&(side, kind));
            there(*p) && info.map_or(kind, |info| card_of(info, kind)) == name
        });
        let put = |p: Sym| there(p) && parts(p).2 == name.as_str();
        if !taken || !t.outputs.iter().any(|(p, _)| put(*p)) {
            return (0.0, 0.0);
        }
        // (`picks`: the card returned, or two of them, or the card sacrificed and the one that enters)
        let picks = t.told("picks").text();
        let first = f64::from(u8::from(picks.starts_with(&format!("{name}+"))));
        let second = f64::from(u8::from(picks.ends_with(&format!("+{name}"))));
        match t.told("effect").text() {
            "exilePermanent" if picks == name.as_str() => (1.0, 1.0),
            "exilePermanent" => (first + second, first + second),
            "sacrificePermanent" => (0.0, second),
            _ => (0.0, 0.0),
        }
    }

    /// A permanent that keeps a colour enters with its choice to make, and leaves with it: one that comes back chooses
    /// again (CR 400.7). Run once the moves that put permanents into play, and those that take them away, are all there.
    pub fn colors_kept(&mut self) {
        if self.dyed.is_empty() {
            return;
        }
        let dyed = self.dyed.clone();
        for id in self.net.transitions.ids() {
            let mut more: Arcs = vec![];
            if let Some(t) = self.net.transitions.listed(id) {
                let any = Sym::new("any");
                let mut gone: Vec<(Sym, Sym, f64)> = vec![];
                for (side, name) in dyed.keys() {
                    let (left, entered) = if Self::enters(t, *side, *name) {
                        (0.0, 1.0)
                    } else {
                        self.renewed(t, *side, *name)
                    };
                    if left > 0.0 {
                        gone.push((*side, *name, left));
                    }
                    if entered > 0.0 {
                        more.push((color_place(*side, *name, any), constant(entered)));
                    }
                }
                for (side, kind, _) in self.leaving(t) {
                    let info = self.net.kinds.get(&(side, kind));
                    gone.push((side, info.map_or(kind, |info| card_of(info, kind)), 1.0));
                }
                for (side, card, n) in gone {
                    for color in dyed.get(&(side, card)).into_iter().flatten().chain([&any]) {
                        let place = color_place(side, card, *color);
                        more.push((place, lin(0.0, [(-1.0, place, false)], -n)));
                    }
                }
            }
            if !more.is_empty() {
                self.at(id).outputs.extend(more);
            }
        }
    }

    /// The colours of the mana that depends on what is in play. Run once every kind is registered and every mana ability is
    /// built, before `late_guards`.
    pub fn mana_colors(&mut self) {
        let of_lands = |card: &Ir| asks(card, OF_MY_LANDS) || asks(card, OF_THEIR_LANDS);
        if !self.any_card(|card| of_lands(card) || asks(card, OF_PERMANENTS)) {
            return;
        }
        let lands = if self.any_card(of_lands) {
            self.lands_there()
        } else {
            LandColors::default()
        };
        let mut told: Set<(Sym, Sym, Sym)> = Set::default();
        for t in self.net.transitions.all() {
            let Some((card, index, rule)) = self.activated_mana(&t) else {
                continue;
            };
            let side = who(t.side);
            let Some(mana) = added(&rule).first().map(|m| (*m).clone()) else {
                continue;
            };
            let q = match mana.kind() {
                OF_PERMANENTS => {
                    self.now_reading(side, card, index);
                    self.each_color(t.id, side, mana.get("where"));
                    self.reading = None;
                    continue;
                }
                OF_MY_LANDS => side,
                OF_THEIR_LANDS => other(side),
                _ => continue,
            };
            self.now_reading(side, card, index);
            let across = lands.asking.contains_key(&q).then(|| other(q));
            for whose in [Some(q), across].into_iter().flatten() {
                for what in lands.unread.get(&whose).into_iter().flatten() {
                    if told.insert((side, card, *what)) {
                        self.said(sym!("manaColors:{what}"));
                    }
                }
            }
            self.reading = None;
            let pool = format!("mana:{side}:");
            let color = t.outputs.iter().find_map(|(p, _)| {
                let color = p.as_str().strip_prefix(pool.as_str())?;
                Some(Sym::from(color))
            });
            let ways = color.map_or(vec![], |color| Self::could_give(&lands, q, color));
            let mut paths = apart(&ways).into_iter();
            let Some(first) = paths.next() else {
                self.net.transitions.remove(t.id); // (no land of these decks could give it)
                continue;
            };
            for (n, path) in paths.enumerate() {
                let mut way = (*t).clone();
                way.id = sym!("{}:if{}", t.id, n + 1);
                way.guards.extend(self.guards_of(&lands, &path));
                self.net.add(way);
            }
            let guards = self.guards_of(&lands, &first);
            self.at(t.id).guards.extend(guards);
        }
    }

    /// What must be in play for a land of `q` to be able to give this type of mana.
    fn could_give(lands: &LandColors, q: Sym, color: Sym) -> Vec<Way> {
        let by_itself = |q: Sym| lands.ways.get(&(q, color)).cloned().unwrap_or_default();
        let mut ways = by_itself(q);
        // (those lands give colours: colourless is none, CR 105.1)
        if let Some(cards) = lands.asking.get(&q).filter(|_| color != *"C") {
            for mut way in by_itself(other(q)) {
                way.insert(0, Fact::There(q, named(cards)));
                ways.push(way);
            }
        }
        ways
    }

    fn guards_of(&mut self, lands: &LandColors, path: &[(Fact, bool)]) -> Vec<Guard> {
        path.iter()
            .map(|(fact, holds)| match fact {
                Fact::There(q, where_) if *holds => self.tally_guard(*q, where_, Op::Ge, 1.0, None),
                Fact::There(q, where_) => self.tally_guard(*q, where_, Op::Le, 0.0, None),
                Fact::Marked(place) if *holds => some_in(*place),
                Fact::Marked(place) => none_in(*place),
                Fact::Holds(n) if *holds => lands.gates[*n].0,
                Fact::Holds(n) => lands.gates[*n].1,
            })
            .collect()
    }

    /// "For each color among permanents you control, add one mana of that color": one of each, all at once.
    fn each_color(&mut self, id: Sym, side: Sym, where_: &Ir) {
        let mut kinds = self.net.kinds.iter();
        let repainted = kinds.any(|((q, _), info)| *q == side && info.colors_set.is_some());
        if repainted || self.any_card(|card| changes(card, &COLOR_CHANGES)) {
            self.said("manaColors:colorsSet");
        }
        let mut made: Arcs = vec![];
        for (color, called) in FIVE_NAMES {
            let mut filter = ir!({"kind": "colorContains", "value": called});
            if where_.is_map() {
                filter = ir!({"kind": "and", "operands": Ir::list([filter, where_.clone()])});
            }
            let terms = self.permanent_terms(side, &filter, None);
            if terms.is_empty() {
                continue;
            }
            let there = least(one(), lin(0.0, terms, 0.0));
            made.extend([
                (sym!("mana:{side}:{color}"), there),
                (sym!("mana:{side}"), there),
            ]);
        }
        if made.is_empty() {
            self.net.transitions.remove(id);
            return;
        }
        let listed = self.at(id);
        listed.outputs.retain(|o| !o.0.starts_with("mana:"));
        listed.outputs.extend(made);
    }

    /// What each player's lands could produce by themselves: their types (CR 305.6), their mana abilities whatever these
    /// cost, the types and the mana abilities that permanents in play give them.
    fn lands_there(&mut self) -> LandColors {
        let mut out = LandColors::default();
        let players = self.net.players.clone();
        let mut printed: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        let mut bodies: Map<Sym, Vec<(Sym, Ir)>> = Map::default();
        for q in players.iter().copied() {
            // (a card with two faces is in play as one of them, a card of its own here)
            let mut lands = self.sorted_definitions(q);
            lands.retain(|(_, body)| is_type(body, "Land".into()) && split_faces(body).is_empty());
            for (land, body) in &lands {
                let unread = out.unread.entry(q).or_default();
                for (color, way) in self.land_gives(q, *land, body, unread) {
                    if way.is_empty() {
                        let held = printed.entry((q, color)).or_default();
                        if !held.contains(land) {
                            held.push(*land);
                        }
                    } else {
                        out.ways.entry((q, color)).or_default().push(way);
                    }
                }
                if asks(body, OF_THEIR_LANDS) {
                    out.asking.entry(q).or_default().push(*land);
                }
            }
            bodies.insert(q, lands);
        }
        // the types a permanent in play gives lands (`given_land_types`)
        for owner in players.iter().copied() {
            for (source, card) in self.sorted_definitions(owner) {
                let rules = card.get("rules").items().iter();
                for (rule, modifier) in rules
                    .filter(|r| r.kind() == "staticAbility")
                    .flat_map(|r| r.get("modifiers").items().iter().map(move |m| (r, m)))
                {
                    let objects = modifier.get("objects");
                    let Some(color) = land_color(rule, modifier) else {
                        if modifier.kind() == "addSubtype"
                            && objects.kind() != "self"
                            && land_color_of(modifier.get("subtype").text()).is_some()
                        {
                            for q in &players {
                                out.unread.entry(*q).or_default().insert("landTypes".into());
                            }
                        }
                        continue;
                    };
                    let sides = match objects.get("controller").kind() {
                        "controllerOf" => vec![owner],
                        "opponentsOf" => vec![other(owner)],
                        _ => players.clone(),
                    };
                    for q in sides {
                        let mut others = vec![];
                        for (land, body) in &bodies[&q] {
                            let known = printed
                                .get(&(q, color))
                                .is_some_and(|held| held.contains(land));
                            if known || !self.matches(body, objects.get("where")) {
                                continue;
                            }
                            if (q, *land) == (owner, source) {
                                printed.entry((q, color)).or_default().push(*land); // (it is there: its own type)
                            } else {
                                others.push(*land);
                            }
                        }
                        if !others.is_empty() {
                            out.ways.entry((q, color)).or_default().push(vec![
                                Fact::There(owner, named(&[source])),
                                Fact::There(q, named(&others)),
                            ]);
                        }
                    }
                }
            }
        }
        // the mana abilities a static gives them (`granted_mana`)
        for given in self.mana_given_to_lands() {
            let q = given.holder;
            let mut found: Vec<(Sym, Way)> = vec![];
            let unread = out.unread.entry(q).or_default();
            for mana in added(&given.ability) {
                self.mana_gives(q, given.piece, mana, &mut found, unread);
            }
            let gate = given.gate.map(|gate| {
                out.gates.push(gate);
                Fact::Holds(out.gates.len() - 1)
            });
            let colors: Set<Sym> = found.into_iter().map(|(color, _)| color).collect();
            for color in colors {
                let held = printed.get(&(q, color));
                let mut others = given.lands.clone();
                others.retain(|land| held.is_none_or(|held| !held.contains(land)));
                if !others.is_empty() {
                    let mut way = vec![Fact::Marked(given.marker)];
                    way.extend(gate.clone());
                    way.push(Fact::There(q, named(&others)));
                    out.ways.entry((q, color)).or_default().push(way);
                }
            }
        }
        for ((q, color), cards) in printed {
            let ways = out.ways.entry((q, color)).or_default();
            ways.insert(0, vec![Fact::There(q, named(&cards))]);
        }
        for ways in out.ways.values_mut() {
            ways.retain(|way| {
                way.iter().all(|fact| match fact {
                    Fact::There(q, where_) => !self.permanent_terms(*q, where_, None).is_empty(),
                    // (the marker of a card in play is written out later: `locks`)
                    Fact::Marked(place) => {
                        matches!(parts(*place).0, IN_PLAY | READY) || self.net.has(*place)
                    }
                    Fact::Holds(_) => true,
                })
            });
        }
        // what is not read
        let mut unread: Vec<(Sym, Sym)> = vec![];
        for q in players.iter().copied() {
            if self.any_card(|card| changes(card, &LAND_CHANGES)) {
                unread.push((q, "landTypes".into()));
            }
            if self.any_card(gives_enchanted_land_mana) {
                unread.push((q, "enchantedLand".into()));
            }
            let lost = self.net.kinds.iter().any(|((p, kind), info)| {
                let card = card_of(info, *kind);
                *p == q && info.blank && bodies[&q].iter().any(|(land, _)| *land == card)
            });
            if lost {
                unread.push((q, "lostAbilities".into()));
            }
        }
        for (q, what) in unread {
            out.unread.entry(q).or_default().insert(what);
        }
        out
    }

    /// The types of mana a land could produce by itself, with what each asks for beside the land being there (nothing: an
    /// empty way).
    fn land_gives(&self, q: Sym, land: Sym, body: &Ir, unread: &mut Set<Sym>) -> Vec<(Sym, Way)> {
        let types = subtypes(body.get("typeLine").text());
        let mut out: Vec<(Sym, Way)> = types
            .iter()
            .filter_map(|t| land_color_of(t))
            .map(|color| (color.into(), vec![]))
            .collect();
        for rule in body.get("rules").items() {
            match rule.kind() {
                "manaAbility" => {
                    let made = added(rule);
                    if adds_mana(rule) != made.len() {
                        unread.insert("nested".into());
                    }
                    for mana in made {
                        self.mana_gives(q, land, mana, &mut out, unread);
                    }
                }
                "staticAbility" | "rulesMarker" => {}
                _ if adds_mana(rule) > 0 => {
                    unread.insert("ability".into()); // (CR 106.7: any ability, not only a mana ability)
                }
                _ => {}
            }
        }
        out
    }

    /// The types this mana could be (CR 106.7: as if the ability resolved now).
    fn mana_gives(
        &self,
        q: Sym,
        land: Sym,
        mana: &Ir,
        out: &mut Vec<(Sym, Way)>,
        unread: &mut Set<Sym>,
    ) {
        let kind = mana.kind();
        match kind {
            "" => {
                for symbol in symbols(mana.text()) {
                    if FIVE.contains(&symbol) || symbol == "C" {
                        out.push((symbol.into(), vec![]));
                    } else {
                        unread.insert("symbol".into());
                    }
                }
            }
            "chooseColor" | "chooseColors" | "fixedMana" => {
                let colors: Vec<Sym> = if kind == "fixedMana" {
                    vec![text_of(mana.get("symbol"))]
                } else {
                    FIVE.map(Sym::from).to_vec()
                };
                let amount = mana.get("amount");
                let mut ways: Vec<Way> = vec![];
                if fixed(amount).is_some() {
                    ways.push(vec![]);
                } else if amount.kind() == "countPermanents"
                    && !amount.get("excludeSource").truthy()
                {
                    // (none counted: no mana, so no type)
                    let counted = if amount.get("allPlayers").truthy() {
                        self.net.players.clone()
                    } else {
                        vec![self.player_side(amount.get("player"), q)]
                    };
                    ways.extend(counted.into_iter().map(|p| {
                        vec![
                            Fact::There(q, named(&[land])),
                            Fact::There(p, amount.get("where").clone()),
                        ]
                    }));
                } else {
                    unread.insert("amount".into());
                }
                for color in colors {
                    out.extend(ways.iter().map(|way| (color, way.clone())));
                }
            }
            "chooseOne" => {
                for option in mana.get("options").items() {
                    self.mana_gives(q, land, option, out, unread);
                }
            }
            "conditionalMana" => {
                // a type both branches give, whatever the condition
                let mut branches = ["then", "else"].map(|branch| {
                    let mut found = vec![];
                    self.mana_gives(q, land, mana.get(branch), &mut found, unread);
                    found
                });
                let [then, otherwise] = &mut branches;
                if !(then.iter().all(|way| otherwise.contains(way))
                    && otherwise.iter().all(|way| then.contains(way)))
                {
                    unread.insert("condition".into());
                }
                then.retain(|way| otherwise.contains(way));
                out.append(then);
            }
            OF_COMMANDERS => match self.commander_colors.get(&q).cloned().flatten() {
                Some(colors) => out.extend(colors.into_iter().map(|color| (color, vec![]))),
                None => {
                    unread.insert("commander".into());
                }
            },
            CHOSEN => {
                // (the colour of a land that entered in this reading is not said before it is tapped)
                unread.insert("chosen".into());
                for color in self.dyed.get(&(q, land)).into_iter().flatten() {
                    let place = color_place(q, land, *color);
                    out.push((*color, vec![Fact::Marked(place)]));
                }
            }
            OF_MY_LANDS | OF_THEIR_LANDS => {} // (`could_give`)
            _ => {
                unread.insert(kind.into());
            }
        }
    }
}
