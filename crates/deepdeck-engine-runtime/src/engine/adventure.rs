//! Alternative spell parts linked to a card: the Adventure layout (CR 716)
//! and the Omen layout (CR 721).
//!
//! An adventurer card carries its Adventure as an `adventureSpell` rule, and
//! an omen card its Omen as an `omenSpell` rule (the playable-card adapter
//! links the parsed spell part, like `prepareSpell`). Casting it as that
//! spell uses only the part's characteristics (CR 716.3b, 721.3b): name, mana
//! cost, type line and rules. The ordinary stack resolution then exiles an
//! Adventure with an `adventureCastPermission` bound to that exile
//! incarnation (CR 716.3d, 400.7), and shuffles an Omen into its owner's
//! library (CR 721.3d); if either is countered or otherwise leaves the stack
//! without resolving, it goes to the graveyard as usual. In every other zone,
//! and once it leaves the stack, the card has its normal characteristics
//! again (CR 716.4, 721.4; the stack departure restores the printed
//! definition).
//!
//! The choice to cast the spell part (CR 716.3, 721.3) exists only where the
//! part itself may be cast (CR 601.3e): from the hand, or from another zone
//! under a route that admits a card with the part's characteristics. A
//! permission that admitted the primary part does not, by itself, admit its
//! spell part, and the reverse.
use super::*;

const ADVENTURE_PERMISSION: &str = "adventureCastPermission";

/// The layout of a linked alternative spell part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AlternativeSpellLayout {
    /// CR 716: exiled on resolution, the creature castable from that exile.
    Adventure,
    /// CR 721: shuffled into its owner's library on resolution.
    Omen,
}

const LAYOUTS: [AlternativeSpellLayout; 2] = [
    AlternativeSpellLayout::Adventure,
    AlternativeSpellLayout::Omen,
];

impl AlternativeSpellLayout {
    fn rule_kind(self) -> &'static str {
        match self {
            Self::Adventure => "adventureSpell",
            Self::Omen => "omenSpell",
        }
    }

    fn spell_subtype(self) -> &'static str {
        match self {
            Self::Adventure => "Adventure",
            Self::Omen => "Omen",
        }
    }

    /// The decision that marks a cast as the card's spell part (CR 716.3,
    /// 721.3). Every cast of such a card carries it, `false` for the
    /// primary part.
    pub(super) fn cast_decision(self) -> &'static str {
        match self {
            Self::Adventure => "castAsAdventure",
            Self::Omen => "castAsOmen",
        }
    }

    /// Casting-source flag set on the transient card that offers the part.
    fn casting_flag(self) -> &'static str {
        match self {
            Self::Adventure => "castingAsAdventure",
            Self::Omen => "castingAsOmen",
        }
    }

    /// The suffix of the legal cast action that casts the part.
    pub(super) fn action_suffix(self) -> &'static str {
        match self {
            Self::Adventure => "adventure",
            Self::Omen => "omen",
        }
    }
}

fn linked_alternative_spell(card: &CardDefinition) -> Option<(AlternativeSpellLayout, &Value)> {
    card.printed_rules().iter().find_map(|rule| {
        LAYOUTS
            .into_iter()
            .find(|layout| value_kind(rule) == Some(layout.rule_kind()))
            .map(|layout| (layout, &rule["spell"]))
    })
}

fn linked_adventure(card: &CardDefinition) -> Option<&Value> {
    linked_alternative_spell(card).map(|(_, spell)| spell)
}

/// The layout of the alternative spell part `card` carries, if any.
pub(super) fn alternative_spell_layout(card: &CardDefinition) -> Option<AlternativeSpellLayout> {
    linked_alternative_spell(card).map(|(layout, _)| layout)
}

/// CR 716.4, 721.4: outside the stack a card with an Adventure or an Omen has
/// only its normal characteristics, and a card with a prepare spell is only
/// its creature: the linked spell exists as the copy a prepared permanent
/// offers. A definition built from the whole card's data carries both halves
/// ("Name // Spell", "{W} // {1}{W}", "Creature // Sorcery"); when the second
/// half is exactly its linked spell's, the definition keeps the first half.
pub(in crate::engine) fn restore_linked_spell_card_characteristics(card: &mut CardDefinition) {
    let prepared = || {
        card.printed_rules()
            .iter()
            .find(|rule| value_kind(rule) == Some("prepareSpell"))
            .map(|rule| &rule["spell"])
    };
    let Some(spell) = linked_adventure(card).or_else(prepared) else {
        return;
    };
    let first_half = |whole: &str, linked: Option<&str>| {
        let linked = linked?;
        let (first, second) = whole.split_once(" // ")?;
        (second.trim() == linked.trim()).then(|| first.trim().to_string())
    };
    let name = first_half(&card.name, spell["name"].as_str());
    let type_line = first_half(&card.type_line, spell["typeLine"].as_str());
    let mana_cost = first_half(&card.mana_cost, spell["manaCost"].as_str());
    if let Some(name) = name {
        card.name = name;
    }
    if let Some(type_line) = type_line {
        card.type_line = type_line;
    }
    if let Some(mana_cost) = mana_cost {
        card.mana_cost = mana_cost;
    }
}

/// An `adventureSpell` or `omenSpell` rule whose linked part is an instant or
/// sorcery of that layout's spell subtype the runtime supports.
pub(super) fn alternative_spell_rule_supported(rule: &Value) -> bool {
    LAYOUTS.into_iter().any(|layout| {
        value_kind(rule) == Some(layout.rule_kind())
            && linked_spell_part::linked_spell_part_supported(
                &rule["spell"],
                Some(layout.spell_subtype()),
            )
    })
}

/// The card as its spell part (CR 716.3b, 721.3b): only the part's name, mana
/// cost, type line and rules, with no power or toughness. An Adventure's
/// spell abilities exile it on resolution with permission to cast the
/// creature later (CR 716.3d); an Omen's shuffle it into its owner's library
/// (CR 721.3d).
pub(super) fn adventure_spell_definition(card: &CardDefinition) -> Option<CardDefinition> {
    let (layout, spell) = linked_alternative_spell(card)?;
    let mut definition = card.clone();
    definition.name = spell["name"].as_str()?.to_string();
    definition.type_line = spell["typeLine"].as_str()?.to_string();
    definition.mana_cost = spell["manaCost"].as_str()?.to_string();
    definition.power = None;
    definition.toughness = None;
    definition.set_printed_rules(
        spell["rules"]
            .as_array()?
            .iter()
            .cloned()
            .map(|mut rule| {
                if value_kind(&rule) == Some("spellAbility") {
                    match layout {
                        AlternativeSpellLayout::Adventure => {
                            rule["exileAfterResolution"] = Value::Bool(true);
                            rule["adventureAfterResolution"] = Value::Bool(true);
                        }
                        AlternativeSpellLayout::Omen => {
                            rule["destinationAfterResolution"] = Value::from("library");
                        }
                    }
                }
                rule
            })
            .collect(),
    );
    Some(definition)
}

/// The layout of the spell part a transient casting card offers, if any.
pub(super) fn casting_alternative_spell(card: &CardInstance) -> Option<AlternativeSpellLayout> {
    LAYOUTS
        .into_iter()
        .find(|layout| card.flags.get(layout.casting_flag()).copied() == Some(true))
}

/// Whether the transient casting card offers a spell part (an Adventure or
/// an Omen) rather than the card's primary part.
pub(super) fn casting_as_adventure(card: &CardInstance) -> bool {
    casting_alternative_spell(card).is_some()
}

fn cast_as_adventure(decisions: &BTreeMap<String, Value>) -> bool {
    LAYOUTS.into_iter().any(|layout| {
        decisions
            .get(layout.cast_decision())
            .and_then(Value::as_bool)
            == Some(true)
    })
}

/// The characteristics a cast uses: the Adventure's when the cast declares it.
pub(super) fn casting_definition(
    decisions: &BTreeMap<String, Value>,
    definition: CardDefinition,
) -> Result<CardDefinition, EngineError> {
    if !cast_as_adventure(decisions) {
        return Ok(definition);
    }
    adventure_spell_definition(&definition)
        .ok_or_else(|| EngineError::new("card has no Adventure or Omen to cast"))
}

/// The permission an Adventure resolution grants: cast the creature from that
/// exile incarnation only (CR 716.3d). Leaving exile ends it (CR 400.7).
pub(super) fn adventure_cast_permission(card: &CardInstance, controller: &str) -> Value {
    let mut permission = json!({
        "kind": ADVENTURE_PERMISSION,
        "action": "play",
        "cardInstanceId": card.instance_id,
        "playerId": controller,
        "whileInZone": "exile",
        "normalTimingApplies": true,
        "normalCostsApply": true,
    });
    if let Some(identity) = GameEngine::tracked_zone_identity(card) {
        permission["zoneIdentity"] = Value::from(identity);
    }
    permission
}

impl GameEngine {
    /// The Adventure casting sources of `player`: each adventurer card whose
    /// Adventure may be cast from its zone, with the Adventure's
    /// characteristics and the casting-source flag.
    ///
    /// Known gap, failing closed: exile is scanned only for cards `player`
    /// owns, so an Adventure on another player's exiled card (cast under a
    /// "you may cast that card" permission) is not offered, while the creature
    /// half still follows the ordinary permission route.
    pub(super) fn adventure_casting_sources(
        &self,
        player: &EnginePlayer,
    ) -> Vec<(CardInstance, &'static str)> {
        let library_top = player
            .library
            .last()
            .into_iter()
            .map(|card| (card, "library"));
        let exile = player
            .exile
            .iter()
            .filter(|card| card.owner == player.id)
            .map(|card| (card, "exile"));
        player
            .hand
            .iter()
            .map(|card| (card, "hand"))
            .chain(player.graveyard.iter().map(|card| (card, "graveyard")))
            .chain(exile)
            .chain(library_top)
            .filter_map(|(card, zone)| {
                let layout = alternative_spell_layout(&card.definition)?;
                let definition = adventure_spell_definition(&card.definition)?;
                let mut casting = card.clone();
                casting.definition = definition.into();
                casting
                    .flags
                    .insert(layout.casting_flag().to_string(), true);
                self.casting_route(player, &casting, zone, true)
                    .is_some()
                    .then_some((casting, zone))
            })
            .collect()
    }
}
