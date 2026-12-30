//! Static-ability selectors and the battlefield static modifiers that use them.

use super::super::*;

/// The modifiers that change no power, toughness or type.
const READ_LAST: [&str; 6] = [
    "grantKeyword",
    "allowAttackWithDefender",
    "attackAlone",
    "attackEachCombatIfAble",
    "blockRestriction",
    "minimumBlockers",
];

impl GameEngine {
    pub(in crate::engine) fn static_modifier_matches_permanent_name(
        source: &CardInstance,
        modifier: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let stored_reference = match value_kind(modifier) {
            Some("prohibitActivation") => &modifier["abilities"]["sourceWhere"]["value"],
            Some("grantAbility") => &modifier["objects"]["where"]["operands"][1]["value"],
            _ => return false,
        };
        let Some(decision_id) = stored_reference["decisionId"].as_str() else {
            return false;
        };
        stored_decision_value(&source.definition, decision_id)
            .is_some_and(|name| permanent.definition.name.eq_ignore_ascii_case(name))
    }

    pub(in crate::engine) fn static_card_filter_matches(
        source: &CardInstance,
        definition: &CardDefinition,
        filter: &Value,
    ) -> bool {
        if value_kind(filter) == Some("nameEquals")
            && value_kind(&filter["value"]) == Some("storedDecision")
        {
            return filter["value"]["decisionId"]
                .as_str()
                .and_then(|decision_id| stored_decision_value(&source.definition, decision_id))
                .is_some_and(|name| definition.name.eq_ignore_ascii_case(name));
        }
        matches_card_filter(definition, filter)
    }

    /// A permanent's controller relation to a static's controller: absent
    /// (any controller), the static's controller, or another player.
    pub(in crate::engine) fn controller_relation_matches(
        source: &CardInstance,
        relation: &Value,
        permanent: &CardInstance,
    ) -> bool {
        match value_kind(relation) {
            None => true,
            Some("controllerOf") => permanent.controller == source.controller,
            Some("opponentsOf" | "playersExcept") => permanent.controller != source.controller,
            _ => false,
        }
    }

    pub(in crate::engine) fn static_selector_relations_match(
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let controller_matches =
            Self::controller_relation_matches(source, &selector["controller"], permanent);
        let ownership_matches = match selector.get("ownership").and_then(Value::as_str) {
            None => !selector.get("ownership").is_some(),
            Some("owned") => permanent.owner == source.controller,
            Some("notOwned") => permanent.owner != source.controller,
            _ => false,
        };
        controller_matches && ownership_matches
    }

    pub(in crate::engine) fn static_selector_matches(
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        match value_kind(selector) {
            Some("self") => source.instance_id == permanent.instance_id,
            Some("permanentInstance") => {
                selector["instanceId"].as_str() == Some(permanent.instance_id.as_str())
            }
            // A union of coordinated subjects (CR 604.1): membership in any
            // member, so an object in two members is matched once.
            Some("union") => selector["selectors"].as_array().is_some_and(|members| {
                members
                    .iter()
                    .any(|member| Self::static_selector_matches(source, member, permanent))
            }),
            Some("attachedPermanent") => {
                value_kind(&selector["attachment"]) == Some("self")
                    && source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
            }
            Some("permanents") => {
                let filter_matches = if value_kind(&selector["where"]) == Some("chosenCreatureType")
                {
                    Self::chosen_creature_type_matches(
                        source,
                        object_predicate::DefinitionView::for_permanent(permanent),
                        &selector["where"],
                    )
                } else {
                    matches_permanent_filter(permanent, &selector["where"])
                };
                Self::static_selector_relations_match(source, selector, permanent)
                    && !(selector["excludeSource"].as_bool().unwrap_or(false)
                        && source.instance_id == permanent.instance_id)
                    && filter_matches
            }
            _ => false,
        }
    }

    /// Matches selectors used by combat block restrictions against effective
    /// battlefield characteristics. In particular, `hasKeyword` must observe
    /// granted and lost abilities at the moment blockers are declared rather
    /// than only the printed definition.
    pub(in crate::engine) fn block_restriction_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        if value_kind(selector) == Some("union") {
            return selector["selectors"].as_array().is_some_and(|members| {
                members.iter().any(|member| {
                    self.block_restriction_selector_matches(source, member, permanent)
                })
            });
        }
        let bound = self.bind_static_source_selector(selector, source);
        let selector = bound.as_ref();
        if value_kind(selector) != Some("permanents") {
            return Self::static_selector_matches(source, selector, permanent);
        }
        let controller_matches = match value_kind(&selector["controller"]) {
            None => true,
            Some("controllerOf") => permanent.controller == source.controller,
            Some("opponentsOf") => permanent.controller != source.controller,
            _ => false,
        };
        controller_matches
            && !(selector["excludeSource"].as_bool().unwrap_or(false)
                && source.instance_id == permanent.instance_id)
            && self.permanent_matches_effective_filter(permanent, &selector["where"])
    }

    pub(in crate::engine) fn static_keyword_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        if value_kind(selector) == Some("union") {
            return selector["selectors"].as_array().is_some_and(|members| {
                members
                    .iter()
                    .any(|member| self.static_keyword_selector_matches(source, member, permanent))
            });
        }
        // `creatures blocking or blocked by this creature` (CR 509.1).
        if static_related_selector::is_related_static_selector(selector) {
            return self.related_static_selector_matches(source, selector, permanent);
        }
        if value_kind(selector) == Some("spells") {
            let controller_matches = match value_kind(&selector["controller"]) {
                None => true,
                Some("controllerOf") => permanent.controller == source.controller,
                Some("opponentsOf") => permanent.controller != source.controller,
                _ => false,
            };
            return controller_matches
                && self
                    .state
                    .stack
                    .iter()
                    .any(|object| object.card.instance_id == permanent.instance_id)
                && matches_card_filter(
                    object_predicate::DefinitionView::for_permanent(permanent),
                    &selector["where"],
                );
        }
        if value_kind(selector) != Some("permanents")
            || !rule_contains_kind(&selector["where"], "isEquipped")
        {
            return Self::static_selector_matches(source, selector, permanent)
                && self.static_selector_history_matches(source, selector, permanent);
        }
        let controller_matches = match value_kind(&selector["controller"]) {
            None => true,
            Some("controllerOf") => permanent.controller == source.controller,
            Some("opponentsOf") => permanent.controller != source.controller,
            _ => false,
        };
        controller_matches
            && !(selector["excludeSource"].as_bool().unwrap_or(false)
                && source.instance_id == permanent.instance_id)
            && self.permanent_matches_effective_filter(permanent, &selector["where"])
            && self.static_selector_history_matches(source, selector, permanent)
    }

    fn static_selector_history_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        let Some(history) = selector.get("history") else {
            return true;
        };
        match value_kind(history) {
            Some("receivedCountersPlacedBy") => {
                let minimum = integer_value(&history["minimum"]).unwrap_or(1).max(1);
                let counter = history["counter"].as_str().unwrap_or_default();
                self.state
                    .events
                    .iter()
                    .filter(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "countersPlaced"
                            && event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                            && event.detail["counter"].as_str() == Some(counter)
                            && event.detail["placedByPlayerId"].as_str()
                                == Some(source.controller.as_str())
                    })
                    .filter_map(|event| event.detail["count"].as_i64())
                    .map(|count| count as i32)
                    .sum::<i32>()
                    >= minimum
            }
            _ => false,
        }
    }

    pub(in crate::engine) fn chosen_creature_type_matches<'a>(
        source: &CardInstance,
        object: impl Into<object_predicate::DefinitionView<'a>>,
        filter: &Value,
    ) -> bool {
        let object = object.into();
        let decision_id = filter["decisionId"]
            .as_str()
            .unwrap_or("chosenCreatureType");
        stored_decision_value(&source.definition, decision_id).is_some_and(|chosen_type| {
            object.has_keyword("changeling")
                || type_line_contains(&object.definition().type_line, chosen_type)
        })
    }

    pub(in crate::engine) fn battlefield_static_modifiers(&self) -> Vec<(CardInstance, Value)> {
        std::rc::Rc::unwrap_or_clone(self.shared_battlefield_static_modifiers())
    }

    /// Runs a read of the whole board inside one static modifier frame, for
    /// a caller that changes the game before or after it.
    pub(in crate::engine) fn sharing_static_modifiers<T>(
        &self,
        read: impl FnOnce(&Self) -> T,
    ) -> T {
        let _frame = StaticModifierFrame::enter(self);
        read(self)
    }

    /// [`Self::battlefield_static_modifiers`] without copying the list:
    /// inside a static modifier frame every reader shares the frame's one
    /// collection. Readers asked for every permanent of a board (a view's
    /// power, toughness and card types) read it here, as a copy of the list
    /// per read cost a copy of every source object per permanent.
    pub(in crate::engine) fn shared_battlefield_static_modifiers(
        &self,
    ) -> std::rc::Rc<Vec<(CardInstance, Value)>> {
        // While layer-6 grants are collected the result differs (granted
        // statics are hidden), so that read has its own slot.
        // A read nested in this engine's own collection is partial (see
        // `collect_battlefield_static_modifiers`), so it is never shared.
        let layer = if self.collecting_rule_grants.get() {
            StaticModifierLayer::PrintedGrants
        } else {
            StaticModifierLayer::Ordinary
        };
        if let Some(settled) = StaticConditionCollection::settled(self) {
            return settled;
        }
        let shareable = !StaticConditionCollection::active(self);
        if shareable && let Some(cached) = StaticModifierFrame::get(self, layer) {
            return cached;
        }
        let modifiers = std::rc::Rc::new(self.collect_battlefield_static_modifiers());
        if shareable {
            StaticModifierFrame::insert(self, layer, &modifiers);
        }
        modifiers
    }

    /// The active static modifiers. Collecting them evaluates the conditions
    /// of conditional static abilities and grants, and such a condition can
    /// read effective characteristics (`as long as enchanted permanent is a
    /// creature`), which read these modifiers again. A read nested in the
    /// evaluation of those conditions sees only the unconditional modifiers: the
    /// conditions being evaluated never depend on themselves, and the
    /// collection cannot recurse without bound.
    ///
    /// A granted keyword or a combat rule changes no power, toughness or
    /// type: its condition is read once more when another conditional
    /// modifier is active, and sees it then.
    fn collect_battlefield_static_modifiers(&self) -> Vec<(CardInstance, Value)> {
        #[cfg(test)]
        STATIC_MODIFIER_COLLECTIONS.with(|count| count.set(count.get() + 1));
        let sites = self.battlefield_static_modifier_sites();
        let Some(collection) = StaticConditionCollection::enter(self) else {
            return sites
                .into_iter()
                .filter(|site| site.outer_rule_supported && site.outer_condition.is_none())
                .map(|site| (site.source, site.modifier))
                .collect();
        };
        let read_last = |site: &static_modifier_site::BattlefieldStaticModifierSite| {
            site.outer_condition.is_some()
                && value_kind(&site.modifier).is_some_and(|kind| READ_LAST.contains(&kind))
        };
        let mut held: Vec<bool> = sites
            .iter()
            .map(|site| self.static_modifier_site_is_active(site))
            .collect();
        let gives =
            |(site, held): (&static_modifier_site::BattlefieldStaticModifierSite, &bool)| {
                *held && site.outer_condition.is_some() && !read_last(site)
            };
        if sites.iter().any(read_last) && sites.iter().zip(&held).any(gives) {
            let settled = sites
                .iter()
                .zip(&held)
                .filter(|(site, held)| **held && !read_last(site))
                .map(|(site, _)| (site.source.clone(), site.modifier.clone()))
                .collect();
            collection.settle(settled);
            for (site, held) in sites.iter().zip(&mut held) {
                if read_last(site) {
                    *held = self.static_modifier_site_is_active(site);
                }
            }
        }
        let active = sites
            .into_iter()
            .zip(held)
            .filter(|(_, held)| *held)
            .map(|(site, _)| (site.source, site.modifier))
            .collect();
        // Grant conditions are bounded by the grant layer's own guard.
        drop(collection);
        self.with_granted_static_modifiers(active)
    }

    pub(in crate::engine) fn eminence_static_modifiers(&self) -> Vec<(CardInstance, Value)> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.command_zone.iter())
            .flat_map(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| eminence_static_rule_supported(rule))
                    .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
                    .cloned()
                    .map(|modifier| (source.clone(), modifier))
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

#[cfg(test)]
thread_local! {
    static STATIC_MODIFIER_COLLECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PRINTED_BOARD_FACT_COLLECTIONS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// How many times this thread has scanned the battlefield's printed rules
/// for its printed board facts.
#[cfg(test)]
pub(in crate::engine) fn printed_board_fact_collections() -> usize {
    PRINTED_BOARD_FACT_COLLECTIONS.with(std::cell::Cell::get)
}

/// How many times this thread has collected the battlefield static modifiers.
#[cfg(test)]
pub(in crate::engine) fn static_modifier_collections() -> usize {
    STATIC_MODIFIER_COLLECTIONS.with(std::cell::Cell::get)
}

/// Which read of the static modifiers a frame slot holds: the ordinary one,
/// or the one made while layer-6 grants are collected, which hides granted
/// statics so that the grant layer never depends on itself.
#[derive(Clone, Copy)]
enum StaticModifierLayer {
    Ordinary,
    PrintedGrants,
}

/// The engine address a frame belongs to, and its lists once collected:
/// the ordinary read, then the grant-layer read.
type StaticModifierFrameSlot = (
    usize,
    [Option<std::rc::Rc<Vec<(CardInstance, Value)>>>; 2],
    Option<crate::engine::effective_rules::PrintedBoardFacts>,
);

thread_local! {
    /// The battlefield static modifiers read during one legal-priority
    /// computation, with the address of the engine read.
    static STATIC_MODIFIER_FRAME: std::cell::RefCell<Option<StaticModifierFrameSlot>> =
        const { std::cell::RefCell::new(None) };
}

/// Shares the battlefield static modifiers across one legal-priority
/// computation, as `targeting::TargetCandidateFrame` shares target
/// candidates: the computation borrows its engine immutably for the guard's
/// whole life, so the state at that address cannot change, and engines
/// cloned meanwhile (projected payment worlds) have other addresses and read
/// nothing from it. A read-only computation of such a world enters its own
/// frame, and the enclosing one returns when it ends. Every keyword, selector, cost and condition query of
/// the computation reads this list, and a board with conditional statics
/// rebuilt it thousands of times per call. The grant-layer read is shared the
/// same way, in its own slot: every permanent's effective rules read it once
/// a grant is on the battlefield, so a board of N permanents rebuilt it N
/// times per target or activation check.
pub(in crate::engine) struct StaticModifierFrame {
    /// The frame this one replaced; `None` when the engine's own frame was
    /// already installed and is shared.
    enclosing: Option<Option<StaticModifierFrameSlot>>,
}

impl StaticModifierFrame {
    pub(in crate::engine) fn enter(engine: &GameEngine) -> Self {
        let address = std::ptr::from_ref(engine) as usize;
        let enclosing = STATIC_MODIFIER_FRAME.with(|frame| {
            let mut frame = frame.borrow_mut();
            let shared = matches!(frame.as_ref(), Some((owner, _, _)) if *owner == address);
            (!shared).then(|| frame.replace((address, [None, None], None)))
        });
        Self { enclosing }
    }

    fn get(
        engine: &GameEngine,
        layer: StaticModifierLayer,
    ) -> Option<std::rc::Rc<Vec<(CardInstance, Value)>>> {
        let address = std::ptr::from_ref(engine) as usize;
        STATIC_MODIFIER_FRAME.with(|frame| match frame.borrow().as_ref() {
            Some((owner, slots, _)) if *owner == address => slots[layer as usize].clone(),
            _ => None,
        })
    }

    fn insert(
        engine: &GameEngine,
        layer: StaticModifierLayer,
        modifiers: &std::rc::Rc<Vec<(CardInstance, Value)>>,
    ) {
        let address = std::ptr::from_ref(engine) as usize;
        STATIC_MODIFIER_FRAME.with(|frame| {
            if let Some((owner, slots, _)) = frame.borrow_mut().as_mut()
                && *owner == address
            {
                slots[layer as usize] = Some(std::rc::Rc::clone(modifiers));
            }
        });
    }

    /// The printed board facts of `engine`, collected once while its frame
    /// is installed, and on every read otherwise.
    pub(in crate::engine) fn printed_board_facts(
        engine: &GameEngine,
        collect: impl FnOnce() -> crate::engine::effective_rules::PrintedBoardFacts,
    ) -> crate::engine::effective_rules::PrintedBoardFacts {
        let collect = || {
            #[cfg(test)]
            PRINTED_BOARD_FACT_COLLECTIONS.with(|count| count.set(count.get() + 1));
            collect()
        };
        let address = std::ptr::from_ref(engine) as usize;
        let cached = STATIC_MODIFIER_FRAME.with(|frame| match frame.borrow().as_ref() {
            Some((owner, _, facts)) if *owner == address => Some(facts.clone()),
            _ => None,
        });
        match cached {
            Some(Some(facts)) => facts,
            Some(None) => {
                let facts = collect();
                STATIC_MODIFIER_FRAME.with(|frame| {
                    if let Some((owner, _, cached)) = frame.borrow_mut().as_mut()
                        && *owner == address
                    {
                        *cached = Some(facts.clone());
                    }
                });
                facts
            }
            None => collect(),
        }
    }
}

impl Drop for StaticModifierFrame {
    fn drop(&mut self) {
        if let Some(enclosing) = self.enclosing.take() {
            STATIC_MODIFIER_FRAME.with(|frame| *frame.borrow_mut() = enclosing);
        }
    }
}

thread_local! {
    /// Addresses of the engines whose static modifiers this thread is
    /// collecting, each with the modifiers a nested read sees once those
    /// that change a characteristic are settled.
    static STATIC_CONDITION_COLLECTIONS: std::cell::RefCell<Vec<CollectionInProgress>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

type CollectionInProgress = (usize, Option<std::rc::Rc<Vec<(CardInstance, Value)>>>);

/// Marks one engine's static-modifier collection in progress on this thread.
/// Engines cloned meanwhile (projected worlds) have other addresses and
/// collect normally.
struct StaticConditionCollection {
    address: usize,
}

impl StaticConditionCollection {
    fn active(engine: &GameEngine) -> bool {
        let address = std::ptr::from_ref(engine) as usize;
        STATIC_CONDITION_COLLECTIONS
            .with(|engines| engines.borrow().iter().any(|(held, _)| *held == address))
    }

    /// What a read nested in this engine's collection sees, once settled.
    fn settled(engine: &GameEngine) -> Option<std::rc::Rc<Vec<(CardInstance, Value)>>> {
        let address = std::ptr::from_ref(engine) as usize;
        STATIC_CONDITION_COLLECTIONS.with(|engines| {
            let engines = engines.borrow();
            let (_, settled) = engines.iter().find(|(held, _)| *held == address)?;
            settled.clone()
        })
    }

    fn settle(&self, modifiers: Vec<(CardInstance, Value)>) {
        STATIC_CONDITION_COLLECTIONS.with(|engines| {
            let mut engines = engines.borrow_mut();
            if let Some(held) = engines.iter_mut().find(|(held, _)| *held == self.address) {
                held.1 = Some(std::rc::Rc::new(modifiers));
            }
        });
    }

    /// `None` when this engine's collection is already in progress.
    fn enter(engine: &GameEngine) -> Option<Self> {
        let address = std::ptr::from_ref(engine) as usize;
        STATIC_CONDITION_COLLECTIONS.with(|engines| {
            let mut engines = engines.borrow_mut();
            (!engines.iter().any(|(held, _)| *held == address)).then(|| {
                engines.push((address, None));
                Self { address }
            })
        })
    }
}

impl Drop for StaticConditionCollection {
    fn drop(&mut self) {
        STATIC_CONDITION_COLLECTIONS.with(|engines| {
            let mut engines = engines.borrow_mut();
            if let Some(index) = engines
                .iter()
                .rposition(|(address, _)| *address == self.address)
            {
                engines.remove(index);
            }
        });
    }
}
