//! What a card does that no pass of the builder plays, said by kind of part (`PetriNet.unread`): a keyword, an instruction of
//! a spell, a choice made as a permanent enters, an effect the graph has no edge for. Nothing of the net changes here. A
//! mechanic the net learns to play is taken off these lists by the pass that plays it.

use super::abilities::event_card_plan;
use super::chosen_types::typed_bonus;
use super::core::Builder;
use super::effects::{in_delayed_leave, in_later_trigger, unless_discard};
use super::flags::counted_entry;
use super::mana_colors::READ_COLORS;
use crate::cards::readers::{controller_of_self, effect_paths, read_in_flicker};
use crate::{Ir, Sym, sym};

/// The keywords a pass plays, or tells itself when it cannot. (An Aura goes on a creature: only one that enchants a player
/// is told.)
const READ_KEYWORDS: [&str; 58] = [
    "allMustBlockIfAble",
    "alternativeCost",
    "annihilator",
    "attackEachCombatIfAble",
    "cantAttack",
    "cantBeBlocked",
    "cantBlock",
    "cascade",
    "convoke",
    "cycling",
    "deathtouch",
    "delve",
    "devoid",
    "doubleStrike",
    "dredge",
    "enchant",
    "equip",
    "escalate",
    "escape",
    "firstStrike",
    "flash",
    "flashback",
    "flying",
    "fuse",
    "gift",
    "graveyardCastWithDiscard",
    "haste",
    "hexproof",
    "impending",
    "indestructible",
    "infect",
    "jumpStart",
    "kicker",
    "lifelink",
    "maxOneBlocker",
    "menace",
    "mustBeBlockedIfAble",
    "openingHandAction",
    "persist",
    "protection",
    "prowess",
    "reach",
    "retrace",
    "shadow",
    "shroud",
    "storm",
    "sunburst",
    "suspend",
    "trample",
    "undying",
    "unearth",
    "vigilance",
    "ward",
    "waterbend",
    "wither",
    // what a deck may hold, before the game (CR 903.3, 903.13)
    "commanderEligibility",
    "partner",
    "spellCommander",
];

/// The counts a permanent may enter with that a pass reads: a number, X (CR 107.3m), the cards its delve exiled (CR 702.66),
/// the colours or the mana spent on it.
const ENTERING_COUNTS: [&str; 5] = [
    "integer",
    "decisionResult",
    "countDecisionCardsMatching",
    "colorsOfManaSpentToCastSource",
    "manaSpentToCast",
];

/// The mana written otherwise than in symbols that a pass reads; any other is taken for one {C}.
const READ_MANA: [&str; 6] = [
    "chooseColor",
    "chooseColors",
    "chooseOne",
    "conditionalMana",
    "fixedMana",
    "linkedExiledCardColors",
];

/// The kind of a condition no pass reads, the first one in it; None for one another part of the builder reads (the modes of a
/// spell, a cost paid or not, a kicker, X, the filter of what the spell chose).
pub fn unread_condition(condition: &Ir) -> Option<Sym> {
    let kind = condition.kind();
    match kind {
        "" => None,
        "not" => unread_condition(condition.get("operand")),
        "and" | "or" => condition
            .get("operands")
            .items()
            .iter()
            .find_map(unread_condition),
        "costWasPaid"
        | "selectionContains"
        | "selectionCountAtLeast"
        | "castChoiceMade"
        | "wasKicked"
        | "departedObjectMatches" => None,
        "objectMatchesFilter" => {
            let where_ = condition.get("where");
            let own = condition.get("object").kind() == "self";
            let event = matches!(
                condition.get("object").kind(),
                "observedEventObject" | "triggeringPermanent" | "triggeringStackObject"
            );
            // (the last counter of a depletion land is read with its mana ability)
            let last = where_.kind() == "hasCounter" && !where_.get("maximum").is_null();
            let shared = where_.kind() == "sharesCharacteristic";
            ((own && !last) || (event && !shared)).then(|| kind.into())
        }
        "compare" => {
            let left = condition.get("left").kind();
            let elsewhere = matches!(
                left,
                "decisionResult" | "countDecisionCardsMatching" | "aggregateObjects"
            ) || left == "boundValue"
                && condition.get("right").kind() == "countCards";
            (!elsewhere).then(|| left.into())
        }
        _ => Some(kind.into()),
    }
}

/// The abilities that are keywords, in a list of a card or of a token.
fn keywords_in(rule: &Ir) -> Vec<&Ir> {
    match rule.kind() {
        "keywordAbility" => vec![rule.get("ability")],
        "keywordAbilityGroup" => rule.get("abilities").items().iter().collect(),
        _ => vec![],
    }
}
fn unread_keyword(ability: &Ir) -> Option<Sym> {
    let kind = ability.kind();
    if kind == "enchant" && ability.get("players").truthy() {
        return Some("keyword:enchant:player".into()); // (CR 702.5a: an Aura attached to a player)
    }
    let before = ability.get("rulesScope").text() == "deckConstruction";
    (!kind.is_empty() && !before && !READ_KEYWORDS.contains(&kind)).then(|| sym!("keyword:{kind}"))
}

/// What is not read of a replacement as the permanent enters (CR 614.1c, 614.12): the counters of a count no pass keeps, and
/// those a condition gives.
fn unread_entering(definition: &Ir, rule: &Ir, out: &mut Vec<Sym>) {
    let event = rule.get("event");
    if rule.kind() != "replacementEffect"
        || event.kind() != "wouldEnterBattlefield"
        || event.get("object").kind() != "self"
    {
        return;
    }
    let condition = rule.get("condition");
    let sized = counted_entry(definition);
    for put in rule.get("replacement").walk() {
        if put.kind() != "putEnteringCounters" {
            continue;
        }
        let count = put.get("count");
        if condition.truthy() && condition.kind() != "castChoiceMade" {
            let kind = match condition.kind() {
                "not" => condition.get("operand").kind(),
                kind => kind,
            };
            out.push(sym!("entersWith:condition:{kind}"));
        } else if !ENTERING_COUNTS.contains(&count.kind())
            && put.get("counter").text() != "stun"
            && !sized.iter().any(|(read, _)| read == count)
            && typed_bonus(definition).is_none()
        {
            out.push(sym!("entersWith:{}", put.get("counter").py_str()));
        }
    }
}

/// What is not read of the effect at `path` of a card.
fn unread_effect(definition: &Ir, rule: &Ir, path: Sym, node: &Ir) -> Option<Sym> {
    let kind = node.kind();
    let performer = node.get("performer");
    match kind {
        // a choice of a type later parts of the card ask for: only the mana of a land that names it is read
        // (or the counters and the bonus of the creatures of that type)
        "chooseCreatureType"
            if !definition.repr().contains("'chosenCreatureTypeFromSource'")
                && typed_bonus(definition).is_none() =>
        {
            Some(sym!("decision:{kind}"))
        }
        "chooseCardType" => Some(sym!("decision:{kind}")),
        // a token's own ability: the graph walks the cards, not the tokens they make
        "loseGame" if path.contains(".token.") => Some(sym!("token:{kind}")),
        // the net attaches the source of an ability, no other permanent (CR 701.3)
        "attachPermanent" if node.get("attachment").kind() != "self" => {
            Some(sym!("attachPermanent:{}", node.get("attachment").kind()))
        }
        "gainControlPermanent"
            if !matches!(
                node.get("permanent").kind(),
                "chosenTarget" | "eachPermanent" | "self"
            ) || !controller_of_self(node.get("controller")) =>
        {
            Some(sym!("gainControl:{}", node.get("permanent").kind()))
        }
        // (the targets of a spell, untapped by an effect of its own: `untap_targets`, or told there)
        "untapPermanents"
            if node.get("objects").kind() == "chosenTargets"
                && (rule.kind() != "spellAbility" || path.split('.').count() > 2) =>
        {
            Some(sym!("untap:chosenTargets"))
        }
        "changeTargets" => Some(kind.into()),
        "addMana" => {
            let mana = node.get("mana");
            // (the colours that depend on the game are read, or told, with a mana ability: `mana_of_colors`)
            let read = |kind: &str| {
                READ_MANA.contains(&kind)
                    || rule.kind() == "manaAbility" && READ_COLORS.contains(&kind)
            };
            std::iter::once(mana)
                .chain(mana.get("options").items())
                .find(|m| m.is_map() && !read(m.kind()))
                .map(|m| sym!("addMana:{}", m.kind()))
        }
        // "if its mana value is less than the number of Mountains you control": a filter of a card is matched alone
        "castAnyNumber" => node
            .get("spellWhere")
            .walk()
            .into_iter()
            .find(|w| w.kind() == "compare" && w.get("right").kind() != "integer")
            .map(|w| sym!("filter:{}", w.get("right").kind())),
        // a copy of a permanent (CR 707.2) is a permanent with no name, but where a trigger copies the card its event names
        "createTokens"
            if node.get("token").kind() == "copyOf" && event_card_plan(rule).is_none() =>
        {
            Some(sym!(
                "token:copyOf:{}",
                node.get("token").get("object").kind()
            ))
        }
        // the counters a token enters with (CR 614.12)
        "createTokens" if node.get("counters").truthy() => Some(sym!("{kind}:counters")),
        // a cost offered as an ability resolves (CR 118.12): mana, or the card discarded instead of the rest
        "tryPayCost" if rule.kind() != "replacementEffect" => {
            let cost = node.get("cost").kind();
            // (an unpaid cost as it enters or at an upkeep is read, or told, with the trigger)
            let event = rule.get("event");
            let rider = event.kind() == "enterBattlefield" && event.get("object").kind() == "self"
                || event.kind() == "stepBegan" && event.get("step").text() == "upkeep";
            let countered = rule.walk().iter().any(|n| n.kind() == "counterStackObject");
            let instead = || {
                effect_paths(rule.get("effects"), sym!("{}.effects", head(path)))
                    .iter()
                    .any(|(at, _)| unless_discard(definition, *at).is_some())
            };
            let read = rider
                || matches!(cost, "" | "payMana" | "payPlayerCounters")
                || cost == "discardCard" && (countered || instead());
            (!read).then(|| sym!("tryPayCost:{cost}"))
        }
        "moveCards" => {
            let to = node.get("to");
            if to.get("gainsSuspend").truthy() {
                return Some("moveCards:gainsSuspend".into()); // (CR 702.62f)
            }
            let put = to.get("enterWithCounters").items();
            let read = put.iter().all(|c| c.get("counter").text() == "+1/+1")
                && read_in_flicker(definition, path);
            (!put.is_empty() && !read).then(|| "moveCards:enterWithCounters".into())
        }
        // what another player chooses among their permanents, or may do, once chosen for it
        "choosePermanents" if performer.kind() == "chosenTarget" => Some(sym!("performer:{kind}")),
        "optionalEffects" if performer.kind() == "boundValue" => Some(sym!("performer:{kind}")),
        "sharesCharacteristic" if path.contains(".candidates.") => Some(sym!("filter:{kind}")),
        _ => None,
    }
}
/// `rules[i]` of a path.
fn head(path: Sym) -> &'static str {
    path.as_str().split('.').next().unwrap_or_default()
}

/// The effects of a delayed trigger (CR 603.7) that have no edge in the graph, or whose edge is under another effect: mana
/// added at a later step, and a leaving no move of the net is told of.
fn unread_delayed(definition: &Ir, path: Sym, node: &Ir, out: &mut Vec<Sym>) {
    if node.kind() != "installDelayedStepTrigger" {
        return;
    }
    for (i, effect) in node.get("effects").items().iter().enumerate() {
        let at = sym!("{path}.effects[{i}]");
        let kind = effect.kind();
        let leaves = matches!(
            kind,
            "sacrificePermanent" | "sacrificePermanents" | "exilePermanent"
        );
        let read = || {
            read_in_flicker(definition, at)
                || in_later_trigger(definition, at)
                || in_delayed_leave(definition, at)
        };
        if kind == "addMana" || leaves && !read() {
            out.push(sym!("delayed:{kind}"));
        }
    }
}

/// A condition on what an `exilePermanent` of the rule moved: no move of the net keeps it.
fn asks_what_it_exiled(rule: &Ir, condition: &Ir) -> bool {
    let left = condition.get("left");
    left.kind() == "countObjects"
        && left.walk().into_iter().any(|counted| {
            counted.kind() == "boundObjects"
                && rule.walk().into_iter().any(|e| {
                    e.kind() == "exilePermanent" && e.get("bind") == counted.get("binding")
                })
        })
}

/// Every part of a rule no pass plays.
fn unread_parts(definition: &Ir, index: usize, rule: &Ir) -> Vec<Sym> {
    let mut out: Vec<Sym> = keywords_in(rule)
        .into_iter()
        .filter_map(unread_keyword)
        .collect();
    let instruction = rule.get("castingInstruction");
    if instruction.is_map() {
        // done as the spell is cast (CR 601.2)
        out.push(sym!("castingInstruction:{}", instruction.kind()));
    }
    unread_entering(definition, rule, &mut out);
    for (path, node) in effect_paths(rule, sym!("rules[{index}]")) {
        if path.contains("splitFaces") {
            continue; // (a face has a definition of its own)
        }
        if node.kind() == "createTokens" {
            for ability in node.get("token").get("abilities").items() {
                out.extend(match keywords_in(ability)[..] {
                    // (a keyword alone, or a whole rule)
                    [] if !ability.has("effects") && !ability.has("modifiers") => {
                        unread_keyword(ability)
                    }
                    [] => None,
                    [first, ..] => unread_keyword(first),
                });
            }
        }
        if matches!(node.kind(), "conditional" | "conditionalEffect")
            && asks_what_it_exiled(rule, node.get("condition"))
        {
            out.push("condition:countObjects".into()); // "if a creature is put into exile this way, ..."
        }
        if node.kind() == "copyEnteringPermanent" {
            // the counters a copy enters with, and a copy that is not legendary (CR 614.12, 707.9b)
            for exception in ["counters", "removeLegendary"] {
                if node.get(exception).truthy() {
                    out.push(sym!("entersAsCopy:{exception}"));
                }
            }
        }
        if !node.get("onDeclined").items().is_empty() {
            out.push("onDeclined".into()); // "if you don't, ...": walked by nobody
        }
        unread_delayed(definition, path, &node, &mut out);
        out.extend(unread_effect(definition, rule, path, &node));
    }
    out
}

impl Builder {
    /// Tells the parts of each card that no pass plays, with their rule.
    pub fn declared_parts(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                for (index, rule) in definition.get("rules").items().iter().enumerate() {
                    let parts = unread_parts(&definition, index, rule);
                    if parts.is_empty() {
                        continue;
                    }
                    self.now_reading(side, name, index as i64);
                    for part in parts {
                        self.said(part);
                    }
                }
            }
        }
        self.reading = None;
    }
}
