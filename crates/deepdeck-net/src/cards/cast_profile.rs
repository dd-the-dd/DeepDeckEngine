//! Port of `cast_profile.py`: what one card needs to be cast and what mana it supplies.

use crate::cards::card_fields::{is_digits, symbols};
use crate::cards::rule_language::{compared, matches_card};
use crate::pynum::first_max;
use crate::{Ir, Map, Set, Sym, ir};

pub const COLORS: &str = "WUBRG";

/// `COLOR_NAMES.get(name, "")`.
pub fn color_letter(name: &str) -> &'static str {
    match name {
        "White" => "W",
        "Blue" => "U",
        "Black" => "B",
        "Red" => "R",
        "Green" => "G",
        _ => "",
    }
}
/// `LAND_COLORS.get(basic type)`.
pub fn land_color_of(basic: &str) -> Option<&'static str> {
    Some(match basic {
        "Plains" => "W",
        "Island" => "U",
        "Swamp" => "B",
        "Mountain" => "R",
        "Forest" => "G",
        _ => return None,
    })
}

/// A mana cost read: `{"generic", "pips": {colour: n}, "total"}`.
pub fn parse_cost(mana_cost: &Ir) -> Ir {
    let text = if mana_cost.truthy() {
        mana_cost.py_str()
    } else {
        String::new()
    };
    let mut generic = 0_i64;
    let mut pips: Map<Sym, i64> = Map::default();
    for symbol in symbols(&text) {
        if is_digits(symbol) {
            generic += symbol.parse::<i64>().unwrap_or(0);
        } else if COLORS.contains(symbol) {
            *pips.entry(symbol.into()).or_insert(0) += 1;
        } else if matches!(symbol, "C" | "S") {
            generic += 1; // colourless, or snow: one mana of any colour here
        } else if symbol.contains('/') && !symbol.ends_with("/P") {
            // Hybrid: either colour; count it as its first colour, or 2 generic.
            let first = symbol.split('/').next().unwrap_or("");
            if COLORS.contains(first) {
                *pips.entry(first.into()).or_insert(0) += 1;
            } else {
                generic += 1;
            }
        }
    }
    let total = generic + pips.values().sum::<i64>();
    ir!({"generic": generic, "pips": Ir::map(pips), "total": total})
}

/// `_walk`: every mapping inside `value`, itself included, each before what it holds.
pub fn walk(value: &Ir) -> Vec<&Ir> {
    value.walk()
}
/// `_walk` of a Python list held as a slice.
pub fn walk_all(values: &[Ir]) -> impl Iterator<Item = &Ir> {
    values.iter().flat_map(Ir::walk)
}

pub fn subtypes(type_line: &str) -> Vec<Sym> {
    type_line.split_once('—').map_or(vec![], |(_, tail)| {
        tail.split_whitespace().map(Sym::from).collect()
    })
}

/// `_mana_units`: a colour letter, "C" or "*" (any colour) per mana.
pub fn mana_units(mana: &Ir) -> Vec<Sym> {
    if let Ir::Str(text) = mana {
        return symbols(text)
            .into_iter()
            .map(|s| {
                if COLORS.contains(s) {
                    s.into()
                } else {
                    "C".into()
                }
            })
            .collect();
    }
    if mana.kind() == "chooseColor" {
        let amount = mana.find("amount").map_or(1, fixed_amount);
        return vec!["*".into(); amount as usize];
    }
    vec![]
}

pub fn fixed_amount(amount: &Ir) -> i64 {
    match amount {
        Ir::Int(n) => (*n).max(0),
        Ir::Map(_) if amount.kind() == "integer" => match amount.get("value") {
            Ir::Int(n) => (*n).max(0),
            Ir::Bool(b) => i64::from(*b),
            _ => 1,
        },
        _ => 1,
    }
}

/// `identity`: the colours of the list's commanders, None when they are not known. Mana of a colour in that identity is
/// one of them (CR 903.4), and there is none when it has no colour (CR 903.4f).
pub fn land_supply(definition: &Ir, rules: &[Ir], identity: Option<&[Sym]>) -> Ir {
    let type_line = definition
        .find("typeLine")
        .map_or(String::new(), Ir::py_str);
    let mut options: Vec<Vec<Sym>> = Vec::new();
    let mut fetch: Vec<Sym> = Vec::new();
    let mut tapped = false;
    let mut untapped: Option<Ir> = None;
    for rule in rules {
        if rule.kind() == "manaAbility" {
            for node in rule.get("effects").walk() {
                if node.kind() == "addMana" {
                    let mana = node.get("mana");
                    options.push(match identity {
                        Some([]) if mana.kind() == "chooseCommanderColor" => vec![],
                        Some(colors) if mana.kind() == "chooseCommanderColor" => {
                            let any: String = colors.iter().map(|c| c.as_str()).collect();
                            let amount = mana.find("amount").map_or(1, fixed_amount);
                            vec![any.into(); amount as usize]
                        }
                        _ => mana_units(mana),
                    });
                }
            }
        }
        if rule.kind() == "replacementEffect" {
            let enters = rule
                .walk()
                .iter()
                .any(|n| n.kind() == "setEnteringState" && n.get("tapped").truthy());
            tapped = tapped || enters;
            if enters {
                untapped = untapped_with(rule.get("condition")).or(untapped);
            }
        }
        if rule.kind() == "activatedAbility" {
            for node in rule.get("effects").walk() {
                if node.kind() == "chooseCards"
                    && node.get("candidates").get("zone").kind() == "library"
                {
                    fetch.extend(
                        node.get("candidates")
                            .walk()
                            .iter()
                            .filter(|n| n.kind() == "subtypeContains")
                            .map(|n| Sym::from(n.get("value").py_str())),
                    );
                }
            }
        }
    }
    let basic: String = subtypes(&type_line)
        .iter()
        .filter_map(|t| land_color_of(t))
        .collect();
    if !basic.is_empty() {
        options.push(vec![basic.into()]);
    }
    let units = match first_max(options.iter(), |o| o.len()) {
        None => vec![],
        Some(best) if best.len() == 1 => {
            // One mana: any of the options' colours.
            let mut colors: Vec<char> = options
                .iter()
                .flatten()
                .flat_map(|u| {
                    if u.as_str() == "*" {
                        COLORS.chars()
                    } else {
                        u.as_str().chars()
                    }
                })
                .collect();
            colors.sort_unstable();
            colors.dedup();
            let colors: String = colors.into_iter().collect();
            vec![if colors.is_empty() {
                "C".into()
            } else {
                colors.into()
            }]
        }
        Some(best) => best.clone(),
    };
    let out = ir!({"kind": "land", "units": units, "fetch": fetch, "tapped": tapped});
    match untapped {
        Some(held) => out.with("untappedWith", held),
        None => out,
    }
}

pub fn untapped_with(condition: &Ir) -> Option<Ir> {
    if condition.kind() != "not" {
        return None;
    }
    let inner = condition.get("operand");
    let (left, right) = (inner.get("left"), inner.get("right"));
    if inner.kind() != "compare"
        || inner.get("operator").text() != ">="
        || left.kind() != "countPermanents"
        || right.kind() != "integer"
    {
        return None;
    }
    Some(
        ir!({"where": left.get("where"), "atLeast": right.get("value").num().unwrap_or(0.0) as i64}),
    )
}

/// The largest X an estimate of a line reads for a card whose entering counters depend on X.
pub const TURNS_AHEAD: i64 = 6;
pub const X_DECISION: &str = "xValue";

pub fn uses_x(value: &Ir) -> bool {
    value
        .walk()
        .iter()
        .any(|n| n.kind() == "decisionResult" && n.get("decisionId").text() == X_DECISION)
}

pub fn amount(expression: &Ir, x: i64) -> Option<i64> {
    if let Ir::Int(n) = expression {
        return Some(*n);
    }
    match expression.kind() {
        "integer" => Some(expression.get("value").num().unwrap_or(0.0) as i64),
        "decisionResult" if expression.get("decisionId").text() == X_DECISION => Some(x),
        kind @ ("add" | "subtract" | "multiply") => {
            let (left, right) = (
                amount(expression.get("left"), x)?,
                amount(expression.get("right"), x)?,
            );
            Some(match kind {
                "add" => left + right,
                "subtract" => left - right,
                _ => left * right,
            })
        }
        _ => None,
    }
}

pub fn holds(condition: &Ir, x: i64) -> Option<bool> {
    if condition.kind() != "compare" {
        return None;
    }
    let (left, right) = (
        amount(condition.get("left"), x)?,
        amount(condition.get("right"), x)?,
    );
    compared(condition.get("operator").text(), left as f64, right as f64)
}

/// How a permanent enters, as its replacements are read.
#[derive(Default)]
pub struct Entering {
    pub counters: Map<Sym, i64>,
    pub tapped: bool,
    pub unknown: bool,
}

pub fn entering_state(effects: &Ir, x: i64, state: &mut Entering) {
    for effect in effects.items() {
        match effect.kind() {
            "putEnteringCounters" => match amount(effect.get("count"), x) {
                None => state.unknown = true,
                Some(count) => {
                    *state
                        .counters
                        .entry(effect.get("counter").py_str().into())
                        .or_insert(0) += count.max(0)
                }
            },
            "setEnteringState" if effect.get("tapped").truthy() => state.tapped = true,
            "conditional" | "conditionalEffect" => {
                let held = holds(effect.get("condition"), x);
                if held.is_none() {
                    state.unknown = true;
                }
                entering_state(
                    effect.get(if held == Some(true) { "then" } else { "else" }),
                    x,
                    state,
                );
            }
            _ => {}
        }
    }
}

/// How the permanent enters, one option per useful X. `most`: `TURNS_AHEAD` by default in Python.
pub fn entering_options(definition: &Ir, most: i64) -> Vec<Ir> {
    let replacements: Vec<&Ir> = definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| {
            r.kind() == "replacementEffect"
                && r.get("event").kind() == "wouldEnterBattlefield"
                && r.get("event").get("object").kind() == "self"
        })
        .map(|r| r.get("replacement"))
        .collect();
    if !replacements
        .iter()
        .flat_map(|r| r.walk())
        .any(|n| matches!(n.kind(), "putEnteringCounters" | "setEnteringState"))
    {
        return vec![];
    }
    let cost = definition.get("manaCost");
    let has_x = cost.truthy() && cost.py_str().contains("{X}");
    let last = if has_x && replacements.iter().any(|r| uses_x(r)) {
        most
    } else {
        0
    };
    let mut options: Vec<(Ir, i64, i64, i64)> = Vec::new();
    for x in 0..=last {
        let mut state = Entering::default();
        for replacement in &replacements {
            entering_state(replacement, x, &mut state);
        }
        let of = |name: &str| state.counters.get(&Sym::from(name)).copied().unwrap_or(0);
        let (power, delay) = (of("+1/+1") - of("-1/-1"), of("stun"));
        // A higher X is only worth it if it enters bigger or sooner.
        if options
            .iter()
            .any(|(_, _, p, d)| *p >= power && *d <= delay)
        {
            continue;
        }
        let mut option = ir!({
            "x": x, "counters": Ir::map(state.counters.iter().map(|(k, n)| (*k, *n))), "tapped": state.tapped,
            "power": power, "delay": delay
        });
        if state.unknown {
            option = option.with("unknown", true);
        }
        options.push((option, x, power, delay));
    }
    // `len(xs) > 1 and options[-1]["x"] == most`: a larger X would still be better.
    let open = last > 0 && options.last().is_some_and(|(_, x, ..)| *x == most);
    options
        .into_iter()
        .map(|(o, ..)| if open { o.with("open", true) } else { o })
        .collect()
}

fn int_of(value: &Ir, default: i64) -> i64 {
    value.num().map_or(default, |n| n as i64)
}

/// `x or {"kind": "any"}`.
fn any_if_none(where_: &Ir) -> Ir {
    if where_.truthy() {
        where_.clone()
    } else {
        ir!({"kind": "any"})
    }
}

/// JSON profile: cost, colours, timing, alternative costs, mana supplied.
pub fn cast_profile(definition: &Ir) -> Ir {
    cast_profile_in(definition, None)
}

/// `cast_profile` of a card of a list whose commanders have this colour identity (`land_supply`).
pub fn cast_profile_in(definition: &Ir, identity: Option<&[Sym]>) -> Ir {
    let rules: Vec<Ir> = definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map())
        .cloned()
        .collect();
    let type_line = definition
        .find("typeLine")
        .map_or(String::new(), Ir::py_str);
    let cost = parse_cost(definition.get("manaCost"));
    let keywords: Set<&str> = rules
        .iter()
        .filter(|r| r.kind() == "keywordAbility")
        .map(|r| r.get("ability").kind())
        .collect();
    let mut colors: Vec<Sym> = cost.get("pips").entries().iter().map(|(c, _)| *c).collect();
    colors.sort_unstable();
    let is_land = type_line.contains("Land");
    let mut profile = ir!({
        "cost": &cost, "colors": colors, "isLand": is_land, "legendary": type_line.starts_with("Legendary"),
        "timing": if type_line.contains("Instant") || keywords.contains("flash") { "instant" } else { "sorcery" },
        "permanent": ["Creature", "Artifact", "Enchantment", "Planeswalker", "Battle", "Land"].iter().any(|t| type_line.contains(t)),
        "alternativeCosts": Ir::list(Vec::<Ir>::new()), "delve": keywords.contains("delve")
    });
    let entering = entering_options(definition, TURNS_AHEAD);
    if !entering.is_empty() {
        profile = profile.with("enters", entering);
    }
    let mut alternatives: Vec<Ir> = Vec::new();
    for rule in &rules {
        let ability = rule.get("ability");
        if rule.kind() != "keywordAbility" || ability.kind() != "alternativeCost" {
            continue;
        }
        let mut alt = ir!({"life": 0_i64, "mana": parse_cost(&Ir::Null), "exileFromHand": Ir::Null, "returnLand": Ir::Null});
        let mut unmapped: Vec<Ir> = Vec::new();
        // The entries go in the order Python writes them: `unmapped` when its first item comes.
        for c in ability.get("costs").items() {
            match c.kind() {
                "payLife" => {
                    let life = int_of(alt.get("life"), 0) + int_of(c.get("amount").get("value"), 0);
                    alt = alt.with("life", life);
                }
                "exileCard" if c.get("zone").kind() == "hand" => {
                    alt = alt.with("exileFromHand", any_if_none(c.get("where")));
                    if c.get("count").truthy() {
                        alt = alt.with("exiledCards", int_of(c.get("count"), 1)); // (more than one)
                    }
                    if c.get("declaresX").truthy() {
                        // X is the exiled card's mana value (Blazing Shoal)
                        alt = alt.with("pitchX", c.get("declaresX").py_str());
                    }
                }
                "returnPermanentToOwnersHand" => {
                    alt = alt.with("returnLand", any_if_none(c.get("where")))
                }
                "sacrificePermanent" if !alt.has("sacrifice") => {
                    let count = c.get("count");
                    let count = if count.is_map() {
                        count.get("value")
                    } else {
                        count
                    };
                    let count = if count.truthy() { int_of(count, 1) } else { 1 };
                    alt = alt.with("sacrifice", ir!({"where": c.get("where"), "count": count}));
                }
                "payMana" => alt = alt.with("mana", parse_cost(c.get("manaCost"))),
                _ => {
                    unmapped.push(c.get("kind").clone());
                    alt = alt.with("unmapped", unmapped.clone());
                }
            }
        }
        if ability.get("condition").truthy() {
            alt = alt
                .with("condition", ability.get("condition").get("kind"))
                .with("when", ability.get("condition"));
        }
        alternatives.push(alt);
    }
    profile = profile.with("alternativeCosts", alternatives);
    if is_land {
        profile = profile.with("mana", land_supply(definition, &rules, identity));
    } else {
        for rule in &rules {
            let Some(effect) = rule
                .get("effects")
                .walk()
                .into_iter()
                .find(|n| n.kind() == "addMana")
            else {
                continue;
            };
            let units = mana_units(effect.get("mana"));
            let one_shot = rule.get("costs").items().iter().any(|c| {
                matches!(c.kind(), "sacrificePermanent" | "exileSource")
                    && c.get("permanent").or(c.get("object")).kind() == "self"
            });
            if rule.kind() == "spellAbility" {
                profile = profile.with("mana", ir!({"kind": "ritual", "units": units}));
            } else if one_shot && int_of(cost.get("total"), 0) == 0
                || rule.get("activationZone").text() == "hand"
            {
                profile = profile.with("mana", ir!({"kind": "oneShot", "units": units}));
            }
        }
    }
    let nodes: Vec<&Ir> = walk_all(&rules).collect();
    let mut filters: Vec<Ir> = nodes
        .iter()
        .filter(|n| n.kind() == "objectMatchesFilter" && n.get("where").is_map())
        .map(|n| n.get("where").clone())
        .collect();
    filters.extend(
        nodes
            .iter()
            .filter(|n| {
                let candidates = n.get("candidates");
                n.kind() == "chooseTargets"
                    && candidates.get("where").is_map()
                    && matches!(candidates.kind(), "spells" | "stackItems")
            })
            .map(|n| n.get("candidates").get("where").clone()),
    );
    if !filters.is_empty() {
        let filter = if filters.len() == 1 {
            filters.remove(0)
        } else {
            ir!({"kind": "and", "operands": filters})
        };
        profile = profile.with("counterFilter", filter);
    }
    for node in nodes {
        if node.kind() == "tryPayCost" && node.get("cost").kind() == "payMana" {
            profile = profile.with(
                "counterTax",
                parse_cost(node.get("cost").get("manaCost")).get("total"),
            );
        }
        if matches!(node.kind(), "counterStackObject" | "counterSpell") && !profile.has("counters")
        {
            profile = profile.with("counters", "spells");
        }
        if node.kind() == "isActivatedAbility" {
            profile = profile.with("counters", "abilities"); // Stifle: fetchlands, not spells
        }
        if node.kind() == "grantKeyword" && node.get("keyword").text() == "haste" {
            profile = profile.with("grantsHaste", true);
        }
    }
    profile
}

/// The colours of a card: every colour of its mana symbols, hybrid and Phyrexian ones too, and of its colour indicator
/// (CR 105.2, 202.2, 204), never its colour identity (CR 903.4). None for one with devoid (CR 702.114a).
pub fn card_colors(card: &Ir) -> Set<Sym> {
    if card.get("colorsSet").is_list() {
        // an effect set its colours (`colored`)
        return card
            .get("colorsSet")
            .items()
            .iter()
            .filter_map(Ir::sym)
            .collect();
    }
    let rules = card.get("rules").items();
    if rules.iter().any(|r| {
        r.get("ability").kind() == "devoid"
            || r.get("abilities")
                .items()
                .iter()
                .any(|a| a.kind() == "devoid")
    }) {
        return Set::default();
    }
    let cost = card.get("manaCost");
    let cost = if cost.truthy() {
        cost.py_str()
    } else {
        String::new()
    };
    let mut colors: Set<Sym> = symbols(&cost)
        .into_iter()
        .flat_map(|symbol| symbol.split('/'))
        .filter(|part| part.len() == 1 && COLORS.contains(*part))
        .map(Sym::from)
        .collect();
    colors.extend(
        rules
            .iter()
            .flat_map(|r| r.get("colorIndicator").items())
            .filter(|c| !c.text().is_empty() && COLORS.contains(c.text()))
            .map(|c| Sym::from(c.text())),
    );
    colors
}

/// `matches_card` plus colour and mana-value tests. A missing filter is `Ir::Null`.
pub fn matches(card: &Ir, where_: &Ir) -> bool {
    if !where_.truthy() {
        return true;
    }
    let line = || card.find("typeLine").map_or(String::new(), Ir::py_str);
    let spaceless = |x: &Ir| {
        if x.truthy() {
            x.py_str().replace(' ', "")
        } else {
            String::new()
        }
    };
    match where_.kind() {
        "any" => true,
        "isPermanentCard" => {
            let line = line();
            !line.contains("Instant") && !line.contains("Sorcery")
        }
        "isToken" => {
            card.get("isToken").truthy()
                || card.get("typeLine").truthy() && line().split_whitespace().any(|t| t == "Token")
        }
        "colorContains" => {
            let letter = color_letter(&where_.get("value").py_str());
            card_colors(card).iter().any(|c| c.as_str() == letter)
        }
        "compare"
            if where_.get("left").kind() == "colorCountOf"
                && where_.get("right").kind() == "integer" =>
        {
            // "a colored spell", "a multicolored one": the number of its colours
            let n = where_
                .get("right")
                .get("value")
                .num()
                .unwrap_or(0.0)
                .trunc();
            compared(
                where_.get("operator").text(),
                card_colors(card).len() as f64,
                n,
            )
            .unwrap_or(false)
        }
        // Urza's Saga: "an artifact card with mana cost {0} or {1}" (the printed cost, not the mana value).
        "manaCostEquals" => spaceless(card.get("manaCost")) == spaceless(where_.get("value")),
        "manaCostContainsX" => card.get("manaCost").py_str().contains("{X}"),
        "and" => where_
            .get("operands")
            .items()
            .iter()
            .all(|w| matches(card, w)),
        "or" => where_
            .get("operands")
            .items()
            .iter()
            .any(|w| matches(card, w)),
        "not" => !matches(card, where_.get("operand")),
        _ => matches_card(card, where_).unwrap_or(false),
    }
}
