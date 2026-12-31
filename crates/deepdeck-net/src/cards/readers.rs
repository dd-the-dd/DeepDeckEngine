//! Port of `petri_ir.py`: readers of the Engine's rule IR shared by several rule families.
//!
//! Pure functions of a card definition, a rule or an effect node: types, faces, printed stats, keywords, targets,
//! modes, X and kicker. Nothing here names a card.

use crate::cards::card_fields::{is_digits, symbols};
use crate::cards::cast_profile::{entering_options, land_color_of, mana_units, matches};
use crate::cards::game_pieces::as_read;
use crate::cards::graph::{in_main, other};
use crate::cards::own_subtypes::with_own_subtypes;
use crate::expr::constant;
use crate::kinds::{
    ATTACKS_ALONE, BLOCKS_ONLY_FLYERS, DESTROYS_DAMAGED, Keywords, granted, is_combat_keyword,
    protection_choices,
};
use crate::pynum::pymax;
use crate::{Guard, Ir, Map, Set, Sym, ir, sym};
use std::borrow::Cow;
use std::rc::Rc;

/// Trigger events read from a permanent leaving the battlefield (`zone_change_signals`).
pub const LEAVE_EVENTS: [&str; 2] = ["permanentDied", "permanentLeftBattlefield"];
/// The id of the decision that announces X as a spell is cast or an ability activated.
pub const X_DECISION: &str = "xValue";
/// The condition of an enter trigger that works only for a permanent its controller cast (`etb_if`).
pub const WAS_CAST: &str = "wasCast";
/// `prevent:side:source:protected`: the player has protection from everything (CR 702.16).
pub const PROTECTED: &str = "protected";
pub const PERMANENT_TYPES: [&str; 6] = [
    "Artifact",
    "Battle",
    "Creature",
    "Enchantment",
    "Land",
    "Planeswalker",
];
/// Keywords that cast a card from its owner's graveyard, and where the spell goes after.
pub const GRAVEYARD_CASTS: [(&str, &str); 5] = [
    ("flashback", "exile"),
    ("escape", "exile"),
    ("jumpStart", "exile"),
    ("retrace", "graveyard"),
    ("graveyardCastWithDiscard", "graveyard"),
];
/// The places of the cards given to cast (`Give::zone`; `givenReady:`, a suspended creature: it comes with haste).
pub const GIVEN: [&str; 5] = [
    "given:",
    "givenAway:",
    "givenKept:",
    "givenReady:",
    "copied:",
];
/// Counter kinds the net keeps elsewhere: a creature kind's body and bonus, loyalty, lore, poison.
pub const OWN_COUNTERS_ELSEWHERE: [&str; 5] = ["+1/+1", "-1/-1", "loyalty", "lore", "poison"];
/// Keywords the net reads as a flag on a creature (`read_flags`), with no kind of its own.
pub const FLAG_KEYWORDS: [&str; 5] = [
    "flying",
    "lifelink",
    "deathtouch",
    "haste",
    "indestructible",
];
/// The name suffix of a card that came back with other types ("it's an enchantment").
pub const RETURNED_AS: &str = " (no creature)";
/// The value an event gives its triggers ("that much"), by the decision id they read it from.
pub const EVENT_AMOUNTS: [(&str, &str); 3] = [
    ("lifeGained", "lifeGainedAmount"),
    ("lifeLost", "lifeLostAmount"),
    ("combatDamageToPlayer", "damageAmount"),
];
pub const OWN_REMOVALS: [&str; 4] = [
    "destroyPermanent",
    "exilePermanent",
    "returnToOwnersHand",
    "modifyPowerToughness",
];
pub const OPTIONAL_EFFECTS: [&str; 2] = ["optionalPayCostPerformEffects", "optionalAction"];
pub const SPELL: &str = "isSpell";
pub const ACTIVATED: &str = "isActivatedAbility";
pub const TRIGGERED: &str = "isTriggeredAbility";

pub fn own_counter_elsewhere(counter: &str) -> bool {
    OWN_COUNTERS_ELSEWHERE.contains(&counter)
}
/// `GRAVEYARD_CASTS.get(keyword)`.
pub fn graveyard_cast(keyword: &str) -> Option<&'static str> {
    GRAVEYARD_CASTS
        .iter()
        .find(|(k, _)| *k == keyword)
        .map(|(_, to)| *to)
}
/// `EVENT_AMOUNTS.get(event)`.
pub fn event_amount(event: &str) -> Option<&'static str> {
    EVENT_AMOUNTS
        .iter()
        .find(|(k, _)| *k == event)
        .map(|(_, id)| *id)
}
/// `KEYWORD_COUNTERS.get(counter)`: the keyword a counter gives (CR 122.1b).
pub fn keyword_counter(counter: &str) -> Option<&'static str> {
    Some(match counter {
        "flying" => "flying",
        "first strike" => "firstStrike",
        "double strike" => "doubleStrike",
        "deathtouch" => "deathtouch",
        "haste" => "haste",
        "hexproof" => "hexproof",
        "indestructible" => "indestructible",
        "lifelink" => "lifelink",
        "menace" => "menace",
        "reach" => "reach",
        "trample" => "trample",
        "vigilance" => "vigilance",
        _ => return None,
    })
}

/// "Put a flying counter on target creature": (the target, the keyword).
pub fn keyword_on_target(effect: &Ir) -> Option<(Sym, &'static str)> {
    let on = effect.get("permanent");
    if effect.kind() != "putCounters" || on.kind() != "chosenTarget" {
        return None;
    }
    let keyword = keyword_counter(effect.get("counter").text())?;
    Some((on.get("id").sym()?, keyword))
}

/// `str(value)`.
fn text(value: &Ir) -> Sym {
    value.py_str().into()
}
/// `str(value or "")`.
fn text_or(value: &Ir) -> String {
    if value.truthy() {
        value.py_str()
    } else {
        String::new()
    }
}
fn is_false(value: &Ir) -> bool {
    matches!(value, Ir::Bool(false))
}
/// `[e for e in value or [] if isinstance(e, Mapping)]`.
fn maps(value: &Ir) -> Vec<&Ir> {
    value.items().iter().filter(|e| e.is_map()).collect()
}
/// `rule.get("activeFaceIndex", 0) in (0, None)`.
pub fn on_front(rule: &Ir) -> bool {
    let face = rule.get("activeFaceIndex");
    face.is_null() || *face == Ir::Int(0)
}
fn creature() -> Ir {
    ir!({"kind": "cardTypeContains", "value": "Creature"})
}
/// "it would enter the battlefield", of the card itself.
pub fn enters_itself(rule: &Ir) -> bool {
    let event = rule.get("event");
    rule.kind() == "replacementEffect"
        && event.kind() == "wouldEnterBattlefield"
        && event.get("object").kind() == "self"
}

pub fn creatures_may_match(where_: &Ir) -> bool {
    match where_.kind() {
        "cardTypeContains" => where_.get("value").text() == "Creature",
        "and" => where_
            .get("operands")
            .items()
            .iter()
            .all(creatures_may_match),
        "or" => where_
            .get("operands")
            .items()
            .iter()
            .any(creatures_may_match),
        _ => true,
    }
}

pub fn definition(card: &Ir) -> Ir {
    crate::cards::graph::definition(card)
}

pub fn entry_copies(deck: &[Ir]) -> Rc<dyn Fn(&Ir) -> i64> {
    let key = |card: &Ir| {
        (
            text(definition(card).get("name")),
            text(card.find("section").unwrap_or(card.get("isSideboard"))),
        )
    };
    let quantity = |card: &Ir| card.get("quantity").or(&Ir::Int(1)).num().unwrap_or(1.0) as i64;
    let mut entries: Map<(Sym, Sym), i64> = Map::default();
    for card in deck {
        *entries.entry(key(card)).or_insert(0) += 1;
    }
    let mut several = deck.iter().filter(|card| quantity(card) > 1).peekable();
    let dealt =
        several.peek().is_some() && several.all(|card| entries[&key(card)] >= quantity(card));
    Rc::new(move |card| if dealt { 1 } else { quantity(card).max(1) })
}

pub fn main_deck(deck: &[Ir]) -> Vec<Ir> {
    let copies = entry_copies(deck);
    let mut out = Vec::new();
    for card in deck.iter().filter(|c| in_main(c)) {
        let read = as_read(&definition(card));
        out.extend(std::iter::repeat_n(read, copies(card) as usize));
    }
    out
}

pub fn wished(deck: &[Ir]) -> Vec<Ir> {
    let copies = entry_copies(deck);
    let mut side: Vec<Ir> = Vec::new();
    for c in deck {
        if (c.get("isSideboard").truthy() || c.get("section").text() == "sideboard")
            && definition(c).get("name").truthy()
        {
            side.extend(std::iter::repeat_n(
                with_own_subtypes(&definition(c)),
                copies(c) as usize,
            ));
        }
    }
    if side.is_empty() {
        return vec![];
    }
    let mut taken = Vec::new();
    let mut readers = main_deck(deck);
    while !readers.is_empty() {
        let named: Map<Sym, &Ir> = readers.iter().map(|r| (text(r.get("name")), r)).collect();
        let filters: Vec<&Ir> = named
            .values()
            .flat_map(|d| d.get("rules").walk())
            .filter(|n| n.kind() == "chooseCards" && outside_game(n.get("candidates")))
            .map(|n| n.get("candidates").get("where"))
            .collect();
        let (found, left): (Vec<Ir>, Vec<Ir>) = side
            .into_iter()
            .partition(|d| filters.iter().any(|w| matches(d, w)));
        side = left;
        taken.extend(found.iter().cloned());
        readers = found;
    }
    taken
}

pub fn outside_game(candidates: &Ir) -> bool {
    candidates.get("zone").kind() == "outsideGame"
        || candidates
            .get("sets")
            .or(candidates.get("operands"))
            .items()
            .iter()
            .any(|part| part.get("zone").kind() == "outsideGame")
}

pub fn sends_itself(rules: &[Ir]) -> Option<Sym> {
    for rule in rules.iter().filter(|r| r.kind() == "spellAbility") {
        for e in rule.get("effects").items() {
            let own = ["cards", "object", "permanent"]
                .iter()
                .any(|key| e.get(key).kind() == "self");
            let zone = match e.kind() {
                "moveCards" => e.get("to").kind(),
                "returnToOwnersHand" => "hand",
                "putPermanentOnOwnerLibrary" => "library",
                _ => "",
            };
            if own && matches!(zone, "exile" | "library" | "hand") {
                return Some(zone.into());
            }
        }
    }
    None
}

/// A printed number: None for a star, or nothing printed.
fn printed(value: &Ir) -> Option<f64> {
    let text = text_or(value);
    is_digits(text.trim_start_matches('-')).then(|| text.parse().unwrap_or(0.0))
}
pub fn power(definition: &Ir) -> f64 {
    printed(definition.get("power")).unwrap_or(0.0)
}

pub fn mana_added(rule: &Ir) -> Vec<(Option<Sym>, Map<Sym, i64>)> {
    let effects = rule.get("effects").walk();
    let added: Vec<&Ir> = effects
        .iter()
        .copied()
        .filter(|n| n.kind() == "addMana")
        .map(|n| n.get("mana"))
        .collect();
    if let [only] = added[..]
        && only.kind() == "chooseColor"
    {
        let one = mana_units(only).len();
        if one > 1 {
            return ["W", "U", "B", "R", "G"]
                .map(|c| (Some(c.into()), Map::from_iter([(Sym::from(c), one as i64)])))
                .into();
        }
    }
    let mut units: Vec<Sym> = Vec::new();
    for mana in added {
        let picks: Vec<Vec<Sym>> = if mana.kind() == "chooseOne" {
            mana.get("options").items().iter().map(mana_units).collect()
        } else {
            vec![]
        };
        if !picks.is_empty()
            && picks
                .iter()
                .all(|p| p.len() == 1 && p[0].chars().count() == 1)
        {
            let colors: Set<Sym> = picks.iter().map(|p| p[0]).collect();
            units.push(colors.iter().map(|c| c.as_str()).collect::<String>().into()); // one of these colours
        } else {
            let more = mana_units(mana);
            units.extend(if more.is_empty() {
                vec!["C".into()]
            } else {
                more
            });
        }
    }
    if units.is_empty() {
        return vec![];
    }
    let options: Vec<Sym> = units
        .into_iter()
        .map(|u| if u == "*" { "WUBRG".into() } else { u })
        .collect();
    let letters = |unit: Sym| {
        unit.as_str()
            .chars()
            .map(|c| Sym::from(c.to_string()))
            .collect::<Vec<Sym>>()
    };
    let choices: Vec<Option<Sym>> = if options.len() == 1 && options[0].len() > 1 {
        letters(options[0]).into_iter().map(Some).collect()
    } else {
        vec![None]
    };
    choices
        .into_iter()
        .map(|choice| {
            let mut added: Map<Sym, i64> = Map::default();
            for unit in &options {
                *added
                    .entry(choice.unwrap_or_else(|| letters(*unit)[0]))
                    .or_insert(0) += 1;
            }
            (choice, added)
        })
        .collect()
}

pub fn gives_free_casts(modifier: &Ir) -> bool {
    modifier.kind() == "castingPermission"
        && modifier.get("withoutPayingManaCost").truthy()
        && modifier.get("sourceZone").text() == "hand"
        && !modifier.get("onceEachTurn").truthy()
        && !modifier.get("additionalCost").truthy()
        && (modifier.get("players").kind() == "eachPlayer"
            || controller_of_self(modifier.get("players")))
}

/// "You may cast this card from your graveyard", for its cost and at its timing: the statics of the card that say so there,
/// each with its place among its rules.
pub fn own_graveyard_casts(definition: &Ir) -> impl Iterator<Item = (usize, &Ir)> {
    own_casts_from(definition, "graveyard")
}
/// The same, from the graveyard or from exile ("from your graveyard or from exile": one static, a permission per zone).
pub fn own_casts_from<'a>(
    definition: &'a Ir,
    zone: &'static str,
) -> impl Iterator<Item = (usize, &'a Ir)> {
    let rules = definition.get("rules").items().iter().enumerate();
    rules.filter(move |(_, rule)| {
        let mut modifiers = rule.get("modifiers").items().iter();
        let works = rule.get("activeWhile").get("zone").kind();
        (works == zone || works == "graveyardOrExile")
            && modifiers.any(|modifier| casts_itself_from(modifier, zone))
    })
}
pub fn casts_itself_from(modifier: &Ir, zone: &str) -> bool {
    modifier.kind() == "castingPermission"
        && modifier.get("sourceZone").text() == zone
        && modifier.get("object").kind() == "self"
        && controller_of_self(modifier.get("players"))
        && ![
            "usingKeyword",
            "withoutPayingManaCost",
            "additionalCost",
            "onceEachTurn",
            "asThoughFlash",
            "where",
        ]
        .iter()
        .any(|k| modifier.get(k).truthy())
}

pub fn split_faces(definition: &Ir) -> Vec<Ir> {
    definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "rulesMarker")
        .map(|r| r.get("splitFaces"))
        .find(|f| f.is_list())
        .map_or(vec![], |faces| {
            faces
                .items()
                .iter()
                .filter(|f| f.get("name").truthy())
                .cloned()
                .collect()
        })
}

pub fn is_type(definition: &Ir, card_type: Sym) -> bool {
    match definition.get("typeLine") {
        Ir::Str(line) => line.contains(card_type.as_str()),
        Ir::Null if !definition.has("typeLine") => card_type.is_empty(),
        line => line.py_str().contains(card_type.as_str()),
    }
}

/// What a card is outside the battlefield: "as long as it isn't on the battlefield, it's a 1/1 Insect creature in addition to
/// its other types" (CR 604.3); as printed for the others.
pub fn off_battlefield(definition: &Ir) -> Cow<'_, Ir> {
    let rules = definition.get("rules").items();
    let Some(rule) = rules
        .iter()
        .find(|r| r.kind() == "characteristicsOutsideBattlefield")
    else {
        return Cow::Borrowed(definition);
    };
    let line = definition.get("typeLine").text();
    let (types, subtypes) = line.split_once('\u{2014}').unwrap_or((line, ""));
    let with = |held: &str, added: &str| {
        let mut words: Vec<&str> = held.split_whitespace().collect();
        for word in rule.get(added).items() {
            if !words.contains(&word.text()) {
                words.push(word.text());
            }
        }
        words.join(" ")
    };
    let (types, subtypes) = (with(types, "cardTypes"), with(subtypes, "subtypes"));
    let line = if subtypes.is_empty() {
        types
    } else {
        format!("{types} \u{2014} {subtypes}")
    };
    let mut card = definition.with("typeLine", line);
    for size in ["power", "toughness"] {
        if !rule.get(size).is_null() {
            card = card.with(size, rule.get(size).clone());
        }
    }
    Cow::Owned(card)
}

pub fn animation(definition: &Ir) -> Option<(i64, f64, f64, Set<Sym>)> {
    if is_type(definition, "Creature".into()) {
        return None;
    }
    for (index, rule) in definition.get("rules").items().iter().enumerate() {
        if rule.kind() != "activatedAbility" {
            continue;
        }
        let effects: Vec<&Ir> = rule
            .get("effects")
            .items()
            .iter()
            .filter(|e| {
                e.get("object").kind() == "self"
                    && e.get("duration").kind() == "untilEndOfCurrentTurn"
            })
            .collect();
        if !effects
            .iter()
            .any(|e| e.kind() == "addCardType" && e.get("cardType").text() == "Creature")
        {
            continue;
        }
        let Some(body) = effects.iter().find(|e| e.kind() == "setBasePowerToughness") else {
            continue;
        };
        let (power, toughness) = (body.get("power"), body.get("toughness"));
        if power.kind() != "integer" || toughness.kind() != "integer" {
            continue;
        }
        let keywords = effects
            .iter()
            .filter(|e| e.kind() == "grantKeyword" && e.get("keyword").truthy())
            .map(|e| text(e.get("keyword")));
        return Some((
            index as i64,
            number(power.get("value")),
            number(toughness.get("value")),
            keywords.collect(),
        ));
    }
    None
}

/// The colours the ability `animation` reads gives ("becomes a 2/1 blue Faerie creature"), with the path of the effect. None
/// when it gives none, or some that are not stated: the creature keeps those of its card.
pub fn animation_colors(definition: &Ir) -> Option<(Sym, Keywords)> {
    let (index, ..) = animation(definition)?;
    let effects = definition.get("rules").items()[index as usize].get("effects");
    let mut given = effects.items().iter().enumerate().filter(|(_, e)| {
        e.kind() == "setColors"
            && e.get("object").kind() == "self"
            && e.get("duration").kind() == "untilEndOfCurrentTurn"
            && e.get("colors").is_list()
    });
    let (at, effect) = given.next()?;
    let colors = effect.get("colors").items().iter().filter_map(Ir::sym);
    given
        .next()
        .is_none()
        .then(|| (sym!("rules[{index}].effects[{at}]"), colors.collect()))
}

/// What a permanent an ability chooses becomes (`animates_target`).
#[derive(Clone, Debug)]
pub struct Animated {
    pub where_: Ir,
    /// Whether it may choose a permanent of its controller's, and one of the other player's.
    pub own: bool,
    pub foe: bool,
    /// Its power and toughness; None: its mana value, both.
    pub body: Option<(f64, f64)>,
    pub keywords: Vec<Sym>,
    /// Until its controller's next turn, else until end of turn.
    pub until_next_turn: bool,
}
/// An activated ability that makes one chosen permanent a creature for a while ("up to one target noncreature artifact becomes
/// an artifact creature with power and toughness each equal to its mana value until your next turn"). None for another
/// ability, or one with a part that is not read.
pub fn animates_target(rule: &Ir) -> Option<Animated> {
    if rule.kind() != "activatedAbility" {
        return None;
    }
    let effects: Vec<&Ir> = rule.get("effects").items().iter().collect();
    let made = effects.iter().find(|e| {
        e.kind() == "addCardType"
            && e.get("cardType").text() == "Creature"
            && e.get("object").kind() == "chosenTarget"
    })?;
    let [chosen] = rule.get("declaration").get("decisions").items() else {
        return None;
    };
    let (object, lasts) = (made.get("object"), made.get("duration").kind());
    let read = |e: &&&Ir| {
        matches!(
            e.kind(),
            "addCardType" | "addSubtype" | "setBasePowerToughness" | "setColor" | "grantKeyword"
        ) && e.get("object") == object
            && e.get("duration").kind() == lasts
    };
    if chosen.kind() != "chooseTargets"
        || number(chosen.get("maximum")) != 1.0
        || chosen.get("id") != object.get("id")
        || !matches!(lasts, "untilNextTurn" | "untilEndOfCurrentTurn")
        || effects.iter().filter(read).count() != effects.len()
    {
        return None;
    }
    let body = effects
        .iter()
        .find(|e| e.kind() == "setBasePowerToughness")?;
    let sizes = [body.get("power"), body.get("toughness")];
    let its_value = |s: &&Ir| s.kind() == "manaValueOf" && s.get("object") == object;
    let body = if sizes.iter().all(its_value) {
        None
    } else if sizes.iter().all(|s| s.kind() == "integer") {
        Some((number(sizes[0].get("value")), number(sizes[1].get("value"))))
    } else {
        return None;
    };
    let candidates = chosen.get("candidates");
    let whose = candidates.get("controller").kind();
    let keywords = effects
        .iter()
        .filter(|e| e.kind() == "grantKeyword" && e.get("keyword").truthy());
    Some(Animated {
        where_: candidates.get("where").clone(),
        own: !matches!(whose, "opponentsOf" | "opponent"),
        foe: !matches!(whose, "controllerOf" | "you"),
        body,
        keywords: keywords.map(|e| text(e.get("keyword"))).collect(),
        until_next_turn: lasts == "untilNextTurn",
    })
}

pub fn permanent_types(definition: &Ir) -> Set<Sym> {
    PERMANENT_TYPES
        .iter()
        .map(|t| Sym::from(*t))
        .filter(|t| is_type(definition, *t))
        .collect()
}

pub fn keyword_abilities(definition: &Ir) -> Vec<Ir> {
    let mut found = Vec::new();
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.is_map() && on_front(r))
    {
        if rule.kind() == "keywordAbility" && rule.get("ability").is_map() {
            found.push(rule.get("ability").clone());
        } else if rule.kind() == "keywordAbilityGroup" {
            found.extend(maps(rule.get("abilities")).into_iter().cloned());
        }
    }
    found
}

pub fn destroys_damaged(rule: &Ir) -> bool {
    let (event, effects) = (rule.get("event"), rule.get("effects").items());
    rule.kind() == "triggeredAbility"
        && event.kind() == "damageDealtBySource"
        && event.get("source").kind() == "self"
        && event.get("combatOnly").truthy()
        && event
            .get("recipient")
            .get("where")
            .json(false)
            .contains("Creature")
        && !effects.is_empty()
        && effects.iter().all(|e| {
            e.kind() == "destroyPermanent" && e.get("permanent").kind() == "triggeringPermanent"
        })
}

/// Its keyword abilities, and the combat keywords a static of its own gives itself. // set order
pub fn keywords(definition: &Ir) -> Set<Sym> {
    let abilities = keyword_abilities(definition);
    let mut found: Set<Sym> = abilities.iter().map(|a| text(a.get("kind"))).collect();
    // printed protection from fixed colours (CR 702.16)
    found.extend(
        abilities
            .iter()
            .filter_map(|a| protection_choices(a, &[]))
            .flatten(),
    );
    let rules = definition.get("rules").items();
    if rules.iter().any(destroys_damaged) {
        found.insert(DESTROYS_DAMAGED.into());
    }
    for rule in rules
        .iter()
        .filter(|r| r.kind() == "staticAbility" && !r.get("condition").truthy() && on_front(r))
    {
        let while_ = rule.get("activeWhile");
        let zone = while_.get("zone");
        if (!while_.truthy() || !while_.has("kind") || while_.kind() == "inZone")
            && (!zone.truthy() || !zone.has("kind") || zone.kind() == "battlefield")
        {
            for m in rule.get("modifiers").items() {
                if m.kind() == "grantKeyword" && m.get("objects").kind() == "self" {
                    let name = m.get("keyword").py_str();
                    if is_combat_keyword(granted(&name)) {
                        found.insert(granted(&name).into());
                    }
                }
            }
        }
        if rule
            .get("modifiers")
            .items()
            .iter()
            .any(|m| blocks_only_flyers(m) && m.get("blockers").kind() == "self")
        {
            found.insert(BLOCKS_ONLY_FLYERS.into());
        }
        if rule
            .get("modifiers")
            .items()
            .iter()
            .any(|m| attacks_alone(m) && m.get("object").kind() == "self")
        {
            found.insert(ATTACKS_ALONE.into());
        }
    }
    found
}

/// "can only attack alone", said of the permanent itself or of the one an Aura enchants.
pub fn attacks_alone(modifier: &Ir) -> bool {
    modifier.kind() == "attackAlone"
        && matches!(modifier.get("object").kind(), "self" | "attachedPermanent")
}
pub fn blocks_only_flyers(modifier: &Ir) -> bool {
    modifier.kind() == "blockRestriction"
        && modifier
            .get("attackers")
            .get("where")
            .walk()
            .iter()
            .any(|n| {
                n.kind() == "not"
                    && n.get("operand").kind() == "hasKeyword"
                    && n.get("operand").get("value").text() == "flying"
            })
}

pub fn toughness(definition: &Ir) -> f64 {
    printed(definition.get("toughness")).unwrap_or_else(|| pymax(1.0, power(definition)))
}

/// Null for a card that asks none.
pub fn entry_discard(definition: &Ir) -> Ir {
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| enters_itself(r))
    {
        let Some(asked) = rule
            .get("decisions")
            .items()
            .iter()
            .find(|d| d.kind() == "payEntryCost")
        else {
            continue;
        };
        let gone = rule.get("replacement").items().iter().any(|e| {
            e.kind() == "conditional"
                && is_false(e.get("condition").get("value"))
                && e.get("then").items().iter().any(|x| {
                    x.kind() == "replaceEntryDestination"
                        && x.get("destination").text() == "graveyard"
                })
        });
        if gone && asked.get("cost").kind() == "discardCard" {
            let where_ = asked.get("cost").get("where");
            return if where_.truthy() {
                where_.clone()
            } else {
                ir!({"kind": "any"})
            };
        }
    }
    Ir::Null
}

/// The effects of a rule that let its controller cast cards of their graveyard until end of turn, at the card's mana cost and
/// timing: (the path, the filter, whether every such card there instead of a chosen one, the mark they get). `flash`, exiled
/// as it leaves the stack: flashback given, or "you may cast target card ..., exile it instead"; `mayCast`: a permission alone.
pub fn flashback_grants(definition: &Ir, index: i64) -> Vec<(Sym, Ir, bool, Sym)> {
    let mut found = Vec::new();
    let rule = usize::try_from(index)
        .ok()
        .and_then(|i| definition.get("rules").items().get(i))
        .unwrap_or(&crate::ir::NULL);
    for (path, effect) in effect_paths(rule.get("effects"), sym!("rules[{index}].effects")) {
        let ability = effect.get("ability");
        let action = effect.get("action");
        if effect.kind() == "grantPermission" && action.is_map() {
            let named = action.get("card").get("binding");
            let value = effect_paths(rule.get("effects"), "".into())
                .into_iter()
                .find(|(_, e)| e.kind() == "bind" && !named.is_null() && e.get("id") == named)
                .map_or(Ir::Null, |(_, e)| e.get("value").clone());
            let aimed = rule
                .get("declaration")
                .get("decisions")
                .items()
                .iter()
                .find(|d| {
                    value.kind() == "chosenTargets"
                        && d.is_map()
                        && d.get("id") == value.get("id")
                        && !d.get("condition").truthy()
                        && d.find("maximum").map_or(1.0, number) == 1.0
                })
                .map_or(&crate::ir::NULL, |d| d.get("candidates"));
            let zone = aimed.get("zone");
            if action.kind() == "cast"
                && action.get("normalCostsApply").truthy()
                && action.get("normalTimingApplies").truthy()
                && !action.get("alternativeManaCost").truthy()
                && effect.get("duration").kind() == "untilEndOfCurrentTurn"
                && controller_of_self(effect.get("player"))
                && zone.kind() == "graveyard"
                && controller_of_self(zone.get("player"))
            {
                let mark = if action.get("exileInsteadOfGraveyard").truthy() {
                    "flash"
                } else {
                    "mayCast"
                };
                found.push((path, aimed.get("where").clone(), false, mark.into()));
            }
            continue;
        }
        if effect.kind() != "grantAbility"
            || ability.kind() != "flashback"
            || ability.get("cost").kind() != "manaCostOf"
        {
            continue;
        }
        let mut cards = effect.get("object").clone();
        let each = cards.kind() == "cardsInZone";
        if !each {
            cards = target_decision(definition, path, &["object".into()])
                .map_or(Ir::Null, |d| d.get("candidates").clone());
        }
        let zone = cards.get("zone");
        let player = zone.get("player");
        if zone.kind() == "graveyard" && (controller_of_self(player) || player.kind() == "you") {
            found.push((path, cards.get("where").clone(), each, "flash".into()));
        }
    }
    found
}

pub fn copies_for_each_target(rule: &Ir) -> Option<Vec<Ir>> {
    let effects = maps(rule.get("effects"));
    if effects.len() != 1 || effects[0].kind() != "copyStackItem" {
        return None;
    }
    let alternatives = maps(effects[0].get("forEachOtherTarget").get("anyOf"));
    (!alternatives.is_empty() && alternatives.iter().all(|a| a.kind() == "permanents"))
        .then(|| alternatives.into_iter().cloned().collect())
}

pub fn damage_lifegain(rule: &Ir) -> bool {
    let (event, effects) = (rule.get("event"), rule.get("effects").items());
    let source = event.get("source");
    if rule.kind() != "triggeredAbility"
        || rule.get("condition").truthy()
        || event.kind() != "eventPattern"
        || event.get("lemma").text() != "dealDamage"
        || source.kind() != "attachedPermanent"
        || source.get("attachment").kind() != "self"
        || effects.len() != 1
        || effects[0].kind() != "gainLife"
    {
        return false;
    }
    let amount = effects[0].get("amount");
    amount.kind() == "decisionResult"
        && amount.get("decisionId").text() == "damageAmount"
        && controller_of_self(effects[0].get("player"))
}

pub fn spell_x(definition: &Ir) -> bool {
    x_counters(definition).is_some()
        || (is_type(definition, "Instant".into()) || is_type(definition, "Sorcery".into()))
            && text_or(definition.get("manaCost")).contains("{X}")
            && definition
                .get("rules")
                .items()
                .iter()
                .any(|r| r.kind() == "spellAbility" && mentions_x(r.get("effects")))
}

pub fn x_counters(definition: &Ir) -> Option<Sym> {
    if !text_or(definition.get("manaCost")).contains("{X}")
        || is_type(definition, "Creature".into())
    {
        return None;
    }
    definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "replacementEffect")
        .flat_map(|r| r.get("replacement").items())
        .find(|e| {
            e.kind() == "putEnteringCounters"
                && mentions_x(e.get("count"))
                && !own_counter_elsewhere(e.get("counter").text())
        })
        .map(|e| text(e.get("counter")))
}

pub fn counter_lock(rule: &Ir) -> Option<Sym> {
    let (event, effects) = (rule.get("event"), rule.get("effects").items());
    if rule.kind() != "triggeredAbility"
        || event.kind() != "spellCast"
        || !event.get("anyPlayer").truthy()
        || effects.len() != 1
        || effects[0].kind() != "counterSpell"
        || effects[0].get("spell").kind() != "triggeringStackObject"
    {
        return None;
    }
    let where_ = event.get("where");
    let right = where_.get("right");
    (where_.kind() == "compare"
        && where_.get("operator").text() == "=="
        && where_.get("left").kind() == "manaValueOf"
        && right.kind() == "countCounters"
        && right.get("object").kind() == "self")
        .then(|| text(right.get("counter")))
}

/// "Whenever a player casts a spell, if no mana was spent to cast it, counter that spell" (Lavinia, Vexing Bauble): `any`; "if
/// no colored mana was spent" (Void Mirror): `colored`.
pub fn free_lock(rule: &Ir) -> Option<&'static str> {
    fn spent(node: &Ir, asked: &mut Vec<Ir>) -> bool {
        if !node.is_map() {
            return false;
        }
        if node.kind() == "add" {
            return spent(node.get("left"), asked) && spent(node.get("right"), asked);
        }
        asked.push(node.get("symbol").clone());
        node.kind() == "manaSpentToCast"
            && node.get("spell").kind() == "triggeringSpell"
            && node
                .entries()
                .iter()
                .all(|(key, _)| matches!(key.as_str(), "kind" | "spell" | "symbol"))
    }
    let (event, effects, condition) = (
        rule.get("event"),
        rule.get("effects").items(),
        rule.get("condition"),
    );
    if rule.kind() != "triggeredAbility"
        || event.kind() != "spellCast"
        || event.get("where").truthy()
        || effects.len() != 1
        || effects[0].kind() != "counterSpell"
        || effects[0].get("spell").kind() != "triggeringStackObject"
        || condition.kind() != "compare"
        || !matches!(condition.get("operator").text(), "==" | "<=")
        || *condition.get("right") != ir!({"kind": "integer", "value": 0_i64})
    {
        return None;
    }
    let mut asked = vec![];
    if !spent(condition.get("left"), &mut asked) {
        return None;
    }
    if asked.len() == 1 && asked[0].is_null() {
        return Some("any");
    }
    let mut named: Vec<&str> = asked.iter().map(Ir::text).collect();
    named.sort_unstable();
    (named == ["B", "G", "R", "U", "W"]).then_some("colored")
}

pub fn counted_value(where_: &Ir) -> Option<(Sym, Ir)> {
    let parts: Vec<&Ir> = if where_.kind() == "and" {
        maps(where_.get("operands"))
    } else if where_.is_map() {
        vec![where_]
    } else {
        vec![]
    };
    let at = parts.iter().position(|part| {
        let (left, right) = (part.get("left"), part.get("right"));
        part.kind() == "compare"
            && part.get("operator").text() == "=="
            && left.kind() == "manaValueOf"
            && left.get("object").kind() == "candidate"
            && right.kind() == "countCounters"
            && right.get("object").kind() == "self"
    })?;
    let rest: Vec<Ir> = parts
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != at)
        .map(|(_, p)| (*p).clone())
        .collect();
    Some((
        text(parts[at].get("right").get("counter")),
        ir!({"kind": "and", "operands": rest}),
    ))
}

pub fn untaps_entered(rule: &Ir) -> bool {
    let (event, effects) = (rule.get("event"), rule.get("effects").items());
    rule.kind() == "triggeredAbility"
        && event.kind() == "permanentEntered"
        && !event.get("where").truthy()
        && matches!(event.get("entryState").get("tapped"), Ir::Bool(true))
        && effects.len() == 1
        && effects[0].kind() == "untapPermanent"
        && effects[0].get("permanent").kind() == "observedEventObject"
}

/// Cards an ability takes among those it looked at (`Dig`): how many, how many more under a condition, whether it
/// may take none, which ones, and where they go.
#[derive(Clone, Debug)]
pub struct Take {
    pub most: i64,
    pub more: Option<(i64, Ir)>,
    pub optional: bool,
    pub where_: Ir,
    pub to: Sym,
    pub id: Sym,
}

/// "Look at the top N cards, put M of them into your hand and the rest on the bottom"; or "mill N cards, you may
/// put one from among them into your hand" (`milled`). `look`: the quantity N.
#[derive(Clone, Debug)]
pub struct Dig {
    pub look: Ir,
    pub takes: Vec<Take>,
    pub rest: Sym,
    /// `Ir::ident` of each effect read.
    pub nodes: Set<usize>,
    pub milled: bool,
}

pub fn dig(rule: &Ir) -> Option<Dig> {
    if !rule.is_map() {
        return None;
    }
    let nodes = walk_effects(rule.get("effects"));
    let look = nodes
        .iter()
        .find(|e| e.kind() == "lookAtTopCards")
        .map(|e| (text(e.get("bind")), e))
        .or_else(|| {
            nodes
                .iter()
                .find(|e| e.kind() == "bind" && e.get("value").kind() == "libraryTopCards")
                .map(|e| (text(e.get("id")), e.get("value")))
        });
    let Some((looked, seen)) = look else {
        return mill_dig(&nodes);
    };
    if looked.contains("dread")
        || seen.get("count").kind() != "integer"
        || !controller_of_self(seen.get("zone").get("player"))
    {
        return None;
    }
    let among = format!("'binding': '{looked}'");
    let moves: Vec<&Ir> = nodes.iter().filter(|e| e.kind() == "moveCards").collect();
    let offered: Set<usize> = nodes
        .iter()
        .filter(|o| o.kind() == "optionalEffects")
        .flat_map(|o| walk_effects(o.get("effects")))
        .map(|e| e.ident())
        .collect();
    let (mut takes, mut used) = (Vec::new(), Set::default());
    for choice in &nodes {
        if choice.kind() != "chooseCards" || !choice.get("from").repr().contains(&among) {
            continue;
        }
        let move_ = moves
            .iter()
            .find(|m| m.get("cards").get("decisionId") == choice.get("id"))?;
        let mut to = move_.get("to").kind();
        if to == "exile" && move_.get("linkToSource").truthy() {
            to = "held"; // exiled with its source, which may let it be cast later (hideaway)
        }
        let fixed = !choice.get("count").is_null();
        let (count, more) = dig_count(if fixed {
            choice.get("count")
        } else {
            choice.get("maximum")
        });
        if !matches!(to, "hand" | "battlefield" | "held") {
            return None;
        }
        let least = choice.get("minimum");
        let least = if least.is_map() {
            least.get("value")
        } else {
            least
        };
        let optional = offered.contains(&choice.ident()) || !fixed && number(least) == 0.0;
        takes.push(Take {
            most: count?,
            more,
            optional,
            where_: choice.get("where").clone(),
            to: to.into(),
            id: text(choice.get("id")),
        });
        used.extend([choice.ident(), move_.ident()]);
    }
    let orders: Set<Sym> = nodes
        .iter()
        .filter(|e| e.kind() == "chooseOrder" && e.get("objects").repr().contains(&among))
        .map(|e| text(e.get("id")))
        .collect();
    let rest = moves.iter().find(|m| {
        !used.contains(&m.ident())
            && (m.get("cards").repr().contains(&among)
                || orders.contains(&text(m.get("cards").get("decisionId"))))
    });
    if takes.is_empty() {
        let (where_, read) = turned_by(&nodes, looked)?;
        let turn = Take {
            most: 1,
            more: None,
            optional: true,
            where_,
            to: "turns".into(),
            id: "".into(),
        };
        return Some(Dig {
            look: seen.get("count").clone(),
            takes: vec![turn],
            rest: "top".into(),
            nodes: read,
            milled: false,
        });
    }
    let rest = rest?;
    let away = rest.get("to");
    let where_ = if away.kind() == "library" && away.get("position").text() == "bottom" {
        "bottom"
    } else {
        away.kind()
    };
    if !matches!(where_, "bottom" | "graveyard") {
        return None;
    }
    used.insert(rest.ident());
    Some(Dig {
        look: seen.get("count").clone(),
        takes,
        rest: where_.into(),
        nodes: used,
        milled: false,
    })
}

pub fn turned_by(nodes: &[Ir], looked: Sym) -> Option<(Ir, Set<usize>)> {
    for node in nodes {
        let (test, then) = (node.get("condition"), node.get("then").items());
        let counted = if test.kind() == "compare" {
            test.get("left").get("objects")
        } else {
            &crate::ir::NULL
        };
        if node.kind() == "conditional"
            && !node.get("else").truthy()
            && test.get("operator").text() == ">="
            && *test.get("right").get("value") == Ir::Int(1)
            && counted.kind() == "filterObjects"
            && *counted.get("objects").get("binding") == Ir::Str(looked)
            && then.len() == 1
            && then[0].kind() == "transformPermanent"
            && then[0].get("object").kind() == "self"
        {
            return Some((
                counted.get("where").clone(),
                Set::from_iter([node.ident(), then[0].ident()]),
            ));
        }
    }
    None
}

pub fn mill_dig(nodes: &[Ir]) -> Option<Dig> {
    let mill = nodes.iter().find(|e| {
        e.kind() == "mill" && e.get("bind").truthy() && controller_of_self(e.get("player"))
    })?;
    let picks: Vec<&Ir> = nodes
        .iter()
        .filter(|e| e.kind() == "chooseCards" && e.get("from").get("binding") == mill.get("bind"))
        .collect();
    let [choice] = picks[..] else { return None };
    let (count, more) = dig_count(choice.get("count").or(choice.get("maximum")));
    let move_ = nodes.iter().find(|e| {
        e.kind() == "moveCards" && e.get("cards").get("decisionId") == choice.get("id")
    })?;
    let to = move_.get("to").kind();
    if !matches!(to, "hand" | "battlefield") {
        return None;
    }
    let take = Take {
        most: count?,
        more,
        optional: number(choice.get("minimum").get("value")) < 1.0,
        where_: choice.get("where").clone(),
        to: to.into(),
        id: text(choice.get("id")),
    };
    Some(Dig {
        look: mill.get("count").clone(),
        takes: vec![take],
        rest: "graveyard".into(),
        nodes: Set::from_iter([mill.ident(), choice.ident(), move_.ident()]),
        milled: true,
    })
}

/// A card an ability lets its controller cast at once without paying its mana cost: where it comes from ("held":
/// exiled with its source; "until": the first of the library a filter accepts; "random": one of the graveyard;
/// "search": one its controller searches their library for, `found` the filter of the search; "top": the card on top of
/// the library, revealed).
#[derive(Clone, Debug)]
pub struct Give {
    pub source: Sym,
    pub where_: Ir,
    pub copy: bool,
    pub rest: Sym,
    pub after: Sym,
    pub declined: Sym,
    /// `Ir::ident` of the effect that lets it be cast.
    pub cast: usize,
    pub nodes: Set<usize>,
    pub found: Ir,
    /// How its mana value compares with that of the spell whose cast made the ability trigger.
    pub limit: Option<Sym>,
}

impl Give {
    /// `Give(source, where)`, the rest by default.
    pub fn new(source: &str, where_: Ir) -> Self {
        Self {
            source: source.into(),
            where_,
            copy: false,
            rest: "exile".into(),
            after: "graveyard".into(),
            declined: "exile".into(),
            cast: 0,
            nodes: Set::default(),
            found: Ir::Null,
            limit: None,
        }
    }
    /// The places its card waits in, until it is cast or left.
    pub fn zone(&self) -> Sym {
        if self.copy {
            "copied"
        } else if self.after != "graveyard" {
            "givenAway"
        } else if self.declined == "hand" {
            "givenKept"
        } else {
            "given"
        }
        .into()
    }
}

pub fn cascade(mana_value: f64) -> Give {
    let lesser = ir!({
        "kind": "compare", "left": ir!({"kind": "manaValueOf", "object": ir!({"kind": "candidate"})}), "operator": "<",
        "right": ir!({"kind": "integer", "value": mana_value})
    });
    let nonland =
        ir!({"kind": "not", "operand": ir!({"kind": "cardTypeContains", "value": "Land"})});
    let where_ = ir!({"kind": "and", "operands": Ir::list([nonland, lesser])});
    Give {
        rest: "bottom".into(),
        declined: "bottom".into(),
        ..Give::new("until", where_)
    }
}

pub fn refers_to(node: &Ir, named: Sym) -> bool {
    match node {
        Ir::Map(entries) => {
            *node.get("decisionId") == Ir::Str(named)
                || *node.get("binding") == Ir::Str(named)
                || entries.iter().any(|(_, v)| refers_to(v, named))
        }
        Ir::List(items) => items.iter().any(|v| refers_to(v, named)),
        _ => false,
    }
}

pub fn gives(rule: &Ir) -> Option<Give> {
    if !rule.is_map() {
        return None;
    }
    let nodes = walk_effects(rule.get("effects"));
    let cast = nodes
        .iter()
        .find(|e| matches!(e.kind(), "castAnyNumber" | "castOneCard"))?;
    if !(cast.get("withoutPayingManaCost").truthy() || is_false(cast.get("normalCostsApply")))
        || !controller_of_self(cast.get("player"))
    {
        return None;
    }
    let cards = cast.get("cards");
    let named = text(cards.get("binding").or(cards.get("decisionId")));
    let is_named = |value: &Ir| *value == Ir::Str(named);
    let after: Sym = if cast.get("exileInsteadOfGraveyard").truthy() {
        "exile"
    } else {
        "graveyard"
    }
    .into();
    let mut done: Set<usize> = Set::from_iter([cast.ident()]);
    let base = |source: &str, where_: &Ir| Give {
        cast: cast.ident(),
        ..Give::new(source, where_.clone())
    };
    if cards.kind() == "cardsExiledWithSource" {
        return Some(Give {
            after,
            declined: "held".into(),
            nodes: done,
            ..base("held", &Ir::Null)
        });
    }
    if let Some(top) = crate::build::revealed_cards::top_card(&nodes, cast, named) {
        return Some(top);
    }
    let made = nodes.iter().find(|e| {
        (is_named(e.get("bind")) || is_named(e.get("stopCardBind"))) && e.ident() != cast.ident()
    });
    let moves = || nodes.iter().filter(|e| e.kind() == "moveCards");
    if let Some(made) = made {
        if made.kind() == "createCardCopy" && made.get("card").kind() == "cardExiledWithSource" {
            done.insert(made.ident());
            done.extend(
                nodes
                    .iter()
                    .filter(|e| e.kind() == "ceaseToExist")
                    .map(Ir::ident),
            );
            return Some(Give {
                copy: true,
                nodes: done,
                ..base("held", &Ir::Null)
            });
        }
        if made.kind() == "exileFromTopUntil"
            && is_named(made.get("stopCardBind"))
            && controller_of_self(made.get("zone").get("player"))
            && !nodes.iter().any(|e| e.kind() == "forEachPlayer")
        {
            let moved: Vec<&Ir> = moves()
                .filter(|e| {
                    let binding = e.get("cards").get("binding");
                    is_named(binding) || binding == made.get("bind")
                })
                .collect();
            let to = |own: bool, zone: &str| {
                moved.iter().any(|e| {
                    is_named(e.get("cards").get("binding")) == own && e.get("to").kind() == zone
                })
            };
            let rest: Sym = if to(false, "library") {
                "bottom"
            } else {
                "exile"
            }
            .into();
            let declined = if to(true, "hand") {
                "hand".into()
            } else {
                rest
            };
            done.insert(made.ident());
            done.extend(moved.iter().map(|e| e.ident()));
            return Some(Give {
                rest,
                after,
                declined,
                nodes: done,
                ..base("until", made.get("stopWhere"))
            });
        }
    }
    let pick = nodes
        .iter()
        .find(|e| e.kind() == "chooseCards" && is_named(e.get("id")))?;
    let candidates = pick.get("candidates");
    let zone = candidates.get("zone");
    if !controller_of_self(zone.get("player")) {
        return None;
    }
    if pick.get("selection").kind() == "random" && zone.kind() == "graveyard" {
        done.insert(pick.ident());
        done.extend(
            moves()
                .filter(|e| is_named(e.get("cards").get("decisionId")))
                .map(Ir::ident),
        );
        return Some(Give {
            after,
            nodes: done,
            ..base("random", candidates.get("where"))
        });
    }
    if zone.kind() == "library" && number(pick.get("maximum").or(&Ir::Int(1))) == 1.0 {
        let moved: Vec<&Ir> = moves()
            .filter(|e| refers_to(e.get("cards"), named))
            .collect();
        let left: Set<Sym> = moved
            .iter()
            .map(|e| text(e.get("to").get("kind")))
            .filter(|z| *z != "exile")
            .collect();
        if left.len() <= 1 {
            done.insert(pick.ident());
            done.extend(moved.iter().map(|e| e.ident()));
            let declined = left.first().copied().unwrap_or_else(|| "exile".into());
            return Some(Give {
                after,
                declined,
                nodes: done,
                found: candidates.get("where").clone(),
                ..base("search", cast.get("spellWhere"))
            });
        }
    }
    None
}

/// Cards an ability exiles that its controller may play from there, until the end of this turn or of their next one
/// (`lasts`): the top `count` of the library, or the whole hand (`count` Null).
#[derive(Clone, Debug)]
pub struct Exiled {
    pub count: Ir,
    pub lasts: bool,
    pub grant: usize,
    pub nodes: Set<usize>,
    /// What the permission asks of the card, Null for any.
    pub where_: Ir,
    /// It ends as their next turn begins, not as that turn ends.
    pub until_turn: bool,
    /// It lets them cast the card, not play it as a land.
    pub spells: bool,
}

impl Exiled {
    /// Whether the card must be read before it may be played (`filtered_exiles`).
    pub fn filtered(&self) -> bool {
        self.where_.truthy() || self.until_turn
    }
}

pub fn exiled_to_play(rule: &Ir) -> Option<Exiled> {
    if !rule.is_map() {
        return None;
    }
    let nodes = walk_effects(rule.get("effects"));
    for grant in &nodes {
        let action = grant.get("action");
        let lasts = match grant.get("duration").kind() {
            "untilEndOfCurrentTurn" => false,
            "untilEndOfNextTurn" => true,
            "untilNextTurn" if controller_of_self(grant.get("duration").get("player")) => true,
            _ => continue,
        };
        let until_turn = grant.get("duration").kind() == "untilNextTurn";
        let named = action.get("card").get("binding");
        if grant.kind() != "grantPermission"
            || !matches!(action.kind(), "play" | "cast")
            || named.is_null()
            || action.get("withoutPayingManaCost").truthy()
            || is_false(action.get("normalCostsApply"))
            || action.get("alternativeManaCost").truthy()
            || !controller_of_self(grant.get("player"))
        {
            continue;
        }
        let seen = nodes.iter().find(|e| {
            e.kind() == "bind" && e.get("id") == named && e.get("value").kind() == "libraryTopCards"
        });
        let away = nodes.iter().find(|e| {
            e.kind() == "moveCards"
                && e.get("to").kind() == "exile"
                && (if seen.is_some() {
                    e.get("cards").get("binding")
                } else {
                    e.get("bind")
                }) == named
        });
        let Some(away) = away else { continue };
        let mut done: Set<usize> = Set::from_iter([grant.ident(), away.ident()]);
        if let Some(seen) =
            seen.filter(|s| controller_of_self(s.get("value").get("zone").get("player")))
        {
            done.insert(seen.ident());
            return Some(Exiled {
                count: seen.get("value").get("count").clone(),
                lasts,
                grant: grant.ident(),
                nodes: done,
                where_: if until_turn {
                    action.get("where").clone()
                } else {
                    Ir::Null
                },
                until_turn,
                spells: action.kind() == "cast",
            });
        }
        let cards = away.get("cards");
        if !until_turn
            && cards.kind() == "cardsInZone"
            && !cards.get("where").truthy()
            && cards.get("zone").kind() == "hand"
            && controller_of_self(cards.get("zone").get("player"))
        {
            let quoted = format!("'{}'", named.py_str());
            done.extend(
                nodes
                    .iter()
                    .filter(|e| {
                        let count = e.get("count").repr();
                        e.kind() == "drawCards"
                            && count.contains("countObjects")
                            && count.contains(&quoted)
                    })
                    .map(Ir::ident),
            );
            return Some(Exiled {
                count: Ir::Null,
                lasts,
                grant: grant.ident(),
                nodes: done,
                where_: Ir::Null,
                until_turn: false,
                spells: false,
            });
        }
    }
    None
}

pub fn of_opponent(condition: &Ir) -> Ir {
    match condition {
        Ir::Map(_) if condition.kind() == "quantifiedPlayer" => ir!({
            "kind": "opponentsOf", "player": ir!({"kind": "controllerOf", "object": ir!({"kind": "self"})})
        }),
        Ir::Map(entries) => Ir::map(
            entries
                .iter()
                .map(|(key, value)| (*key, of_opponent(value))),
        ),
        Ir::List(items) => Ir::list(items.iter().map(of_opponent)),
        _ => condition.clone(),
    }
}

pub fn dig_count(given: &Ir) -> (Option<i64>, Option<(i64, Ir)>) {
    let whole = |value: &Ir| number(value.get("value")) as i64;
    match given {
        Ir::Int(n) => return (Some(*n), None),
        Ir::Bool(b) => return (Some(i64::from(*b)), None),
        _ => {}
    }
    match given.kind() {
        "integer" => (Some(whole(given)), None),
        "minimum" => (
            given
                .get("operands")
                .items()
                .iter()
                .find(|o| o.kind() == "integer")
                .map(whole),
            None,
        ),
        "conditionalValue" => match (
            dig_count(given.get("ifFalse")).0,
            dig_count(given.get("ifTrue")).0,
        ) {
            (Some(less), Some(more)) if more >= less => (
                Some(less),
                Some((more - less, given.get("condition").clone())),
            ),
            _ => (None, None),
        },
        _ => (None, None),
    }
}

pub fn amassed(rule: &Ir) -> Option<(f64, Ir)> {
    let (mut count, mut token) = (None, None);
    for node in walk_effects(rule.get("effects")) {
        if node.kind() == "putCounters"
            && army_counters(&node)
            && node.get("count").kind() == "integer"
        {
            count = Some(number(node.get("count").get("value")));
        } else if node.kind() == "createTokens"
            && node
                .get("token")
                .get("subtypes")
                .items()
                .iter()
                .any(|s| *s == "Army")
        {
            token = Some(node.get("token").clone());
        }
    }
    Some((count?, token?))
}

pub fn army_counters(node: &Ir) -> bool {
    node.get("permanent")
        .get("decisionId")
        .text()
        .ends_with("amassedArmy")
}

/// Null for a rule that is no earthbend.
pub fn earthbent(rule: &Ir) -> Ir {
    let effects = maps(rule.get("effects"));
    if !effects
        .iter()
        .any(|e| e.kind() == "emitAbilitySignal" && e.get("abilityId").text() == "earthbend")
    {
        return Ir::Null;
    }
    let mut count = effects
        .iter()
        .find(|e| bends_earth(e) && e.kind() == "putCounters")
        .map_or(&crate::ir::NULL, |e| e.get("count"));
    if count.kind() == "boundValue" {
        count = effects
            .iter()
            .find(|e| e.kind() == "bind" && e.get("id") == count.get("id"))
            .map_or(&crate::ir::NULL, |e| e.get("value"));
    }
    count.clone()
}

/// A permanent sacrificed as a card of its controller's graveyard enters, both chosen as targets (Goblin Welder):
/// the filter of each.
#[derive(Clone, Debug)]
pub struct Swap {
    pub leaves: Ir,
    pub enters: Ir,
}

pub fn swap(rule: &Ir) -> Option<Swap> {
    let mut done = maps(rule.get("effects"));
    while let [only] = done[..]
        && matches!(only.kind(), "conditional" | "simultaneous")
        && !only.get("else").truthy()
    {
        let conditional = only.kind() == "conditional";
        if conditional && !only.get("condition").py_str().contains("targetLegal") {
            return None;
        }
        done = maps(only.get(if conditional { "then" } else { "effects" }));
    }
    let moved = done.iter().find(|e| e.kind() == "moveCards")?;
    let gone = done.iter().find(|e| e.kind() == "sacrificePermanent")?;
    if done.len() != 2 {
        return None;
    }
    let chosen: Map<Sym, &Ir> = rule
        .get("declaration")
        .get("decisions")
        .items()
        .iter()
        .filter(|d| d.kind() == "chooseTargets")
        .map(|d| (text(d.get("id")), d.get("candidates")))
        .collect();
    let (permanent, card) = (
        text(gone.get("permanent").get("id")),
        text(moved.get("cards").get("id")),
    );
    let both: Set<Sym> = Set::from_iter([permanent, card]);
    let (leaves, enters) = (*chosen.get(&permanent)?, *chosen.get(&card)?);
    let owner =
        ir!({"kind": "controllerOf", "object": ir!({"kind": "chosenTarget", "id": permanent})});
    let to = moved.get("to");
    if both.len() != chosen.len()
        || *enters.get("zone") != ir!({"kind": "graveyard", "player": &owner})
        || to.kind() != "battlefield"
        || *to.get("player") != owner
        || to.get("tapped").truthy()
        || leaves.kind() != "permanents"
        || leaves.get("controller").truthy()
    {
        return None;
    }
    Some(Swap {
        leaves: leaves.get("where").clone(),
        enters: enters.get("where").clone(),
    })
}

pub fn raises(definition: &Ir) -> bool {
    definition
        .get("rules")
        .items()
        .iter()
        .map(|r| r.get("ability"))
        .any(|ability| {
            ability.kind() == "enchant"
                && matches!(ability.get("zone").kind(), "graveyard" | "anyGraveyard")
                && ability.get("where").py_str().contains("Creature")
        })
}

pub fn sacrifices_linked(definition: &Ir) -> bool {
    definition.get("rules").items().iter().any(|rule| {
        rule.kind() == "triggeredAbility"
            && rule.get("event").kind() == "permanentLeftBattlefield"
            && rule.get("effects").items().iter().any(|e| {
                e.kind() == "sacrificePermanent" && e.get("permanent").kind() == "linkedObject"
            })
    })
}

pub fn bends_earth(node: &Ir) -> bool {
    node.get("object")
        .or(node.get("permanent"))
        .or(node.get("trackedObject"))
        .get("id")
        .text()
        .starts_with("earthbendLand")
}

/// An additional cost a spell's caster may pay or decline (bargain, "you may sacrifice an artifact"): where the costs
/// are, the decision, the keyword that gives it, the costs, and the filters of the objects they choose (by decision id).
#[derive(Clone, Debug)]
pub struct AdditionalCost {
    pub path: Sym,
    pub decision: Sym,
    pub keyword: Option<Sym>,
    pub costs: Vec<Ir>,
    pub chosen: Ir,
}

pub fn optional_cost(definition: &Ir) -> Option<AdditionalCost> {
    for (r, rule) in definition.get("rules").items().iter().enumerate() {
        let declaration = rule.get("declaration");
        let decisions = maps(declaration.get("decisions"));
        let asked: Set<Sym> = decisions
            .iter()
            .filter(|d| {
                let options: Set<&str> = d.get("options").items().iter().map(Ir::text).collect();
                d.kind() == "chooseModes"
                    && options.len() == 2
                    && options.contains("decline")
                    && options.contains("pay")
            })
            .map(|d| text(d.get("id")))
            .collect();
        for (c, cost) in declaration
            .get("additionalCosts")
            .items()
            .iter()
            .enumerate()
        {
            if cost.kind() == "conditional"
                && let Some(made) = pays(cost.get("condition")).filter(|made| asked.contains(made))
            {
                return Some(AdditionalCost {
                    path: sym!("rules[{r}].declaration.additionalCosts[{c}]"),
                    decision: made,
                    keyword: rule.get("keywordProvenance").get("keyword").sym(),
                    costs: maps(cost.get("then")).into_iter().cloned().collect(),
                    chosen: Ir::map(
                        decisions
                            .iter()
                            .map(|d| (text(d.get("id")), d.get("candidates").get("where")))
                            .collect::<Map<_, _>>(),
                    ),
                });
            }
        }
    }
    None
}

pub fn pays(condition: &Ir) -> Option<Sym> {
    (condition.kind() == "selectionContains" && condition.get("value").text() == "pay")
        .then(|| text(condition.get("selection").get("decisionId")))
}

pub fn asks_kicked(definition: &Ir, condition: &Ir) -> bool {
    match condition.kind() {
        "wasKicked" => true,
        "selectionContains" => {
            optional_cost(definition).is_some_and(|option| pays(condition) == Some(option.decision))
        }
        "castChoiceMade" => optional_cost(definition).is_some_and(|option| {
            option.keyword.is_some()
                && condition.get("choice").sym() == option.keyword
                && condition.get("spell").kind() == "self"
        }),
        _ => false,
    }
}

pub fn land_color(rule: &Ir, modifier: &Ir) -> Option<Sym> {
    let objects = modifier.get("objects");
    if modifier.kind() != "addSubtype"
        || objects.kind() != "permanents"
        || rule.get("condition").truthy()
    {
        return None;
    }
    let whose = objects.get("controller").get("kind");
    if !whose.is_null() && !matches!(whose.text(), "eachPlayer" | "controllerOf" | "opponentsOf") {
        return None;
    }
    land_color_of(&modifier.get("subtype").py_str()).map(Sym::from)
}

pub fn kicker_branch(definition: &Ir, path: Sym) -> Option<Sym> {
    let parts: Vec<&str> = path.as_str().split('.').collect();
    for depth in 1..parts.len() {
        let node = node_at(definition.get("rules"), parts[..depth].join(".").into());
        if matches!(node.kind(), "conditional" | "conditionalEffect")
            && asks_kicked(definition, node.get("condition"))
            && let Some(branch) = ["then", "else"]
                .into_iter()
                .find(|branch| parts[depth].starts_with(branch))
        {
            return Some(branch.into());
        }
    }
    None
}

pub fn kicker(definition: &Ir) -> Option<(Sym, bool, Ir)> {
    if let Some(option) = optional_cost(definition) {
        let [cost] = &option.costs[..] else {
            return None;
        };
        if cost.kind() == "payMana" {
            return Some((text_or(cost.get("manaCost")).into(), false, Ir::Null));
        }
        let given = cost.get("permanent");
        return (given.kind() == "chosenObject" && cost.kind() == "sacrificePermanent").then(
            || {
                (
                    "".into(),
                    true,
                    option.chosen.get(&given.get("id").py_str()).clone(),
                )
            },
        );
    }
    for ability in keyword_abilities(definition) {
        if ability.kind() != "kicker" || ability.get("repeatable").truthy() {
            continue;
        }
        let mut pending: std::collections::VecDeque<Ir> = ability
            .get("cost")
            .is_map()
            .then(|| ability.get("cost").clone())
            .into_iter()
            .chain(maps(ability.get("costs")).into_iter().cloned())
            .collect();
        let (mut mana, mut sacrifices, mut where_) = (String::new(), 0, Ir::Null);
        while let Some(cost) = pending.pop_front() {
            if cost.get("costs").is_list() {
                pending.extend(maps(cost.get("costs")).into_iter().cloned()); // a composite cost: its parts
            } else if cost.kind() == "payMana" {
                mana += &text_or(cost.get("manaCost"));
            } else if cost.kind() == "sacrificePermanent"
                && number(cost.get("count").or(&Ir::Int(1))) == 1.0
                && cost.get("permanent").kind() != "self"
            {
                sacrifices += 1;
                where_ = cost.get("where").clone();
            } else {
                return None;
            }
        }
        if sacrifices > 1 || mana.is_empty() && sacrifices == 0 {
            return None;
        }
        return Some((mana.into(), sacrifices == 1, where_));
    }
    None
}

pub const IMPENDING: &str = " (impending ";
/// The permanent of a card cast for its impending cost while it has `n` time counters (`impending`).
pub fn impending_name(name: Sym, n: i64) -> Sym {
    sym!("{name}{IMPENDING}{n})")
}
/// Impending (CR 702.176): the mana it is cast for, and the time counters it enters with.
pub fn impending(definition: &Ir) -> Option<(Ir, i64)> {
    let mut held = definition.get("rules").items().iter();
    let ability = held
        .find(|r| r.kind() == "keywordAbility" && r.get("ability").kind() == "impending")?
        .get("ability");
    let (cost, counters) = (ability.get("cost"), ability.get("timeCounters"));
    let counters = match counters {
        Ir::Int(n) => *n as i64,
        _ if counters.kind() == "integer" => number(counters.get("value")) as i64,
        _ => return None,
    };
    let read = cost.kind() == "payMana" && !cost.get("manaCost").py_str().contains("{X}");
    (read && counters >= 1).then(|| (cost.get("manaCost").clone(), counters))
}
/// What the card is with `n` time counters: everything but a creature, and no creature subtype (CR 205.1b). It has its
/// own enter trigger with all of them only: with fewer it was there already.
pub fn impending_definition(definition: &Ir, n: i64, whole: bool) -> Ir {
    let line = definition.get("typeLine").py_str();
    let types: Vec<&str> = line
        .split('—')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .filter(|t| *t != "Creature")
        .collect();
    let own = |event: &Ir| {
        matches!(event.kind(), "enterBattlefield" | "declaredAttacker")
            && event.get("object").kind() == "self"
    };
    let enters = |rule: &Ir| {
        let (event, several) = (rule.get("event"), rule.get("event").get("events").items());
        rule.kind() == "triggeredAbility"
            && (own(event) || !several.is_empty() && several.iter().all(own))
    };
    let kept: Vec<Ir> = definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.get("ability").kind() != "impending" && (whole || !enters(r)))
        .cloned()
        .collect();
    definition
        .without(&["power", "toughness"])
        .with(
            "name",
            impending_name(definition.get("name").py_str().into(), n),
        )
        .with("typeLine", types.join(" "))
        .with("castAs", definition.get("typeLine").clone())
        .with("rules", kept)
}
/// Whether the net's name of a permanent says that it is no creature now (`returned_types`, `impending`).
pub fn no_creature(name: &str) -> bool {
    card_called(name) != name
}
/// The name of the card a permanent of the net is: without what the net adds to it while it is no creature.
pub fn card_called(name: &str) -> &str {
    let name = name.strip_suffix(RETURNED_AS).unwrap_or(name);
    name.split_once(IMPENDING).map_or(name, |(card, _)| card)
}

pub fn returned_types(rule: &Ir) -> Option<Vec<Sym>> {
    let (event, condition) = (rule.get("event"), rule.get("condition"));
    if rule.kind() != "triggeredAbility"
        || event.kind() != "permanentDied"
        || event.get("object").kind() != "self"
        || !condition.is_null()
            && (condition.kind() != "objectMatchesFilter"
                || condition.get("object").kind() != "self"
                || *condition.get("where") != creature())
    {
        return None;
    }
    let (mut moved, mut types) = (&crate::ir::NULL, Vec::new());
    for effect in rule.get("effects").items() {
        let kind = effect.kind();
        if kind == "moveCards"
            && effect.get("cards").kind() == "triggeringCard"
            && effect.get("to").kind() == "battlefield"
        {
            moved = effect.get("bind");
        } else if kind == "setCardTypes"
            && moved.truthy()
            && effect.get("duration").kind() == "permanent"
        {
            types = effect.get("cardTypes").items().iter().map(text).collect();
        } else if kind != "bind" || effect.get("value").get("binding") != moved {
            return None;
        }
    }
    (!types.is_empty() && !types.iter().any(|t: &Sym| *t == "Creature")).then_some(types)
}

/// `path.rsplit("[", 1)[0]`: the list that holds the node at `path`; None without a "[".
fn beside(definition: &Ir, path: Sym) -> Option<Ir> {
    let (list, _) = path.as_str().rsplit_once('[')?;
    Some(node_at(definition.get("rules"), list.into())).filter(Ir::is_list)
}
/// An `exilePermanent` at `path` that binds what it exiles.
fn bound_exile(definition: &Ir, path: Sym) -> Option<Ir> {
    Some(node_at(definition.get("rules"), path))
        .filter(|e| e.kind() == "exilePermanent" && e.get("bind").truthy())
}

pub fn castable_from_exile(definition: &Ir, path: Sym) -> Option<Sym> {
    let exile = bound_exile(definition, path)?;
    beside(definition, path)?
        .items()
        .iter()
        .filter(|n| n.kind() == "grantPermission")
        .find(|node| {
            let action = node.get("action");
            action.kind() == "cast"
                && action.get("card").get("binding") == exile.get("bind")
                && action.get("alternativeManaCost").truthy()
                && node.get("player").kind() == "ownerOf"
                && node.get("duration").kind() == "whileInExile"
        })
        .map(|node| text(node.get("action").get("alternativeManaCost")))
}

pub fn target_power_life(definition: &Ir) -> bool {
    let nodes = definition.get("rules").walk();
    let binds: Map<Sym, &Ir> = nodes
        .iter()
        .filter(|n| n.kind() == "bind")
        .map(|n| (text(n.get("id")), n.get("value")))
        .collect();
    let read = |node: &Ir, kind: &str| {
        let mut node = if node.kind() == "boundValue" {
            binds
                .get(&text(node.get("id")))
                .copied()
                .unwrap_or(&crate::ir::NULL)
        } else {
            node
        };
        if node.kind() == "maximum" {
            node = node
                .get("operands")
                .items()
                .iter()
                .find(|n| n.kind() != "integer")
                .unwrap_or(&crate::ir::NULL);
        }
        node.kind() == kind && node.get("object").kind() == "chosenTarget"
    };
    let gains: Vec<&&Ir> = nodes.iter().filter(|n| n.kind() == "gainLife").collect();
    gains.len() == 1
        && read(gains[0].get("amount"), "powerOf")
        && read(gains[0].get("player"), "controllerOf")
}

pub fn keyword_test(where_: &Ir, negated: bool) -> Option<Sym> {
    let test = if !negated {
        where_
    } else if where_.kind() == "not" {
        where_.get("operand")
    } else {
        return None;
    };
    (test.kind() == "hasKeyword").then(|| text(test.get("value")))
}

pub fn copied_keywords(rule: &Ir) -> Option<(Sym, Map<Sym, Sym>)> {
    let mut found: Map<Sym, Sym> = Map::default();
    let mut targets: Set<Sym> = Set::default();
    for effect in rule.get("effects").items() {
        let (tests, then) = (
            effect.get("condition").get("operands").items(),
            effect.get("then").items(),
        );
        if tests.len() != 2
            || then.len() != 1
            || effect.get("else").truthy()
            || effect.get("condition").kind() != "and"
            || tests.iter().any(|t| t.kind() != "objectMatchesFilter")
        {
            return None;
        }
        let aimed = tests[0].get("object");
        let keyword = keyword_test(tests[0].get("where"), false)?;
        let counter = own_counter(&then[0])?;
        if aimed.kind() != "chosenTarget"
            || tests[1].get("object").kind() != "self"
            || keyword_test(tests[1].get("where"), true) != Some(keyword)
            || keyword_counter(&counter) != Some(keyword.as_str())
        {
            return None;
        }
        targets.insert(text(aimed.get("id")));
        found.insert(keyword, counter);
    }
    if found.is_empty() || targets.len() != 1 {
        None
    } else {
        Some((targets[0], found))
    }
}

pub fn graveyard_keyword(effect: &Ir) -> Option<(Sym, Sym)> {
    let (condition, then) = (effect.get("condition"), effect.get("then").items());
    let (left, right) = (condition.get("left"), condition.get("right"));
    if effect.kind() != "conditional"
        || then.len() != 1
        || effect.get("else").truthy()
        || then[0].kind() != "grantKeyword"
        || left.kind() != "countCards"
        || condition.get("operator").text() != ">="
        || *right.get("value") != Ir::Int(1)
    {
        return None;
    }
    let (where_, zone, target) = (left.get("where"), left.get("zone"), then[0].get("object"));
    let tests = if where_.kind() == "and" {
        where_.get("operands").items()
    } else {
        &[]
    };
    let held = tests.iter().find_map(|t| keyword_test(t, false))?;
    if tests.len() != 2
        || !tests.contains(&creature())
        || zone.kind() != "graveyard"
        || zone.get("player").kind() != "controllerOf"
        || target.kind() != "eachPermanent"
        || target.get("player").kind() != "controllerOf"
        || *target.get("where") != creature()
        || then[0].get("duration").kind() != "untilEndOfCurrentTurn"
    {
        return None;
    }
    Some((text(then[0].get("keyword")), held))
}

pub fn trigger_modes(rule: &Ir) -> Option<(Sym, Vec<Sym>)> {
    let decision = rule
        .get("declaration")
        .get("decisions")
        .items()
        .iter()
        .find(|d| d.kind() == "chooseModes")?;
    let options: Vec<Sym> = decision.get("options").items().iter().map(text).collect();
    let one = |key: &str| decision.find(key).is_none_or(|n| number(n) == 1.0);
    let apart = rule.get("effects").items().iter().all(|e| {
        let alone = Ir::list([ir!({"effects": Ir::list([e.clone()])})]);
        selection_mode(&alone, "rules[0].effects[0]".into())
            .is_some_and(|mode| *decision.get("id") == Ir::Str(mode.0))
    });
    (one("maximum") && one("minimum") && options.len() >= 2 && apart)
        .then(|| (text(decision.get("id")), options))
}

pub fn entry_discards(definition: &Ir) -> Option<(Ir, Map<Sym, Sym>)> {
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "replacementEffect")
    {
        let steps = maps(rule.get("replacement"));
        let Some(discard) = steps.iter().find(|s| s.kind() == "discardEntryChoices") else {
            continue;
        };
        let chosen = rule
            .get("decisions")
            .items()
            .iter()
            .find(|d| d.get("id") == discard.get("decisionId"))
            .unwrap_or(&crate::ir::NULL);
        let mut gives: Map<Sym, Sym> = Map::default();
        for step in &steps {
            let left = step.get("condition").get("left");
            if left.kind() != "countDecisionCardsMatching" {
                continue;
            }
            let put = step
                .get("then")
                .items()
                .iter()
                .find(|e| e.kind() == "putEnteringCounters");
            if let (Some(keyword), Some(put)) = (keyword_test(left.get("where"), false), put)
                && keyword_counter(&put.get("counter").py_str()) == Some(keyword.as_str())
            {
                gives.insert(keyword, text(put.get("counter")));
            }
        }
        return (!gives.is_empty()).then(|| (chosen.get("where").clone(), gives));
    }
    None
}

/// The condition (Null for none) and the rule under it.
pub fn lifted_condition(rule: &Ir) -> (Ir, Ir) {
    if let [only] = rule.get("effects").items()
        && rule.get("condition").is_null()
        && only.kind() == "conditional"
        && !only.get("else").truthy()
        && only.get("condition").kind() == "compare"
    {
        return (
            only.get("condition").clone(),
            rule.with(
                "effects",
                Ir::list(only.get("then").items().iter().cloned()),
            ),
        );
    }
    (rule.get("condition").clone(), rule.clone())
}

pub fn found_by(rules: &Ir, path: Sym) -> Option<Sym> {
    let (index, _) = path.strip_prefix("rules[")?.split_once(']')?;
    let rule = rules.items().get(index.parse::<usize>().ok()?)?;
    let node = node_at(rules, path);
    let mut player = node.get("to").get("player").clone();
    if player.kind() == "boundValue" {
        player = walk_effects(rule.get("effects"))
            .iter()
            .find(|e| e.kind() == "bind" && e.get("id") == player.get("id"))
            .map_or(Ir::Null, |e| e.get("value").clone());
    }
    (matches!(player.kind(), "controllerOf" | "ownerOf")
        && player.get("object").kind() == "chosenTarget")
        .then(|| "target".into())
}

pub fn looked_cards(rules: &[Ir], path: Sym) -> bool {
    let decision = node_in(rules, path).get("cards").get("decisionId").text();
    ["surveil", "scry"].iter().any(|which| {
        ["Graveyard", "Bottom", "Top"]
            .iter()
            .any(|part| decision.contains(&format!("{which}{part}")))
    })
}

pub fn sacrifices_itself(node: &Ir) -> bool {
    node.kind() == "sacrificePermanent" && node.get("permanent").kind() == "self"
}

pub fn unless_escaped(rules: &[Ir], path: Sym) -> bool {
    let Some((held, index)) = path.as_str().rsplit_once(".then[") else {
        return false;
    };
    if !index.strip_suffix(']').is_some_and(is_digits) {
        return false;
    }
    let node = node_in(rules, held.into());
    let condition = node.get("condition");
    let operand = condition.get("operand");
    condition.kind() == "not"
        && operand.kind() == "castChoiceMade"
        && operand.get("choice").text() == "escape"
}

/// "..., then <this> if it was not paid": the conditional after a `tryPayCost`, its one effect.
fn if_unpaid<'a>(effects: &[&'a Ir]) -> Option<&'a Ir> {
    let [tried, after] = effects else { return None };
    let (condition, then) = (after.get("condition"), after.get("then").items());
    (tried.kind() == "tryPayCost"
        && after.kind() == "conditional"
        && condition.kind() == "costWasPaid"
        && is_false(condition.get("value"))
        && !after.get("else").truthy()
        && condition.get("decisionId") == tried.get("id")
        && then.len() == 1)
        .then(|| &then[0])
}

/// "This spell can't be countered" (CR 101.2, 113.6b): what the card says of itself, not of other spells.
pub fn uncounterable(definition: &Ir) -> bool {
    let rules = definition.get("rules").items().iter();
    rules
        .filter(|rule| rule.kind() == "staticAbility" && !rule.get("condition").truthy())
        .flat_map(|rule| rule.get("modifiers").items())
        .any(|m| m.kind() == "cantBeCountered" && m.get("object").kind() == "self")
}

/// "Whenever an opponent casts a spell, counter it unless that player pays {1}" (no ordinal, no other effect): the mana asked,
/// in generic mana. None for any other rule.
pub fn counter_tax(rule: &Ir) -> Option<f64> {
    let event = rule.get("event");
    if rule.kind() != "triggeredAbility"
        || event.kind() != "spellCast"
        || rule.get("condition").truthy()
        || !event.entries().iter().all(|(key, value)| {
            matches!(
                key.as_str(),
                "kind" | "where" | "opponentOfSourceController" | "anyPlayer"
            ) || !value.truthy()
        })
        || !(event.get("opponentOfSourceController").truthy() || event.get("anyPlayer").truthy())
    {
        return None;
    }
    let effects = maps(rule.get("effects"));
    if_unpaid(&effects).filter(|then| {
        then.kind() == "counterSpell" && then.get("spell").kind() == "triggeringStackObject"
    })?;
    let tried = effects[0];
    let cost = tried.get("cost");
    if cost.kind() != "payMana" || tried.get("player").kind() != "triggeringPlayer" {
        return None;
    }
    let digits = cost
        .get("manaCost")
        .text()
        .strip_prefix('{')?
        .strip_suffix('}')?;
    is_digits(digits).then(|| digits.parse().ok())?
}

pub fn unless_paid(rule: &Ir) -> Option<Ir> {
    let effects = maps(rule.get("effects"));
    if_unpaid(&effects).filter(|then| sacrifices_itself(then))?;
    Some(effects[0].get("cost").clone()).filter(Ir::is_map)
}

pub fn counter_unless(rule: &Ir) -> Option<(Ir, Set<Sym>)> {
    let event = rule.get("event");
    let effects = maps(rule.get("effects"));
    if event.kind() != "becameTarget"
        || event.get("object").kind() != "self"
        || event.get("turnOrdinal").truthy()
    {
        return None;
    }
    let then = if_unpaid(&effects)?;
    let by = event.get("targetingStackObject");
    if by.get("controller").kind() != "opponentsOf"
        || !matches!(then.kind(), "counterSpell" | "counterStackObject")
        || !then.repr().contains("'triggeringStackObject'")
    {
        return None;
    }
    let where_ = by.get("where").repr();
    let all = [SPELL, ACTIVATED, TRIGGERED];
    let asked: Set<Sym> = all
        .iter()
        .filter(|n| where_.contains(&format!("'{n}'")))
        .map(|n| Sym::from(*n))
        .collect();
    let empty = Ir::empty();
    let cost = effects[0].get("cost").or(&empty).clone();
    Some((
        cost,
        if asked.is_empty() {
            all.iter().map(|n| Sym::from(*n)).collect()
        } else {
            asked
        },
    ))
}

pub fn counters_abilities(definition: &Ir) -> bool {
    definition.get("rules").items().iter().any(|rule| {
        rule.kind() == "spellAbility"
            && walk_effects(rule.get("effects"))
                .iter()
                .any(|e| e.kind() == "counterStackObject")
            && rule
                .get("declaration")
                .get("decisions")
                .repr()
                .contains(TRIGGERED)
    })
}

pub fn own_counter(node: &Ir) -> Option<Sym> {
    if !matches!(node.kind(), "putCounters" | "removeCounters") {
        return None;
    }
    let counter = text_or(node.get("counter"));
    (node.get("permanent").or(node.get("object")).kind() == "self"
        && !counter.is_empty()
        && !own_counter_elsewhere(&counter))
    .then(|| counter.into())
}

/// The counters an ability has put on its own permanent when the effect at `path` happens (CR 608.2c, in the order written):
/// "put a burden counter on it, then draw a card for each burden counter on it" counts the new one.
pub fn counters_put_before(rules: &Ir, path: Sym) -> Map<Sym, f64> {
    fn number_in<'a>(text: &'a str, front: &str) -> Option<(usize, &'a str)> {
        let (digits, rest) = text.strip_prefix(front)?.split_once(']')?;
        Some((digits.parse().ok()?, rest))
    }
    let mut out: Map<Sym, f64> = Map::default();
    let Some((rule, rest)) = number_in(path.as_str(), "rules[") else {
        return out;
    };
    let Some((before, _)) = number_in(rest, ".effects[") else {
        return out;
    };
    let Some(rule) = rules.items().get(rule) else {
        return out;
    };
    for effect in rule.get("effects").items().iter().take(before) {
        let count = effect.get("count");
        if let Some(counter) = own_counter(effect)
            .filter(|_| effect.kind() == "putCounters" && count.kind() == "integer")
        {
            *out.entry(counter).or_insert(0.0) += number(count.get("value"));
        }
    }
    out
}

pub fn mana_value(definition: &Ir) -> f64 {
    if let given @ (Ir::Int(_) | Ir::Float(_)) = definition.get("manaValue") {
        return given.num().unwrap_or(0.0);
    }
    let cost = text_or(definition.get("manaCost"));
    let mut total = 0.0;
    for symbol in symbols(cost.split("//").next().unwrap_or("")) {
        let known = symbol
            .split('/')
            .filter(|p| is_digits(p))
            .filter_map(|p| p.parse::<f64>().ok())
            .reduce(pymax);
        total += known.unwrap_or(if matches!(symbol, "X" | "Y" | "Z") {
            0.0
        } else {
            1.0
        });
    }
    total
}

/// `re.findall(r"([A-Za-z_]+)(?:\[(\d+)\])?", path)`.
fn steps(path: &str) -> Vec<(&str, Option<usize>)> {
    let letter = |b: u8| b.is_ascii_alphabetic() || b == b'_';
    let (bytes, mut out, mut at) = (path.as_bytes(), Vec::new(), 0);
    while at < bytes.len() {
        if !letter(bytes[at]) {
            at += 1;
            continue;
        }
        let end = at + bytes[at..].iter().take_while(|b| letter(**b)).count();
        let name = &path[at..end];
        at = end;
        let index = path[end..]
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .map(|(digits, _)| digits)
            .filter(|d| is_digits(d));
        if let Some(digits) = index {
            at += digits.len() + 2;
        }
        out.push((
            name,
            index.map(|digits| digits.parse().unwrap_or(usize::MAX)),
        ));
    }
    out
}
fn follow<'a>(mut node: &'a Ir, steps: &[(&str, Option<usize>)]) -> &'a Ir {
    for (name, index) in steps {
        node = node.get(name);
        if let Some(index) = index {
            node = if node.is_list() {
                node.items().get(*index).unwrap_or(&crate::ir::NULL)
            } else {
                &crate::ir::NULL
            };
        }
    }
    node
}

/// The IR node at a provenance path (`rules[1].effects[0]`), or Null.
pub fn node_at(root: &Ir, path: Sym) -> Ir {
    match steps(&path)[..] {
        [] => ir!({"rules": root}),
        [("rules", None), ref rest @ ..] => follow(root, rest).clone(),
        [("rules", Some(index)), ref rest @ ..] if root.is_list() => {
            follow(root.items().get(index).unwrap_or(&crate::ir::NULL), rest).clone()
        }
        _ => Ir::Null,
    }
}
/// `node_at` of a list of rules held as a slice.
pub fn node_in(rules: &[Ir], path: Sym) -> Ir {
    match steps(&path)[..] {
        [("rules", Some(index)), ref rest @ ..] => {
            follow(rules.get(index).unwrap_or(&crate::ir::NULL), rest).clone()
        }
        _ => Ir::Null,
    }
}

pub fn target_decision(definition: &Ir, path: Sym, keys: &[Sym]) -> Option<Ir> {
    let rules = definition.get("rules");
    let effect = node_at(rules, path);
    let aimed = keys.iter().map(|k| effect.get(k)).find(|v| v.is_map())?;
    let rule = node_at(rules, path.as_str().split('.').next().unwrap_or("").into());
    if aimed.kind() == "decisionResult" && rule.is_map() {
        // chosen as the effect resolves: the `choosePermanents` it names
        return rule
            .get("effects")
            .walk()
            .into_iter()
            .find(|e| e.kind() == "choosePermanents" && e.get("id") == aimed.get("decisionId"))
            .cloned();
    }
    if !matches!(aimed.kind(), "chosenTarget" | "chosenTargets") {
        return None;
    }
    std::iter::once(&rule)
        .chain(rules.items())
        .flat_map(|r| r.get("declaration").get("decisions").items())
        .find(|d| d.is_map() && d.get("id") == aimed.get("id"))
        .cloned()
}

/// A `modifyPowerToughness` of a chosen target at `path`.
fn target_change(definition: &Ir, path: Sym) -> Option<Ir> {
    Some(node_at(definition.get("rules"), path))
        .filter(|e| e.kind() == "modifyPowerToughness" && e.get("object").kind() == "chosenTarget")
}
/// `{"kind": "integer", "value": <int>}`.
fn whole(value: &Ir) -> Option<i64> {
    match value.get("value") {
        Ir::Int(n) if value.kind() == "integer" => Some(*n),
        Ir::Bool(b) if value.kind() == "integer" => Some(i64::from(*b)),
        _ => None,
    }
}

pub fn shrink(definition: &Ir, path: Sym) -> Option<f64> {
    whole(target_change(definition, path)?.get("toughness"))
        .filter(|value| *value < 0)
        .map(|value| -value as f64)
}

pub fn kind_matches(
    definition: &Ir,
    keywords: &Keywords,
    where_: &Ir,
    matches: &dyn Fn(&Ir, &Ir) -> bool,
) -> bool {
    if !where_.is_map() {
        return true;
    }
    let became;
    let definition = if is_type(definition, "Creature".into()) {
        definition
    } else {
        // a land or an artifact that became a creature, still what it was
        became = definition.with(
            "typeLine",
            format!("Creature {}", text_or(definition.get("typeLine"))),
        );
        &became
    };
    let inner = |operand: &Ir| kind_matches(definition, keywords, operand, matches);
    match where_.kind() {
        "hasKeyword" => keywords.has(&where_.get("value").py_str()),
        "not" => !inner(where_.get("operand")),
        "and" => where_.get("operands").items().iter().all(inner),
        "or" => where_.get("operands").items().iter().any(inner),
        _ => matches(definition, where_),
    }
}

pub fn target_pump(definition: &Ir, path: Sym) -> Option<(f64, f64)> {
    let effect = target_change(definition, path)?;
    let (power, toughness) = (whole(effect.get("power"))?, whole(effect.get("toughness"))?);
    (toughness >= 0).then_some((power as f64, toughness as f64))
}

pub fn target_controllers(definition: &Ir, path: Sym) -> Set<Sym> {
    let sides = |names: &[&str]| names.iter().map(|n| Sym::from(*n)).collect();
    let Some(decision) = target_decision(
        definition,
        path,
        &["permanent".into(), "object".into(), "recipient".into()],
    ) else {
        return sides(&["foe"]);
    };
    let candidates = decision.get("candidates");
    let controller = candidates.get("controller");
    if !controller.is_map() {
        // "target creature you own": read as one its owner controls
        return if candidates.get("ownership").text() == "owned" {
            sides(&["own"])
        } else {
            sides(&["foe", "own"])
        };
    }
    let object = controller.get("object");
    match controller.kind() {
        "opponentsOf" | "opponent" => sides(&["foe"]),
        // "you don't control": every player but the source's controller
        "playersExcept"
            if controller.get("player").kind() == "controllerOf"
                && controller.get("player").get("object").kind() == "self" =>
        {
            sides(&["foe"])
        }
        "you" | "controllerOf" if !object.truthy() || object.kind() == "self" => sides(&["own"]),
        // "a permanent that player controls": who controls what destroyed one of yours
        "triggeringPlayer" if destroyed_by_foe(definition, path) => sides(&["foe"]),
        _ => sides(&["foe", "own"]),
    }
}
/// Is `path` in a rule that triggers on what an opponent destroys?
fn destroyed_by_foe(definition: &Ir, path: Sym) -> bool {
    let rule = path.as_str().split('.').next().unwrap_or("");
    let event = node_at(definition.get("rules"), rule.into());
    event.get("event").kind() == "opponentDestroyedControlledPermanent"
}

/// What becomes of a target exiled by an effect that also returns it (`flicker`).
#[derive(Clone, Debug)]
pub struct Flicker {
    /// The Engine's name of the step it returns at; None: it returns as the same effect goes on.
    pub step: Option<Sym>,
    /// Whether it returns under its owner's control (else under the control of the effect's).
    pub owner: bool,
    /// The +1/+1 counters it returns with.
    pub counters: f64,
    /// The +1/+1 counters the source gets if it returned under the source's controller's control.
    pub source_counters: f64,
    /// The effects read here (`Ir::ident`).
    pub read: Vec<usize>,
}

pub fn flicker(definition: &Ir, path: Sym) -> Option<Flicker> {
    let exile = bound_exile(definition, path)?;
    let siblings = beside(definition, path)?;

    fn back(exile: &Ir, node: &Ir, step: Option<Sym>, beside: &[Ir]) -> Option<Flicker> {
        let (to, cards) = (node.get("to"), node.get("cards"));
        if node.kind() == "moveCards"
            && to.kind() == "battlefield"
            && cards.kind() == "boundObjects"
            && cards.get("binding") == exile.get("bind")
        {
            let counters = to
                .get("enterWithCounters")
                .items()
                .iter()
                .filter(|c| c.get("counter").text() == "+1/+1")
                .fold(0.0, |sum, c| sum + number(c.get("count").get("value")));
            let (mut read, mut source_counters) = (vec![node.ident()], 0.0);
            for later in if step.is_some() { beside } else { &[] } {
                // "if it entered under your control, put a +1/+1 counter on this"
                let condition = later.get("condition");
                let sides = [condition.get("left"), condition.get("right")];
                if condition.kind() != "playersEqual"
                    || !sides.iter().any(|s| controller_of_self(s))
                    || !sides
                        .iter()
                        .any(|s| s.get("object").get("binding") == node.get("bind"))
                {
                    continue;
                }
                for put in later.get("then").walk() {
                    if put.kind() == "putCounters"
                        && put.get("counter").text() == "+1/+1"
                        && put.get("permanent").kind() == "self"
                    {
                        source_counters += number(put.get("count").get("value"));
                        read.push(put.ident());
                    }
                }
            }
            return Some(Flicker {
                step,
                owner: !controller_of_self(to.get("player")),
                counters,
                source_counters,
                read,
            });
        }
        let inner = if node.kind() == "installDelayedStepTrigger" {
            Some(text(node.get("step")))
        } else {
            step
        };
        ["then", "effects"].iter().find_map(|key| {
            let children = if node.get(key).is_list() {
                node.get(key).items()
            } else {
                &[]
            };
            children
                .iter()
                .find_map(|child| back(exile, child, inner, children))
        })
    }

    let items = siblings.items();
    let at = items
        .iter()
        .position(|node| node.ident() == exile.ident())?;
    items[at + 1..]
        .iter()
        .find_map(|node| back(&exile, node, None, items))
}

pub fn read_in_flicker(definition: &Ir, path: Sym) -> bool {
    let node = node_at(definition.get("rules"), path);
    let head: Sym = path.as_str().split('.').next().unwrap_or("").into();
    node.is_map()
        && effect_paths(&node_at(definition.get("rules"), head), head)
            .into_iter()
            .any(|(at, effect)| {
                effect.kind() == "exilePermanent"
                    && flicker(definition, at)
                        .is_some_and(|found| found.read.contains(&node.ident()))
            })
}

pub fn effect_paths(node: &Ir, path: Sym) -> Vec<(Sym, Ir)> {
    fn visit(node: &Ir, path: &str, out: &mut Vec<(Sym, Ir)>) {
        match node {
            Ir::Map(entries) => {
                if node.get("kind").truthy() {
                    out.push((path.into(), node.clone()));
                }
                for (key, value) in entries.iter().filter(|(_, v)| v.is_map() || v.is_list()) {
                    visit(value, &format!("{path}.{key}"), out);
                }
            }
            Ir::List(items) => {
                for (i, value) in items
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_map() || v.is_list())
                {
                    visit(value, &format!("{path}[{i}]"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    visit(node, &path, &mut out);
    out
}

/// "Until your next turn, whenever a creature attacks you or a planeswalker you control, it gets -N/-0 until end of turn"
/// (CR 603.7): the N of this installed trigger, or None for another one.
pub fn weakens_attackers(node: &Ir) -> Option<f64> {
    let (event, duration) = (node.get("event"), node.get("duration"));
    let [effect] = node.get("effects").items() else {
        return None;
    };
    let me =
        |defender: &Ir| defender.kind() == "player" && controller_of_self(defender.get("player"));
    let defender = event.get("defender");
    let read = node.kind() == "installDelayedTriggeredAbility"
        && controller_of_self(node.get("controller"))
        && duration.kind() == "untilNextTurn"
        && controller_of_self(duration.get("player"))
        && event.kind() == "permanentAttacks"
        && *event.get("attacker") == ir!({"kind": "cardTypeContains", "value": "Creature"})
        && (me(defender)
            || defender.kind() == "union" && defender.get("operands").items().iter().any(me));
    if !read {
        return None;
    }
    weakened_by(effect)
}
/// The N of "it gets -N/-0 until end of turn", said of the permanent a trigger's event names.
pub fn weakened_by(effect: &Ir) -> Option<f64> {
    let (power, toughness) = (effect.get("power"), effect.get("toughness"));
    let read = effect.kind() == "modifyPowerToughness"
        && effect.get("object").kind() == "triggeringPermanent"
        && effect.get("duration").kind() == "untilEndOfCurrentTurn"
        && power.kind() == "integer"
        && toughness.kind() == "integer"
        && number(toughness.get("value")) == 0.0;
    let less = -number(power.get("value"));
    (read && less > 0.0).then_some(less)
}

pub fn controller_of_self(player: &Ir) -> bool {
    player.kind() == "controllerOf" && player.get("object").kind() == "self"
}

pub fn selection_mode(rules: &Ir, path: Sym) -> Option<(Sym, Sym)> {
    // `re.match(r"rules\[\d+\]\.effects\[\d+\]", path)`
    let (rule, rest) = path
        .as_str()
        .strip_prefix("rules[")?
        .split_once("].effects[")?;
    let (effect, _) = rest.split_once(']')?;
    if !is_digits(rule) || !is_digits(effect) {
        return None;
    }
    let node = node_at(rules, sym!("rules[{rule}].effects[{effect}]"));
    chosen_mode(&node)
}
/// The (decision, mode) of a conditional on a `selectionContains`.
fn chosen_mode(node: &Ir) -> Option<(Sym, Sym)> {
    let condition = node.get("condition");
    (node.kind() == "conditional"
        && condition.kind() == "selectionContains"
        && condition.has("value"))
    .then(|| {
        (
            text(condition.get("selection").get("decisionId")),
            text(condition.get("value")),
        )
    })
}

pub fn modal_effects(effects: &Ir) -> Vec<(Ir, Option<(Sym, Sym)>)> {
    let mut out = Vec::new();
    for effect in maps(effects) {
        match chosen_mode(effect) {
            Some(mode) => out.extend(
                maps(effect.get("then"))
                    .into_iter()
                    .map(|e| (e.clone(), Some(mode))),
            ),
            None => out.push((effect.clone(), None)),
        }
    }
    out
}

pub fn x_in_costs(rule: &Ir) -> i64 {
    rule.get("costs")
        .items()
        .iter()
        .filter(|c| c.kind() == "payMana")
        .map(|c| text_or(c.get("manaCost")).matches("{X}").count() as i64)
        .sum()
}

/// Every mapping with a `kind` in a rule, at any depth, each before what it holds.
pub fn walk_effects(node: &Ir) -> Vec<Ir> {
    node.walk()
        .into_iter()
        .filter(|n| n.get("kind").truthy())
        .cloned()
        .collect()
}

pub fn threshold_guards(place: Sym, op: &Ir, n: f64) -> Option<(Vec<Guard>, Vec<Guard>)> {
    let (ge, le) = (
        |n: f64| vec![Guard::ge(place, constant(n))],
        |n: f64| vec![Guard::le(place, constant(n))],
    );
    Some(match op.text() {
        "<=" => (le(n), ge(n + 1.0)),
        "<" => (le(n - 1.0), ge(n)),
        ">=" => (ge(n), le(n - 1.0)),
        ">" => (ge(n + 1.0), le(n)),
        _ => return None,
    })
}

pub fn creature_count_guards(condition: &Ir, side: Sym) -> Option<(Vec<Guard>, Vec<Guard>)> {
    let (left, right) = (condition.get("left"), condition.get("right"));
    if condition.kind() != "compare"
        || left.kind() != "countPermanentsControlledByOpponents"
        || !matches!(left.get("player").kind(), "controllerOf" | "you")
        || *left.get("where") != creature()
        || right.kind() != "integer"
    {
        return None;
    }
    threshold_guards(
        sym!("creatures:{}", other(side)),
        condition.get("operator"),
        number(right.get("value")),
    )
}

pub fn turns_over(rule: &Ir) -> Option<Sym> {
    let mut effects = maps(rule.get("effects"));
    let inner: Vec<&Ir> = effects
        .iter()
        .filter(|e| e.kind() == "optionalEffects")
        .flat_map(|e| maps(e.get("effects")))
        .collect();
    effects.extend(inner);
    let exiled: Set<Sym> = effects
        .iter()
        .filter(|e| {
            e.kind() == "moveCards"
                && e.get("cards").kind() == "self"
                && e.get("to").kind() == "exile"
        })
        .map(|e| text(e.get("bind")))
        .collect();
    for effect in effects {
        let to = effect.get("to");
        if effect.kind() == "moveCards"
            && to.get("faceChange").kind() == "transformFace"
            && to.kind() == "battlefield"
            && effect
                .get("cards")
                .get("binding")
                .sym()
                .is_some_and(|b| exiled.contains(&b))
        {
            return Some("returns".into());
        }
        if effect.kind() == "transformPermanent" && effect.get("object").kind() == "self" {
            return Some("transforms".into());
        }
    }
    None
}

/// "If you win the flip, you may exile this, then return it transformed": the option its controller has then.
pub fn turns_over_when_won(rule: &Ir) -> Option<Sym> {
    let branches: Vec<Ir> = walk_effects(rule.get("effects"))
        .into_iter()
        .filter(|e| {
            e.kind() == "conditional"
                && e.get("condition")
                    .walk()
                    .iter()
                    .any(|n| n.kind() == "randomOutcomeValue")
        })
        .collect();
    branches
        .iter()
        .flat_map(|e| maps(e.get("then")))
        .filter(|e| e.kind() == "optionalAction")
        .find_map(|e| {
            let done = maps(e.get("actions"))
                .into_iter()
                .chain(maps(e.get("onPerformed")))
                .cloned();
            turns_over(&ir!({"effects": Ir::list(done.collect::<Vec<Ir>>())}))
        })
}

/// What an instruction takes from the player who follows it: done without its worth being known, it may only cost.
const TAKES: [&str; 10] = [
    "pay",
    "lose",
    "discard",
    "sacrifice",
    "mill",
    "exile",
    "move",
    "dealDamage",
    "return",
    "remove",
];

/// The two kinds of "you may" of the Engine's rules.
pub fn is_may(node: &Ir) -> bool {
    ["optionalAction", "optionalEffects"].contains(&node.kind())
}

/// Whether doing what a rule offers ("you may") asks its player to give something up.
pub fn takes_from_its_player(rule: &Ir) -> bool {
    rule.walk()
        .into_iter()
        .filter(|node| is_may(node))
        .flat_map(|node| [node.get("action"), node.get("actions"), node.get("effects")])
        .flat_map(Ir::walk)
        // (a card moved to a hand or to the battlefield is not given up)
        .filter(|node| {
            node.kind() != "moveCards" || !["hand", "battlefield"].contains(&node.get("to").kind())
        })
        .any(|node| TAKES.iter().any(|word| node.kind().starts_with(word)))
}

/// "You may discard a card. If you do, draw two cards": an offer with a price its player may refuse, that aims at nothing.
pub fn offered_at_a_price(rule: &Ir) -> bool {
    let pays =
        |e: &Ir| e.kind() == "optionalPayCostPerformEffects" && !e.get("declineEffects").truthy();
    !rule.get("declaration").get("decisions").truthy()
        && (rule.get("effects").items().iter().any(pays) || takes_from_its_player(rule))
}

/// The card the move at `path` takes was looked for in its player's library: the decision that chose it.
pub fn searched_for(rules: &Ir, path: Sym) -> bool {
    let chosen = node_at(rules, path).get("cards").clone();
    let rule = path
        .strip_prefix("rules[")
        .and_then(|rest| rest.split_once(']')?.0.parse::<usize>().ok())
        .and_then(|index| rules.items().get(index));
    chosen.kind() == "decisionResult"
        && rule.is_some_and(|rule| {
            walk_effects(rule.get("effects")).iter().any(|e| {
                e.kind() == "chooseCards"
                    && e.get("id") == chosen.get("decisionId")
                    && e.get("candidates").get("zone").kind() == "library"
            })
        })
}

/// "You may discard up to N cards. If you do, draw that many cards": N.
pub fn discards_to_draw(rule: &Ir) -> Option<i64> {
    let [effect] = rule.get("effects").items() else {
        return None;
    };
    let ([chosen, discarded], [drawn]) = (
        effect.get("actions").items(),
        effect.get("onPerformed").items(),
    ) else {
        return None;
    };
    let from = chosen.get("candidates");
    let count = drawn.get("count");
    let shape = effect.kind() == "optionalAction"
        && chosen.kind() == "chooseCards"
        && from.get("zone").kind() == "hand"
        && !from.get("where").truthy()
        && chosen.get("maximum").kind() == "integer"
        && discarded.kind() == "discardCards"
        && discarded.get("cards").get("decisionId") == chosen.get("id")
        && drawn.kind() == "drawCards"
        && count.kind() == "countObjects"
        && discarded.get("bind").truthy()
        && count.get("objects").get("binding") == discarded.get("bind");
    shape.then(|| number(chosen.get("maximum").get("value")) as i64)
}

pub fn moves_itself(rule: &Ir) -> Option<Sym> {
    if rule.get("triggerZone").text() != "graveyard"
        && !arrival(rule.get("event")).is_some_and(|a| a.get("self").truthy())
    {
        return None;
    }
    walk_effects(rule.get("effects")).iter().find_map(|effect| {
        let cards = effect.get("cards");
        let cards = if cards.kind() == "referencedObject" {
            cards.get("object")
        } else {
            cards
        };
        let to = effect.get("to").kind();
        (effect.kind() == "moveCards"
            && cards.kind() == "self"
            && matches!(to, "battlefield" | "exile"))
        .then(|| to.into())
    })
}

/// {"self", "owner" (the player's kind), "where", "from", "once" (one or more at a time)}.
pub fn arrival(event: &Ir) -> Option<Ir> {
    let moved = event.get("subject").get("object");
    if event.kind() != "eventPattern"
        || event.get("lemma").text() != "move"
        || event.get("to").text() != "graveyard"
        || event.get("counterpart").truthy()
        || !matches!(moved.kind(), "self" | "cards")
    {
        return None;
    }
    Some(ir!({
        "self": moved.kind() == "self", "owner": moved.get("owner").get("kind"), "where": moved.get("where"), "from": event.get("from"),
        "once": event.get("aggregation").text() == "oneOrMore"
    }))
}

/// The filter of the card imprinted, an empty mapping for any card.
pub fn imprint(rule: &Ir) -> Option<Ir> {
    let [asked] = rule.get("effects").items() else {
        return None;
    };
    let done = maps(asked.get("effects"));
    let [choice, moved] = done[..] else {
        return None;
    };
    if asked.kind() != "optionalEffects"
        || choice.kind() != "chooseCards"
        || moved.kind() != "moveCards"
        || !moved.get("linkToSource").truthy()
        || moved.get("to").kind() != "exile"
        || moved.get("cards").get("decisionId") != choice.get("id")
    {
        return None;
    }
    let (source, count) = (choice.get("from"), choice.get("count"));
    let one = |o: &Ir| o.kind() == "integer" && *o.get("value") == Ir::Int(1);
    let operands = count.get("operands");
    let ones = if operands.truthy() {
        operands.items().iter().any(one)
    } else {
        one(count)
    };
    let zone = source.get("zone");
    if !ones
        || source.kind() != "cardsInZone"
        || zone.kind() != "hand"
        || !controller_of_self(zone.get("player"))
    {
        return None;
    }
    let empty = Ir::empty();
    Some(source.get("where").or(&empty).clone())
}

/// ("life", N), "you may pay N life; if you don't, it enters tapped"; ("tapped if", condition).
pub fn own_entry(definition: &Ir) -> Option<(Sym, Ir)> {
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| enters_itself(r))
    {
        let done = maps(rule.get("replacement"));
        let [mut state] = done[..] else { continue };
        let mut condition = rule.get("condition");
        if state.kind() == "conditional"
            && state.get("then").items().len() == 1
            && !state.get("else").truthy()
            && condition.is_null()
        {
            condition = state.get("condition");
            state = &state.get("then").items()[0];
        }
        if state.kind() != "setEnteringState"
            || !state.get("tapped").truthy()
            || !condition.is_map()
        {
            continue;
        }
        let Some(asked) = rule
            .get("decisions")
            .items()
            .iter()
            .find(|d| d.kind() == "chooseWhetherToPay")
        else {
            return Some(("tapped if".into(), condition.clone()));
        };
        let (cost, unpaid) = (asked.get("cost"), condition.get("operand"));
        if condition.kind() == "not"
            && unpaid.kind() == "costWasPaid"
            && unpaid.get("decisionId") == asked.get("id")
            && cost.kind() == "payLife"
            && cost.get("amount").kind() == "integer"
        {
            return Some((
                "life".into(),
                number(cost.get("amount").get("value")).into(),
            ));
        }
    }
    None
}

pub fn searches(rule: &Ir, side: Sym, foe: Sym) -> Vec<Sym> {
    fn visit(node: &Ir, bound: &Map<Sym, Ir>, side: Sym, foe: Sym, found: &mut Set<Sym>) {
        if let Ir::List(items) = node {
            items
                .iter()
                .for_each(|item| visit(item, bound, side, foe, found));
        }
        let Ir::Map(entries) = node else { return };
        let mut inner = None;
        if node.kind() == "forEachPlayer" {
            let mut more = bound.clone();
            more.insert(text(node.get("bind")), node.get("players").clone());
            inner = Some(more);
        }
        let bound = inner.as_ref().unwrap_or(bound);
        if node.kind() == "recordLibrarySearch" {
            let who = bound
                .get(&text(node.get("performer").get("id")))
                .filter(|w| w.truthy())
                .unwrap_or(node.get("player"));
            let object = who.get("object");
            if matches!(who.kind(), "eachPlayer" | "chosenTargets") {
                found.extend([side, foe]);
            } else if matches!(who.kind(), "opponentsOf" | "boundValue" | "chosenTarget")
                || object.truthy() && object.kind() != "self"
            {
                found.insert(foe);
            } else {
                found.insert(side);
            }
        }
        entries
            .iter()
            .for_each(|(_, value)| visit(value, bound, side, foe, found));
    }
    let mut found = Set::default();
    visit(rule.get("effects"), &Map::default(), side, foe, &mut found);
    let mut out: Vec<Sym> = found.into_iter().collect();
    out.sort_unstable();
    out
}

/// "Exile a creature you control: add X mana, where X is 1 plus the exiled creature's mana value": one permanent exiled as
/// a cost, whose mana value the effects read.
pub fn exiled_for_mana(cost: &Ir) -> bool {
    cost.kind() == "chosenObjectsCost"
        && cost.get("action").text() == "exile"
        && cost.get("bindManaValueAs").truthy()
        && cost.get("from").is_null()
        && cost.get("count").kind() == "integer"
        && number(cost.get("count").get("value")) == 1.0
}

/// A cost of the ability the build cannot pay: it is no ability at no cost (CR 118.3), so it is not built, and told.
pub fn unpayable_cost(rule: &Ir) -> Option<Sym> {
    let mana = rule.kind() == "manaAbility";
    rule.get("costs").items().iter().find_map(|cost| {
        let read = match cost.kind() {
            "putCounters" | "fixedSetCost" => false,
            "payWaterbend" => cost.get("amount").kind() == "integer",
            "chosenObjectsCost" => {
                cost.get("action").text() == "tap" || mana && exiled_for_mana(cost)
            }
            _ => true,
        };
        (!read).then(|| cost.kind().into())
    })
}

/// A quantity whose only unknown is the decision `bound`, worth `value`; None when it asks anything else.
pub fn with_bound(quantity: &Ir, bound: &Ir, value: f64) -> Option<f64> {
    let side = |key: &str| with_bound(quantity.get(key), bound, value);
    match quantity.kind() {
        "integer" => quantity.get("value").num(),
        "decisionResult" => (quantity.get("decisionId") == bound).then_some(value),
        "add" => Some(side("left")? + side("right")?),
        "subtract" => Some(side("left")? - side("right")?),
        "multiply" => Some(side("left")? * side("right")?),
        _ => None,
    }
}

/// The place that counts what "if an opponent ... this turn" asks (the Traps), and how many it asks: the libraries `foe`
/// searched, the spells it cast, the cards put into its graveyard (`gyArrived`, `graveyards_counted`), or the spells of one
/// type of the other player that it countered (`counteredSpells`).
pub fn event_cost(condition: &Ir, foe: Sym) -> Option<(Sym, f64)> {
    let (left, right) = (condition.get("left"), condition.get("right"));
    if condition.kind() != "compare"
        || condition.get("operator").text() != ">="
        || left.kind() != "countEventsThisTurn"
        || right.kind() != "integer"
    {
        return None;
    }
    let (event, where_) = (left.get("event").text(), left.get("where"));
    if event == "spellCountered" {
        let whose = left.get("relatedPlayers");
        let read = whose.entries().len() == 2
            && whose.get("casterId").kind() == "controllerOf"
            && whose.get("counterSourceControllerId").kind() == "opponentsOf"
            && where_.kind() == "cardTypeContains"
            && !left.get("measure").truthy();
        let place = sym!(
            "counteredSpells:{}:{}",
            super::graph::other(foe),
            where_.get("value").py_str()
        );
        return read.then_some((place, right.get("value").num()?));
    }
    let measure = left.get("measure");
    let place = match event {
        "librarySearched" if !measure.truthy() => "searched",
        "spellCast" if !measure.truthy() => "storm",
        "cardsEnteredGraveyard" if measure.text() == "cards" => "gyArrived",
        _ => return None,
    };
    if where_.truthy() || left.get("player").kind() != "opponentsOf" {
        return None;
    }
    Some((sym!("{place}:{foe}"), right.get("value").num()?))
}

pub fn distinct_lands(condition: &Ir) -> Option<f64> {
    let (left, right) = (condition.get("left"), condition.get("right"));
    if condition.kind() != "compare"
        || condition.get("operator").text() != ">="
        || left.kind() != "countDistinctPermanentNames"
        || right.kind() != "integer"
        || left.get("player").kind() != "controllerOf"
        || *left.get("where") != ir!({"kind": "cardTypeContains", "value": "Land"})
    {
        return None;
    }
    right.get("value").num()
}

pub fn events_this_turn(condition: &Ir, side: Sym) -> Option<(Sym, f64)> {
    let operator = condition.get("operator").text();
    if condition.kind() != "compare" || !matches!(operator, ">=" | ">") {
        return None;
    }
    let (left, right) = (condition.get("left"), condition.get("right"));
    if left.kind() == "countDistinctPermanentNames"
        && let Some(names) = distinct_lands(condition)
    {
        return Some((sym!("landNames:{side}"), names));
    }
    if left.kind() != "countEventsThisTurn"
        || right.kind() != "integer"
        || left.get("where").truthy()
    {
        return None;
    }
    let event = left.get("event").text();
    let least = number(right.get("value")) + if operator == ">" { 1.0 } else { 0.0 };
    if event == "cardEnteredExile" && !left.get("player").truthy() {
        // cards put into exile this turn, whoever owns them (`exiles_counted`)
        return Some(("exiledThisTurn".into(), least));
    }
    if !matches!(left.get("player").kind(), "controllerOf" | "you") {
        return None;
    }
    match event {
        "attackerDeclared" | "attackDeclared" => Some((sym!("attacked:{side}"), least)),
        // revolt: a permanent of the controller's left the battlefield this turn (`leftThisTurn`)
        "permanentLeftBattlefield" => Some((sym!("leftThisTurn:{side}"), least)),
        _ => None,
    }
}

pub fn number(value: &Ir) -> f64 {
    match value {
        Ir::Str(text) => text.trim().parse().unwrap_or(0.0),
        Ir::Map(_) => ["count", "amount", "value"]
            .iter()
            .find_map(|key| value.find(key))
            .map_or(0.0, number),
        Ir::Bool(b) => f64::from(*b),
        Ir::Int(_) | Ir::Float(_) => value.num().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn mentions_x(value: &Ir) -> bool {
    match value {
        Ir::Map(entries) => {
            value.kind() == "decisionResult" && value.get("decisionId").text() == X_DECISION
                || entries.iter().any(|(_, v)| mentions_x(v))
        }
        Ir::List(items) => items.iter().any(mentions_x),
        _ => false,
    }
}

/// `most`: 10 by default in Python.
pub fn x_entering(definition: &Ir, most: i64) -> Vec<Ir> {
    if !is_type(definition, "Creature".into())
        || !text_or(definition.get("manaCost")).contains("{X}")
    {
        return vec![];
    }
    let options = entering_options(definition, most);
    if options.len() > 1 { options } else { vec![] } // (one option per X)
}

pub fn token_key(token: &Ir) -> Sym {
    token.json(true).into()
}
