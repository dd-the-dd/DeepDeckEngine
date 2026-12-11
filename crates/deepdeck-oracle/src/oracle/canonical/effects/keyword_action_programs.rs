//! Primitive programs for keyword actions (CR 701, 2026-11-06). Each action
//! keeps its identity in the parse tree and expands here into ordinary
//! runtime primitives: binds, draws, discards, choices, counters, tokens and
//! designations. No runtime branch interprets a keyword-action opcode.
use super::super::*;

const SINGULAR_OBJECT: &str =
    "one object for a keyword action performed by one object at a time (CR 701.44d, 701.50c)";

fn bound(id: &str) -> Value {
    json!({ "kind": "boundValue", "id": id })
}

fn plural_object(object: &Value) -> bool {
    matches!(
        object["kind"].as_str(),
        Some("chosenTargets" | "eachPermanent" | "chosenObjects")
    )
}

fn positive_literal(quantity: &Value) -> bool {
    quantity.as_i64().is_some_and(|value| value > 0)
        || (quantity["kind"] == "integer" && quantity["value"].as_i64().is_some_and(|v| v > 0))
}

/// `N > 0`, used where a zero quantity means that no event occurs at all
/// (CR 701.50e, 701.63b). A positive literal needs no runtime guard.
fn guard_positive(quantity: &Value, effects: Vec<Value>) -> Vec<Value> {
    if positive_literal(quantity) {
        return effects;
    }
    vec![json!({
        "kind": "conditional",
        "condition": {
            "kind": "compare", "left": quantity, "operator": ">", "right": integer(0),
        },
        "then": effects,
        "else": [],
    })]
}

fn plus_one_counters(object: Value, count: Value, placed_by: Option<Value>) -> Value {
    let mut effect = json!({
        "kind": "putCounters", "permanent": object, "counter": "+1/+1", "count": count,
    });
    if let Some(player) = placed_by {
        effect["placedBy"] = player;
    }
    effect
}

/// The ability's own source is already a stable object reference whose last
/// known information the engine captures; other references are bound once.
pub(in crate::oracle::canonical) fn source_reference(object: &Value) -> bool {
    matches!(object["kind"].as_str(), Some("self" | "abilitySource"))
}

/// Binds the acting object and its controller. CR 701.44c/701.50b: once it
/// has left the battlefield, last known information names both.
fn bind_subject(object: Value, scope: &str) -> (Vec<Value>, Value, Value) {
    let subject_id = format!("{scope}:subject");
    let player_id = format!("{scope}:controller");
    let player = bound(&player_id);
    let mut effects = Vec::new();
    let subject = if source_reference(&object) {
        object
    } else {
        effects.push(json!({ "kind": "bind", "id": subject_id, "value": object }));
        bound(&subject_id)
    };
    effects.push(json!({
        "kind": "bind", "id": player_id,
        "value": { "kind": "controllerOfObject", "object": subject },
    }));
    (effects, subject, player)
}

/// CR 701.50a/d: the controller draws N, discards N, then puts a +1/+1
/// counter on the conniving permanent for each nonland card discarded.
/// CR 701.50f: it connives even if some actions were impossible.
fn lower_connive_program(
    object: Value,
    quantity: Value,
    scope: &str,
) -> Result<Vec<Value>, String> {
    let (mut effects, subject, player) = bind_subject(object, scope);
    let discarded_id = format!("{scope}:discarded");
    let mut signal = lower_registered_ability_signal("connive", player.clone())
        .ok_or("an afterActionCompletes signal registered for Connive (CR 701.50f)")?;
    signal["object"] = subject.clone();
    effects.extend([
        json!({ "kind": "drawCards", "player": player, "count": quantity }),
        json!({
            "kind": "discardCards", "player": player, "count": quantity, "bind": discarded_id,
        }),
        json!({
            "kind": "conditional",
            "condition": { "kind": "objectOnBattlefield", "object": subject },
            "then": [plus_one_counters(
                subject.clone(),
                json!({
                    "kind": "countObjects",
                    "objects": {
                        "kind": "filterObjects",
                        "objects": { "kind": "boundObjects", "binding": discarded_id },
                        "where": { "kind": "not", "operand": card_type("Land") },
                    },
                }),
                Some(player.clone()),
            )],
            "else": [],
        }),
        signal,
    ]);
    Ok(guard_positive(&quantity, effects))
}

/// CR 701.63a: the controller creates an N/N white Spirit creature token
/// unless they put N +1/+1 counters on the permanent. A permanent no longer
/// on the battlefield cannot receive them. CR 701.63b: endure 0 does nothing.
fn lower_endure_program(object: Value, quantity: Value, scope: &str) -> Vec<Value> {
    let (mut effects, subject, player) = bind_subject(object, scope);
    let token = json!({
        "kind": "createTokens", "controller": player, "quantity": integer(1),
        "token": {
            // The subtype plus "Token" is its CR 111.4 name.
            "name": "Spirit Token", "colors": ["White"], "types": ["Creature"],
            "subtypes": ["Spirit"], "power": quantity, "toughness": quantity,
        },
    });
    effects.push(json!({
        "kind": "conditional",
        "condition": { "kind": "objectOnBattlefield", "object": subject },
        "then": [{
            "kind": "chooseOneEffect", "player": player,
            "options": [
                {
                    "label": "Put +1/+1 counters on the enduring permanent",
                    "effects": [plus_one_counters(subject.clone(), quantity.clone(), Some(player.clone()))],
                },
                { "label": "Create a white Spirit creature token", "effects": [token.clone()] },
            ],
        }],
        "else": [token],
    }));
    guard_positive(&quantity, effects)
}

/// CR 701.46a: if this permanent has no +1/+1 counters on it, put N +1/+1
/// counters on it.
fn lower_adapt_program(object: Value, quantity: Value) -> Vec<Value> {
    vec![json!({
        "kind": "conditional",
        "condition": {
            "kind": "compare",
            "left": { "kind": "countCounters", "object": object, "counter": "+1/+1" },
            "operator": "==",
            "right": integer(0),
        },
        "then": [plus_one_counters(object, quantity, None)],
        "else": [],
    })]
}

/// The permanent gets the designation (kept until it leaves, CR 701.37b;
/// a saddled permanent only until end of turn, CR 702.171b).
fn set_designation(object: Value, designation: PermanentDesignation) -> Value {
    // Prepare: the engine's `setPrepared` installs the permission to cast a
    // copy of the prepare spell with the flag; a bare flag would not.
    if designation == PermanentDesignation::Prepared {
        return json!({ "kind": "setPrepared", "object": object, "value": true });
    }
    let mut effect = json!({
        "kind": "setPermanentFlag",
        "object": object,
        "flag": designation.flag(),
        "value": true,
    });
    // CR 702.171b: a saddled permanent stays saddled until end of turn.
    if designation.lasts_until_end_of_turn() {
        effect["duration"] = json!({ "kind": "untilEndOfCurrentTurn" });
    }
    effect
}

/// CR 701.37a-b: if this permanent isn't monstrous, put N +1/+1 counters on
/// it and it becomes monstrous (a designation kept until it leaves).
fn lower_monstrosity_program(object: Value, quantity: Value) -> Vec<Value> {
    vec![json!({
        "kind": "conditional",
        "condition": {
            "kind": "not",
            "operand": {
                "kind": "sourceFlagSet",
                "flag": PermanentDesignation::Monstrous.flag(),
            },
        },
        "then": [
            plus_one_counters(object.clone(), quantity, None),
            set_designation(object, PermanentDesignation::Monstrous),
        ],
        "else": [],
    })]
}

/// CR 701.35a: until the next turn of the controller of the spell or
/// ability, the permanent can't attack or block and its activated abilities
/// can't be activated.
fn lower_detain(object: Value) -> Vec<Value> {
    let duration = json!({ "kind": "untilNextTurn", "player": controller() });
    vec![
        json!({
            "kind": "grantKeyword", "object": object, "keyword": "cantAttack",
            "duration": duration,
        }),
        json!({
            "kind": "grantKeyword", "object": object, "keyword": "cantBlock",
            "duration": duration,
        }),
        json!({
            "kind": "prohibitPermanentActivations", "object": object, "duration": duration,
        }),
    ]
}

/// Designations apply to each object of a plural operand independently.
fn for_each_object(object: Value, scope: &str, apply: impl Fn(Value) -> Vec<Value>) -> Vec<Value> {
    if plural_object(&object) {
        let id = format!("{scope}:object");
        return vec![json!({
            "kind": "forEachObject", "objects": object, "bind": id,
            "effects": apply(bound(&id)),
        })];
    }
    if source_reference(&object) {
        return apply(object);
    }
    let id = format!("{scope}:object");
    let mut effects = vec![json!({ "kind": "bind", "id": id, "value": object })];
    effects.extend(apply(bound(&id)));
    effects
}

/// Lowers one permanent keyword action over one lowered object reference.
pub(in crate::oracle::canonical) fn lower_permanent_keyword_action(
    action: PermanentKeywordAction,
    object: Value,
    quantity: Option<Value>,
    scope: &str,
) -> Result<Vec<Value>, String> {
    if action.requires_singular_object() && plural_object(&object) {
        return Err(SINGULAR_OBJECT.to_string());
    }
    let quantity_or_one = quantity.clone().unwrap_or_else(|| integer(1));
    let required = || {
        quantity
            .clone()
            .ok_or_else(|| format!("a quantity for {}", action.name()))
    };
    Ok(match action {
        PermanentKeywordAction::Regenerate => vec![lower_regeneration_shield(object)],
        // CR 701.15a: the ability controller goads; the designation lasts
        // until that player's next turn (engine `goaded` modifier).
        PermanentKeywordAction::Goad => vec![json!({"kind": "goadPermanents", "objects": object})],
        // CR 701.60a-d: the engine designation grants menace and "can't
        // block" and is never applied twice.
        PermanentKeywordAction::Suspect => for_each_object(object, scope, |object| {
            vec![json!({ "kind": "suspectPermanent", "object": object })]
        }),
        PermanentKeywordAction::Detain => for_each_object(object, scope, lower_detain),
        PermanentKeywordAction::Explore => {
            lower_explore_program(object, scope).map_err(|failure| failure.expected)?
        }
        PermanentKeywordAction::Connive => lower_connive_program(object, quantity_or_one, scope)?,
        PermanentKeywordAction::Endure => lower_endure_program(object, required()?, scope),
        PermanentKeywordAction::Adapt => lower_adapt_program(object, required()?),
        PermanentKeywordAction::Monstrosity => {
            if object["kind"] != "self" {
                return Err("monstrosity of the ability's own source (CR 701.37a)".to_string());
            }
            lower_monstrosity_program(object, required()?)
        }
        PermanentKeywordAction::BecomeDesignated(designation) => {
            for_each_object(object, scope, |object| {
                vec![set_designation(object, designation)]
            })
        }
        // CR 702.26b: each permanent phases out (with what is attached to
        // it, CR 702.26d); it phases in during its controller's next untap
        // step.
        PermanentKeywordAction::PhaseOut => for_each_object(object, scope, |object| {
            vec![json!({ "kind": "phaseOutPermanent", "permanent": object })]
        }),
        // CR 506.4: each permanent stops being an attacking or blocking
        // creature; it deals and is dealt no combat damage.
        PermanentKeywordAction::RemoveFromCombat => for_each_object(object, scope, |object| {
            vec![json!({ "kind": "removeFromCombat", "permanent": object })]
        }),
        // CR 509.1h: each attacking creature becomes blocked; it remains
        // blocked although no creature blocks it.
        PermanentKeywordAction::BecomeBlocked => for_each_object(object, scope, |object| {
            vec![json!({ "kind": "becomeBlocked", "permanent": object })]
        }),
        // CR 122.1, 608.2h: each recipient gets as many counters of each
        // kind as the source object has, or had as it last existed.
        PermanentKeywordAction::PutCountersOf(reference) => {
            let source = match reference {
                PermanentEffectReference::Source(LocalObjectReference::SourceSelf) => self_ref(),
                PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent) => {
                    json!({ "kind": "triggeringPermanent" })
                }
                _ => {
                    return Err(
                        "the ability's source or the event's permanent as the object whose counters are put"
                            .to_string(),
                    );
                }
            };
            for_each_object(object, scope, |object| {
                vec![json!({ "kind": "putSameCountersAs", "permanent": object, "source": source })]
            })
        }
        // CR 708.8 / 708.2a: each permanent keeps its identity, counters and
        // attachments; only its face status (and so its copiable values)
        // changes. The runtime primitive owns the no-op cases (CR 708.2b,
        // 701.40g).
        PermanentKeywordAction::TurnFace(direction) => {
            let kind = match direction {
                FaceDirection::Up => "turnPermanentFaceUp",
                FaceDirection::Down => "turnPermanentFaceDown",
                FaceDirection::Unread => {
                    return Err("`face up` or `face down` after `turn` (CR 708)".to_string());
                }
            };
            for_each_object(object, scope, |object| {
                vec![json!({ "kind": kind, "permanent": object })]
            })
        }
        // CR 701.3, 301.5c: each attachment stays on the battlefield,
        // attached to nothing; an Aura then goes to its owner's graveyard as
        // a state-based action (CR 704.5m).
        PermanentKeywordAction::Unattach => for_each_object(object, scope, |object| {
            vec![json!({ "kind": "unattachPermanent", "permanent": object })]
        }),
        // A permanent assembles for its controller (Unstable Contraptions);
        // the assembling permanent is kept for the event it publishes.
        PermanentKeywordAction::Assemble => vec![json!({
            "kind": "assembleContraptions",
            "player": { "kind": "controllerOf", "object": object.clone() },
            "count": required()?,
            "assembler": object,
        })],
        // CR 709.5f-g: the ability controller chooses one door of each Room
        // whose designation the change allows; a Room with no such door,
        // or a permanent that isn't a Room, is unchanged. Unlocking fires
        // the door's own `unlock` triggers (CR 709.5h).
        PermanentKeywordAction::RoomDoor(change) => for_each_object(object, scope, |object| {
            vec![json!({
                "kind": "changeRoomDoor",
                "permanent": object,
                "player": controller(),
                "change": change.runtime_name(),
            })]
        }),
        // CR 122.8: counters of any kinds leave each permanent; the ability
        // controller chooses which while the action resolves.
        PermanentKeywordAction::RemoveUnnamedCounters(removal) => {
            let maximum = match removal {
                UnnamedCounterRemoval::UpTo => Some(required()?),
                UnnamedCounterRemoval::Every | UnnamedCounterRemoval::AnyNumber => None,
            };
            for_each_object(object, scope, |object| {
                vec![match (removal, &maximum) {
                    (UnnamedCounterRemoval::Every, _) => {
                        json!({ "kind": "removeAllCounters", "permanent": object })
                    }
                    (UnnamedCounterRemoval::AnyNumber, _) => json!({
                        "kind": "removeAnyNumberOfCounters",
                        "permanent": object,
                        "player": controller(),
                    }),
                    (UnnamedCounterRemoval::UpTo, maximum) => json!({
                        "kind": "removeUpToCounters",
                        "permanent": object,
                        "player": controller(),
                        "maximum": maximum,
                    }),
                }]
            })
        }
    })
}

/// CR 701.48a: "Learn" means "You may reveal a Lesson card you own from
/// outside the game and put it into your hand, or discard a card to draw a
/// card." The learning player chooses one of the two instructions; the
/// first chooses up to one Lesson, so choosing none is doing neither. A
/// player's outside-the-game zone holds only cards they own (CR 400.11a),
/// so the owned Lesson is a Lesson of that zone; with none there, nothing
/// is revealed (CR 701.48b). The draw follows only a card actually
/// discarded.
fn lower_learn_program(scope: &str) -> Vec<Value> {
    let lesson_id = format!("{scope}:learnedLesson");
    let discarded_id = format!("{scope}:learnDiscarded");
    let lesson = decision_result(&lesson_id);
    vec![json!({
        "kind": "chooseOneEffect",
        "player": controller(),
        "options": [
            {
                "label": "Reveal a Lesson card you own from outside the game and put it into your hand",
                "effects": [
                    {
                        "kind": "chooseCards", "id": lesson_id, "player": controller(),
                        "candidates": {
                            "kind": "cards",
                            "zone": { "kind": "outsideGame", "player": controller() },
                            "where": subtype("Lesson"),
                        },
                        "minimum": integer(0), "maximum": integer(1),
                    },
                    { "kind": "revealCards", "cards": lesson.clone() },
                    {
                        "kind": "moveCards", "cards": lesson,
                        "to": { "kind": "hand", "player": controller() },
                    },
                ],
            },
            {
                "label": "Discard a card to draw a card",
                "effects": [
                    {
                        "kind": "discardCards", "player": controller(), "count": integer(1),
                        "bind": discarded_id,
                    },
                    {
                        "kind": "conditional",
                        "condition": { "kind": "bindingNotEmpty", "binding": discarded_id },
                        "then": [{ "kind": "drawCards", "player": controller(), "count": integer(1) }],
                        "else": [],
                    },
                ],
            },
        ],
    })]
}

/// CR 701.36a-b: choose a creature token you control and create a token
/// that's a copy of it; with no creature token, no token is created.
fn lower_populate_program(scope: &str) -> Vec<Value> {
    let choice_id = format!("{scope}:populated");
    let object_id = format!("{choice_id}:object");
    let creature_token = and(vec![card_type("Creature"), json!({ "kind": "isToken" })]);
    vec![json!({
        "kind": "conditional",
        "condition": { "kind": "controlsPermanent", "where": creature_token },
        "then": [
            {
                "kind": "choosePermanents", "id": choice_id, "player": controller(),
                "candidates": {
                    "kind": "permanents", "controller": controller(), "where": creature_token,
                },
                "minimum": integer(1), "maximum": integer(1),
            },
            {
                "kind": "forEachObject", "objects": decision_result(&choice_id),
                "bind": object_id,
                "effects": [{
                    "kind": "createTokens",
                    "controller": controller(),
                    "quantity": integer(1),
                    "token": { "kind": "copyOf", "object": bound(&object_id), "except": [] },
                }],
            },
        ],
        "else": [],
    })]
}

/// CR 701.57a: exile from the top until a nonland card with mana value N or
/// less; it may be cast without paying its mana cost if the resulting spell's
/// mana value is N or less, otherwise it is put into its owner's hand; the
/// rest go to the bottom in a random order. The same primitives as cascade.
///
/// `discover X, where X is ...` (CR 701.57a, 608.2h): a numeric quantity is
/// determined once, as the discover begins, and bound; the exile-until stop
/// query and the cast limit both compare with that one bound number, never
/// re-evaluate the expression while cards are exiled.
fn lower_discover_program(quantity: &Value, scope: &str) -> Result<Vec<Value>, String> {
    let mut program = Vec::new();
    let threshold = match quantity["value"]
        .as_i64()
        .filter(|_| quantity["kind"] == "integer")
    {
        Some(literal) => integer(literal),
        // `where X is ...`: the program already bound the number once.
        None if quantity["kind"] == "boundValue" && quantity["id"].is_string() => quantity.clone(),
        None => {
            if quantity["kind"].as_str().is_none() {
                return Err("a numeric discover quantity for the exile-until threshold".into());
            }
            let quantity_id = format!("{scope}:discoverQuantity");
            program.push(json!({ "kind": "bind", "id": quantity_id, "value": quantity }));
            json!({ "kind": "boundValue", "id": quantity_id })
        }
    };
    let exiled_id = format!("{scope}:discoverExiled");
    let hit_id = format!("{scope}:discovered");
    let at_most = json!({
        "kind": "compare",
        "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
        "operator": "<=",
        "right": threshold,
    });
    let hit = json!({ "kind": "boundObjects", "binding": hit_id });
    let library = json!({ "kind": "library", "player": controller() });
    let exile = json!({ "kind": "exile", "player": controller() });
    program.extend([
        json!({
            "kind": "exileFromTopUntil", "zone": library, "bind": exiled_id,
            "stopCardBind": hit_id, "faceDown": false,
            "stopWhere": and(vec![not(card_type("Land")), at_most.clone()]),
            "alsoStopsWhen": { "kind": "sourceZoneEmpty" },
        }),
        json!({
            "kind": "castOneCard", "player": controller(), "cards": hit,
            "sourceZone": "exile", "normalCostsApply": false, "optional": true,
            "spellWhere": at_most, "bind": format!("{scope}:discoverCast"),
        }),
        // A cast card has left exile; only an uncast discovered card moves.
        json!({
            "kind": "moveCards", "cards": hit, "from": exile,
            "to": { "kind": "hand", "player": controller() },
        }),
        json!({
            "kind": "moveCards",
            "cards": { "kind": "boundObjects", "binding": exiled_id },
            "from": exile,
            "to": { "kind": "library", "player": controller(), "position": "bottom" },
            "order": { "kind": "random" },
        }),
    ]);
    Ok(program)
}

/// CR 701.39a: choose a creature you control with the least toughness (or
/// tied for it) among creatures you control and put N +1/+1 counters on it.
fn lower_bolster_program(quantity: Value, scope: &str) -> Vec<Value> {
    let choice_id = format!("{scope}:bolstered");
    let creature = card_type("Creature");
    vec![json!({
        "kind": "conditional",
        "condition": { "kind": "controlsPermanent", "where": creature },
        "then": [
            {
                "kind": "choosePermanents", "id": choice_id, "player": controller(),
                "candidates": {
                    "kind": "permanents", "controller": controller(), "where": creature,
                    "extremum": { "property": "toughness", "direction": "least" },
                },
                "minimum": integer(1), "maximum": integer(1),
            },
            plus_one_counters(decision_result(&choice_id), quantity, None),
        ],
        "else": [],
    })]
}

fn face_down_onto_battlefield(cards: Value, from: Value) -> Value {
    json!({
        "kind": "moveCards", "cards": cards, "from": from,
        "to": {
            "kind": "battlefield", "player": controller(), "tapped": false, "faceDown": true,
        },
    })
}

/// The ward {2} a cloaked permanent has while it is face down (CR 701.58a):
/// the same keyword rule a face-down disguise permanent has (CR 702.168a).
fn cloaked_ward() -> Value {
    json!({
        "kind": "keywordAbility",
        "source": self_ref(),
        "ability": { "kind": "ward", "cost": { "kind": "payMana", "manaCost": "{2}" } },
    })
}

/// CR 701.40a/e: each card is turned face down and put onto the battlefield
/// as a 2/2 creature, one card at a time from the top of the library. CR
/// 701.58a/e: cloak is the same procedure whose face-down characteristics
/// also have ward {2}.
fn lower_manifest_program(quantity: &Value, cloak: bool) -> Result<Vec<Value>, String> {
    let count = quantity["value"]
        .as_i64()
        .filter(|count| quantity["kind"] == "integer" && *count > 0)
        .ok_or("a positive literal count of cards manifested one at a time (CR 701.40e)")?;
    let library = json!({ "kind": "library", "player": controller() });
    Ok((0..count)
        .map(|_| {
            let mut entry = face_down_onto_battlefield(
                json!({ "kind": "libraryTopCards", "zone": library, "count": integer(1) }),
                library.clone(),
            );
            if cloak {
                entry["to"]["faceDownAbilities"] = json!([cloaked_ward()]);
            }
            entry
        })
        .collect())
}

/// CR 701.53a-b: an Incubator token with N +1/+1 counters. It is a
/// double-faced token: a colorless Incubator artifact with "{2}: Transform
/// this token." whose back face is a 0/0 colorless Phyrexian artifact
/// creature named Phyrexian Token. The faces are the shared transform
/// marker of double-faced permanents; the activated ability is active on
/// the front face only. Incubate 0 still creates the token.
fn lower_incubate_program(quantity: Value) -> Vec<Value> {
    vec![json!({
        "kind": "createTokens",
        "controller": controller(),
        "quantity": integer(1),
        "token": {
            "name": "Incubator Token",
            "types": ["Artifact"],
            "subtypes": ["Incubator"],
            "abilities": [
                {
                    "kind": "activatedAbility",
                    "activeFaceIndex": 0,
                    "source": self_ref(),
                    "costs": [{ "kind": "payMana", "manaCost": "{2}" }],
                    "effects": [{ "kind": "transformPermanent", "object": self_ref() }],
                },
                {
                    "kind": "rulesMarker",
                    "text": "Transformable token faces.",
                    "transformFaces": [
                        {
                            "id": "incubator",
                            "name": "Incubator Token",
                            "typeLine": "Artifact - Incubator",
                            "manaCost": "",
                            "oracleText": "{2}: Transform this token.",
                            "power": null,
                            "toughness": null,
                            "loyalty": null,
                        },
                        {
                            "id": "phyrexian",
                            "name": "Phyrexian Token",
                            "typeLine": "Artifact Creature - Phyrexian",
                            "manaCost": "",
                            "oracleText": "",
                            "power": "0",
                            "toughness": "0",
                            "loyalty": null,
                        },
                    ],
                },
            ],
        },
        "counters": [{ "counter": "+1/+1", "count": quantity }],
    })]
}

/// CR 701.29a: look at the top N cards of an opponent's library, then put
/// any number of them on the bottom of that library in any order and the
/// rest on top in any order. The opponent is the shared resolution-time
/// player choice (as for clash, CR 701.30b); the looking, choosing and
/// ordering player is the fatesealing controller, the library the
/// opponent's. The same primitives as scry over another library.
fn lower_fateseal_program(quantity: Value, scope: &str) -> Vec<Value> {
    let opponent_id = format!("{scope}:fatesealOpponent");
    let looked_id = format!("{scope}:fatesealLooked");
    let bottom_id = format!("{scope}:fatesealBottom");
    let bottom_order_id = format!("{scope}:fatesealBottomOrder");
    let top_order_id = format!("{scope}:fatesealTopOrder");
    let opponent = bound(&opponent_id);
    let library = |position: Option<&str>| {
        let mut zone = json!({ "kind": "library", "player": opponent.clone() });
        if let Some(position) = position {
            zone["position"] = json!(position);
        }
        zone
    };
    let looked = json!({ "kind": "boundObjects", "binding": looked_id });
    let bottom = decision_result(&bottom_id);
    vec![
        json!({
            "kind": "choosePlayers",
            "id": opponent_id,
            "player": controller(),
            "candidates": lower_player_set_reference(
                PlayerSetReferenceNode::OpponentsOfAbilityController,
            ),
            "minimum": integer(1),
            "maximum": integer(1),
            "bindAs": opponent_id,
        }),
        json!({
            "kind": "lookAtTopCards", "zone": library(None), "player": controller(),
            "count": quantity, "bind": looked_id,
        }),
        json!({
            "kind": "chooseCards", "id": bottom_id, "player": controller(),
            "from": looked.clone(), "minimum": integer(0),
            "maximum": { "kind": "countObjects", "objects": looked.clone() },
        }),
        json!({
            "kind": "chooseOrder", "id": bottom_order_id,
            "player": controller(), "objects": bottom.clone(),
        }),
        json!({
            "kind": "moveCards", "cards": decision_result(&bottom_order_id),
            "to": library(Some("bottom")),
            "order": { "kind": "decisionOrder", "decisionId": bottom_order_id },
        }),
        json!({
            "kind": "chooseOrder", "id": top_order_id, "player": controller(),
            "objects": { "kind": "setDifference", "left": looked, "right": bottom },
        }),
        json!({
            "kind": "moveCards", "cards": decision_result(&top_order_id),
            "to": library(Some("top")),
            "order": { "kind": "decisionOrder", "decisionId": top_order_id },
        }),
    ]
}

/// CR 701.62a: look at the top two cards, manifest one of them, then put the
/// cards looked at that were not manifested into the graveyard.
fn lower_manifest_dread_program(scope: &str) -> Vec<Value> {
    let looked_id = format!("{scope}:dreadLooked");
    let chosen_id = format!("{scope}:dreadManifested");
    let looked = json!({ "kind": "boundObjects", "binding": looked_id });
    let chosen = decision_result(&chosen_id);
    let library = json!({ "kind": "library", "player": controller() });
    vec![
        json!({
            "kind": "lookAtTopCards", "zone": library, "count": integer(2), "bind": looked_id,
        }),
        json!({
            "kind": "conditional",
            "condition": { "kind": "bindingNotEmpty", "binding": looked_id },
            "then": [
                {
                    "kind": "chooseCards", "id": chosen_id, "player": controller(),
                    "from": looked, "minimum": integer(1), "maximum": integer(1),
                },
                face_down_onto_battlefield(chosen.clone(), library.clone()),
                {
                    "kind": "moveCards",
                    "cards": { "kind": "setDifference", "left": looked, "right": chosen },
                    "from": library,
                    "to": { "kind": "graveyard", "player": controller() },
                },
            ],
            "else": [],
        }),
    ]
}

/// CR 701.65a: to blight N, the acting player puts N -1/-1 counters on a
/// creature they control, chosen as the action is performed. The engine
/// action counts a positive literal amount; blighting 0 does nothing and a
/// variable amount is refused rather than evaluated early.
fn lower_blight(quantity: Value) -> Result<Value, String> {
    let literal = (quantity["kind"] == "integer")
        .then(|| quantity["value"].as_i64())
        .flatten()
        .filter(|value| *value > 0);
    let count = literal.ok_or("a positive literal blight amount (CR 701.65a)")?;
    Ok(json!({ "kind": "blightPlayer", "player": controller(), "count": count }))
}

pub(in crate::oracle::canonical) fn lower_controller_keyword_action(
    action: ControllerKeywordAction,
    quantity: Option<Value>,
    scope: &str,
) -> Result<Vec<Value>, String> {
    match action {
        ControllerKeywordAction::Populate => Ok(lower_populate_program(scope)),
        ControllerKeywordAction::Discover => {
            lower_discover_program(quantity.as_ref().ok_or("a discover quantity")?, scope)
        }
        ControllerKeywordAction::Learn => Ok(lower_learn_program(scope)),
        ControllerKeywordAction::Manifest => {
            lower_manifest_program(quantity.as_ref().ok_or("a manifested card count")?, false)
        }
        ControllerKeywordAction::Cloak => {
            lower_manifest_program(quantity.as_ref().ok_or("a cloaked card count")?, true)
        }
        ControllerKeywordAction::Incubate => Ok(lower_incubate_program(
            quantity.ok_or("an incubate quantity (CR 701.53a)")?,
        )),
        ControllerKeywordAction::Fateseal => Ok(lower_fateseal_program(
            quantity.ok_or("a fateseal quantity (CR 701.29a)")?,
            scope,
        )),
        ControllerKeywordAction::ManifestDread => Ok(lower_manifest_dread_program(scope)),
        ControllerKeywordAction::Blight => Ok(vec![lower_blight(
            quantity.ok_or("a blight amount (CR 701.65a)")?,
        )?]),
        ControllerKeywordAction::Bolster => Ok(lower_bolster_program(
            quantity.ok_or("a bolster quantity")?,
            scope,
        )),
        // CR 705.1-705.3: the acting player flips the coins; the outcome is
        // the definite antecedent of `the flip` (`lower_random_result_quantity`).
        ControllerKeywordAction::FlipCoins(stop) => {
            let mut flip = json!({
                "kind": "flipCoins",
                "player": controller(),
                "count": quantity.ok_or("a number of coins flipped")?,
                "bind": COIN_FLIP_BINDING,
            });
            // CR 705.2: one coin at a time until the flipping player loses
            // a flip; every flip of the streak is one outcome of the
            // instruction.
            if stop == RepetitionStop::UntilFlipLost {
                flip["untilFlipLost"] = json!(true);
            }
            Ok(vec![flip])
        }
        // CR 706.1-706.2: the acting player rolls the dice; `the result`
        // reads their total.
        ControllerKeywordAction::RollDice(DieSides(sides)) => {
            if sides < 2 {
                return Err("a die with at least two faces (CR 706.1)".to_string());
            }
            Ok(vec![json!({
                "kind": "rollDice",
                "player": controller(),
                "count": quantity.ok_or("a number of dice rolled")?,
                "sides": sides,
                "bind": DIE_ROLL_BINDING,
            })])
        }
        ControllerKeywordAction::Clash => Ok(lower_clash_program(scope)),
        ControllerKeywordAction::Recruit => Ok(lower_recruit_program(scope)),
        ControllerKeywordAction::ExchangeZones(ZoneExchange(Some((first, second)))) => {
            Ok(lower_zone_exchange_program(first, second, scope))
        }
        ControllerKeywordAction::ExchangeZones(ZoneExchange(None)) => {
            Err("the two zones of an exchange (CR 701.12a)".to_string())
        }
        ControllerKeywordAction::CommandZone(action) => Ok(vec![lower_command_zone_action(action)]),
        // CR 701.51a, 701.52a, 702.159b: one primitive of the Attraction
        // domain each; the acting player is the ability's controller.
        ControllerKeywordAction::Attraction(AttractionKeywordAction::Open) => Ok(vec![json!({
            "kind": "openAttractions",
            "player": controller(),
            "count": quantity.ok_or("an opened Attraction count (CR 701.51a)")?,
        })]),
        ControllerKeywordAction::Attraction(AttractionKeywordAction::RollToVisit) => Ok(vec![
            json!({ "kind": "rollToVisitAttractions", "player": controller() }),
        ]),
        ControllerKeywordAction::Attraction(AttractionKeywordAction::ClaimPrize) => Ok(vec![
            json!({ "kind": "claimAttractionPrize", "attraction": self_ref() }),
        ]),
        // Unstable Contraptions: the acting player assembles from their own
        // Contraption deck (`engine::contraptions`).
        ControllerKeywordAction::Contraption(ContraptionKeywordAction::Assemble) => {
            Ok(vec![json!({
                "kind": "assembleContraptions",
                "player": controller(),
                "count": quantity.ok_or("an assembled Contraption count")?,
            })])
        }
        // CR 723.1: one turn-structure action of the turn domain.
        ControllerKeywordAction::EndTurn => Ok(vec![json!({ "kind": "endTurn" })]),
    }
}

/// `ACTION twice|N times` (`incubate 2 twice`): the whole lowered action
/// performed that many times in a row, the count read once before the first
/// performance; without a repetition the action is unchanged.
pub(in crate::oracle::canonical) fn repeat_keyword_action(
    effects: Vec<Value>,
    times: Option<Value>,
) -> Vec<Value> {
    match times {
        None => effects,
        Some(count) => vec![json!({ "kind": "repeatEffects", "count": count, "effects": effects })],
    }
}

/// CR 701.12a: the cards of both zones trade places at once. Each zone's
/// cards are bound before either moves, so no card moves twice; every card
/// goes to its owner's zone (CR 400.3).
fn lower_zone_exchange_program(
    first: CardZoneName,
    second: CardZoneName,
    scope: &str,
) -> Vec<Value> {
    let zone = |name: CardZoneName| json!({ "kind": name.ir_name(), "player": controller() });
    let first_id = format!("{scope}:exchangedFirst");
    let second_id = format!("{scope}:exchangedSecond");
    vec![
        json!({
            "kind": "bind", "id": first_id,
            "value": { "kind": "cardsInZone", "zone": zone(first) },
        }),
        json!({
            "kind": "bind", "id": second_id,
            "value": { "kind": "cardsInZone", "zone": zone(second) },
        }),
        json!({
            "kind": "moveCards",
            "cards": { "kind": "boundObjects", "binding": first_id },
            "from": zone(first),
            "to": zone(second),
        }),
        json!({
            "kind": "moveCards",
            "cards": { "kind": "boundObjects", "binding": second_id },
            "from": zone(second),
            "to": zone(first),
        }),
    ]
}

/// CR 701.70a: "Recruit" means "Draw a card, then discard a card. If you
/// discarded a nonland card this way, create a 1/1 white Human Soldier
/// creature token." The same primitives as connive (CR 701.50a).
fn lower_recruit_program(scope: &str) -> Vec<Value> {
    let discarded_id = format!("{scope}:recruitDiscarded");
    vec![
        json!({ "kind": "drawCards", "player": controller(), "count": integer(1) }),
        json!({
            "kind": "discardCards", "player": controller(), "count": integer(1),
            "bind": discarded_id,
        }),
        json!({
            "kind": "conditional",
            "condition": {
                "kind": "compare",
                "left": {
                    "kind": "countObjects",
                    "objects": {
                        "kind": "filterObjects",
                        "objects": { "kind": "boundObjects", "binding": discarded_id },
                        "where": { "kind": "not", "operand": card_type("Land") },
                    },
                },
                "operator": ">",
                "right": integer(0),
            },
            "then": [{
                "kind": "createTokens", "controller": controller(), "quantity": integer(1),
                "token": {
                    // The subtypes plus "Token" are its CR 111.4 name.
                    "name": "Human Soldier Token", "colors": ["White"],
                    "types": ["Creature"], "subtypes": ["Human", "Soldier"],
                    "power": 1, "toughness": 1,
                },
            }],
            "else": [],
        }),
    ]
}

/// Definite bindings of the latest random or contested outcome of a
/// program (CR 705, 706, 701.30). The runtime `flipCoins`, `rollDice` and
/// `clash` primitives (`engine/random_outcome.rs`) write them; a later
/// outcome of the same kind rebinds them, as `the flip` and `the result`
/// then name that later outcome. The suffixes are the same runtime contract.
pub(in crate::oracle::canonical) const COIN_FLIP_BINDING: &str = "randomOutcome:coinFlip";
pub(in crate::oracle::canonical) const DIE_ROLL_BINDING: &str = "randomOutcome:dieRoll";
pub(in crate::oracle::canonical) const CLASH_BINDING: &str = "randomOutcome:clash";

/// The runtime reader of one quantity of the latest outcome. It reads 0 when
/// no outcome of that kind happened while the program resolves (an optional
/// flip that was declined won and lost no flip, CR 705.2; no die showed a
/// face, and every face of a die is at least 1, CR 706.1).
pub(in crate::oracle::canonical) fn lower_random_result_quantity(
    quantity: RandomResultQuantity,
) -> Value {
    let id = match quantity {
        RandomResultQuantity::DieResult => DIE_ROLL_BINDING.to_string(),
        RandomResultQuantity::CoinFlipsWon => COIN_FLIP_BINDING.to_string(),
        RandomResultQuantity::CoinFlipsLost => format!("{COIN_FLIP_BINDING}:lost"),
        RandomResultQuantity::CoinsHeads => format!("{COIN_FLIP_BINDING}:heads"),
        RandomResultQuantity::CoinsTails => format!("{COIN_FLIP_BINDING}:tails"),
        RandomResultQuantity::ClashWon => CLASH_BINDING.to_string(),
    };
    json!({ "kind": "randomOutcomeValue", "binding": id })
}

/// CR 701.30b: `clash with an opponent` means "choose an opponent; you and
/// that opponent each clash". The opponent is the shared resolution-time
/// player choice; the clash itself (reveal, top-or-bottom, winner) is one
/// runtime primitive over both players.
fn lower_clash_program(scope: &str) -> Vec<Value> {
    let opponent_id = format!("{scope}:clashOpponent");
    vec![
        json!({
            "kind": "choosePlayers",
            "id": opponent_id,
            "player": controller(),
            "candidates": lower_player_set_reference(
                PlayerSetReferenceNode::OpponentsOfAbilityController,
            ),
            "minimum": integer(1),
            "maximum": integer(1),
            "bindAs": opponent_id,
        }),
        json!({
            "kind": "clash",
            "player": controller(),
            "opponent": bound(&opponent_id),
            "bind": CLASH_BINDING,
        }),
    ]
}

/// CR 701.16a: "Investigate" means "Create a Clue token."
pub(in crate::oracle::canonical) fn lower_investigate(
    effect: &InvestigateEffectNode,
) -> Option<Value> {
    if effect.player != LocalPlayerReference::Controller {
        return None;
    }
    let investigation = json!({
        "kind": "createTokens", "controller": controller(), "quantity": integer(1),
        "token": { "kind": "namedToken", "name": "Clue" },
    });
    if effect.times == NumericExpression::from(1_i64) {
        return Some(investigation);
    }
    // `investigate twice|N times`: N separate investigations, each its own
    // token creation event, the count read once before the first.
    Some(json!({
        "kind": "repeatEffects",
        "count": lower_numeric_expression(&effect.times)?,
        "effects": [investigation],
    }))
}

#[cfg(test)]
#[path = "keyword_action_programs_tests.rs"]
mod tests;
