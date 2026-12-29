//! Port of `factors.py`: the alternate wins a card has on the size of my library.
//!
//! v5 reads one thing of `card_factors`: the goals "win" of its conditions (`LineSearch.library_lines`). So only the family
//! `condition` is made here, with the order and the merging of repeated conditions Python has; the event rates, the counts,
//! the cost reductions and the notes are not ported.

use deepdeck_net::cards::cast_profile::{parse_cost, walk_all};
use deepdeck_net::{Ir, Map, Set, Sym, ir};

const COUNT_KINDS: [&str; 8] = [
    "countPermanents",
    "countCards",
    "countDistinctCardTypes",
    "countDistinctPermanentNames",
    "countDecisionCardsMatching",
    "countEventsThisTurn",
    "countCounters",
    "countObjects",
];

fn int(value: &Ir) -> Option<i64> {
    match value {
        Ir::Int(n) => Some(*n),
        Ir::Map(_) if value.kind() == "integer" => {
            Some(value.find("value").and_then(Ir::num).unwrap_or(0.0) as i64)
        }
        _ => None,
    }
}

/// `_int(value) or 1`
fn at_least_one(value: &Ir) -> i64 {
    int(value).filter(|n| *n != 0).unwrap_or(1)
}

fn is_self(obj: &Ir) -> bool {
    obj.kind() == "self"
}

/// me / opponent / any / target / each, from a player expression.
fn side(player: &Ir) -> &'static str {
    match player.kind() {
        "controllerOf" | "ownerOf" if is_self(player.get("object")) => "me",
        "you" => "me",
        "opponentsOf" | "opponent" | "eachOpponent" => "opponent",
        "chosenTarget" => "target",
        "boundValue" => "each",
        _ => "any",
    }
}

/// What one resolution is worth, read from the effects.
fn payoff(effects: &Ir) -> Map<Sym, f64> {
    let mut unit: Map<Sym, f64> = Map::default();
    let add = |unit: &mut Map<Sym, f64>, key: &str, value: f64| {
        *unit.entry(key.into()).or_insert(0.0) += value
    };
    let body = |unit: &mut Map<Sym, f64>, value: f64| {
        add(unit, "power", value);
        add(unit, "toughness", value);
    };
    for effect in effects.items() {
        let counter = effect.get("counter");
        match effect.kind() {
            "removeCounters" if is_self(effect.get("permanent")) => {
                let n = at_least_one(effect.get("count")) as f64;
                match counter.text() {
                    "-1/-1" => body(&mut unit, n),
                    "+1/+1" => body(&mut unit, -n),
                    _ => add(&mut unit, &format!("removes{}", counter.py_str()), n),
                }
            }
            "putCounters" if matches!(counter.text(), "+1/+1" | "-1/-1") => {
                let n = at_least_one(effect.get("count")) as f64;
                body(&mut unit, if counter.text() == "+1/+1" { n } else { -n });
            }
            "createTokens" => {
                let token = effect.get("token");
                if let Some(power) = int(token.get("power")).filter(|p| *p != 0)
                    && token.get("types").items().iter().any(|t| *t == *"Creature")
                {
                    add(
                        &mut unit,
                        "power",
                        power as f64 * at_least_one(effect.get("quantity")) as f64,
                    );
                }
            }
            kind @ ("dealDamage" | "loseLife")
                if kind == "dealDamage" || side(effect.get("player")) != "me" =>
            {
                if let Some(amount) = int(effect.get("amount")) {
                    add(&mut unit, "damage", amount as f64);
                }
            }
            "drawCards" if side(effect.get("player")) == "me" => {
                add(&mut unit, "cards", at_least_one(effect.get("count")) as f64);
            }
            "mill" if side(effect.get("player")) != "me" => {
                add(&mut unit, "mill", at_least_one(effect.get("count")) as f64)
            }
            "transformPermanent" if is_self(effect.get("object")) => {
                add(&mut unit, "transform", 1.0)
            }
            "winGame" => add(&mut unit, "win", 1.0),
            "conditional" => {
                let (then, other) = (payoff(effect.get("then")), payoff(effect.get("else")));
                let sum = |unit: &Map<Sym, f64>| unit.values().fold(0.0, |s, v| s + v);
                let best = if sum(&then) >= sum(&other) {
                    then
                } else {
                    other
                };
                best.iter().for_each(|(k, v)| add(&mut unit, k, *v));
            }
            "optionalEffects" => payoff(effect.get("effects"))
                .iter()
                .for_each(|(k, v)| add(&mut unit, k, *v)),
            _ => {}
        }
    }
    unit
}

/// The stat an event listens to; None for one on the card itself, one of each turn, or one that is not read.
fn event_stat(event: &Ir) -> Option<Ir> {
    let kind = event.kind();
    if is_self(event.get("object"))
        || is_self(event.get("source"))
        || matches!(kind, "wouldEnterBattlefield" | "stepBegan")
    {
        return None;
    }
    let moved = |subject: &str, owner: &str, where_: &Ir, from: Ir, to: Ir| ir!({"stat": "event", "event": "move", "subject": subject, "owner": owner, "where": where_, "from": from, "to": to});
    let player = event.get("player");
    Some(match kind {
        "eventPattern" if event.get("lemma").text() == "move" => {
            let subject = event.get("subject");
            let inner = if subject.get("object").is_map() {
                subject.get("object")
            } else {
                subject
            };
            let owner = inner
                .get("owner")
                .or(inner.get("controller"))
                .or(inner.get("player"));
            let kind = if inner.get("kind").truthy() {
                inner.get("kind").py_str()
            } else {
                "cards".to_string()
            };
            moved(
                &kind,
                side(owner),
                inner.get("where"),
                event.get("from").clone(),
                event.get("to").clone(),
            )
        }
        "permanentDied" => moved(
            "permanents",
            side(player),
            event.get("where"),
            "battlefield".into(),
            "graveyard".into(),
        ),
        "cardsLeftGraveyard" => moved(
            "cards",
            side(player),
            event.get("where"),
            "graveyard".into(),
            Ir::Null,
        ),
        "permanentEntered" => moved(
            "permanents",
            side(player.or(event.get("controller"))),
            event.get("where"),
            Ir::Null,
            "battlefield".into(),
        ),
        "cardDrawn" => {
            let who = if event.get("opponentOfSourceController").truthy() {
                "opponent"
            } else {
                side(player)
            };
            let except: Ir = if event.get("exceptFirstInDrawStep").truthy() {
                "firstInDrawStep".into()
            } else {
                Ir::Null
            };
            ir!({"stat": "event", "event": "draw", "player": who, "except": except})
        }
        "spellCast" => {
            ir!({"stat": "event", "event": "cast", "player": side(player.or(event.get("caster"))), "where": event.get("where")})
        }
        "landPlayed" => ir!({"stat": "event", "event": "landPlay", "player": side(player)}),
        _ => return None,
    })
}

/// Bound looks at the library top: binding id -> how many cards.
fn bindings(rules: &[Ir]) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    for node in walk_all(rules) {
        if node.kind() == "lookAtTopCards" && node.get("bind").truthy() {
            out.insert(
                node.get("bind").py_str().into(),
                at_least_one(node.get("count")),
            );
        }
        if node.kind() == "bind" && node.get("value").kind() == "libraryTopCards" {
            out.insert(
                node.get("id").py_str().into(),
                at_least_one(node.get("value").get("count")),
            );
        }
    }
    out
}

/// The stat a count expression reads.
fn count_stat(node: &Ir, rules: &[Ir], keywords: &Set<Sym>) -> Option<Ir> {
    let cards = |zone: &Ir, where_: &Ir| ir!({"stat": "count", "of": "cards", "zone": zone.get("kind"), "owner": side(zone.get("player")), "where": where_});
    let where_ = node.get("where");
    match node.kind() {
        "countPermanents" => {
            Some(ir!({"stat": "count", "of": "permanents", "controller": side(node.get("player")), "where": where_}))
        }
        "countCards" => Some(cards(node.get("zone"), where_)),
        "countDistinctCardTypes" => {
            let zone = node.get("zone");
            Some(ir!({"stat": "count", "of": "distinctCardTypes", "zone": zone.get("kind"), "owner": side(zone.get("player"))}))
        }
        "countDistinctPermanentNames" => {
            Some(ir!({"stat": "count", "of": "distinctNames", "controller": side(node.get("player")), "where": where_}))
        }
        // the delve decision: cards exiled from my graveyard to pay the spell
        "countDecisionCardsMatching" => keywords.iter().any(|k| *k == *"delve")
            .then(|| ir!({"stat": "count", "of": "cards", "zone": "graveyard", "owner": "me", "where": where_})),
        "countEventsThisTurn" => {
            event_stat(&ir!({"kind": node.get("event"), "where": where_})).map(|event| event.with("window", "thisTurn"))
        }
        "countCounters" => is_self(node.get("object"))
            .then(|| ir!({"stat": "count", "of": "counters", "object": "self", "counter": node.get("counter")})),
        "countObjects" => {
            let objects = node.get("objects");
            match objects.kind() {
                "cardsInZone" => Some(cards(objects.get("zone"), objects.get("where"))),
                "filterObjects" if objects.get("objects").kind() == "boundObjects" => {
                    let top = bindings(rules).get(&Sym::from(objects.get("objects").get("binding").py_str())).copied()?;
                    Some(ir!({"stat": "count", "of": "cards", "zone": "library", "top": top, "owner": "me",
                              "where": objects.get("where")}))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn keywords(rules: &[Ir]) -> Set<Sym> {
    rules
        .iter()
        .filter(|r| r.kind() == "keywordAbility")
        .map(|r| r.get("ability").get("kind").py_str().into())
        .collect()
}

/// Indexes of sibling conditionals whose conditions are X and not X (sequenced branches: amass).
fn complementary(effects: &[Ir]) -> Set<usize> {
    let conditions: Vec<(usize, &Ir)> = effects
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind() == "conditional")
        .map(|(i, e)| (i, e.get("condition")))
        .collect();
    let mut out: Set<usize> = Set::default();
    for (i, a) in &conditions {
        for (j, b) in &conditions {
            if i != j && a.kind() == "not" && a.get("operand") == *b {
                out.extend([*i, *j]);
            }
        }
    }
    out
}

/// `{"operator", "value"}`, or the colours of a devotion instead of the value.
#[derive(Clone, Debug)]
struct Limit {
    operator: Ir,
    value: Option<i64>,
    devotion: Option<Vec<Sym>>,
    negated: bool,
}

/// (stat, threshold) of each atom of a condition.
fn threshold(expr: &Ir, rules: &[Ir], keywords: &Set<Sym>) -> Vec<(Option<Ir>, Option<Limit>)> {
    match expr.kind() {
        "and" | "or" => expr
            .get("operands")
            .items()
            .iter()
            .flat_map(|o| threshold(o, rules, keywords))
            .collect(),
        "not" => threshold(expr.get("operand"), rules, keywords)
            .into_iter()
            .map(|(stat, limit)| {
                (
                    stat,
                    limit.map(|limit| Limit {
                        negated: true,
                        ..limit
                    }),
                )
            })
            .collect(),
        "compare" => {
            let (left, right, operator) =
                (expr.get("left"), expr.get("right"), expr.get("operator"));
            let (counted, value, operator) = if COUNT_KINDS.contains(&left.kind()) {
                (left, right, operator.clone())
            } else {
                let turned: Ir = match operator.text() {
                    "<" => ">".into(),
                    ">" => "<".into(),
                    "<=" => ">=".into(),
                    ">=" => "<=".into(),
                    _ => operator.clone(),
                };
                (right, left, turned)
            };
            if !COUNT_KINDS.contains(&counted.kind()) {
                return vec![(None, None)];
            }
            let stat = count_stat(counted, rules, keywords);
            let n = int(value);
            let limit = |value, devotion| {
                Some(Limit {
                    operator: operator.clone(),
                    value,
                    devotion,
                    negated: false,
                })
            };
            if n.is_none()
                && stat.is_some()
                && let Some(colours) = bound_devotion(value, rules)
            {
                return vec![(stat, limit(None, Some(colours)))];
            }
            vec![(stat, n.and_then(|n| limit(Some(n), None)))]
        }
        "controlsPermanent" => {
            let stat = ir!({"stat": "count", "of": "permanents", "controller": "me", "where": expr.get("where")});
            vec![(
                Some(stat),
                Some(Limit {
                    operator: ">=".into(),
                    value: Some(1),
                    devotion: None,
                    negated: false,
                }),
            )]
        }
        _ => vec![(None, None)],
    }
}

/// The colours of a devotion the value reads, directly or through a `bind` (whereX).
fn bound_devotion(value: &Ir, rules: &[Ir]) -> Option<Vec<Sym>> {
    if value.kind() == "boundValue" {
        let bound =
            walk_all(rules).find(|n| n.kind() == "bind" && n.get("id") == value.get("id"))?;
        return bound_devotion(bound.get("value"), rules);
    }
    (value.kind() == "devotion" && side(value.get("player")) == "me").then(|| {
        value
            .get("colors")
            .items()
            .iter()
            .map(|c| c.py_str().into())
            .collect()
    })
}

/// The devotion a permanent gives by itself once on the battlefield: its own pips of those colours.
fn devotion_floor(card: &Ir, colours: &[Sym]) -> i64 {
    let line = if card.get("typeLine").truthy() {
        card.get("typeLine").py_str()
    } else {
        String::new()
    };
    if line.contains("Instant") || line.contains("Sorcery") {
        return 0;
    }
    let letters: Vec<&str> = colours
        .iter()
        .map(|c| match c.as_str() {
            "White" => "W",
            "Blue" => "U",
            "Black" => "B",
            "Red" => "R",
            "Green" => "G",
            other => other,
        })
        .collect();
    parse_cost(card.get("manaCost"))
        .get("pips")
        .entries()
        .iter()
        .filter(|(pip, _)| letters.iter().any(|w| pip.contains(w)))
        .map(|(_, n)| n.num().unwrap_or(0.0) as i64)
        .sum()
}

struct Conditions<'a> {
    card: &'a Ir,
    rules: &'a [Ir],
    keywords: Set<Sym>,
    /// The (stat, threshold) already said.
    seen: Set<Ir>,
    floor: Option<i64>,
}

impl Conditions<'_> {
    /// A factor of the family `condition`; `wins`: it wins the game.
    fn push(&mut self, stat: Ir, limit: Option<Limit>, wins: bool) {
        let threshold = limit.as_ref().map_or(Ir::Null, |l| {
            let mut out = ir!({"operator": &l.operator, "value": l.value});
            if let Some(colours) = &l.devotion {
                out = out.with("devotion", colours.clone());
            }
            if l.negated {
                out.with("negated", true)
            } else {
                out
            }
        });
        // the same condition twice is one factor, the first: a win said after it is lost (`factors.py:560`)
        if !self.seen.insert(Ir::list([stat.clone(), threshold])) {
            return;
        }
        let library = ir!({"of": "cards", "owner": "me", "stat": "count", "where": Ir::Null, "zone": "library"});
        if let Some(limit) = limit.filter(|l| wins && stat == library && l.operator == *"<=") {
            let most = limit.value.unwrap_or(0);
            self.floor = Some(self.floor.unwrap_or(0).max(most));
        }
    }

    fn scan_list(&mut self, items: &[Ir]) {
        let skip = complementary(items);
        for (i, item) in items.iter().enumerate() {
            if skip.contains(&i) {
                self.scan(&item.without(&["condition"]))
            } else {
                self.scan(item)
            }
        }
    }

    fn scan(&mut self, node: &Ir) {
        if let Ir::List(items) = node {
            return self.scan_list(items);
        }
        let kind = node.kind();
        if !node.is_map() || COUNT_KINDS.contains(&kind) {
            return;
        }
        if node.get("condition").is_map() {
            let wins = kind == "conditional"
                && payoff(node.get("then"))
                    .iter()
                    .any(|(k, v)| *k == *"win" && *v != 0.0);
            for (stat, limit) in threshold(node.get("condition"), self.rules, &self.keywords) {
                let Some(stat) = stat else { continue };
                let limit = limit.map(|limit| match &limit.devotion {
                    Some(colours) => Limit {
                        value: Some(devotion_floor(self.card, colours)),
                        ..limit
                    },
                    None => limit,
                });
                self.push(stat, limit, wins);
            }
        }
        if kind == "staticAbility"
            && node.get("activeWhile").is_map()
            && node.get("activeWhile").kind() != "inZone"
        {
            for (stat, limit) in threshold(node.get("activeWhile"), self.rules, &self.keywords) {
                if let Some(stat) = stat {
                    self.push(stat, limit, false);
                }
            }
        }
        for (_, value) in node
            .entries()
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "condition" | "activeWhile"))
        {
            self.scan(value);
        }
    }
}

fn rules_of(card: &Ir) -> Vec<Ir> {
    card.get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map())
        .cloned()
        .collect()
}

/// The most cards my library may hold for the card to win the game: `card_factors`, its goals "win" with "<=" on the size of
/// my library. None: it has no such win.
pub fn library_win(card: &Ir) -> Option<i64> {
    let rules = rules_of(card);
    let mut found = Conditions {
        card,
        rules: &rules,
        keywords: keywords(&rules),
        seen: Set::default(),
        floor: None,
    };
    found.scan_list(&rules);
    found.floor
}

/// Cards left in my library by the card (Doomsday): a fixed choice from my library plus a move of the library minus it.
pub fn library_setter(card: &Ir) -> Option<i64> {
    let rules = rules_of(card);
    let library = |zones: &Ir| {
        let sets = if zones.kind() == "union" {
            zones.get("sets").items()
        } else {
            std::slice::from_ref(zones)
        };
        sets.iter().any(|z| {
            z.kind() == "cardsInZone"
                && z.get("zone").kind() == "library"
                && side(z.get("zone").get("player")) == "me"
        })
    };
    let mut chosen: Map<Sym, i64> = Map::default();
    for node in walk_all(&rules).filter(|n| n.kind() == "chooseCards" && library(n.get("from"))) {
        if let (Some(low), Some(high)) = (int(node.get("minimum")), int(node.get("maximum")))
            && low == high
        {
            chosen.insert(node.get("id").py_str().into(), low);
        }
    }
    walk_all(&rules)
        .filter(|n| n.kind() == "moveCards")
        .find_map(|node| {
            let cards = node.get("cards");
            if cards.kind() != "setDifference"
                || !library(cards.get("left"))
                || !matches!(node.get("to").kind(), "exile" | "graveyard")
            {
                return None;
            }
            chosen
                .get(&Sym::from(cards.get("right").get("decisionId").py_str()))
                .copied()
        })
}

/// Cards the card draws me, minus the cards it puts back from my hand (Brainstorm: 3 - 2).
pub fn net_draws(card: &Ir) -> i64 {
    let rules = rules_of(card);
    let (mut drawn, mut back) = (0, 0);
    for node in walk_all(&rules) {
        let from = node.get("from");
        if node.kind() == "drawCards" && side(node.get("player")) == "me" {
            drawn += at_least_one(node.get("count"));
        } else if node.kind() == "chooseCards"
            && from.kind() == "cardsInZone"
            && from.get("zone").kind() == "hand"
            && side(from.get("zone").get("player")) == "me"
        {
            let mut count = node.get("count").or(node.get("maximum"));
            if count.kind() == "minimum" {
                count = count
                    .get("operands")
                    .items()
                    .iter()
                    .find(|o| int(o).is_some())
                    .unwrap_or(&deepdeck_net::ir::NULL);
            }
            back += int(count).unwrap_or(0);
        }
    }
    (drawn - back).max(0)
}
