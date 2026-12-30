//! The one accessor for the rules an object has.
//!
//! Two layers are distinguished, and every engine read of a definition's
//! rules goes through exactly one of them:
//!
//! * the printed layer (`PrintedRules::printed_rules`) is the copiable rule
//!   text a definition carries before any continuous effect applies (CR 707.2).
//!   Face switching, copies, tokens, declarations of a card's own spell
//!   abilities, and cards that are not on the battlefield read this layer;
//! * the effective layer (`GameEngine::effective_rules`) is what a permanent
//!   currently has after layer 6 (CR 613.1f): printed rules whose metadata
//!   gate is open (class level CR 716, Room doors CR 709.5), removed when the
//!   permanent loses all abilities, plus complete rules granted by static
//!   grants (`grantTriggeredAbility`, `grantKeywordAbility`,
//!   `grantActivatedAbility` and the zone-linked activated grants). Each
//!   granted triggered or keyword rule carries its grantor
//!   (`grantedByInstanceId`): two grantors give two instances (CR 113.2c).
//!
//! A granted static ability (`grantStaticAbility`, CR 613.1f) contributes its
//! modifiers to the static-modifier collection with the grantee as their
//! source, so `this creature` inside it is the grantee.
//!
//! The static-modifier collector reads the printed layer filtered by
//! `rule_active_for_source`: grants are themselves static modifiers, so the
//! grant layer is computed from the printed layer and never from itself.

use super::*;

/// Modifier kinds whose `ability` field is one complete granted rule.
const RULE_GRANT_KINDS: [&str; 5] = [
    "grantTriggeredAbility",
    "grantKeywordAbility",
    "grantActivatedAbility",
    "grantActivatedAbilitiesFromLinkedExile",
    "grantActivatedAbilitiesFromZone",
];

/// Granted rule kinds merged into the effective layer as complete rules.
const MERGED_RULE_GRANT_KINDS: [&str; 2] = ["grantTriggeredAbility", "grantKeywordAbility"];

/// Modifiers a granted static ability may not carry: rule grants and ability
/// loss (layer 6 is computed from the printed layer, never from itself), and
/// type, subtype, control or mana-production changes, whose ordered
/// projections read the printed static layer only (`static_modifier_site.rs`).
const GRANTED_STATIC_EXCLUDED_MODIFIERS: [&str; 26] = [
    "grantTriggeredAbility",
    "grantCardRule",
    "cardsCantBeTargeted",
    "setCardColors",
    "addCardColors",
    "grantKeywordAbility",
    "grantStaticAbility",
    "grantActivatedAbility",
    "grantActivatedAbilitiesFromLinkedExile",
    "grantActivatedAbilitiesFromZone",
    "grantAbility",
    "grantManaAbility",
    "loseAllAbilities",
    "addCardType",
    "removeCardTypeWhile",
    "addSubtype",
    "setSubtypes",
    "setLandSubtype",
    "setCardTypes",
    "modifySubtypeSet",
    "nonbasicLandsBecomeMountains",
    "addAllBasicLandTypes",
    "multiplyManaProduction",
    "dampingSphereMana",
    "replaceLandManaType",
    "controlAttachedPermanent",
];

/// Whether every keyword of a granted keyword rule is read by a runtime
/// reader that consults the granted layer (CR 702.1, 613.1f), so the grantee
/// really has it: the equip activation list, the ward costs of a targeted
/// permanent, the parameter readers of toxic and annihilator, and the shared
/// has-keyword reader. A printed
/// keyword whose runtime reads only the printed rules (cascade, kicker, ...)
/// would be granted in name only, so its grant is refused.
pub(super) fn granted_keyword_rule_executes(rule: &Value) -> bool {
    let reads_granted = |ability: &Value| {
        equip_ability_supported(ability)
            || keyword_kind_supported(ability)
            || ward_ability_supported(ability)
            // CR 702.11d: targeting reads a granted `hexproof from` through
            // `temporary_hexproof_from_card_for_permanent`.
            || keyword_programs::hexproof_from_supported(ability)
            || matches!(
                value_kind(ability),
                Some("toxic" | "annihilator" | "undying" | "persist" | "exalted")
            )
    };
    match value_kind(rule) {
        Some("keywordAbility") => reads_granted(&rule["ability"]),
        Some("keywordAbilityGroup") => rule["abilities"]
            .as_array()
            .is_some_and(|abilities| !abilities.is_empty() && abilities.iter().all(reads_granted)),
        _ => false,
    }
}

/// Validation of the layer-6 rule grants this module owns. `None` for any
/// other modifier kind.
pub(super) fn granted_rule_modifier_supported(modifier: &Value) -> Option<bool> {
    let condition_supported_or_absent = modifier.get("condition").is_none_or(condition_supported);
    match value_kind(modifier) {
        Some("grantKeywordAbility") => Some(
            static_object_selector_supported(&modifier["objects"])
                && keyword_rule_supported(&modifier["ability"])
                && granted_keyword_rule_executes(&modifier["ability"])
                && condition_supported_or_absent,
        ),
        Some("grantStaticAbility") => Some(
            static_object_selector_supported(&modifier["objects"])
                && granted_static_rule_supported(&modifier["ability"])
                && condition_supported_or_absent,
        ),
        // CR 113.6: a rule granted to each card of a population outside the
        // battlefield, functioning from the population's zone.
        Some("grantCardRule") => Some(
            card_population_supported(&modifier["cards"])
                && granted_card_rule_supported(&modifier["ability"]),
        ),
        // CR 115.4: cards of a population that can't be targeted.
        Some("cardsCantBeTargeted") => Some(
            card_population_supported(&modifier["cards"])
                && card_targeting_sources_supported(&modifier["sources"]),
        ),
        _ => None,
    }
}

/// The targeting sources of a card-population prohibition (the shared
/// `cantBeTargeted` branches). A card target is chosen and checked knowing
/// only the targeting player, not the spell or ability, so only branches
/// that depend on nothing else are evaluated: no source characteristics, and
/// the same controller scopes for spells as for abilities. Any other branch
/// set is refused instead of being approximated.
fn card_targeting_sources_supported(sources: &Value) -> bool {
    let Some(branches) = sources.as_array().filter(|branches| !branches.is_empty()) else {
        return false;
    };
    let scopes = |kind: &str| {
        let mut scopes = branches
            .iter()
            .filter(|branch| branch["stackObject"].as_str() == Some(kind))
            .map(|branch| value_kind(&branch["controller"]).unwrap_or("any"))
            .collect::<Vec<_>>();
        scopes.sort_unstable();
        scopes.dedup();
        scopes
    };
    branches.iter().all(|branch| {
        static_object_prohibitions::targeting_source_supported(branch)
            && branch.get("where").is_none()
    }) && scopes("spell") == scopes("ability")
}

/// The card zones a card population may name: a population is never the
/// battlefield, whose objects are permanents (CR 110.1).
const CARD_POPULATION_ZONES: [&str; 4] = ["hand", "graveyard", "library", "exile"];

/// A population of cards outside the battlefield, relative to its source:
/// the cards in the zones of a holder population (`cardsInZone`), their
/// union, or the cards a player owns outside the battlefield.
fn card_population_supported(cards: &Value) -> bool {
    card_population_supported_in(cards, false)
}

/// A card population a colour effect reads (CR 105.2c): the populations of
/// the card-rule grants and, since a spell's colours are read on the stack,
/// `spellsOnStack`.
pub(super) fn colored_card_population_supported(cards: &Value) -> bool {
    card_population_supported_in(cards, true)
}

fn card_population_supported_in(cards: &Value, stack: bool) -> bool {
    let filter_supported = cards
        .get("where")
        .is_none_or(|filter| filter.is_null() || card_filter_supported(filter));
    match value_kind(cards) {
        Some("union") => cards["sets"].as_array().is_some_and(|sets| {
            !sets.is_empty()
                && sets
                    .iter()
                    .all(|set| card_population_supported_in(set, stack))
        }),
        // CR 112.1: every spell on the stack, cards and copies alike.
        Some("spellsOnStack") => stack && filter_supported,
        Some("cardsInZone") => {
            value_kind(&cards["zone"]).is_some_and(|zone| CARD_POPULATION_ZONES.contains(&zone))
                && player_query::zone_holders_supported(&cards["zone"])
                && filter_supported
        }
        // Without an owner: the cards of every player.
        Some("cardsOutsideBattlefield") => {
            cards
                .get("owner")
                .is_none_or(player_query::reference_supported)
                && filter_supported
        }
        _ => false,
    }
}

/// The placeholder a granted rule uses for the receiving card's own mana
/// cost (flashback or escape `equal to its mana cost`).
fn is_card_mana_cost_placeholder(value: &Value) -> bool {
    value_kind(value) == Some("manaCostOf") && value_kind(&value["card"]) == Some("abilitySource")
}

/// The granted rule with each own-mana-cost placeholder replaced by
/// `mana_cost`; `None` when it needs a mana cost the card lacks (CR 202.1b).
fn rule_with_card_mana_cost(rule: &Value, mana_cost: &str) -> Option<Value> {
    fn substitute(value: &mut Value, mana_cost: &str) -> bool {
        if is_card_mana_cost_placeholder(value) {
            if mana_cost.is_empty() {
                return false;
            }
            *value = Value::String(mana_cost.to_string());
            return true;
        }
        match value {
            Value::Array(items) => items.iter_mut().all(|item| substitute(item, mana_cost)),
            Value::Object(fields) => fields
                .values_mut()
                .all(|field| substitute(field, mana_cost)),
            _ => true,
        }
    }
    let mut rule = rule.clone();
    substitute(&mut rule, mana_cost).then_some(rule)
}

/// A rule a card population may receive: a keyword or activated ability the
/// engine reads from the card's printed rules, checked with a stand-in mana
/// cost for an own-mana-cost placeholder.
fn granted_card_rule_supported(rule: &Value) -> bool {
    rule_with_card_mana_cost(rule, "{1}").is_some_and(|rule| {
        (value_kind(&rule) == Some("keywordAbility") && keyword_rule_supported(&rule))
            || (value_kind(&rule) == Some("activatedAbility") && activated_rule_supported(&rule))
    })
}

/// The marker of a rule materialized on a card by a card-population grant;
/// its value is the grantor's instance id (CR 113.2c).
const CARD_RULE_GRANTOR: &str = "grantedToCardBy";

/// A static ability another permanent can have: a supported battlefield
/// static rule carrying none of the excluded modifiers.
fn granted_static_rule_supported(rule: &Value) -> bool {
    value_kind(rule) == Some("staticAbility")
        && battlefield_static_rule_supported(rule)
        && rule["modifiers"].as_array().is_some_and(|modifiers| {
            modifiers.iter().all(|modifier| {
                value_kind(modifier)
                    .is_none_or(|kind| !GRANTED_STATIC_EXCLUDED_MODIFIERS.contains(&kind))
            })
        })
}

/// The printed layer of a definition. `CardDefinition` belongs to
/// `deepdeck-engine-state`, so the engine's accessor is an extension trait.
pub(in crate::engine) trait PrintedRules {
    /// Printed (copiable) rules of this definition, before continuous effects.
    fn printed_rules(&self) -> &[Value];

    /// Mutable printed layer. Only definition construction (faces, copies,
    /// splice, entering replacements recorded on the object) writes it.
    fn printed_rules_mut(&mut self) -> &mut Vec<Value>;

    /// Replace the printed layer, as a face switch or declaration probe does.
    fn set_printed_rules(&mut self, rules: Vec<Value>);

    /// Move the printed layer out of an owned definition.
    fn into_printed_rules(self) -> Vec<Value>;
}

impl PrintedRules for CardDefinition {
    fn printed_rules(&self) -> &[Value] {
        &self.rules
    }

    fn printed_rules_mut(&mut self) -> &mut Vec<Value> {
        &mut self.rules
    }

    fn set_printed_rules(&mut self, rules: Vec<Value>) {
        self.rules = rules;
    }

    fn into_printed_rules(self) -> Vec<Value> {
        self.rules
    }
}

/// Rules an object currently has. It borrows only the object, never the
/// engine, so a caller may mutate the engine while iterating it.
pub(super) struct EffectiveRules<'a> {
    object: &'a CardInstance,
    functioning: bool,
    /// CR 305.7: an effect set this land's subtype to basic land types, so
    /// the abilities of its rules text are gone. What resolved effects
    /// recorded on the object (characteristic markers, until-end-of-turn
    /// grants) is not rules text and stays.
    rules_text_lost: bool,
    /// A permanent's printed triggered rules that function only from
    /// another zone (CR 113.6: `triggerZone` graveyard, hand, exile) do not
    /// function while it is on the battlefield.
    on_battlefield: bool,
    granted: Vec<Value>,
}

/// Whether a printed-layer entry survives the loss of the rules text: only
/// what a resolved effect recorded on the object.
fn survives_rules_text_loss(rules_text_lost: bool, rule: &Value) -> bool {
    !rules_text_lost || GameEngine::is_resolved_characteristic_marker(rule)
}

/// Whether a printed rule functions where its object is, as far as this
/// layer knows it: on the battlefield, a triggered rule whose zone of
/// function is another zone does not (CR 113.6). Off the battlefield the
/// observer that reads the rules checks the object's zone.
fn functions_in_known_zone(on_battlefield: bool, rule: &Value) -> bool {
    !on_battlefield || !zone_of_function::functions_only_off_battlefield(rule)
}

impl<'a> EffectiveRules<'a> {
    /// Printed rules that currently function, with their printed index. The
    /// index addresses `printed_rules()`, so activation and trigger records
    /// that store a rule index stay valid for the printed layer.
    pub(super) fn printed(&self) -> impl Iterator<Item = (usize, &'a Value)> + use<'a> {
        let object = self.object;
        let functioning = self.functioning;
        let rules_text_lost = self.rules_text_lost;
        let on_battlefield = self.on_battlefield;
        object
            .definition
            .rules
            .iter()
            .enumerate()
            .filter(move |(_, rule)| {
                functioning
                    && survives_rules_text_loss(rules_text_lost, rule)
                    && functions_in_known_zone(on_battlefield, rule)
                    && GameEngine::rule_metadata_active_for_source(object, rule)
            })
    }

    /// Rules granted by static abilities, in static-modifier order, each
    /// tagged with its grantor (`grantedByInstanceId`).
    pub(super) fn granted(&self) -> &[Value] {
        &self.granted
    }

    /// Every rule the object currently has: functioning printed rules, then
    /// granted rules in static-modifier order.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Value> + '_ {
        let object: &CardInstance = self.object;
        let printed: &[Value] = &object.definition.rules;
        let functioning = self.functioning;
        let rules_text_lost = self.rules_text_lost;
        let on_battlefield = self.on_battlefield;
        printed
            .iter()
            .filter(move |rule| {
                functioning
                    && survives_rules_text_loss(rules_text_lost, rule)
                    && functions_in_known_zone(on_battlefield, rule)
                    && GameEngine::rule_metadata_active_for_source(object, rule)
            })
            .chain(self.granted.iter())
    }
}

fn modifier_grants_rule(modifier: &Value) -> bool {
    value_kind(modifier).is_some_and(|kind| RULE_GRANT_KINDS.iter().any(|grant| *grant == kind))
}

fn rule_declares_ability_loss(rule: &Value) -> bool {
    rule["modifiers"].as_array().is_some_and(|modifiers| {
        modifiers
            .iter()
            .any(|modifier| value_kind(modifier) == Some("loseAllAbilities"))
    })
}

/// Facts the printed rules of the battlefield's permanents declare: whether
/// any grants a rule, whether any sets a land's subtype, and the active
/// `loseAllAbilities` modifiers of the permanents that are not phased out,
/// with their sources.
#[derive(Clone, Debug, Default)]
pub(in crate::engine) struct PrintedBoardFacts {
    rule_grant: bool,
    land_subtype_set: bool,
    /// Whether a permanent prints a `grantKeywordAbility` modifier.
    keyword_grant: bool,
    /// Whether a permanent prints a `loseKeywords` rule.
    keyword_loss: bool,
    ability_loss: Vec<(CardInstance, Value)>,
    /// The unconditional `setLandSubtype` modifiers of the permanents that
    /// are not phased out, with their sources.
    land_subtype_sets: Vec<(CardInstance, Value)>,
}

impl GameEngine {
    /// Rules the object currently has (see module documentation). Ability
    /// loss and grants apply to permanents only (CR 613.1f); an object in
    /// another zone keeps its printed rules, whose own zone of function is
    /// checked by the observer that reads them (CR 113.6).
    pub(super) fn effective_rules<'a>(&self, object: &'a CardInstance) -> EffectiveRules<'a> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        // An object that prints no rule and receives no grant has no rules,
        // whether or not it functions: skip the battlefield-wide queries.
        if object.definition.rules.is_empty()
            && (self.collecting_rule_grants.get() || !self.any_rule_grant_printed())
        {
            return EffectiveRules {
                object,
                functioning: true,
                rules_text_lost: false,
                on_battlefield: false,
                granted: Vec::new(),
            };
        }
        let on_battlefield = self.permanent_position(&object.instance_id).is_some();
        let functioning = !self.object_loses_all_abilities(object, on_battlefield);
        let granted = if functioning
            && on_battlefield
            && !self.collecting_rule_grants.get()
            && self.any_rule_grant_printed()
        {
            self.with_rule_grant_collection(|engine| {
                engine.granted_rules_from(object, &engine.shared_battlefield_static_modifiers())
            })
        } else {
            Vec::new()
        };
        let rules_text_lost = on_battlefield
            && (subtypes::land_rules_text_replaced(&object.definition)
                || self.static_land_subtype_set_applies(object, None));
        EffectiveRules {
            object,
            functioning,
            rules_text_lost,
            on_battlefield,
            granted,
        }
    }

    /// The same layer for an observer pass that already collected the active
    /// static modifiers once (departure and death snapshots, step triggers).
    pub(super) fn effective_rules_with_modifiers<'a>(
        &self,
        object: &'a CardInstance,
        modifiers: &[(CardInstance, Value)],
    ) -> EffectiveRules<'a> {
        // As in `effective_rules`: an object that prints no rule and that no
        // given grant reaches has no rules. This skips the battlefield-wide
        // queries below, which an observer pass makes for every permanent.
        if object.definition.rules.is_empty()
            && (self.collecting_rule_grants.get()
                || self
                    .with_rule_grant_collection(|engine| {
                        engine.granted_rules_from(object, modifiers)
                    })
                    .is_empty())
        {
            return EffectiveRules {
                object,
                functioning: true,
                rules_text_lost: false,
                on_battlefield: false,
                granted: Vec::new(),
            };
        }
        let on_battlefield = self.permanent_position(&object.instance_id).is_some();
        let functioning = !self.object_loses_all_abilities(object, on_battlefield);
        let granted = if functioning && on_battlefield && !self.collecting_rule_grants.get() {
            self.with_rule_grant_collection(|engine| engine.granted_rules_from(object, modifiers))
        } else {
            Vec::new()
        };
        let rules_text_lost = on_battlefield
            && (subtypes::land_rules_text_replaced(&object.definition)
                || self.static_land_subtype_set_applies(object, Some(modifiers)));
        EffectiveRules {
            object,
            functioning,
            rules_text_lost,
            on_battlefield,
            granted,
        }
    }

    /// CR 305.7: a static ability that sets a land's subtype to a basic land
    /// type (`setLandSubtype`) removes the abilities of its rules text, as a
    /// recorded subtype-set marker does; the intrinsic mana ability of the
    /// new type is read by mana production. A cheap printed scan avoids the
    /// static-modifier collection when no source prints such a change.
    fn static_land_subtype_set_applies(
        &self,
        object: &CardInstance,
        modifiers: Option<&[(CardInstance, Value)]>,
    ) -> bool {
        let printed = self.printed_board_facts().land_subtype_set;
        // Like the grant layer, this read is computed from the printed
        // layer: a nested read while it is collected sees no such loss.
        if !printed || self.collecting_rule_grants.get() {
            return false;
        }
        let applies = |source: &CardInstance, modifier: &Value| {
            value_kind(modifier) == Some("setLandSubtype")
                && Self::static_selector_matches(source, &modifier["objects"], object)
        };
        match modifiers {
            Some(modifiers) => modifiers
                .iter()
                .any(|(source, modifier)| applies(source, modifier)),
            None => self.with_rule_grant_collection(|engine| {
                engine
                    .shared_battlefield_static_modifiers()
                    .iter()
                    .any(|(source, modifier)| applies(source, modifier))
            }),
        }
    }

    /// The rules an entering permanent has as it would exist on the
    /// battlefield (CR 614.12): the abilities of a land's rules text are
    /// already gone when a static ability sets its subtype (CR 305.7).
    pub(super) fn entry_rules<'a>(&self, card: &'a CardInstance) -> &'a [Value] {
        if self.land_static_abilities_replaced(card) {
            &[]
        } else {
            card.definition.printed_rules()
        }
    }

    /// Layer 6 is computed from the printed layer: a static condition or
    /// selector evaluated while grants are collected sees no grants, so the
    /// grant layer never depends on itself.
    pub(super) fn with_rule_grant_collection<T>(&self, work: impl FnOnce(&Self) -> T) -> T {
        self.collecting_rule_grants.set(true);
        let result = work(self);
        self.collecting_rule_grants.set(false);
        result
    }

    /// Ability loss is a continuous effect on a permanent (CR 613.1f). An
    /// object in another zone is a new object (CR 400.7) whose printed
    /// abilities function from their own zone of function; departure
    /// observers capture the permanent's effective rules before it leaves.
    fn object_loses_all_abilities(&self, object: &CardInstance, on_battlefield: bool) -> bool {
        on_battlefield && self.permanent_loses_all_abilities(object)
    }

    /// Cheap printed scan: whether any permanent prints a rule grant. It
    /// avoids evaluating every static condition when no grant exists.
    fn any_rule_grant_printed(&self) -> bool {
        self.printed_board_facts().rule_grant
    }

    /// Cheap printed scan: whether any permanent prints a keyword loss.
    pub(super) fn any_keyword_loss_printed(&self) -> bool {
        self.printed_board_facts().keyword_loss
    }

    /// What the battlefield's printed rules declare, read once per static
    /// modifier frame (see `statics::StaticModifierFrame`): every rule,
    /// keyword and characteristic read of every permanent asks these, and
    /// each answer scanned the whole battlefield.
    pub(super) fn printed_board_facts(&self) -> PrintedBoardFacts {
        statics::StaticModifierFrame::printed_board_facts(self, || {
            self.collect_printed_board_facts()
        })
    }

    fn collect_printed_board_facts(&self) -> PrintedBoardFacts {
        let mut facts = PrintedBoardFacts::default();
        for source in self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
        {
            for rule in source.definition.rules.iter() {
                facts.keyword_loss |= rule_contains_kind(rule, "loseKeywords");
                let modifiers = rule["modifiers"].as_array().into_iter().flatten();
                for modifier in modifiers {
                    facts.rule_grant |= modifier_grants_rule(modifier);
                    facts.land_subtype_set |= value_kind(modifier) == Some("setLandSubtype");
                    facts.keyword_grant |= value_kind(modifier) == Some("grantKeywordAbility");
                }
                if !source.flags.get("phasedOut").copied().unwrap_or(false)
                    && rule_declares_ability_loss(rule)
                    && battlefield_static_rule_supported(rule)
                    && Self::rule_metadata_active_for_source(source, rule)
                {
                    for modifier in rule["modifiers"].as_array().into_iter().flatten() {
                        if value_kind(modifier) == Some("loseAllAbilities") {
                            facts.ability_loss.push((source.clone(), modifier.clone()));
                        }
                    }
                }
                if !source.flags.get("phasedOut").copied().unwrap_or(false)
                    && rule.get("condition").is_none()
                    && battlefield_static_rule_supported(rule)
                    && Self::rule_metadata_active_for_source(source, rule)
                {
                    for modifier in rule["modifiers"].as_array().into_iter().flatten() {
                        if value_kind(modifier) == Some("setLandSubtype")
                            && modifier.get("condition").is_none()
                        {
                            facts
                                .land_subtype_sets
                                .push((source.clone(), modifier.clone()));
                        }
                    }
                }
            }
        }
        facts
    }

    /// Complete rules granted by the given active static modifiers.
    fn granted_rules_from(
        &self,
        object: &CardInstance,
        modifiers: &[(CardInstance, Value)],
    ) -> Vec<Value> {
        let mut granted = Vec::new();
        for (source, modifier) in modifiers.iter().filter(|(source, modifier)| {
            value_kind(modifier).is_some_and(|kind| MERGED_RULE_GRANT_KINDS.contains(&kind))
                && Self::static_selector_matches(source, &modifier["objects"], object)
                && modifier.get("condition").is_none_or(|condition| {
                    self.condition_value_with_source(
                        condition,
                        &source.controller,
                        &BTreeMap::new(),
                        Some(source),
                    )
                })
        }) {
            // Each grantor gives its own instance of the rule (CR 113.2c).
            let mut rule = modifier["ability"].clone();
            rule["grantedByInstanceId"] = Value::String(source.instance_id.clone());
            if !granted.contains(&rule) {
                granted.push(rule);
            }
        }
        for rule in self.granted_activated_abilities_from(object, modifiers) {
            if !granted.contains(&rule) {
                granted.push(rule);
            }
        }
        granted
    }

    pub(super) fn granted_activated_abilities(&self, permanent: &CardInstance) -> Vec<Value> {
        self.granted_activated_abilities_from(
            permanent,
            &self.shared_battlefield_static_modifiers(),
        )
    }

    /// Activated abilities granted to `permanent` by the given active static
    /// modifiers, each tagged with its grantor.
    pub(super) fn granted_activated_abilities_from(
        &self,
        permanent: &CardInstance,
        modifiers: &[(CardInstance, Value)],
    ) -> Vec<Value> {
        let mut abilities = Vec::new();
        for (source, modifier) in modifiers.iter().filter(|(source, modifier)| {
            value_kind(modifier) == Some("grantActivatedAbility")
                && Self::static_selector_matches(source, &modifier["objects"], permanent)
        }) {
            let mut ability = modifier["ability"].clone();
            ability["grantedByInstanceId"] = Value::String(source.instance_id.clone());
            if !abilities.contains(&ability) {
                abilities.push(ability);
            }
        }
        for (source, modifier) in modifiers
            .iter()
            .filter(|(_, modifier)| {
                matches!(
                    value_kind(modifier),
                    Some(
                        "grantActivatedAbilitiesFromLinkedExile"
                            | "grantActivatedAbilitiesFromZone"
                    )
                )
            })
            .filter(|(source, modifier)| {
                Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
        {
            let cards = if value_kind(modifier) == Some("grantActivatedAbilitiesFromLinkedExile") {
                self.cards_exiled_with(source)
            } else {
                let player_id = match value_kind(&modifier["cards"]["zone"]["player"]) {
                    Some("controllerOf") => source.controller.as_str(),
                    _ => continue,
                };
                let Ok(player_index) = self.player_index(player_id) else {
                    continue;
                };
                match value_kind(&modifier["cards"]["zone"]) {
                    Some("graveyard") => {
                        self.state.players[player_index].graveyard.iter().collect()
                    }
                    Some("exile") => self.state.players[player_index].exile.iter().collect(),
                    _ => Vec::new(),
                }
            };
            for card in cards
                .into_iter()
                .filter(|card| matches_card_filter(&card.definition, &modifier["cards"]["where"]))
            {
                for rule in card
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| activated_rule_supported(rule))
                {
                    if !abilities.contains(rule) {
                        abilities.push(rule.clone());
                    }
                }
            }
        }
        abilities
    }

    pub(super) fn rule_metadata_active_for_source(source: &CardInstance, rule: &Value) -> bool {
        // A level, station or Case band (S6) gates its rule on the source.
        if !band_gate::band_gate_open(source, rule) {
            return false;
        }
        if rule["minimumClassLevel"].as_i64().is_some_and(|minimum| {
            i64::from(source.counters.get("classLevel").copied().unwrap_or(1)) < minimum
        }) {
            return false;
        }
        let Some(door_index) = rule["roomDoorIndex"].as_u64() else {
            return true;
        };
        source
            .flags
            .get(&format!("roomDoor{door_index}Unlocked"))
            .copied()
            .unwrap_or(false)
    }

    /// The same metadata read for an object that is not a permanent. It has
    /// no counters (CR 122.2), so level and station bands with a positive
    /// threshold are closed, and a Class is at its first level (CR 716.2a).
    /// Room doors are battlefield designations (CR 709.5): off the
    /// battlefield the card has the characteristics of both halves.
    pub(super) fn rule_metadata_active_off_battlefield(rule: &Value) -> bool {
        band_gate::band_gate_open_for_counters(&BTreeMap::new(), rule)
            && rule["minimumClassLevel"]
                .as_i64()
                .is_none_or(|minimum| minimum <= 1)
    }

    /// Ability loss is computed from the printed layer only: a granted rule
    /// can never remove abilities, and reading the effective layer here would
    /// make the layer depend on itself.
    pub(super) fn permanent_loses_all_abilities(&self, permanent: &CardInstance) -> bool {
        if self.state.rule_modifiers.iter().any(|modifier| {
            (value_kind(modifier) == Some("loseAllAbilities")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number)))
                || (value_kind(modifier) == Some("linkedAbilityLoss")
                    && modifier["targetCardInstanceId"].as_str()
                        == Some(permanent.instance_id.as_str())
                    && modifier["sourceCardInstanceId"]
                        .as_str()
                        .and_then(|source_id| self.permanent_position(source_id))
                        .is_some())
        }) {
            return true;
        }

        self.printed_board_facts()
            .ability_loss
            .iter()
            .any(|(source, modifier)| {
                Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    /// Whether a land lost the static abilities of its rules text because an
    /// effect set its subtype to a basic land type (CR 305.7). That happens
    /// in layer 4, so none of those abilities applies afterwards, a grant in
    /// layer 6 included, and one that would apply in layer 4 depends on the
    /// change (CR 613.8a). A subtype set by a conditional static ability is
    /// not read here: evaluating its condition would read static modifiers.
    pub(super) fn land_static_abilities_replaced(&self, land: &CardInstance) -> bool {
        is_land(&land.definition)
            && (subtypes::land_rules_text_replaced(&land.definition)
                || self
                    .printed_board_facts()
                    .land_subtype_sets
                    .iter()
                    .any(|(source, modifier)| {
                        Self::static_selector_matches(source, &modifier["objects"], land)
                            && !self.permanent_loses_all_abilities(source)
                    }))
    }

    pub(super) fn rule_active_for_source(&self, source: &CardInstance, rule: &Value) -> bool {
        Self::rule_metadata_active_for_source(source, rule)
            && !self.permanent_loses_all_abilities(source)
    }

    /// The active static modifiers plus those of static abilities granted by
    /// active `grantStaticAbility` modifiers (CR 613.1f). A granted
    /// modifier's source is the grantee, so its selectors and conditions read
    /// `self` as the permanent that has the ability. Grants are computed from
    /// the printed layer: while they are collected, a nested read sees no
    /// granted static ability, so the layer never depends on itself.
    pub(super) fn with_granted_static_modifiers(
        &self,
        mut modifiers: Vec<(CardInstance, Value)>,
    ) -> Vec<(CardInstance, Value)> {
        if self.collecting_rule_grants.get()
            || !modifiers
                .iter()
                .any(|(_, modifier)| value_kind(modifier) == Some("grantStaticAbility"))
        {
            return modifiers;
        }
        let granted = self.with_rule_grant_collection(|engine| {
            let mut granted = Vec::new();
            for (grantor, modifier) in modifiers
                .iter()
                .filter(|(_, modifier)| value_kind(modifier) == Some("grantStaticAbility"))
            {
                let rule = &modifier["ability"];
                if !granted_static_rule_supported(rule)
                    || modifier.get("condition").is_some_and(|condition| {
                        !engine.condition_value_with_source(
                            condition,
                            &grantor.controller,
                            &BTreeMap::new(),
                            Some(grantor),
                        )
                    })
                {
                    continue;
                }
                for grantee in engine
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|grantee| !grantee.flags.get("phasedOut").copied().unwrap_or(false))
                    .filter(|grantee| {
                        Self::static_selector_matches(grantor, &modifier["objects"], grantee)
                    })
                {
                    if engine.permanent_loses_all_abilities(grantee)
                        || rule.get("condition").is_some_and(|condition| {
                            !engine.condition_value_with_source(
                                condition,
                                &grantee.controller,
                                &BTreeMap::new(),
                                Some(grantee),
                            )
                        })
                    {
                        continue;
                    }
                    for inner in rule["modifiers"].as_array().into_iter().flatten() {
                        granted.push((grantee.clone(), inner.clone()));
                    }
                }
            }
            granted
        });
        modifiers.extend(granted);
        modifiers
    }

    /// Keyword abilities of the rules granted to a permanent by static
    /// `grantKeywordAbility` modifiers (`has toxic 2`, `has annihilator 1`).
    pub(in crate::engine) fn granted_keyword_abilities(
        &self,
        permanent: &CardInstance,
    ) -> Vec<Value> {
        // Cheap printed scan first: keyword reads are frequent. It is read
        // once per static modifier frame (a view reads every keyword of
        // every permanent of one board).
        if !self.printed_board_facts().keyword_grant {
            return Vec::new();
        }
        self.effective_rules(permanent)
            .granted
            .iter()
            .flat_map(|rule| match value_kind(rule) {
                Some("keywordAbility") => vec![rule["ability"].clone()],
                Some("keywordAbilityGroup") => {
                    rule["abilities"].as_array().cloned().unwrap_or_default()
                }
                _ => Vec::new(),
            })
            .collect()
    }

    /// The summed parameter (`count`, `quantity`) of a keyword granted by a
    /// static rule grant; printed and resolved grants are counted by the
    /// printed reader.
    pub(super) fn granted_keyword_parameter_total(
        &self,
        permanent: &CardInstance,
        keyword: &str,
        field: &str,
    ) -> i32 {
        self.granted_keyword_abilities(permanent)
            .iter()
            .filter(|ability| value_kind(ability) == Some(keyword))
            .filter_map(|ability| integer_value(&ability[field]))
            .fold(0i32, i32::saturating_add)
    }

    /// Whether a static rule grant gives the permanent this keyword.
    pub(super) fn has_granted_keyword_rule(&self, permanent: &CardInstance, keyword: &str) -> bool {
        self.granted_keyword_abilities(permanent)
            .iter()
            .any(|ability| value_kind(ability) == Some(keyword))
    }
}

/// Card-population grants (CR 113.6, 604.3). A rule granted to cards in a
/// hand, graveyard, library or exile is materialized on each card of the
/// population, marked with its grantor, so every printed-rule reader of that
/// zone (cycling, flashback, escape, unearth, flash) sees it. The grant set
/// is recomputed at each state-based action check: a card that leaves the
/// population, or a grantor that leaves the battlefield, loses the rule.
impl GameEngine {
    /// Whether a card in `zone` of `holder` belongs to a source-relative
    /// card population.
    pub(super) fn card_population_contains(
        &self,
        source: &CardInstance,
        cards: &Value,
        card: &CardInstance,
        zone: &str,
        holder: &str,
    ) -> bool {
        let context = player_query::PlayerQueryContext::source(&source.controller, Some(source));
        let located = match value_kind(cards) {
            Some("union") => {
                return cards["sets"].as_array().is_some_and(|sets| {
                    sets.iter()
                        .any(|set| self.card_population_contains(source, set, card, zone, holder))
                });
            }
            Some("cardsInZone") => {
                value_kind(&cards["zone"]) == Some(zone)
                    && context
                        .zone_holders(self, &cards["zone"])
                        .is_ok_and(|holders| holders.iter().any(|id| id == holder))
            }
            // Every zone but the battlefield, the command zone included.
            Some("cardsOutsideBattlefield") => {
                zone != "battlefield"
                    // A copy of a spell is not a card (CR 707.10).
                    && !(zone == "stack" && is_spell_copy(card))
                    && cards.get("owner").is_none_or(|owner| {
                        context
                            .resolve_ref(self, owner)
                            .is_ok_and(|owner| owner == card.owner)
                    })
            }
            Some("spellsOnStack") => zone == "stack",
            _ => false,
        };
        located
            && cards.get("where").is_none_or(|filter| {
                filter.is_null() || matches_card_filter(&card.definition, filter)
            })
    }

    /// Active card-population modifiers of one kind.
    fn card_population_modifiers(&self, kind: &str) -> Vec<(CardInstance, Value)> {
        let printed = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|source| source.definition.rules.iter())
            .filter_map(|rule| rule["modifiers"].as_array())
            .flatten()
            .any(|modifier| value_kind(modifier) == Some(kind));
        if !printed {
            return Vec::new();
        }
        self.battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some(kind))
            .collect()
    }

    /// CR 115.4: whether a card outside the battlefield belongs to a
    /// population that can't be the target of the spells or abilities
    /// `targeting_controller` controls.
    pub(super) fn card_targeting_prohibited(
        &self,
        instance_id: &str,
        targeting_controller: &str,
    ) -> bool {
        let modifiers = self.card_population_modifiers("cardsCantBeTargeted");
        if modifiers.is_empty() {
            return false;
        }
        self.state.players.iter().any(|player| {
            [
                ("hand", &player.hand),
                ("graveyard", &player.graveyard),
                ("library", &player.library),
                ("exile", &player.exile),
            ]
            .into_iter()
            .any(|(zone, cards)| {
                cards
                    .iter()
                    .filter(|card| card.instance_id == instance_id)
                    .any(|card| {
                        modifiers.iter().any(|(source, modifier)| {
                            self.card_population_contains(
                                source,
                                &modifier["cards"],
                                card,
                                zone,
                                &player.id,
                            ) && modifier["sources"].as_array().is_some_and(|branches| {
                                branches.iter().any(|branch| {
                                    match value_kind(&branch["controller"]) {
                                        None => true,
                                        Some("opponentsOf") => {
                                            targeting_controller != source.controller
                                        }
                                        Some(_) => targeting_controller == source.controller,
                                    }
                                })
                            })
                        })
                    })
            })
        })
    }

    /// Recompute the rules card-population grants give: strip every
    /// materialized rule, then give each card of each active population its
    /// grantor's rule. Cards on the battlefield or on the stack keep none
    /// (CR 400.7).
    pub(super) fn refresh_card_rule_grants(&mut self) {
        let marked = |card: &CardInstance| {
            card.definition
                .rules
                .iter()
                .any(|rule| rule.get(CARD_RULE_GRANTOR).is_some())
        };
        let modifiers = self.card_population_modifiers("grantCardRule");
        let any_marked = self.state.stack.iter().any(|object| marked(&object.card))
            || self.state.players.iter().any(|player| {
                [
                    &player.hand,
                    &player.graveyard,
                    &player.library,
                    &player.exile,
                    &player.battlefield,
                    &player.command_zone,
                ]
                .into_iter()
                .flatten()
                .any(marked)
            });
        if modifiers.is_empty() && !any_marked {
            return;
        }
        // Desired grants, keyed by (player index, zone, card index).
        let mut desired: Vec<(usize, &'static str, usize, Vec<Value>)> = Vec::new();
        for (player_index, player) in self.state.players.iter().enumerate() {
            for (zone, cards) in [
                ("hand", &player.hand),
                ("graveyard", &player.graveyard),
                ("library", &player.library),
                ("exile", &player.exile),
                ("command", &player.command_zone),
            ] {
                for (card_index, card) in cards.iter().enumerate() {
                    let mut rules = Vec::new();
                    for (source, modifier) in &modifiers {
                        if !self.card_population_contains(
                            source,
                            &modifier["cards"],
                            card,
                            zone,
                            &player.id,
                        ) {
                            continue;
                        }
                        let Some(mut rule) = rule_with_card_mana_cost(
                            &modifier["ability"],
                            &card.definition.mana_cost,
                        ) else {
                            continue;
                        };
                        rule[CARD_RULE_GRANTOR] = Value::String(source.instance_id.clone());
                        if !rules.contains(&rule) {
                            rules.push(rule);
                        }
                    }
                    if !rules.is_empty() {
                        desired.push((player_index, zone, card_index, rules));
                    }
                }
            }
        }
        let strip = |card: &mut CardInstance| {
            card.definition
                .rules
                .retain(|rule| rule.get(CARD_RULE_GRANTOR).is_none());
        };
        for object in &mut self.state.stack {
            strip(&mut object.card);
        }
        for player in &mut self.state.players {
            for card in player
                .hand
                .iter_mut()
                .chain(player.graveyard.iter_mut())
                .chain(player.library.iter_mut())
                .chain(player.exile.iter_mut())
                .chain(player.battlefield.iter_mut())
                .chain(player.command_zone.iter_mut())
            {
                strip(card);
            }
        }
        for (player_index, zone, card_index, rules) in desired {
            let player = &mut self.state.players[player_index];
            let cards = match zone {
                "hand" => &mut player.hand,
                "graveyard" => &mut player.graveyard,
                "library" => &mut player.library,
                "exile" => &mut player.exile,
                _ => &mut player.command_zone,
            };
            cards[card_index].definition.rules.extend(rules);
        }
    }
}

#[cfg(test)]
#[path = "effective_rules_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "card_population_grants_tests.rs"]
mod card_population_grants_tests;
