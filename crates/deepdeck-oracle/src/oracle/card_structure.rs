//! Card topology is validated before any Oracle grammar is read.
//!
//! A successful plan describes printed parts and their relationship. It is
//! neither an Oracle coverage claim nor proof of executable gameplay rules.

use serde::Serialize;

use super::model::{OracleCardParseRequest, ParserDiagnostic};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CardStructureKind {
    Single,
    Transform,
    ModalDoubleFaced,
    Flip,
    Split,
    Rooms,
    Adventure,
    Omen,
    Preparation,
    DoubleFacedToken,
    ArtSeries,
    MeldComponent,
    /// A reversible card (Scryfall `reversible_card`): two printed sides,
    /// each a complete printing of the same one card. It is one game object
    /// with one set of characteristics (CR 108.1, 201.1); the second side is
    /// a duplicate printing, never a second face to transform into. Only the
    /// first side is a part, and only when both sides print the same card.
    Reversible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CardPartRole {
    Primary,
    Front,
    Back,
    SplitHalf,
    RoomDoor,
    AdventureSpell,
    OmenSpell,
    PreparedSpell,
    PrintedSide,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardStructurePart {
    /// None denotes the request's top-level text; otherwise index into faces.
    pub face_index: Option<usize>,
    pub face_id: Option<String>,
    pub role: CardPartRole,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardStructurePlan {
    pub kind: CardStructureKind,
    pub layout: Option<String>,
    pub parts: Vec<CardStructurePart>,
    /// The face class of a card that functions from the command zone
    /// (CR 311.2, 312.2, 314.2); `None` for every other card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_zone_face: Option<CommandZoneFace>,
    /// CR 718.1: an Attraction card of an Attraction deck. Its lit numbers
    /// are an attribute of each printing (the same English name is printed
    /// with different lights), never Oracle text: the plan only types the
    /// face, and the deck builder attaches the printing's lights.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub attraction_face: bool,
    /// Unstable Contraptions (CR 205.3g, 701.45a): a Contraption card of its
    /// owner's Contraption deck, the same supplementary-deck profile as an
    /// Attraction. It is assembled onto one of its owner's sprockets, never
    /// drawn or cast; the plan types the face and the deck builder keeps it
    /// out of the library.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub contraption_face: bool,
}

/// A card that remains in the command zone throughout the game and whose
/// abilities function only there, face up (CR 311.2-311.4 planes, 312.2,
/// 312.5 phenomena, 314.2-314.4 schemes, 901.7, 904.8). It is never a
/// permanent and can't be cast. The face class is read from the card types
/// of the type line, the same metadata every other face class reads; the
/// ability readers derive the zone of function from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandZoneFace {
    /// CR 311: a plane, controlled by the planar controller (CR 311.5).
    Plane,
    /// CR 312: a phenomenon, encountered when it is turned face up (CR
    /// 312.5) and left by the planar controller afterwards (CR 312.7).
    Phenomenon,
    /// CR 314: a non-ongoing scheme, turned face down once its triggered
    /// abilities have left the stack (CR 314.6).
    Scheme,
    /// CR 904.11: an ongoing scheme, face up until it is abandoned.
    OngoingScheme,
    /// CR 902: a vanguard, put into its owner's command zone face up at the
    /// start of the game (CR 902.5) and controlled by its owner (CR 902.6).
    Vanguard,
    /// CR 905.4 (Conspiracy Draft): a conspiracy, put into its owner's
    /// command zone at the start of the game; its static and triggered
    /// abilities function there (CR 314.5, 905.5) under its owner.
    Conspiracy,
}

impl CommandZoneFace {
    /// A card of a planar deck (CR 901.3): a plane or a phenomenon.
    pub fn is_planar(self) -> bool {
        matches!(self, Self::Plane | Self::Phenomenon)
    }

    /// A card of a scheme deck (CR 904.3).
    pub fn is_scheme(self) -> bool {
        matches!(self, Self::Scheme | Self::OngoingScheme)
    }

    /// A card its owner keeps in the command zone for the whole game (CR
    /// 902.5, 905.4): a vanguard or a conspiracy, never part of a deck the
    /// planar or scheme procedures turn face up.
    pub fn is_owned_for_the_game(self) -> bool {
        matches!(self, Self::Vanguard | Self::Conspiracy)
    }
}

/// CR 718.1, 205.3j: an Artifact card with the Attraction subtype after the
/// type line's dash. Only the subtype words are read.
pub fn attraction_face(type_line: &str) -> bool {
    supplementary_artifact_face(type_line, "attraction")
}

/// CR 205.3g (Unstable Contraptions): an Artifact card with the Contraption
/// subtype after the type line's dash, the card of a Contraption deck.
pub fn contraption_face(type_line: &str) -> bool {
    supplementary_artifact_face(type_line, "contraption")
}

/// An Artifact card whose subtypes include the artifact type of a
/// supplementary deck (an Attraction deck, a Contraption deck). Only the
/// subtype words after the dash are read.
fn supplementary_artifact_face(type_line: &str, artifact_type: &str) -> bool {
    let Some((card_types, subtypes)) = type_line
        .split_once('—')
        .or_else(|| type_line.split_once(" - "))
    else {
        return false;
    };
    let has_word = |part: &str, word: &str| {
        part.split(|c: char| !c.is_alphanumeric())
            .any(|candidate| candidate.eq_ignore_ascii_case(word))
    };
    has_word(card_types, "artifact") && has_word(subtypes, artifact_type)
}

/// Whether a face reads static abilities (CR 604.1): a permanent face reads
/// them on the battlefield, a command-zone face reads the same static
/// grammar and functions from the command zone (CR 113.6, 311.4, 314.4,
/// 902.6). Card composition gives each command-zone static its zone of
/// function from this face class. An emblem is not a card, but its printed
/// face states the abilities it has in the command zone (CR 114.4).
pub(crate) fn static_ability_source_face(type_line: &str) -> bool {
    super::characteristic_vocabulary::type_line_has_permanent_card_type(type_line)
        || emblem_face(type_line)
        || command_zone_face(type_line).is_some()
}

/// The marker face of an emblem (CR 114.1): its type line is the word
/// `Emblem` alone or followed by a planeswalker name.
pub fn emblem_face(type_line: &str) -> bool {
    type_line
        .split(|c: char| !c.is_alphanumeric())
        .find(|word| !word.is_empty())
        .is_some_and(|word| word.eq_ignore_ascii_case("emblem"))
}

/// The command-zone face class a type line names: exactly one of the card
/// types Plane, Phenomenon, Scheme, Vanguard or Conspiracy before the type
/// line's dash (CR 205.2a), with the Ongoing supertype for a scheme (CR
/// 205.4c). Any other card type beside it, or several of them, is no
/// command-zone face.
pub fn command_zone_face(type_line: &str) -> Option<CommandZoneFace> {
    let card_types = type_line
        .split_once('—')
        .or_else(|| type_line.split_once(" - "))
        .map_or(type_line, |(types, _)| types);
    let mut face = None;
    let mut ongoing = false;
    let mut other = false;
    for word in card_types
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let class = if word.eq_ignore_ascii_case("plane") {
            Some(CommandZoneFace::Plane)
        } else if word.eq_ignore_ascii_case("phenomenon") {
            Some(CommandZoneFace::Phenomenon)
        } else if word.eq_ignore_ascii_case("scheme") {
            Some(CommandZoneFace::Scheme)
        } else if word.eq_ignore_ascii_case("vanguard") {
            Some(CommandZoneFace::Vanguard)
        } else if word.eq_ignore_ascii_case("conspiracy") {
            Some(CommandZoneFace::Conspiracy)
        } else if word.eq_ignore_ascii_case("ongoing") {
            ongoing = true;
            None
        } else {
            other = true;
            None
        };
        if let Some(class) = class {
            if face.is_some() {
                return None;
            }
            face = Some(class);
        }
    }
    match (face?, ongoing, other) {
        (_, _, true) => None,
        (CommandZoneFace::Scheme, true, false) => Some(CommandZoneFace::OngoingScheme),
        (face, false, false) => Some(face),
        // `Ongoing` is a supertype of schemes only (CR 205.4c).
        (_, true, false) => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardStructureFailure {
    pub code: &'static str,
    pub state: &'static str,
    pub message: String,
    pub expected: String,
    pub found: String,
}

impl CardStructureFailure {
    pub(crate) fn into_diagnostic(self) -> ParserDiagnostic {
        ParserDiagnostic {
            code: self.code.to_string(),
            message: self.message,
            severity: "unsupported".to_string(),
            automaton: Some("card-face-factory".to_string()),
            state: Some(self.state.to_string()),
            token_index: None,
            span_start: None,
            span_end: None,
            expected: Some(self.expected),
            found: Some(self.found),
            trace: Vec::new(),
            owner: None,
        }
    }
}

fn failure(
    request: &OracleCardParseRequest,
    missing: bool,
    state: &'static str,
    expected: &str,
) -> CardStructureFailure {
    let code = if missing {
        "card_face_factory_missing"
    } else {
        "card_face_structure_invalid"
    };
    let found = format!(
        "layout={:?}; faceCount={}; faceTypes={:?}",
        request.layout,
        request.faces.len(),
        request
            .faces
            .iter()
            .map(|face| face.type_line.as_str())
            .collect::<Vec<_>>()
    );
    CardStructureFailure {
        code,
        state,
        message: format!(
            "{} for card {:?}: expected {expected}; {found}. {}",
            if missing {
                "A card-face factory is missing"
            } else {
                "Invalid card-face structure"
            },
            request.card_name,
            if missing {
                "Implement or select the shared structure factory before extending Oracle grammar"
            } else {
                "Check the complete card metadata before changing Oracle grammar"
            }
        ),
        expected: expected.to_string(),
        found,
    }
}

fn has_word(type_line: &str, expected: &str) -> bool {
    type_line
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case(expected))
}

fn is_spell(type_line: &str) -> bool {
    has_word(type_line, "Instant") || has_word(type_line, "Sorcery")
}

fn has_spell_subtype(type_line: &str, subtype: &str) -> bool {
    // A type header is metadata, not an Oracle effect sentence. Honor the
    // actual subtype boundary instead of matching the card's name or text.
    type_line
        .split_once('—')
        .or_else(|| type_line.split_once(" - "))
        .is_some_and(|(_, subtypes)| has_word(subtypes, subtype))
}

fn require_count(
    request: &OracleCardParseRequest,
    valid: bool,
    expected: &str,
) -> Result<(), CardStructureFailure> {
    if valid {
        Ok(())
    } else {
        Err(failure(request, false, "structure.parts", expected))
    }
}

/// Select a shared structural factory from layout and typed part metadata.
/// Unknown or ambiguous structures never fall back to a flattened text.
pub fn plan_card_structure(
    request: &OracleCardParseRequest,
) -> Result<CardStructurePlan, CardStructureFailure> {
    let count = request.faces.len();
    let kind = match request.layout.as_deref() {
        None if count <= 1 => CardStructureKind::Single,
        None => {
            return Err(failure(
                request,
                true,
                "factory.layout-required",
                "an explicit layout for a card with multiple printed parts",
            ));
        }
        Some(
            "normal" | "token" | "class" | "saga" | "prototype" | "leveler" | "planar" | "scheme"
            | "vanguard" | "emblem" | "host" | "augment" | "mutate" | "case" | "front_card",
        ) => {
            require_count(request, count <= 1, "zero or one explicit part")?;
            CardStructureKind::Single
        }
        Some("reversible_card") => {
            require_count(request, count == 2, "exactly two printed sides")?;
            let (front, back) = (&request.faces[0], &request.faces[1]);
            let same_printing = front.name == back.name
                && front.type_line == back.type_line
                && front.mana_cost == back.mana_cost
                && front.oracle_text == back.oracle_text
                && front.power == back.power
                && front.toughness == back.toughness
                && front.loyalty == back.loyalty;
            if !same_printing {
                // Two different sides (a side naming another card, another
                // type line or other text) are not one card printed twice;
                // no part of them is chosen or merged.
                return Err(failure(
                    request,
                    false,
                    "structure.reversible-sides",
                    "two printed sides with the same name, type line, mana cost, Oracle text and statistics",
                ));
            }
            CardStructureKind::Reversible
        }
        Some("meld") => {
            // A meld partner/result is a different card. This request only
            // describes the local component; no partner text is invented.
            require_count(request, count <= 1, "one local meld component")?;
            CardStructureKind::MeldComponent
        }
        Some("transform" | "modal_dfc" | "flip" | "double_faced_token" | "art_series") => {
            require_count(request, count == 2, "exactly two explicit printed parts")?;
            match request.layout.as_deref() {
                Some("transform") => CardStructureKind::Transform,
                Some("modal_dfc") => CardStructureKind::ModalDoubleFaced,
                Some("flip") => CardStructureKind::Flip,
                Some("double_faced_token") => CardStructureKind::DoubleFacedToken,
                _ => CardStructureKind::ArtSeries,
            }
        }
        Some("split") => {
            require_count(request, count >= 2, "at least two explicit split parts")?;
            let rooms = request
                .faces
                .iter()
                .filter(|face| has_spell_subtype(&face.type_line, "Room"))
                .count();
            if rooms == count {
                require_count(request, count == 2, "exactly two Room doors")?;
                CardStructureKind::Rooms
            } else {
                // Split is an ordered-part envelope. Only the complete Room
                // shape receives door semantics; a partially matching shape
                // remains Split, never a partially assembled Room.
                CardStructureKind::Split
            }
        }
        Some("adventure" | "omen" | "prepare") => {
            require_count(
                request,
                count == 2,
                "a primary part and one associated spell",
            )?;
            let primary = &request.faces[0];
            let spell = &request.faces[1];
            require_count(
                request,
                !primary.type_line.trim().is_empty() && is_spell(&spell.type_line),
                "a primary part followed by an instant or sorcery alternative",
            )?;
            let adventure = has_spell_subtype(&spell.type_line, "Adventure");
            let omen = has_spell_subtype(&spell.type_line, "Omen");
            match (request.layout.as_deref(), adventure, omen) {
                (Some("prepare"), false, false) if !is_spell(&primary.type_line) => {
                    CardStructureKind::Preparation
                }
                (Some("adventure"), true, false) => CardStructureKind::Adventure,
                (Some("adventure" | "omen"), false, true) => CardStructureKind::Omen,
                (Some("adventure"), false, false) => {
                    return Err(failure(
                        request,
                        true,
                        "factory.alternative-spell-profile",
                        "a registered alternative-spell profile, identified by its spell subtype",
                    ));
                }
                _ => {
                    return Err(failure(
                        request,
                        false,
                        "structure.alternative-spell-subtype",
                        "an Adventure or Omen subtype consistent with its layout, or an untagged prepare spell",
                    ));
                }
            }
        }
        Some(_) => {
            return Err(failure(
                request,
                true,
                "factory.layout",
                "a registered card-face factory for this layout",
            ));
        }
    };

    // A reversible card's second side is a duplicate printing with the same
    // identity, not a part (checked above): only its first side is planned.
    let planned_faces = if kind == CardStructureKind::Reversible {
        &request.faces[..1]
    } else {
        &request.faces[..]
    };
    for (index, face) in planned_faces.iter().enumerate() {
        if face.id.trim().is_empty()
            || planned_faces[..index]
                .iter()
                .any(|previous| previous.id == face.id)
        {
            return Err(failure(
                request,
                false,
                "structure.part-identity",
                "a nonempty, unique identity for each printed part",
            ));
        }
    }
    let role = |index| match kind {
        CardStructureKind::Transform
        | CardStructureKind::ModalDoubleFaced
        | CardStructureKind::Flip => {
            if index == 0 {
                CardPartRole::Front
            } else {
                CardPartRole::Back
            }
        }
        CardStructureKind::Split => CardPartRole::SplitHalf,
        CardStructureKind::Rooms => CardPartRole::RoomDoor,
        CardStructureKind::Adventure if index == 1 => CardPartRole::AdventureSpell,
        CardStructureKind::Omen if index == 1 => CardPartRole::OmenSpell,
        CardStructureKind::Preparation if index == 1 => CardPartRole::PreparedSpell,
        CardStructureKind::DoubleFacedToken | CardStructureKind::ArtSeries => {
            CardPartRole::PrintedSide
        }
        _ => CardPartRole::Primary,
    };
    // CR 311.2, 312.2, 314.2, 902.2: a planar, scheme or vanguard layout is one card that
    // stays in the command zone; its type line must name that face class,
    // never a permanent or spell face that would read battlefield grammar.
    let command_face = match request.layout.as_deref() {
        Some(layout @ ("planar" | "scheme" | "vanguard")) => {
            let type_line = request
                .faces
                .first()
                .map_or(request.type_line.as_str(), |face| face.type_line.as_str());
            let face = command_zone_face(type_line).filter(|face| match layout {
                "planar" => face.is_planar(),
                "scheme" => face.is_scheme(),
                _ => *face == CommandZoneFace::Vanguard,
            });
            if face.is_none() {
                return Err(failure(
                    request,
                    false,
                    "structure.command-zone-face",
                    match layout {
                        "planar" => {
                            "a Plane or Phenomenon type line for a planar card (CR 311, 312)"
                        }
                        "scheme" => {
                            "a Scheme or Ongoing Scheme type line for a scheme card (CR 314)"
                        }
                        _ => "a Vanguard type line for a vanguard card (CR 902)",
                    },
                ));
            }
            face
        }
        _ => command_zone_face(&request.type_line),
    };
    let parts = if count == 0 {
        vec![CardStructurePart {
            face_index: None,
            face_id: None,
            role: CardPartRole::Primary,
        }]
    } else {
        planned_faces
            .iter()
            .enumerate()
            .map(|(index, face)| CardStructurePart {
                face_index: Some(index),
                face_id: Some(face.id.clone()),
                role: role(index),
            })
            .collect()
    };
    let first_type_line = request
        .faces
        .first()
        .map_or(request.type_line.as_str(), |face| face.type_line.as_str());
    Ok(CardStructurePlan {
        kind,
        layout: request.layout.clone(),
        parts,
        command_zone_face: command_face,
        attraction_face: attraction_face(first_type_line),
        contraption_face: contraption_face(first_type_line),
    })
}

#[cfg(test)]
#[path = "card_structure_tests.rs"]
mod tests;
