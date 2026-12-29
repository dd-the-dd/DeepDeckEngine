//! A permitted union of uses of produced mana (CR 106.6) beyond the
//! historical cast-only and same-object shapes: at most one cast use (the
//! spells matching `spells`) and one ability use (abilities of sources
//! matching `abilitySources`, or of any source with `any`).
//!
//! ```text
//! { kind: castSpellOrActivateAbilityOf, spells?: FILTER,
//!   abilitySources?: FILTER | "any" }
//! ```

use super::*;

pub(super) const CAST_SPELL_OR_ACTIVATE_ABILITY_OF: &str = "castSpellOrActivateAbilityOf";

/// Whether this restriction is the general union.
pub(super) fn is_use_union(restriction: &Value) -> bool {
    value_kind(restriction) == Some(CAST_SPELL_OR_ACTIVATE_ABILITY_OF)
}

/// A union names at least one use, each with a supported filter.
pub(super) fn use_union_supported(restriction: &Value) -> bool {
    is_use_union(restriction)
        && (restriction.get("spells").is_some() || restriction.get("abilitySources").is_some())
        && restriction.get("spells").is_none_or(card_filter_supported)
        && restriction
            .get("abilitySources")
            .is_none_or(|sources| sources.as_str() == Some("any") || card_filter_supported(sources))
}

// ---------------------------------------------------------------------------
// A cast use restricted to the zone the spell is cast from (CR 601.2a).
//
// ```text
// { kind: castSpellFromZone, zone: hand | graveyard | library | exile,
//   where?: FILTER, zoneOwner?: "caster" }
// ```
//
// The payment reads the cast's zone as a token: a personal zone (hand,
// graveyard, library) the caster doesn't own is reported with a `foreign`
// prefix, so `from your graveyard` excludes another player's graveyard
// while a zone-only restriction still admits it.

pub(super) const CAST_SPELL_FROM_ZONE: &str = "castSpellFromZone";

const FOREIGN_ZONE_TOKENS: [(&str, &str); 3] = [
    ("hand", "foreignHand"),
    ("graveyard", "foreignGraveyard"),
    ("library", "foreignLibrary"),
];

/// The zone token a cast passes to the payment: the zone itself, or its
/// foreign token when the caster doesn't own that personal zone.
pub(super) fn cast_payment_zone(zone: &str, caster_owns_zone: bool) -> &str {
    if caster_owns_zone {
        return zone;
    }
    FOREIGN_ZONE_TOKENS
        .iter()
        .find(|(own, _)| *own == zone)
        .map_or(zone, |(_, foreign)| foreign)
}

/// The zone and whether it is another player's personal zone.
fn payment_zone_parts(token: &str) -> (&str, bool) {
    FOREIGN_ZONE_TOKENS
        .iter()
        .find(|(_, foreign)| *foreign == token)
        .map_or((token, false), |(own, _)| (own, true))
}

/// Whether the zone restriction is supported: a castable zone, an optional
/// spell filter, and an optional caster ownership of a personal zone.
pub(super) fn cast_from_zone_supported(restriction: &Value) -> bool {
    let zone = restriction["zone"].as_str();
    value_kind(restriction) == Some(CAST_SPELL_FROM_ZONE)
        && matches!(zone, Some("graveyard" | "exile" | "hand" | "library"))
        && restriction.get("where").is_none_or(card_filter_supported)
        && restriction
            .get("zoneOwner")
            .is_none_or(|owner| owner.as_str() == Some("caster") && zone != Some("exile"))
}

/// Whether mana restricted to casts from a zone pays for a spell cast from
/// the zone token `spending_source_zone` (`None` for any other payment).
pub(super) fn cast_from_zone_permits(
    restriction: &Value,
    spending_card: Option<&CardDefinition>,
    spending_source_zone: Option<&str>,
) -> bool {
    let Some((zone, foreign)) = spending_source_zone.map(payment_zone_parts) else {
        return false;
    };
    restriction["zone"].as_str() == Some(zone)
        && !(foreign && restriction["zoneOwner"].as_str() == Some("caster"))
        && restriction.get("where").is_none_or(|filter| {
            spending_card.is_some_and(|card| matches_card_filter(card, filter))
        })
}

// ---------------------------------------------------------------------------
// Spending allowances of a cast (CR 609.4b) and the X payment restriction
// (CR 107.3).
//
// ```text
// allowance := { spent: "any" | W|U|B|R|G, asThough: "anyColor" | "anyType" | W|U|B|R|G }
// staticAllowance := { kind: spendManaAsThough,
//                      player: controllerOf self | eachPlayer,
//                      payments?: "spells" (default) | "activations" | "all",
//                      where?: FILTER | null        (spells only),
//                      abilitySources?: SELECTOR    (activations only),
//                      allowance }
// castXRestriction := { kind: restrictXManaType, mana: SYMBOL, amount: xValue }
//                     (a stack-or-cast static of the spell itself)
// castManaProhibition := { kind: prohibitManaPayment, object: self }
//                     (a stack-or-cast static of the spell itself)
// activatedRule.xManaRestriction := { mana: SYMBOL, amount: xValue }
// ```
//
// All but the prohibition rewrite the mana cost the payment search reads; the
// search and the payment executors are unchanged. The prohibition keeps the
// cost and leaves the search no mana, so only convoke, delve, improvise and
// life pay it. An allowance is applied after the X
// restriction: mana spent as though it were black pays a black X unit.

/// The kind of a static spending allowance.
pub(super) const SPEND_MANA_AS_THOUGH: &str = "spendManaAsThough";
/// The kind of a spell's own X payment restriction.
pub(super) const RESTRICT_X_MANA_TYPE: &str = "restrictXManaType";
/// The kind of a spell's own `can't spend mana` restriction.
pub(super) const PROHIBIT_MANA_PAYMENT: &str = "prohibitManaPayment";

fn mana_color_symbol(symbol: Option<&str>) -> bool {
    matches!(symbol, Some("W" | "U" | "B" | "R" | "G"))
}

fn mana_type_symbol(symbol: Option<&str>) -> bool {
    mana_color_symbol(symbol) || symbol == Some("C")
}

/// The allowances a payment rewrite represents: any mana as any color or
/// type, or colored mana as any color or as another color. Colorless mana
/// spent as colored mana has no cost symbol the payment search reads (a
/// hybrid symbol is colored only), so it stays unsupported.
pub(super) fn spend_as_though_supported(allowance: &Value) -> bool {
    let spent = allowance["spent"].as_str();
    let as_though = allowance["asThough"].as_str();
    allowance
        .as_object()
        .is_some_and(|fields| fields.len() == 2)
        && match (spent, as_though) {
            (Some("any"), Some("anyColor" | "anyType")) => true,
            (spent, Some("anyColor")) => mana_color_symbol(spent),
            (spent, as_though) => {
                mana_color_symbol(spent) && mana_color_symbol(as_though) && spent != as_though
            }
        }
}

/// A static allowance of the source's controller or of every player over
/// the spells cast (the default), the abilities activated (of the
/// `abilitySources` permanents) or every mana payment (CR 609.4b).
pub(super) fn static_spend_as_though_supported(modifier: &Value) -> bool {
    let holder = match value_kind(&modifier["player"]) {
        Some("controllerOf") => value_kind(&modifier["player"]["object"]) == Some("self"),
        Some("eachPlayer") => true,
        _ => false,
    };
    let scope = match modifier.get("payments").map(Value::as_str) {
        None | Some(Some("spells")) => {
            modifier.get("abilitySources").is_none()
                && (modifier["where"].is_null() || card_filter_supported(&modifier["where"]))
        }
        Some(Some("activations")) => {
            modifier["where"].is_null()
                && modifier
                    .get("abilitySources")
                    .is_some_and(static_object_selector_supported)
        }
        Some(Some("all")) => {
            modifier["where"].is_null() && modifier.get("abilitySources").is_none()
        }
        Some(_) => false,
    };
    value_kind(modifier) == Some(SPEND_MANA_AS_THOUGH)
        && holder
        && scope
        && spend_as_though_supported(&modifier["allowance"])
}

/// Whether the static allowance's holder is `player_id`.
fn static_allowance_holds_for(source: &CardInstance, modifier: &Value, player_id: &str) -> bool {
    match value_kind(&modifier["player"]) {
        Some("eachPlayer") => true,
        _ => source.controller == player_id,
    }
}

/// Whether the static allowance covers casting spells.
fn static_allowance_covers_casts(modifier: &Value) -> bool {
    matches!(
        modifier.get("payments").map(Value::as_str),
        None | Some(Some("spells" | "all"))
    )
}

/// One symbol rewritten so the allowance's mana can pay it: a colored
/// symbol the allowance covers becomes generic when any mana may be spent,
/// or gains the spent color as a hybrid option otherwise. Generic,
/// colorless, snow, Phyrexian and X symbols are unchanged.
fn rewrite_symbol(symbol: &str, spent: &str, as_though: &str) -> String {
    let options = symbol.split('/').collect::<Vec<_>>();
    let colored = options.iter().all(|option| mana_color_symbol(Some(option)));
    let covered = options
        .iter()
        .any(|option| as_though == "anyColor" || as_though == *option);
    if !colored || !covered {
        return symbol.to_string();
    }
    if spent == "any" {
        return "1".to_string();
    }
    if options.contains(&spent) {
        return symbol.to_string();
    }
    let mut options = options
        .into_iter()
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    options.push(spent.to_string());
    options.join("/")
}

/// One mana cost rewritten by a supported allowance.
pub(super) fn apply_spend_as_though(cost: &str, allowance: &Value) -> String {
    let spent = allowance["spent"].as_str().unwrap_or("any");
    let as_though = allowance["asThough"].as_str().unwrap_or("anyType");
    if spent == "any" && as_though == "anyType" {
        return mana_cost_as_generic(cost);
    }
    parse_mana_symbols(cost)
        .into_iter()
        .map(|symbol| format!("{{{}}}", rewrite_symbol(&symbol, spent, as_though)))
        .collect()
}

/// The X payment restriction of a stack-or-cast static of the spell.
pub(super) fn x_mana_restriction_modifier_supported(modifier: &Value) -> bool {
    value_kind(modifier) == Some(RESTRICT_X_MANA_TYPE)
        && mana_type_symbol(modifier["mana"].as_str())
        && value_kind(&modifier["amount"]) == Some("decisionResult")
        && modifier["amount"]["decisionId"].as_str() == Some("xValue")
}

/// The mana prohibition of a stack-or-cast static of the spell.
pub(super) fn mana_payment_prohibition_supported(modifier: &Value) -> bool {
    value_kind(modifier) == Some(PROHIBIT_MANA_PAYMENT)
        && value_kind(&modifier["object"]) == Some("self")
}

/// Whether no mana may be spent to cast `card` (CR 601.2g-h).
pub(super) fn cast_prohibits_mana(card: &CardDefinition) -> bool {
    own_cast_modifiers(card).any(mana_payment_prohibition_supported)
}

/// Whether the declared payment of a cast spends mana: floating mana, or a
/// mana ability activated for it. Life paid for Phyrexian mana is not mana.
pub(super) fn payment_spends_mana(decisions: &BTreeMap<String, Value>) -> bool {
    let entries = |key: &str| {
        decisions
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    entries("manaPoolPayment").next().is_some()
        || entries("manaPayment").any(|entry| {
            !matches!(
                value_kind(entry),
                Some("manaPaymentMetadata" | "phyrexianManaPayment")
            )
        })
}

/// The modifiers of the statics that function while `card` is cast.
fn own_cast_modifiers(card: &CardDefinition) -> impl Iterator<Item = &Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| {
            value_kind(rule) == Some("staticAbility")
                && super::zone_of_function::static_zone_of_function(rule)
                    == Some(super::zone_of_function::ZoneOfFunction::StackOrCast)
        })
        .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
}

/// The mana symbol each unit of a spell's X must be paid with.
fn cast_x_mana_restriction(card: &CardDefinition) -> Option<&str> {
    own_cast_modifiers(card)
        .find(|modifier| x_mana_restriction_modifier_supported(modifier))
        .and_then(|modifier| modifier["mana"].as_str())
}

/// CR 107.3, 601.2f: the X units of a spell's total cost are generic units
/// of that cost; a restriction pays each with its mana type. Reductions of
/// generic mana were applied first, so the units still to pay are the
/// generic units up to X, read in component order.
pub(super) fn restrict_cast_x_payment(
    card: &CardDefinition,
    decisions: &BTreeMap<String, Value>,
    costs: Vec<String>,
) -> Vec<String> {
    let Some(symbol) = cast_x_mana_restriction(card) else {
        return costs;
    };
    // CR 107.3: every X in the cost stands for the same chosen value, so a
    // cost with {X}{X} has twice X generic units the restriction covers.
    let x_symbols = parse_mana_symbols(&card.mana_cost)
        .iter()
        .filter(|symbol| symbol.eq_ignore_ascii_case("X"))
        .count() as i64;
    let mut remaining = decisions
        .get("xValue")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0)
        * x_symbols.max(1);
    costs
        .into_iter()
        .map(|cost| {
            if remaining == 0 {
                return cost;
            }
            let mut rewritten = String::new();
            for part in parse_mana_symbols(&cost) {
                match part.parse::<i64>() {
                    Ok(amount) if remaining > 0 => {
                        let restricted = amount.min(remaining);
                        remaining -= restricted;
                        if amount > restricted {
                            rewritten.push_str(&format!("{{{}}}", amount - restricted));
                        }
                        for _ in 0..restricted {
                            rewritten.push_str(&format!("{{{symbol}}}"));
                        }
                    }
                    _ => rewritten.push_str(&format!("{{{part}}}")),
                }
            }
            rewritten
        })
        .collect()
}

/// The X restriction an activated ability carries (`{X}, {T}: ... Spend
/// only red mana on X.`).
pub(super) fn activated_x_mana_restriction_supported(rule: &Value) -> bool {
    rule.get("xManaRestriction").is_none_or(|restriction| {
        mana_type_symbol(restriction["mana"].as_str())
            && value_kind(&restriction["amount"]) == Some("decisionResult")
            && restriction["amount"]["decisionId"].as_str() == Some("xValue")
    })
}

/// Binds an activation cost's X (see `bind_mana_cost_x`); a restricted X
/// becomes that many symbols of its mana type instead of generic mana.
pub(super) fn bind_activation_mana_cost_x(
    rule: &Value,
    value: &str,
    x_value: Option<i64>,
) -> Option<String> {
    let Some(symbol) = rule["xManaRestriction"]["mana"]
        .as_str()
        .filter(|symbol| mana_type_symbol(Some(symbol)))
    else {
        return bind_mana_cost_x(value, x_value);
    };
    parse_mana_symbols(value)
        .into_iter()
        .map(|part| {
            if part == "X" {
                let amount = i32::try_from(x_value?).ok().filter(|amount| *amount >= 0)?;
                Some(if amount == 0 {
                    "{0}".to_string()
                } else {
                    (0..amount).map(|_| format!("{{{symbol}}}")).collect()
                })
            } else {
                Some(format!("{{{part}}}"))
            }
        })
        .collect()
}

impl GameEngine {
    /// The mana costs of a cast once every spending allowance that applies
    /// to it rewrote them: the permission it is cast through
    /// (`spendManaAsThough`), then the static allowances its caster
    /// controls whose spell filter it matches (CR 609.4b).
    pub(super) fn apply_mana_spending_allowances(
        &self,
        player_id: &str,
        card: &CardDefinition,
        permission: Option<&Value>,
        mut costs: Vec<String>,
    ) -> Vec<String> {
        // An allowance changes what mana pays, never what convoke pays.
        if cast_prohibits_mana(card) {
            return costs;
        }
        let mut allowances = permission
            .and_then(|permission| permission.get("spendManaAsThough"))
            .filter(|allowance| spend_as_though_supported(allowance))
            .cloned()
            .into_iter()
            .collect::<Vec<_>>();
        allowances.extend(
            self.battlefield_static_modifiers()
                .into_iter()
                .filter(|(source, modifier)| {
                    static_allowance_holds_for(source, modifier, player_id)
                        && static_spend_as_though_supported(modifier)
                        && static_allowance_covers_casts(modifier)
                        && (modifier["where"].is_null()
                            || matches_card_filter(card, &modifier["where"]))
                })
                .map(|(_, modifier)| modifier["allowance"].clone()),
        );
        for allowance in &allowances {
            costs = costs
                .iter()
                .map(|cost| apply_spend_as_though(cost, allowance))
                .collect();
        }
        costs
    }

    /// The mana costs of an activation once every static allowance its
    /// activator holds over it rewrote them (CR 609.4b): an allowance over
    /// every payment, or over the abilities of matching permanents (only an
    /// ability of a permanent, `ability_permanent`, can match one).
    pub(super) fn apply_activation_mana_spending_allowances(
        &self,
        player_id: &str,
        ability_permanent: Option<&CardInstance>,
        mut costs: Vec<String>,
    ) -> Vec<String> {
        let allowances = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                static_allowance_holds_for(source, modifier, player_id)
                    && static_spend_as_though_supported(modifier)
                    && match modifier["payments"].as_str() {
                        Some("all") => true,
                        Some("activations") => ability_permanent.is_some_and(|permanent| {
                            Self::static_selector_matches(
                                source,
                                &modifier["abilitySources"],
                                permanent,
                            )
                        }),
                        _ => false,
                    }
            })
            .map(|(_, modifier)| modifier["allowance"].clone())
            .collect::<Vec<_>>();
        for allowance in &allowances {
            costs = costs
                .iter()
                .map(|cost| apply_spend_as_though(cost, allowance))
                .collect();
        }
        costs
    }
}

/// Whether mana under the union may pay while `spending_card` is cast, or
/// (with no spell being cast) while an ability of `ability_source` is
/// activated. Any other payment is outside every use.
pub(super) fn use_union_permits(
    restriction: &Value,
    spending_card: Option<&CardDefinition>,
    ability_source: Option<&CardDefinition>,
) -> bool {
    match spending_card {
        Some(card) => restriction
            .get("spells")
            .is_some_and(|spells| matches_card_filter(card, spells)),
        None => ability_source.is_some_and(|source| match restriction.get("abilitySources") {
            Some(sources) if sources.as_str() == Some("any") => true,
            Some(sources) => matches_card_filter(source, sources),
            None => false,
        }),
    }
}
