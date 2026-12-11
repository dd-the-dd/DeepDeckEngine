//! The status-predicate registry: every adjective that names a status of an
//! object rather than a characteristic.
//!
//! - Designations (CR 701.37b monstrous, 702.112b renowned, 701.60b
//!   suspected, 720.3b solved), the kicked status a permanent keeps from its kicked spell
//!   (CR 702.33d) and the face-down status (CR 708.2): flags of the object,
//!   kept until it leaves the battlefield.
//! - Saddled (CR 702.171b): a flag of the permanent that also ends with the
//!   turn it was given in.
//! - Cast records (CR 702.166b bargained, 702.143d foretold): how the spell
//!   was cast, read on the spell and on the permanent it became.
//! - Battlefield statuses (CR 110.5 tapped/untapped, 506.4 attacking/
//!   blocking) and attachment-derived statuses (CR 700.9 modified, 301.5/
//!   303.4 equipped/enchanted), read from the permanent's current state.
//!
//! One registry is read by every consumer: the object predicate
//! (`a renowned creature`, `if it was kicked`, `target enchanted
//! permanent`), the source-state condition (`as long as this creature is
//! equipped`) and the designating action (`it becomes renowned`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PermanentDesignation {
    Monstrous,
    Renowned,
    Suspected,
    /// A permanent whose spell was kicked (CR 702.33d).
    Kicked,
    /// A face-down permanent (CR 708.2).
    FaceDown,
    /// A prepared permanent (the prepare mechanic): while it is prepared,
    /// its controller may cast a copy of its prepare spell; doing so
    /// unprepares it. The engine's `setPrepared` owns that permission.
    Prepared,
    /// A saddled Mount (CR 702.171b): it stays saddled until the end of the
    /// turn or until it leaves the battlefield.
    Saddled,
    /// A solved Case (CR 720.3b): it stays solved until it leaves the
    /// battlefield. Its `To solve` ability gives it (CR 720.3a).
    Solved,
    /// A spell whose bargain cost was paid, and the permanent it became
    /// (CR 702.166b): a record of how the spell was cast.
    Bargained,
    /// A spell cast from exile with its foretell permission (CR 702.143c-d):
    /// a record of how the spell was cast.
    Foretold,
}

impl PermanentDesignation {
    pub(in crate::oracle::canonical) fn from_adjective(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "monstrous" => Some(Self::Monstrous),
            "renowned" => Some(Self::Renowned),
            "suspected" => Some(Self::Suspected),
            "kicked" => Some(Self::Kicked),
            "face-down" => Some(Self::FaceDown),
            "prepared" => Some(Self::Prepared),
            "saddled" => Some(Self::Saddled),
            "solved" => Some(Self::Solved),
            "bargained" => Some(Self::Bargained),
            "foretold" => Some(Self::Foretold),
            _ => None,
        }
    }

    /// The runtime designation flag (`setPermanentFlag`, `hasDesignation`).
    pub(in crate::oracle::canonical) const fn flag(self) -> &'static str {
        match self {
            Self::Monstrous => "monstrous",
            Self::Renowned => "renowned",
            Self::Suspected => "suspected",
            Self::Kicked => "kicked",
            Self::FaceDown => "faceDown",
            Self::Prepared => "prepared",
            Self::Saddled => "saddled",
            Self::Solved => "solved",
            Self::Bargained => "bargained",
            Self::Foretold => "foretold",
        }
    }

    /// Whether `becomes DESIGNATION` gives it. Suspected is given only by
    /// the suspect action, which also grants its rules (CR 701.60c).
    pub(in crate::oracle::canonical) const fn given_by_becomes(self) -> bool {
        matches!(
            self,
            Self::Monstrous | Self::Renowned | Self::Prepared | Self::Saddled | Self::Solved
        )
    }

    /// Whether the designation ends at the end of the turn it was given in
    /// (CR 702.171b: `becomes saddled until end of turn`). The written
    /// duration restates that lifetime; it is never a separate effect.
    pub(in crate::oracle::canonical) const fn lasts_until_end_of_turn(self) -> bool {
        matches!(self, Self::Saddled)
    }

    /// Whether the designation is a record of how a spell was cast, held by
    /// the spell and kept by the permanent it becomes (CR 702.33d kicked,
    /// CR 702.166b bargained, CR 702.143d foretold). Such a status applies
    /// to a spell as well as to a permanent.
    pub(in crate::oracle::canonical) const fn is_cast_record(self) -> bool {
        matches!(self, Self::Kicked | Self::Bargained | Self::Foretold)
    }

    /// The cast choice (`castChoiceMade.choice`) a cast-record designation
    /// of the ability's own source reads, when the cast record keeps it as a
    /// choice. Kicked keeps its own kick record (`kicked`, kick counts).
    pub(in crate::oracle::canonical) const fn cast_choice(self) -> Option<&'static str> {
        match self {
            Self::Bargained => Some("bargain"),
            Self::Foretold => Some("foretell"),
            _ => None,
        }
    }
}

/// The object predicate one status adjective names, if it is registered.
pub(in crate::oracle::canonical) fn lookup_status_predicate(
    raw: &str,
) -> Option<super::ObjectPredicate> {
    super::ObjectStatus::from_adjective(raw)
        .map(super::ObjectPredicate::Status)
        .or_else(|| {
            PermanentDesignation::from_adjective(raw).map(super::ObjectPredicate::Designation)
        })
}
