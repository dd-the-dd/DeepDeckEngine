//! Port of `graph.py`: nodes, edges and the pure builder of a two-deck effect graph.

use crate::cards::cast_profile::cast_profile;
use crate::cards::game_pieces::{
    milled_one_by_one, one_spell_ability, paid_as_it_resolves, separate_modes,
    with_chapter_abilities,
};
use crate::cards::own_subtypes::with_own_subtypes;
use crate::cards::quantities::evaluate_quantity;
use crate::cards::routes::find_routes;
use crate::cards::walker::walk_card;
use crate::pynum::round_to;
use crate::{Ir, Map, Sym, ir, sym};

pub const SIDES: [&str; 2] = ["me", "opponent"];
pub const SCHEMA: &str = "deepdeck-effect-graph/v1";

/// `RESOURCES[name]`.
pub fn resource_label(name: &str) -> &'static str {
    match name {
        "hand" => "Hand",
        "library" => "Library",
        "graveyard" => "Graveyard",
        "exile" => "Exile",
        "lands" => "Lands in play",
        "creatures" => "Creatures (clock)",
        "permanents" => "Permanents",
        "artifacts" => "Artifacts",
        "mana" => "Mana",
        "life" => "Life",
        "counters" => "Counters",
        "stack" => "Spells on the stack",
        "landDrops" => "Extra land drops",
        "turns" => "Extra turns",
        "win" => "Wins the game",
        "sideboard" => "Cards outside the game",
        _ => panic!("no resource {name}"),
    }
}

pub fn other(side: Sym) -> Sym {
    crate::zones::other(&side).into()
}

pub fn resource_id(side: Sym, name: &str) -> Sym {
    sym!("res:{side}:{name}")
}

/// The entries of an edge or a node beyond the fixed ones (Python's `**extra`), in the order written.
pub type Extra = Vec<(&'static str, Ir)>;

/// Accumulates nodes and edges, de-duplicated by id.
#[derive(Default)]
pub struct GraphBuilder {
    pub nodes: Map<Sym, Ir>,
    pub edges: Vec<Ir>,
    pub unmapped: Vec<Ir>,
    pub cards: Map<Sym, Ir>,
}

impl GraphBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn node(&mut self, node_id: Sym, kind: &str, label: &str, side: Sym, extra: Extra) -> Sym {
        if !self.nodes.contains_key(&node_id) {
            let mut item = ir!({"id": node_id, "type": kind, "label": label, "side": side});
            for (key, value) in extra {
                item = item.with(key, value);
            }
            self.nodes.insert(node_id, item);
        }
        node_id
    }
    pub fn resource(&mut self, side: Sym, name: &str) -> Sym {
        let id = resource_id(side, name);
        if self.nodes.contains_key(&id) {
            return id;
        }
        self.node(
            id,
            "resource",
            resource_label(name),
            side,
            vec![("resource", name.into())],
        )
    }
    /// An entry of `extra` that is `Null` is left out (Python's None).
    pub fn edge(
        &mut self,
        kind: &str,
        source: Sym,
        target: Sym,
        side: Sym,
        provenance: &Ir,
        extra: Extra,
    ) {
        let mut item: Vec<(Sym, Ir)> = vec![
            ("id".into(), format!("e{}", self.edges.len()).into()),
            ("type".into(), kind.into()),
            ("from".into(), source.into()),
            ("to".into(), target.into()),
            ("side".into(), side.into()),
            ("provenance".into(), provenance.clone()),
        ];
        item.extend(
            extra
                .into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (Sym::from(k), v)),
        );
        self.edges.push(Ir::map(item));
    }
    pub fn missing(&mut self, side: Sym, provenance: &Ir, kind: &str) {
        self.unmapped
            .push(ir!({"side": side, "kind": kind}).merged(provenance));
    }
    pub fn to_dict(&self) -> Ir {
        ir!({
            "schemaVersion": SCHEMA, "nodes": Ir::list(self.nodes.values()), "edges": self.edges.clone(),
            "unmapped": self.unmapped.clone(), "cards": Ir::list(self.cards.values())
        })
    }
}

/// `{"kind": "integer", "value": n}`.
pub fn integer(n: i64) -> Ir {
    ir!({"kind": "integer", "value": n})
}

pub fn definition(card: &Ir) -> Ir {
    let definition = card.find("definition").unwrap_or(card);
    if definition.is_map() {
        definition.clone()
    } else {
        card.clone()
    }
}

/// `not c.get("isSideboard") and str(c.get("section", "main")) not in {"sideboard", "considering"}`.
pub fn in_main(card: &Ir) -> bool {
    !card.get("isSideboard").truthy()
        && !matches!(card.get("section").text(), "sideboard" | "considering")
}

pub fn main_deck(deck: &[Ir]) -> Vec<Ir> {
    // Copies of a card share what is made of its definition, whose reading is long: `made` keeps it.
    let mut made: Map<usize, (Ir, Ir)> = Map::default();
    deck.iter()
        .filter(|c| in_main(c))
        .map(|c| {
            let own = definition(c);
            made.entry(own.ident())
                .or_insert_with(|| {
                    let read = with_chapter_abilities(&paid_as_it_resolves(&separate_modes(
                        &milled_one_by_one(&one_spell_ability(&with_own_subtypes(&own))),
                    )));
                    (own.clone(), read)
                })
                .1
                .clone()
        })
        .collect()
}

/// Game rules no card states: draw step, land drop, cleanup discard to seven.
pub fn add_rules_level(builder: &mut GraphBuilder, side: Sym) {
    let rule = |key: &str| sym!("rule:{side}:{key}");
    for (key, label) in [
        ("manaPool", "Mana empties at each step"),
        ("drawStep", "Draw step"),
        ("landDrop", "One land per turn"),
        ("handSizeCap", "Maximum hand size of 7"),
    ] {
        builder.node(rule(key), "rule", label, side, vec![("rule", key.into())]);
    }
    let origin = ir!({"card": Ir::Null, "ability": Ir::Null, "path": "rules of the game"});
    let [hand, lands, graveyard] =
        ["hand", "lands", "graveyard"].map(|n| builder.resource(side, n));
    let library = builder.resource(side, "library");
    builder.edge(
        "consumes",
        library,
        rule("drawStep"),
        side,
        &origin,
        vec![("quantity", integer(1))],
    );
    builder.edge(
        "produces",
        rule("drawStep"),
        hand,
        side,
        &origin,
        vec![("quantity", integer(1))],
    );
    builder.edge(
        "moves",
        hand,
        lands,
        side,
        &origin,
        vec![
            ("via", rule("landDrop").into()),
            ("filter", ir!({"kind": "cardTypeContains", "value": "Land"})),
            ("quantity", integer(1)),
        ],
    );
    builder.edge(
        "moves",
        hand,
        graveyard,
        side,
        &origin,
        vec![
            ("via", rule("handSizeCap").into()),
            ("quantity", ir!({"kind": "excessOver", "value": 7_i64})),
        ],
    );
    // Resources that announce events abilities trigger on.
    let event = |key: &str| sym!("event:{side}:{key}");
    for (key, label) in [
        ("landEnters", "A land enters"),
        ("creatureEnters", "A creature enters"),
        ("spellCast", "A spell is cast"),
    ] {
        builder.node(
            event(key),
            "event",
            label,
            side,
            vec![("event", key.into())],
        );
    }
    builder.edge("signals", lands, event("landEnters"), side, &origin, vec![]);
    let mana = builder.resource(side, "mana");
    builder.edge("affects", rule("manaPool"), mana, side, &origin, vec![]);
    let creatures = builder.resource(side, "creatures");
    builder.edge(
        "signals",
        creatures,
        event("creatureEnters"),
        side,
        &origin,
        vec![],
    );
    let stack = builder.resource(side, "stack");
    builder.edge("signals", stack, event("spellCast"), side, &origin, vec![]);
}

/// Two compiled decklists (with Engine `rules`) to a JSON graph.
pub fn build_effect_graph(deck_a: &[Ir], deck_b: &[Ir]) -> Ir {
    let mut builder = GraphBuilder::new();
    let mut libraries: Map<Sym, Vec<Ir>> = Map::default();
    for (side, deck) in SIDES.into_iter().zip([deck_a, deck_b]) {
        let side = Sym::from(side);
        let main = main_deck(deck);
        if !main.is_empty() {
            add_rules_level(&mut builder, side);
        }
        for definition in &main {
            let name = definition.find("name").map_or(String::new(), Ir::py_str);
            let key = sym!("{side}:{name}");
            if let Some(card) = builder.cards.get_mut(&key) {
                *card = card.with("copies", card.get("copies").num().unwrap_or(0.0) as i64 + 1);
                continue;
            }
            builder.cards.insert(key, ir!({
                "side": side, "name": name, "copies": 1_i64, "typeLine": definition.get("typeLine"),
                "manaCost": definition.get("manaCost"), "power": definition.get("power"), "profile": cast_profile(definition)
            }));
            walk_card(&mut builder, side, definition);
        }
        libraries.insert(side, main);
    }
    for edge in &mut builder.edges {
        let quantity = edge.get("quantity");
        if !quantity.is_null()
            && let Some(library) = edge.get("side").sym().and_then(|s| libraries.get(&s))
            && let Some(expected) = evaluate_quantity(quantity, library, None)
        {
            *edge = edge.with("expected", round_to(expected, 3));
        }
    }
    let problems: crate::Set<Sym> = builder
        .unmapped
        .iter()
        .map(|u| sym!("{}:{}", u.get("side").py_str(), u.get("card").py_str()))
        .collect();
    for (key, card) in &mut builder.cards {
        let node = builder
            .nodes
            .get(&sym!("card:{key}"))
            .unwrap_or(&crate::ir::NULL);
        let status = if node.get("noRules").truthy() {
            "noRules"
        } else if problems.contains(key) {
            "unmapped"
        } else {
            "mapped"
        };
        *card = card.with("status", status);
    }
    let graph = builder.to_dict();
    add_cast_layer(&mut builder, &graph);
    builder.to_dict()
}

/// A cast node per card, fed by one route node per way to deploy it.
pub fn add_cast_layer(builder: &mut GraphBuilder, graph: &Ir) {
    for (key, routes) in find_routes(graph) {
        let (side, name) = key.as_str().split_once(':').expect("side:name");
        let side = Sym::from(side);
        let cast = builder.node(
            sym!("cast:{key}"),
            "cast",
            &format!("{name} · in play / resolved"),
            side,
            vec![("card", name.into())],
        );
        let origin = ir!({"card": name, "ability": Ir::Null, "path": "manaCost"});
        builder.edge("has", sym!("card:{key}"), cast, side, &origin, vec![]);
        for (i, route) in routes.iter().enumerate() {
            let route_id = sym!("route:{key}:{i}");
            if !builder.nodes.contains_key(&route_id) {
                let node = ir!({"id": route_id, "type": "route", "label": route.get("label"), "side": side});
                builder
                    .nodes
                    .insert(route_id, node.merged(&route.without(&["label", "side"])));
            }
            let told = route.get("provenance").items().first().unwrap_or(&origin);
            builder.edge("resolves", route_id, cast, side, told, vec![]);
            if route.get("enabler").truthy() {
                builder.edge(
                    "enables",
                    sym!("card:{side}:{}", route.get("enabler").py_str()),
                    route_id,
                    side,
                    told,
                    vec![],
                );
            }
        }
    }
}
