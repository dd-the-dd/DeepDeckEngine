//! Port of `routes.py`: every way a card can reach the battlefield or resolve.

use crate::cards::cast_profile::{matches, parse_cost};
use crate::{Ir, Map, Set, Sym, ir, sym};

/// `ZERO`: a cost of nothing.
pub fn zero() -> Ir {
    ir!({"generic": 0_i64, "pips": Ir::empty(), "total": 0_i64})
}

fn int(value: &Ir) -> i64 {
    value.num().unwrap_or(0.0) as i64
}
fn str_of(value: &Ir, key: &str) -> Sym {
    value.find(key).map_or("".into(), |v| v.py_str().into())
}

/// `_add`: two costs as one.
pub fn add(a: &Ir, b: &Ir) -> Ir {
    let mut pips: Map<Sym, i64> = a
        .get("pips")
        .entries()
        .iter()
        .map(|(c, n)| (*c, int(n)))
        .collect();
    for (color, n) in b.get("pips").entries() {
        *pips.entry(*color).or_insert(0) += int(n);
    }
    let generic = int(a.get("generic")) + int(b.get("generic"));
    let total = generic + pips.values().sum::<i64>();
    ir!({"generic": generic, "pips": Ir::map(pips), "total": total})
}

pub fn ref_(edge: &Ir) -> Ir {
    ir!({"edge": edge.get("id"), "type": edge.get("type")}).merged(edge.get("provenance"))
}

pub struct RouteFinder {
    pub nodes: Map<Sym, Ir>,
    pub cards: Map<(Sym, Sym), Ir>,
    pub edges: Vec<Ir>,
}

/// A way to put a chosen card into one's graveyard, or a route: a JSON mapping.
impl RouteFinder {
    pub fn new(graph: &Ir) -> Self {
        Self {
            nodes: graph
                .get("nodes")
                .items()
                .iter()
                .map(|n| (n.get("id").py_str().into(), n.clone()))
                .collect(),
            cards: graph
                .get("cards")
                .items()
                .iter()
                .map(|c| {
                    (
                        (c.get("side").py_str().into(), c.get("name").py_str().into()),
                        c.clone(),
                    )
                })
                .collect(),
            edges: graph.get("edges").items().to_vec(),
        }
    }
    /// The side and the name of a resource node.
    pub fn resource(&self, node_id: &Ir) -> (Sym, Sym) {
        let node = self.ability(node_id);
        (str_of(node, "side"), str_of(node, "resource"))
    }
    pub fn ability(&self, ability_id: &Ir) -> &Ir {
        ability_id
            .sym()
            .and_then(|id| self.nodes.get(&id))
            .unwrap_or(&crate::ir::NULL)
    }
    /// (mana on the deploy turn, setup: the enabler permanent cast earlier or None).
    pub fn enabler_cost(&self, ability_id: &Ir) -> (Ir, Option<Ir>) {
        let ability = self.ability(ability_id);
        let nothing = zero();
        let card = self
            .cards
            .get(&(
                ability.get("side").py_str().into(),
                ability.get("card").py_str().into(),
            ))
            .unwrap_or(&crate::ir::NULL);
        let cost = card.get("profile").find("cost").unwrap_or(&nothing).clone();
        if ability.get("abilityType").text() == "spellAbility" || ability.get("ownEntry").truthy() {
            return (cost, None); // a permanent's own enter trigger happens on the turn it is cast
        }
        let mut activation = nothing;
        for edge in &self.edges {
            if edge.get("type").text() == "consumes"
                && edge.get("to") == ability_id
                && edge.get("manaCost").truthy()
            {
                activation = add(&activation, &parse_cost(edge.get("manaCost")));
            }
        }
        (
            activation,
            Some(ir!({"card": card.get("name"), "mana": cost})),
        )
    }
    /// A `moves` edge of an ability of `side`: (from, to) as (side, resource).
    fn moved(&self, edge: &Ir, side: Sym) -> Option<((Sym, Sym), (Sym, Sym))> {
        if edge.get("type").text() != "moves"
            || edge.get("side").sym() != Some(side)
            || !edge.get("via").text().starts_with("ability:")
        {
            return None;
        }
        Some((
            self.resource(edge.get("from")),
            self.resource(edge.get("to")),
        ))
    }
    /// Does this move put a card I choose into my graveyard, from the library ("search") or the hand ("outlet")?
    fn bins(&self, edge: &Ir, side: Sym) -> Option<&'static str> {
        let ((s_from, r_from), (s_to, r_to)) = self.moved(edge, side)?;
        if s_from != side || s_to != side || r_to.as_str() != "graveyard" {
            return None;
        }
        match r_from.as_str() {
            "library" if edge.get("chosen").truthy() => Some("search"),
            "hand" => Some("outlet"),
            _ => None,
        }
    }
    /// The cards that do so as they enter and never again: a copy in play has done it.
    pub fn bins_on_entering(&self, side: Sym) -> Set<Sym> {
        let mut only: Map<Sym, bool> = Map::default();
        for edge in &self.edges {
            if self.bins(edge, side).is_some() {
                let ability = self.ability(edge.get("via"));
                let known = only
                    .entry(ability.get("card").py_str().into())
                    .or_insert(true);
                *known &= ability.get("ownEntry").truthy();
            }
        }
        only.into_iter()
            .filter(|(_, only)| *only)
            .map(|(card, _)| card)
            .collect()
    }
    /// Ways to put a chosen card of mine into my graveyard.
    pub fn binners(&self, side: Sym) -> Vec<Ir> {
        let mut found: Map<Sym, Ir> = Map::default();
        for edge in &self.edges {
            let Some(kind) = self.bins(edge, side) else {
                continue;
            };
            let name: Sym = self.ability(edge.get("via")).get("card").py_str().into();
            let (mut mana, setup) = self.enabler_cost(edge.get("via"));
            if let Some(setup) = setup {
                mana = add(&mana, setup.get("mana"));
            }
            let total = int(mana.get("total"));
            if found
                .get(&name)
                .is_none_or(|held| total < int(held.get("mana").get("total")))
            {
                found.insert(name, ir!({
                    "card": name, "kind": kind, "mana": mana, "filter": edge.get("filter"), "provenance": Ir::list([ref_(edge)])
                }));
            }
        }
        let mut out: Vec<Ir> = found.into_values().collect();
        out.sort_by_key(|b| (int(b.get("mana").get("total")), b.get("card").sym()));
        out
    }
    pub fn routes(&self, side: Sym, name: Sym) -> Vec<Ir> {
        let card = &self.cards[&(side, name)];
        let profile = card.get("profile");
        let line = card.get("typeLine");
        let none = Ir::list(Vec::<Ir>::new());
        let definition = ir!({
            "name": name, "typeLine": if line.truthy() { line.clone() } else { "".into() }, "manaCost": card.get("manaCost")
        });
        if profile.get("isLand").truthy() {
            return vec![ir!({
                "routeKind": "landDrop", "label": "Play the land", "start": "hand", "deploy": zero(), "pieces": none,
                "tags": Ir::list(["landDrop"]), "card": name, "side": side
            })];
        }
        let spell = sym!("spell:{name}");
        let mut result = vec![ir!({
            "routeKind": "hardCast", "label": "Cast normally", "start": "hand", "deploy": profile.get("cost"), "pieces": &none,
            "timing": profile.get("timing"), "tags": Ir::list([spell])
        })];
        if profile.get("delve").truthy() {
            result.push(ir!({
                "routeKind": "delve", "label": "Cast with delve", "start": "hand", "deploy": profile.get("cost"), "pieces": &none,
                "delve": true, "timing": profile.get("timing"), "tags": Ir::list([spell.as_str(), "zone:graveyard"])
            }));
        }
        for alt in profile.get("alternativeCosts").items() {
            let mut extra: Vec<String> = Vec::new();
            if alt.get("exileFromHand").truthy() {
                extra.push("exiler une carte".into());
            }
            if alt.get("returnLand").truthy() {
                extra.push("return a land".into());
            }
            if alt.get("life").truthy() {
                extra.push(format!("{} PV", alt.get("life").py_str()));
            }
            let how = if extra.is_empty() {
                "free".to_owned()
            } else {
                extra.join(", ")
            };
            result.push(ir!({
                "routeKind": "alternativeCost", "label": format!("Alternative cost: {how}"), "start": "hand",
                "deploy": alt.get("mana"), "pieces": &none, "pitch": alt.get("exileFromHand"), "returnLand": alt.get("returnLand"),
                "life": alt.find("life").cloned().unwrap_or(Ir::Int(0)), "condition": alt.get("condition"),
                "timing": profile.get("timing"), "tags": Ir::list([spell])
            }));
        }
        if profile.get("permanent").truthy() {
            result.extend(self.cheat_routes(side, name, &definition));
        }
        result
            .into_iter()
            .map(|route| route.with("card", name).with("side", side))
            .collect()
    }
    pub fn cheat_routes(&self, side: Sym, name: Sym, definition: &Ir) -> Vec<Ir> {
        let mut result = Vec::new();
        let binners = self.binners(side);
        let mut seen: Set<(Sym, Sym)> = Set::default();
        for edge in &self.edges {
            let Some(((s_from, r_from), (s_to, r_to))) = self.moved(edge, side) else {
                continue;
            };
            if s_to != side
                || !matches!(r_to.as_str(), "creatures" | "permanents" | "artifacts")
                || s_from != side
                || !matches!(r_from.as_str(), "graveyard" | "hand")
                || !matches(definition, edge.get("filter"))
            {
                continue;
            }
            let enabler: Sym = self.ability(edge.get("via")).get("card").py_str().into();
            if enabler == name || !seen.insert((enabler, r_from)) {
                continue;
            }
            let (mana, setup) = self.enabler_cost(edge.get("via"));
            let haste = self
                .cards
                .get(&(side, enabler))
                .is_some_and(|c| c.get("profile").get("grantsHaste").truthy());
            let route = ir!({
                "enabler": enabler, "deploy": mana, "pieces": Ir::list([enabler]), "setup": setup,
                "provenance": Ir::list([ref_(edge)]), "haste": haste
            });
            let spell = sym!("spell:{enabler}");
            result.push(if r_from.as_str() == "graveyard" {
                let usable: Vec<Ir> = binners
                    .iter()
                    .filter(|b| {
                        matches(definition, b.get("filter")) && b.get("card").sym() != Some(name)
                    })
                    .cloned()
                    .collect();
                route
                    .with("routeKind", "reanimation")
                    .with("label", format!("Reanimate with {enabler}"))
                    .with("start", "graveyard")
                    .with("binners", usable)
                    .with("tags", Ir::list(["zone:graveyard", spell.as_str()]))
            } else {
                route
                    .with("routeKind", "fromHand")
                    .with(
                        "label",
                        format!("Mettre en jeu depuis la main avec {enabler}"),
                    )
                    .with("start", "hand")
                    .with("tags", Ir::list([spell]))
            });
        }
        for node in self.nodes.values() {
            // Only a "cast without paying" permission is a route (Aluren).
            if node.get("type").text() != "permission"
                || node.get("side").sym() != Some(side)
                || !node.get("filter").truthy()
                || !node.get("casts").truthy()
                || !node.get("free").truthy()
                || !matches(definition, node.get("filter"))
            {
                continue;
            }
            let Some(source) = self
                .edges
                .iter()
                .find(|e| e.get("type").text() == "enables" && e.get("to") == node.get("id"))
                .map(|e| e.get("from"))
                .filter(|s| !s.is_null())
            else {
                continue;
            };
            let enabler: Sym = self.ability(source).get("card").py_str().into();
            if enabler == name {
                continue;
            }
            let (_, setup) = self.enabler_cost(source);
            result.push(ir!({
                "routeKind": "permission", "label": format!("Cast for free thanks to {enabler}"), "enabler": enabler,
                "start": "hand", "deploy": zero(), "pieces": Ir::list([enabler]), "setup": setup,
                "tags": Ir::list([sym!("spell:{enabler}")])
            }));
        }
        result
    }
}

/// `side:name` -> routes, for every card of both sides.
pub fn find_routes(graph: &Ir) -> Map<Sym, Vec<Ir>> {
    let finder = RouteFinder::new(graph);
    finder
        .cards
        .keys()
        .map(|(side, name)| (sym!("{side}:{name}"), finder.routes(*side, *name)))
        .collect()
}
