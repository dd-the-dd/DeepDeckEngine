//! Day and night (CR 732) and the daybound and nightbound keywords
//! (CR 702.145).
//!
//! ```text
//! designation  neither (game start) | day | night       (CR 732.1-732.2)
//!   stored     one game-wide rule modifier { kind: dayNight, designation }
//! untap step   after phasing, before untapping            (CR 502.2)
//!   day   -> night  the previous turn's active player cast no spells
//!   night -> day    that player cast two or more spells
//! any time     (checked with state-based actions, not one of them)
//!   neither + a permanent with daybound            -> day   (CR 702.145d)
//!   neither + nightbound, no permanent with daybound -> night (CR 702.145g)
//!   night: front face up with daybound   transforms           (CR 702.145c)
//!   day:   back face up with nightbound  transforms           (CR 702.145f)
//! entering     at night, a daybound double-faced permanent enters
//!              transformed                                    (CR 702.145b)
//! transform    a permanent with daybound or nightbound transforms only by
//!              those abilities                          (CR 702.145b, e)
//! ```
//!
//! Once day or night is established it persists for the rest of the game
//! (CR 732.2): removing the last daybound permanent does not clear it.
use super::*;

/// The rule modifier holding the game's designation. Absent while it is
/// neither day nor night.
const DAY_NIGHT_MODIFIER: &str = "dayNight";
const DAYBOUND: &str = "daybound";
const NIGHTBOUND: &str = "nightbound";
/// The face index of a transforming double-faced card's back face.
const BACK_FACE: usize = 1;
const FRONT_FACE: usize = 0;

/// The game's day/night designation (CR 732.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::engine) enum DayNight {
    Day,
    Night,
}

impl DayNight {
    fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Night => "night",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "day" => Some(Self::Day),
            "night" => Some(Self::Night),
            _ => None,
        }
    }

    /// The event recorded as the game becomes this designation.
    fn event_kind(self) -> &'static str {
        match self {
            Self::Day => "becameDay",
            Self::Night => "becameNight",
        }
    }
}

/// Whether the card is represented by a transforming double-faced card
/// (CR 712.2): only such a permanent can transform (CR 701.27c).
fn transforming_double_faced(card: &CardInstance) -> bool {
    card.printed_definition
        .as_ref()
        .unwrap_or(&card.definition)
        .printed_rules()
        .iter()
        .any(|rule| value_kind(rule) == Some("rulesMarker") && rule["transformFaces"].is_array())
}

/// A cheap printed-layer prefilter of the current face's keyword rules, so
/// the effective keyword is computed only for daybound/nightbound faces.
fn prints_keyword(card: &CardInstance, keyword: &str) -> bool {
    card.definition.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility") && value_kind(&rule["ability"]) == Some(keyword)
    })
}

fn front_face_up(card: &CardInstance) -> bool {
    !card.flags.get("transformed").copied().unwrap_or(false)
}

impl GameEngine {
    /// The game's current designation; `None` while it is neither day nor
    /// night.
    pub(in crate::engine) fn day_night(&self) -> Option<DayNight> {
        self.state
            .rule_modifiers
            .iter()
            .find(|modifier| value_kind(modifier) == Some(DAY_NIGHT_MODIFIER))
            .and_then(|modifier| modifier["designation"].as_str())
            .and_then(DayNight::parse)
    }

    fn become_day_or_night(&mut self, designation: DayNight) {
        if self.day_night() == Some(designation) {
            return;
        }
        self.state
            .rule_modifiers
            .retain(|modifier| value_kind(modifier) != Some(DAY_NIGHT_MODIFIER));
        self.state.rule_modifiers.push(json!({
            "kind": DAY_NIGHT_MODIFIER,
            "designation": designation.as_str(),
        }));
        self.record_event(designation.event_kind(), None, None, json!({}));
    }

    /// CR 702.145b, 702.145e: a permanent with daybound or nightbound
    /// transforms only by that ability; another transform instruction does
    /// nothing to it.
    pub(in crate::engine) fn transforms_only_by_day_night(&self, permanent: &CardInstance) -> bool {
        self.permanent_has_keyword(permanent, DAYBOUND)
            || self.permanent_has_keyword(permanent, NIGHTBOUND)
    }

    /// CR 702.145b: if it is night, a daybound permanent represented by a
    /// transforming double-faced card enters transformed. Applied to the
    /// entering object before its other entry modifications read its face.
    pub(in crate::engine) fn enter_transformed_at_night(&self, card: &mut CardInstance) {
        if self.day_night() == Some(DayNight::Night)
            && front_face_up(card)
            && has_keyword(&card.definition, DAYBOUND)
            && transforming_double_faced(card)
        {
            apply_card_face(card, BACK_FACE);
        }
    }

    /// CR 502.2: as the untap step begins (after phasing), if it is day and
    /// the previous turn's active player cast no spells during that turn, it
    /// becomes night; if it is night and that player cast two or more spells
    /// during that turn, it becomes day. While it is neither, nothing
    /// happens. The previous turn is the latest turn started before this one.
    pub(in crate::engine) fn untap_step_day_night_check(&mut self) {
        let Some(designation) = self.day_night() else {
            return;
        };
        let current_turn = self.state.turn_number;
        let Some((previous_turn, previous_player)) = self
            .state
            .events
            .iter()
            .rev()
            .find(|event| event.kind == "turnStarted" && event.turn_number < current_turn)
            .and_then(|event| Some((event.turn_number, event.player_id.clone()?)))
        else {
            return;
        };
        let spells_cast = self
            .state
            .events
            .iter()
            .filter(|event| {
                event.kind == "spellCast"
                    && event.turn_number == previous_turn
                    && event.player_id.as_deref() == Some(previous_player.as_str())
            })
            .count();
        match designation {
            DayNight::Day if spells_cast == 0 => self.become_day_or_night(DayNight::Night),
            DayNight::Night if spells_cast >= 2 => self.become_day_or_night(DayNight::Day),
            DayNight::Day | DayNight::Night => {}
        }
        self.apply_day_night_keywords();
    }

    /// CR 702.145c-d, 702.145f-g: the immediate day/night checks of the
    /// permanents with daybound or nightbound. They are not state-based
    /// actions; they run whenever state-based actions are checked and after
    /// the untap-step change, so a permanent never keeps the wrong face up.
    pub(in crate::engine) fn apply_day_night_keywords(&mut self) {
        // Only a permanent printed with either keyword can have it here; the
        // effective check below also honours ability loss.
        let mut daybound = Vec::new();
        let mut nightbound = Vec::new();
        for player in &self.state.players {
            for permanent in &player.battlefield {
                if permanent.flags.get("phasedOut").copied().unwrap_or(false) {
                    continue;
                }
                if prints_keyword(permanent, DAYBOUND)
                    && self.permanent_has_keyword(permanent, DAYBOUND)
                {
                    daybound.push((permanent.instance_id.clone(), front_face_up(permanent)));
                }
                if prints_keyword(permanent, NIGHTBOUND)
                    && self.permanent_has_keyword(permanent, NIGHTBOUND)
                {
                    nightbound.push((permanent.instance_id.clone(), front_face_up(permanent)));
                }
            }
        }
        if daybound.is_empty() && nightbound.is_empty() {
            return;
        }
        if self.day_night().is_none() {
            if !daybound.is_empty() {
                self.become_day_or_night(DayNight::Day);
            } else {
                self.become_day_or_night(DayNight::Night);
            }
        }
        let transforms = match self.day_night() {
            Some(DayNight::Night) => daybound
                .into_iter()
                .filter(|(_, front)| *front)
                .map(|(instance_id, _)| (instance_id, BACK_FACE))
                .collect::<Vec<_>>(),
            Some(DayNight::Day) => nightbound
                .into_iter()
                .filter(|(_, front)| !*front)
                .map(|(instance_id, _)| (instance_id, FRONT_FACE))
                .collect::<Vec<_>>(),
            None => Vec::new(),
        };
        for (instance_id, face_index) in transforms {
            self.transform_by_day_night(&instance_id, face_index);
        }
    }

    /// Transforms one permanent by its daybound or nightbound ability: the
    /// same transformation event and `transforms into` triggers as any other
    /// transformation (CR 701.27a, 603.6).
    fn transform_by_day_night(&mut self, instance_id: &str, face_index: usize) {
        let Some(transforming) =
            self.permanent_position(instance_id)
                .map(|(player_index, card_index)| {
                    transforming_double_faced(
                        &self.state.players[player_index].battlefield[card_index],
                    )
                })
        else {
            return;
        };
        if !transforming {
            return;
        }
        let Some(source) = self.transform_permanent(instance_id, Some(face_index)) else {
            return;
        };
        self.record_event(
            "permanentTransformed",
            Some(source.controller.clone()),
            Some(source.instance_id.clone()),
            json!({ "cause": "dayNight" }),
        );
        self.refuse_as_transforms_without_decisions(&source);
        self.enqueue_permanent_transformed_triggers(&source);
    }
}
