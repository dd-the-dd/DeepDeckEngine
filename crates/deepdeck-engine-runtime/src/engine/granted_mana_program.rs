//! Admitted native/granted mana programs. Holder owns self, costs and output;
//! granting object is authenticated availability provenance, never the actor.
use super::object_identity::{ObjectIdentity, object_identity_of};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum ManaProgramOrigin {
    Native {
        rule_index: usize,
    },
    Granted {
        holder: ObjectIdentity,
        grantor: ObjectIdentity,
        #[serde(rename = "ruleIndex")]
        rule_index: usize,
        #[serde(rename = "modifierIndex")]
        modifier_index: usize,
        program: Value,
    },
}

impl ManaProgramOrigin {
    pub(super) fn native_index(&self) -> Option<usize> {
        match self {
            Self::Native { rule_index } => Some(*rule_index),
            Self::Granted { .. } => None,
        }
    }
    pub(super) fn program<'a>(&'a self, holder: &'a CardInstance) -> Option<&'a Value> {
        match self {
            Self::Native { rule_index } => holder.definition.printed_rules().get(*rule_index),
            Self::Granted { program, .. } => Some(program),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct AdmittedManaProgram {
    pub origin: ManaProgramOrigin,
    pub rule: Value,
}

/// Same native flag keys; granted restrictions belong to the acquired ability
/// at its authentic site (CR602.5b/c), not all identical wording on the holder.
pub(super) fn mana_activation_limit_flag(
    limit: &Value,
    turn: u32,
    origin: Option<&ManaProgramOrigin>,
) -> Option<String> {
    let id = limit["id"].as_str()?;
    let scoped = match origin {
        Some(ManaProgramOrigin::Granted {
            holder,
            grantor,
            rule_index,
            modifier_index,
            ..
        }) => format!(
            "grantedManaLimit:{}",
            json!([holder, grantor, rule_index, modifier_index, id])
        ),
        _ => id.to_owned(),
    };
    Some(if value_kind(limit) == Some("oncePerTurn") {
        format!("{scoped}:turn:{turn}")
    } else {
        scoped
    })
}

impl ManaChoice {
    pub(super) fn native_rule_index(&self) -> Option<usize> {
        self.origin
            .as_ref()
            .and_then(ManaProgramOrigin::native_index)
    }
    pub(super) fn program<'a>(&'a self, holder: &'a CardInstance) -> Option<&'a Value> {
        self.origin
            .as_ref()
            .and_then(|origin| origin.program(holder))
    }
}

pub(super) fn native_mana_programs(holder: &CardInstance) -> Vec<AdmittedManaProgram> {
    holder
        .definition
        .printed_rules()
        .iter()
        .enumerate()
        .filter(|(_, rule)| mana_rule_supported(rule))
        .map(|(rule_index, rule)| AdmittedManaProgram {
            origin: ManaProgramOrigin::Native { rule_index },
            rule: rule.clone(),
        })
        .collect()
}

/// Grant metadata is absent for native/intrinsic declarations and receipts.
pub(super) fn insert_origin(
    origin: Option<&ManaProgramOrigin>,
    decisions: &mut BTreeMap<String, Value>,
) {
    match origin {
        Some(ManaProgramOrigin::Native { rule_index }) => {
            decisions.insert("abilityRuleIndex".into(), json!(rule_index));
        }
        Some(origin @ ManaProgramOrigin::Granted { .. }) => {
            decisions.insert("grantedManaProgram".into(), json!(origin));
        }
        None => {}
    }
}

pub(super) fn declared_origin(
    action: &LegalAction,
) -> Result<Option<ManaProgramOrigin>, EngineError> {
    if let Some(value) = action.decisions.get("grantedManaProgram") {
        if action.decisions.contains_key("abilityRuleIndex") {
            return Err(EngineError::new(
                "ambiguous native and granted mana program origin",
            ));
        }
        let origin: ManaProgramOrigin = serde_json::from_value(value.clone())
            .map_err(|_| EngineError::new("malformed granted mana program origin"))?;
        if !matches!(origin, ManaProgramOrigin::Granted { .. }) {
            return Err(EngineError::new(
                "granted mana metadata requires a granted origin",
            ));
        }
        return Ok(Some(origin));
    }
    match action.decisions.get("abilityRuleIndex") {
        None => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .map(|rule_index| Some(ManaProgramOrigin::Native { rule_index }))
            .ok_or_else(|| EngineError::new("invalid native mana program index")),
    }
}

pub(super) fn receipt_origin(receipt: &Value) -> Result<Option<ManaProgramOrigin>, EngineError> {
    if let Some(value) = receipt.get("grantedManaProgram") {
        if !receipt["ruleIndex"].is_null() {
            return Err(EngineError::new("ambiguous generated mana program origin"));
        }
        let origin: ManaProgramOrigin = serde_json::from_value(value.clone())
            .map_err(|_| EngineError::new("malformed generated granted mana origin"))?;
        if !matches!(origin, ManaProgramOrigin::Granted { .. }) {
            return Err(EngineError::new("generated granted origin is not granted"));
        }
        return Ok(Some(origin));
    }
    if receipt["ruleIndex"].is_null() {
        return Ok(None);
    }
    receipt["ruleIndex"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .map(|rule_index| Some(ManaProgramOrigin::Native { rule_index }))
        .ok_or_else(|| EngineError::new("invalid generated mana rule index"))
}

/// Decode one ordered receipt without consulting an earlier world. Availability
/// belongs to the normal executor at this activation's actual prefix state.
pub(super) fn ordered_receipt_declaration(
    receipt: &Value,
    payer: &str,
) -> Result<LegalAction, EngineError> {
    let declaration: LegalAction = serde_json::from_value(receipt["activationDeclaration"].clone())
        .map_err(|error| EngineError::new(format!("invalid ordered mana declaration: {error}")))?;
    let origin = receipt_origin(receipt)?;
    let declared = declared_origin(&declaration)?;
    if declaration.kind != ActionKind::ActivateAbility
        || declaration.card_instance_id.as_deref() != receipt["sourceId"].as_str()
        || declaration
            .decisions
            .get("manaAbility")
            .and_then(Value::as_bool)
            != Some(true)
        || declaration.decisions.get("manaProduced") != receipt.get("mana")
        || declaration.player_id != payer
        || origin != declared
        || receipt["lifePaid"]
            .as_i64()
            .is_none_or(|n| n < 0 || i32::try_from(n).is_err())
        || !receipt["sacrificesSource"].is_boolean()
        || !receipt["mana"].as_array().is_some_and(|symbols| {
            !symbols.is_empty()
                && symbols.iter().all(|symbol| {
                    matches!(symbol.as_str(), Some("W" | "U" | "B" | "R" | "G" | "C"))
                })
        })
    {
        return Err(EngineError::new(
            "ordered mana receipt does not match its declaration",
        ));
    }
    Ok(declaration)
}

/// `hasCounter` with an optional counter name and optional count bounds,
/// the fields `counter_presence_matches` reads.
fn counter_presence_filter_supported(filter: &Value) -> bool {
    filter.as_object().is_some_and(|m| {
        m.iter().all(|(key, value)| match key.as_str() {
            "kind" => true,
            "counter" => value.is_string(),
            "minimum" | "maximum" => value.as_u64().is_some(),
            _ => false,
        })
    })
}

fn membership_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        None => filter.is_null(),
        Some("cardTypeContains" | "subtypeContains") => {
            filter.as_object().is_some_and(|m| m.len() == 2) && filter["value"].is_string()
        }
        // Token status is not a characteristic (CR 111.1, 205): no
        // characteristic-changing effect can alter this membership read.
        Some("isToken") => filter.as_object().is_some_and(|m| m.len() == 1),
        // Counters are not characteristics (CR 122.1, 109.3): no
        // characteristic-changing effect can alter `with a counter on it`.
        Some("hasCounter") => counter_presence_filter_supported(filter),
        // `with the chosen name` once bound to the stored name (CR 201.2):
        // the effective name, `setName` statics included.
        Some("nameEquals") => {
            filter.as_object().is_some_and(|m| m.len() == 2) && filter["value"].is_string()
        }
        // `with the chosen name` before its source stored a name: no
        // permanent has it (see `unbound_choice_required`).
        Some("chosenCardName") => {
            filter.as_object().is_some_and(|m| m.len() == 2) && filter["decisionId"].is_string()
        }
        Some("and" | "or") => {
            filter.as_object().is_some_and(|m| m.len() == 2)
                && filter["operands"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty() && v.iter().all(membership_filter_supported))
        }
        Some("not") => {
            filter.as_object().is_some_and(|m| m.len() == 2)
                && membership_filter_supported(&filter["operand"])
        }
        _ => false,
    }
}

/// Whether an unbound stored-name reference (`with the chosen name` before
/// the name is chosen, CR 607.2) is a required conjunct of the filter, so no
/// permanent matches it. `None` when such a reference sits elsewhere (under
/// `or` or `not`), where it has no defined reading.
fn unbound_choice_required(filter: &Value) -> Option<bool> {
    fn mentions(filter: &Value) -> bool {
        value_kind(filter) == Some("chosenCardName")
            || filter["operands"]
                .as_array()
                .is_some_and(|operands| operands.iter().any(mentions))
            || (value_kind(filter) == Some("not") && mentions(&filter["operand"]))
    }
    match value_kind(filter) {
        Some("chosenCardName") => Some(true),
        Some("and") => {
            let operands = filter["operands"].as_array()?;
            let mut required = false;
            for operand in operands {
                required |= unbound_choice_required(operand)?;
            }
            Some(required)
        }
        _ => (!mentions(filter)).then_some(false),
    }
}

fn source_controller(reference: &Value) -> bool {
    reference.as_object().is_some_and(|v| v.len() == 2)
        && value_kind(reference) == Some("controllerOf")
        && reference["object"]
            .as_object()
            .is_some_and(|v| v.len() == 1)
        && value_kind(&reference["object"]) == Some("self")
}

fn controller_relation(reference: &Value) -> bool {
    source_controller(reference)
        || match value_kind(reference) {
            Some("opponentsOf") => {
                reference.as_object().is_some_and(|v| v.len() == 2)
                    && source_controller(&reference["player"])
            }
            Some("playersExcept") => {
                reference.as_object().is_some_and(|v| v.len() == 2)
                    && source_controller(&reference["player"])
            }
            _ => false,
        }
}

fn selector_shape_supported(selector: &Value) -> bool {
    value_kind(selector) == Some("permanents")
        && selector.as_object().is_some_and(|m| {
            m.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "kind" | "where" | "controller" | "ownership" | "excludeSource"
                )
            })
        })
        && selector.get("controller").is_none_or(controller_relation)
        && selector
            .get("ownership")
            .is_none_or(|v| matches!(v.as_str(), Some("owned" | "notOwned")))
        && selector.get("excludeSource").is_none_or(Value::is_boolean)
        && membership_filter_supported(&selector["where"])
}

/// `{"kind":"attachedPermanent","attachment":{"kind":"self"}}` and nothing else.
fn attached_to_self_selector(selector: &Value) -> bool {
    value_kind(selector) == Some("attachedPermanent")
        && selector.as_object().is_some_and(|m| m.len() == 2)
        && selector["attachment"]
            .as_object()
            .is_some_and(|m| m.len() == 1)
        && value_kind(&selector["attachment"]) == Some("self")
}

pub(super) fn filter_reads(filter: &Value, out: &mut BTreeSet<String>) -> bool {
    match value_kind(filter) {
        None => filter.is_null(),
        Some("cardTypeContains" | "subtypeContains") => {
            let Some(name) = filter["value"].as_str() else {
                return false;
            };
            out.insert(format!(
                "{}:{}",
                if value_kind(filter) == Some("cardTypeContains") {
                    "type"
                } else {
                    "subtype"
                },
                name.to_ascii_lowercase()
            ));
            true
        }
        // Token status reads no characteristic that a modifier can write;
        // a name is no type or subtype a producer writes.
        Some("isToken") => filter.as_object().is_some_and(|m| m.len() == 1),
        // Counter presence reads no characteristic a modifier can write.
        Some("hasCounter") => counter_presence_filter_supported(filter),
        Some("nameEquals") => filter["value"].is_string(),
        // `nonbasic`, `snow`, `legendary`: a supertype, which only
        // `addSupertype` writes.
        Some("typeLineContains") => {
            let Some(name) = filter["value"].as_str().filter(|value| {
                ["basic", "snow", "legendary", "world"]
                    .iter()
                    .any(|supertype| value.eq_ignore_ascii_case(supertype))
            }) else {
                return false;
            };
            out.insert(format!("supertype:{}", name.to_ascii_lowercase()));
            true
        }
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_some_and(|v| v.iter().all(|f| filter_reads(f, out))),
        Some("not") => filter_reads(&filter["operand"], out),
        _ => false,
    }
}

fn trait_write(modifier: &Value) -> Option<String> {
    let (prefix, key) = match value_kind(modifier) {
        Some("addCardType" | "temporaryCardType" | "removeCardTypeWhile") => ("type", "cardType"),
        Some("addSubtype" | "temporarySubtype") => ("subtype", "subtype"),
        Some("addSupertype" | "removeSupertype") => ("supertype", "supertype"),
        Some("setSubtypes") => return Some("subtype:*".into()),
        // Only land types are set or added (CR 305.7, 205.1a).
        Some("setLandSubtype" | "nonbasicLandsBecomeMountains" | "addAllBasicLandTypes") => {
            return Some("landSubtype:*".into());
        }
        _ => return None,
    };
    modifier[key]
        .as_str()
        .map(|name| format!("{prefix}:{}", name.to_ascii_lowercase()))
}

/// Whether a characteristic write can change the answer of a read. A read
/// subtype of no registered class is compared with every subtype write.
fn write_reaches_read(write: &str, read: &str) -> bool {
    write == read
        || read
            .strip_prefix("subtype:")
            .is_some_and(|name| match write {
                "subtype:*" => true,
                "landSubtype:*" => {
                    super::subtypes::registered_subtype_class(name) != Some("creature")
                }
                _ => false,
            })
}

/// Every trait a modifier can write, `counterLinkedCharacteristics` included.
fn trait_writes(modifier: &Value) -> Vec<String> {
    let mut writes = trait_write(modifier).into_iter().collect::<Vec<_>>();
    if value_kind(modifier) == Some("counterLinkedCharacteristics") {
        for (field, prefix) in [
            ("addTypes", "type"),
            ("addCardTypes", "type"),
            ("addSubtypes", "subtype"),
        ] {
            writes.extend(
                modifier[field]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|name| format!("{prefix}:{}", name.to_ascii_lowercase())),
            );
        }
    }
    writes
}

/// `{kind: self}`: the source of the grant, read by no characteristic.
fn own_source_selector(selector: &Value) -> bool {
    value_kind(selector) == Some("self")
        && selector.as_object().is_some_and(|fields| fields.len() == 1)
}

impl GameEngine {
    /// The existing effective service evaluates continuous producer selectors
    /// with printed facts. Prove those reads stable before reusing it; direct
    /// temporary changes and independent continuous additions remain supported.
    pub(super) fn has_active_granted_mana_programs(&self) -> bool {
        // Conservative scheduling/preflight gate, never a semantic absence
        // result. A rejected context must enter the fallible checked planner.
        match self.checked_granted_mana_static_modifier_sites() {
            Ok(sites) => sites.iter().any(|site| {
                value_kind(&site.modifier) == Some("grantActivatedAbility")
                    && value_kind(&site.modifier["ability"]) == Some("manaAbility")
            }),
            Err(_) => true,
        }
    }

    /// Whether an active granted mana ability can be held by a permanent of
    /// `player_index`. A grant to the permanents its controller controls
    /// (or to the other players') never reaches a player that relation
    /// excludes, whatever enters during a payment, and no mana ability
    /// changes who controls a permanent, so such a grant leaves the excluded
    /// player's production fixed. Any other selector, and a rejected
    /// context, reaches every player (as in `has_active_granted_mana_programs`).
    pub(super) fn has_granted_mana_programs_reaching(&self, player_index: usize) -> bool {
        let Some(player) = self.state.players.get(player_index) else {
            return self.has_active_granted_mana_programs();
        };
        match self.checked_granted_mana_static_modifier_sites() {
            Ok(sites) => sites.iter().any(|site| {
                value_kind(&site.modifier) == Some("grantActivatedAbility")
                    && value_kind(&site.modifier["ability"]) == Some("manaAbility")
                    && {
                        let selector = &site.modifier["objects"];
                        let relation = &selector["controller"];
                        let grantor_is_player = site.source.controller == player.id;
                        match (value_kind(selector), value_kind(relation)) {
                            (Some("permanents"), Some("controllerOf"))
                                if source_controller(relation) =>
                            {
                                grantor_is_player
                            }
                            (Some("permanents"), Some("opponentsOf" | "playersExcept"))
                                if source_controller(&relation["player"]) =>
                            {
                                !grantor_is_player
                            }
                            // No mana ability moves an Aura or Equipment or
                            // changes who controls the object it is attached to.
                            _ if attached_to_self_selector(selector) => site
                                .source
                                .attached_to
                                .as_deref()
                                .and_then(|id| self.permanent_position(id))
                                .is_some_and(|(p, _)| p == player_index),
                            _ => true,
                        }
                    }
            }),
            Err(_) => true,
        }
    }

    /// Whether the granted mana abilities that can reach the player's
    /// permanents are as fixed as printed ones for one payment: each is a
    /// grant, without a condition the payment could change, of a fixed once-per-source producer to objects
    /// selected by name, type and control only, which no mana ability gives a
    /// permanent (`permanent_types_are_fixed`). A grantor that is sacrificed
    /// only takes producers away. A grant whose condition is false now could
    /// still begin, so it is read from the printed rules.
    pub(super) fn granted_mana_programs_are_fixed(&self, player_index: usize) -> bool {
        fn stable_filter(filter: &Value) -> bool {
            match value_kind(filter) {
                Some("hasCounter") => false,
                Some("and" | "or") => filter["operands"]
                    .as_array()
                    .is_some_and(|operands| operands.iter().all(stable_filter)),
                // A type or name a permanent stops having would start the grant.
                Some("not") => value_kind(&filter["operand"]) == Some("isToken"),
                _ => membership_filter_supported(filter),
            }
        }
        if !self.has_granted_mana_programs_reaching(player_index) {
            return true;
        }
        let grants_mana = |modifier: &Value| {
            value_kind(modifier) == Some("grantActivatedAbility")
                && value_kind(&modifier["ability"]) == Some("manaAbility")
        };
        // `as long as you control six or more lands`: with fixed types, only a
        // departure changes such a count, and only a producer that sacrifices
        // a permanent makes one leave.
        let nothing_departs = || {
            !self
                .state
                .players
                .iter()
                .flat_map(|player| &player.battlefield)
                .flat_map(|permanent| permanent.definition.printed_rules())
                .any(|rule| {
                    value_kind(rule) == Some("manaAbility")
                        && chosen_object_costs::costs_can_move_permanents(rule)
                })
        };
        let counts_types = |condition: &Value| {
            value_kind(condition) == Some("compare")
                && value_kind(&condition["left"]) == Some("countPermanents")
                && stable_filter(&condition["left"]["where"])
                && integer_value(&condition["right"]).is_some()
        };
        let fixed_condition = |condition: &Value| {
            super::static_condition_capability::condition_is_fixed_during_payment(condition)
                || (counts_types(condition) && nothing_departs())
        };
        let conditions_are_fixed = self
            .state
            .players
            .iter()
            .flat_map(|player| &player.battlefield)
            .flat_map(|permanent| permanent.definition.printed_rules())
            .filter(|rule| {
                rule["modifiers"]
                    .as_array()
                    .is_some_and(|modifiers| modifiers.iter().any(grants_mana))
            })
            .all(|rule| {
                rule.get("condition").is_none_or(fixed_condition)
                    && rule
                        .get("activeWhile")
                        .is_none_or(|active| value_kind(active) == Some("inZone"))
            });
        conditions_are_fixed
            && self.permanent_types_are_fixed()
            && self
                .checked_granted_mana_static_modifier_sites()
                .is_ok_and(|sites| {
                    sites
                        .iter()
                        .filter(|site| grants_mana(&site.modifier))
                        .all(|site| {
                            let selector = &site.modifier["objects"];
                            site.modifier.get("condition").is_none()
                                && (attached_to_self_selector(selector)
                                    || (selector_shape_supported(selector)
                                        && stable_filter(&selector["where"])))
                                && super::mana_postcost_ordered::granted_program_is_fixed(
                                    &site.modifier["ability"],
                                )
                        })
                })
    }

    /// The characteristics the active mana grants select their holders by,
    /// and those the producers writing them select their own objects by.
    /// `None` when a selector reads something this vocabulary cannot name.
    fn granted_mana_characteristic_reads(
        &self,
        statics: &[(CardInstance, Value)],
    ) -> Option<BTreeSet<String>> {
        let mut reads = BTreeSet::new();
        for (_, modifier) in statics {
            if value_kind(modifier) == Some("grantActivatedAbility")
                && !activated_rule_supported(&modifier["ability"])
                && !attached_to_self_selector(&modifier["objects"])
                && !own_source_selector(&modifier["objects"])
                // A grant to objects with a name not chosen yet reaches none.
                && unbound_choice_required(&modifier["objects"]["where"]) != Some(true)
                && !filter_reads(&modifier["objects"]["where"], &mut reads)
            {
                return None;
            }
        }
        loop {
            let known = reads.len();
            for (_, modifier) in statics {
                if trait_writes(modifier)
                    .iter()
                    .any(|write| reads.iter().any(|read| write_reaches_read(write, read)))
                    && !filter_reads(&modifier["objects"]["where"], &mut reads)
                {
                    return None;
                }
            }
            if reads.len() == known {
                return Some(reads);
            }
        }
    }

    pub(super) fn certify_granted_mana_characteristics(&self) -> Result<(), EngineError> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        self.validate_granted_mana_static_context()?;
        let statics = self.battlefield_static_modifiers();
        // A producer whose traits no grant depends on cannot change who has
        // the granted ability, whatever its selector and its order.
        let reads = self.granted_mana_characteristic_reads(&statics);
        let relevant = |modifier: &Value| {
            reads.as_ref().is_none_or(|reads| {
                trait_writes(modifier)
                    .iter()
                    .any(|write| reads.iter().any(|read| write_reaches_read(write, read)))
            })
        };
        let mut writes = BTreeSet::new();
        for modifier in self
            .state
            .rule_modifiers
            .iter()
            .chain(statics.iter().map(|(_, m)| m))
            .filter(|modifier| relevant(modifier))
        {
            if let Some(write) = trait_write(modifier) {
                writes.insert(write);
            }
            if value_kind(modifier) == Some("counterLinkedCharacteristics") {
                if ["addTypes", "addCardTypes"].iter().any(|key| {
                    modifier[*key]
                        .as_array()
                        .is_some_and(|types| !types.is_empty())
                }) {
                    return Err(EngineError::new(
                        "unsupported granted mana counter-linked card-type transformation",
                    ));
                }
                for (field, prefix) in [("addSubtypes", "subtype")] {
                    if let Some(values) = modifier[field].as_array() {
                        for name in values.iter().filter_map(Value::as_str) {
                            writes.insert(format!("{prefix}:{}", name.to_ascii_lowercase()));
                        }
                    }
                }
            }
        }
        let mut replacements = 0;
        for (_, modifier) in statics.iter().filter(|(_, modifier)| relevant(modifier)) {
            match value_kind(modifier) {
                Some("nonbasicLandsBecomeMountains" | "addAllBasicLandTypes") => {
                    return Err(EngineError::new(
                        "unsupported granted mana characteristic transformation service",
                    ));
                }
                Some(
                    "addCardType"
                    | "removeCardTypeWhile"
                    | "addSubtype"
                    | "setSubtypes"
                    | "setLandSubtype",
                ) => {}
                _ => continue,
            }
            if modifier.get("condition").is_some() {
                return Err(EngineError::new(
                    "unsupported granted mana characteristic producer condition",
                ));
            }
            if matches!(value_kind(modifier), Some("setSubtypes" | "setLandSubtype")) {
                replacements += 1;
            }
            let selector = &modifier["objects"];
            let mut reads = BTreeSet::new();
            match value_kind(selector) {
                Some("self") if selector.as_object().is_some_and(|m| m.len() == 1) => {}
                Some("attachedPermanent")
                    if selector.as_object().is_some_and(|m| m.len() == 2)
                        && selector["attachment"]
                            .as_object()
                            .is_some_and(|m| m.len() == 1)
                        && value_kind(&selector["attachment"]) == Some("self") => {}
                Some("permanents")
                    if selector_shape_supported(selector)
                        && filter_reads(&selector["where"], &mut reads) => {}
                _ => {
                    return Err(EngineError::new(
                        "unsupported granted mana characteristic producer selector",
                    ));
                }
            }
            if reads
                .iter()
                .any(|read| writes.iter().any(|write| write_reaches_read(write, read)))
            {
                return Err(EngineError::new(
                    "unsupported granted mana effective characteristic selector dependency",
                ));
            }
        }
        if replacements > 0
            && (writes
                .iter()
                .any(|w| w.starts_with("subtype:") && w != "subtype:*")
                || self
                    .state
                    .players
                    .iter()
                    .flat_map(|p| &p.battlefield)
                    .any(|p| {
                        !p.flags.get("phasedOut").copied().unwrap_or(false)
                            && (self.permanent_has_keyword(p, "changeling")
                                || super::subtypes::definition_has_all_subtypes(
                                    &p.definition,
                                    "creature",
                                ))
                    }))
        {
            return Err(EngineError::new(
                "unsupported granted mana subtype replacement/addition ordering",
            ));
        }
        if replacements > 1 {
            return Err(EngineError::new(
                "unsupported granted mana competing subtype replacements",
            ));
        }
        Ok(())
    }

    fn granted_mana_selector_matches(
        &self,
        grantor: &CardInstance,
        selector: &Value,
        holder: &CardInstance,
    ) -> Result<bool, EngineError> {
        // "Enchanted land has ..." / "Equipped creature has ...": the holder is
        // the object the grantor is attached to (CR 303.4a, 301.5a). That
        // relation is no characteristic (CR 109.3), so no characteristic-
        // changing effect alters it and no layer certificate is needed.
        if attached_to_self_selector(selector) {
            return Ok(!holder.flags.get("phasedOut").copied().unwrap_or(false)
                && grantor.attached_to.as_deref() == Some(holder.instance_id.as_str()));
        }
        // "This creature has ...": the source itself, whatever its
        // characteristics are.
        if own_source_selector(selector) {
            return Ok(!holder.flags.get("phasedOut").copied().unwrap_or(false)
                && holder.instance_id == grantor.instance_id);
        }
        if !selector_shape_supported(selector) {
            return Err(EngineError::new(
                "unsupported granted mana selector/domain context",
            ));
        }
        if holder.flags.get("phasedOut").copied().unwrap_or(false) {
            return Ok(false);
        }
        match unbound_choice_required(&selector["where"]) {
            Some(true) => return Ok(false),
            Some(false) => {}
            None => {
                return Err(EngineError::new(
                    "unsupported granted mana selector: an unchosen name outside a conjunction",
                ));
            }
        }
        if !Self::static_selector_relations_match(grantor, selector, holder) {
            return Ok(false);
        }
        if selector["excludeSource"].as_bool() == Some(true)
            && holder.instance_id == grantor.instance_id
        {
            return Ok(false);
        }
        self.certify_granted_mana_characteristics()?;
        Ok(self.permanent_matches_effective_filter(holder, &selector["where"]))
    }

    pub(super) fn admitted_mana_programs(
        &self,
        holder: &CardInstance,
    ) -> Result<Vec<AdmittedManaProgram>, EngineError> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let mut programs = native_mana_programs(holder);
        if holder.flags.get("phasedOut").copied().unwrap_or(false) {
            return Ok(programs);
        }
        // Printed off-battlefield programs retain their old role. A permanent
        // selector cannot grant a program to a hand/graveyard or stale object.
        let Some((p, c)) = self.permanent_position(&holder.instance_id) else {
            return Ok(programs);
        };
        if Self::tracked_zone_identity(&self.state.players[p].battlefield[c])
            != Self::tracked_zone_identity(holder)
        {
            return Ok(programs);
        }
        for site in self.checked_granted_mana_static_modifier_sites()? {
            let super::static_modifier_site::BattlefieldStaticModifierSite {
                source: grantor,
                modifier,
                rule_index,
                modifier_index,
                ..
            } = site;
            if value_kind(&modifier) != Some("grantActivatedAbility") {
                continue;
            }
            let program = &modifier["ability"];
            // The typed ordinary-activated envelope is not a mana ability;
            // its normal (possibly targeted) execution remains with that path.
            if activated_rule_supported(program) {
                continue;
            }
            if !modifier.as_object().is_some_and(|m| {
                m.keys()
                    .all(|k| matches!(k.as_str(), "kind" | "objects" | "ability"))
            }) {
                return Err(EngineError::new(
                    "unsupported granted mana modifier context",
                ));
            }
            if !self.granted_mana_selector_matches(&grantor, &modifier["objects"], holder)? {
                continue;
            }
            if !mana_rule_supported(program) {
                return Err(EngineError::new(
                    "unsupported granted mana producer envelope",
                ));
            }
            if value_kind(&program["source"]) != Some("self") {
                return Err(EngineError::new(
                    "granted mana program must bind self to its holder",
                ));
            }
            let actor = &program["effects"][0]["player"];
            if !source_controller(actor)
                && !(value_kind(actor) == Some("abilityController")
                    && actor.as_object().is_some_and(|m| m.len() == 1))
            {
                return Err(EngineError::new(
                    "unsupported granted mana recipient context",
                ));
            }
            // A land whose subtype was set lost only the abilities of its
            // rules text, in layer 4; this grant applies in layer 6 (CR
            // 305.7, 613.1).
            if self.permanent_loses_all_abilities(holder) {
                return Err(EngineError::new(
                    "unsupported granted mana ability loss/grant layer order",
                ));
            }
            // This certificate index is only its native API's diagnostic slot;
            // no native index is fabricated or serialized for a granted origin.
            super::mana_projection_contract::certify_pure_mana_program(
                &holder.instance_id,
                0,
                program,
            )
            .map_err(|error| {
                EngineError::new(format!(
                    "unsupported granted mana pure program from {}: {:?}",
                    grantor.instance_id, error.state
                ))
            })?;
            let origin = ManaProgramOrigin::Granted {
                holder: object_identity_of(holder)?,
                grantor: object_identity_of(&grantor)?,
                rule_index,
                modifier_index,
                program: program.clone(),
            };
            if !programs.iter().any(|existing| existing.origin == origin) {
                programs.push(AdmittedManaProgram {
                    origin,
                    rule: program.clone(),
                });
            }
        }
        Ok(programs)
    }

    pub(super) fn resolve_mana_program(
        &self,
        holder: &CardInstance,
        origin: Option<&ManaProgramOrigin>,
    ) -> Result<Option<Value>, EngineError> {
        let Some(origin) = origin else {
            return Ok(None);
        };
        self.admitted_mana_programs(holder)?
            .into_iter()
            .find(|candidate| &candidate.origin == origin)
            .map(|candidate| Some(candidate.rule))
            .ok_or_else(|| EngineError::new("declared mana program origin is stale or unavailable"))
    }
}

#[cfg(test)]
#[path = "granted_mana_program_tests.rs"]
mod tests;
