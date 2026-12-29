//! Locations form a union whether Oracle joins them with `and`, `or` or commas.
use super::super::{MachineResult, OracleTokenCursor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardZoneName {
    Graveyard,
    Library,
    Exile,
    Hand,
    Battlefield,
}
impl CardZoneName {
    pub fn ir_name(self) -> &'static str {
        match self {
            Self::Graveyard => "graveyard",
            Self::Library => "library",
            Self::Exile => "exile",
            Self::Hand => "hand",
            Self::Battlefield => "battlefield",
        }
    }
}

#[derive(Clone, Copy)]
enum State {
    Zone,
    Connector,
    AfterComma,
    Complete,
}

pub(in crate::oracle::canonical) fn recognize_card_zone_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<CardZoneName>> {
    let mut state = State::Zone;
    let mut zones = Vec::new();
    // The connector that joined the list so far; one list uses one.
    let mut previous_connector: Option<String> = None;
    loop {
        state = match state {
            State::Zone => {
                cursor.enter("zone-list.zone");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("battlefield"))
                {
                    return Err(
                        cursor.fail("graveyard, library, exile or hand (singular or plural)")
                    );
                }
                let zone = recognize_card_zone_atom(cursor)?;
                if !zones.contains(&zone) {
                    zones.push(zone);
                }
                State::Connector
            }
            State::Connector => {
                cursor.enter("zone-list.connector-or-complete");
                match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                    // A comma continues the list only when a connector or
                    // another zone follows; otherwise it is the parent's
                    // boundary (`cards in your library, rounded up`).
                    Some(",") if comma_continues_zone_list(cursor.peek_ahead(1)) => {
                        cursor.consume(",")?;
                        State::AfterComma
                    }
                    // A connector before a word that names no zone joins
                    // the parent's coordinated predicate (`cards in their
                    // library and loses half their life`), as for a card
                    // collection's coordinated zone. A connector that ends
                    // the input still dangles in the list.
                    Some("and" | "or" | "and/or")
                        if (cursor.peek_ahead(1).is_none()
                            || comma_continues_zone_list(cursor.peek_ahead(1)))
                            && !zone_list_ends_before_connector(
                                cursor,
                                previous_connector.as_deref(),
                            ) =>
                    {
                        let word = cursor.peek().unwrap().to_owned();
                        cursor.consume(&word)?;
                        previous_connector = Some(word);
                        State::Zone
                    }
                    _ => State::Complete,
                }
            }
            State::AfterComma => {
                cursor.enter("zone-list.after-comma");
                if cursor.peek().is_some_and(|w| {
                    w.eq_ignore_ascii_case("and")
                        || w.eq_ignore_ascii_case("or")
                        || w.eq_ignore_ascii_case("and/or")
                }) {
                    let word = cursor.peek().unwrap().to_owned();
                    cursor.consume(&word)?;
                }
                State::Zone
            }
            State::Complete => {
                cursor.enter("zone-list.complete");
                return Ok(zones);
            }
        }
    }
}

/// A word that opens an object operand after a verb (`exile it`, `exile
/// that card`, `exile the rest`, `exile up to two ...`).
fn object_operand_starts(raw: &str) -> bool {
    raw.parse::<i64>().is_ok()
        || super::super::parse_number_word(raw).is_some()
        || raw == "X"
        || [
            "it", "them", "that", "those", "this", "these", "the", "a", "an", "target", "all",
            "each", "up", "another", "card", "cards",
        ]
        .iter()
        .any(|word| raw.eq_ignore_ascii_case(word))
}

/// Whether a coordinated zone list ends before the connector at the cursor
/// (`and`, `or`, `and/or`) although a zone word may follow it. One list
/// uses one connector: after `that player's graveyard or hand`, `and exile
/// it` joins a second instruction to the sentence, not a third zone. The
/// verb `exile` opening its own object (`and exile it`, `or exile the
/// rest`) is never a zone either. Any other connector stays the list's, so
/// a dangling one still fails in the list. Pure lookahead.
pub(in crate::oracle::canonical) fn zone_list_ends_before_connector(
    cursor: &OracleTokenCursor<'_>,
    previous: Option<&str>,
) -> bool {
    let Some(connector) = cursor.peek() else {
        return false;
    };
    let mixed = previous.is_some_and(|previous| !previous.eq_ignore_ascii_case(connector));
    let exile_verb = cursor
        .peek_ahead(1)
        .is_some_and(|zone| zone.eq_ignore_ascii_case("exile"))
        && cursor.peek_ahead(2).is_some_and(object_operand_starts);
    mixed || exile_verb
}

fn comma_continues_zone_list(next: Option<&str>) -> bool {
    next.is_some_and(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "and"
                | "or"
                | "and/or"
                | "graveyard"
                | "graveyards"
                | "library"
                | "libraries"
                | "exile"
                | "hand"
                | "hands"
                | "battlefield"
        )
    })
}

/// The written holder of the zones a complement excludes (CR 400.1, 400.3):
/// `your hand`, `their hands`, `a graveyard`, `the battlefield`. The
/// complement child reports it; the parent proves whom the possessive names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ZoneHolderWord {
    /// No determiner (`anywhere other than exile`).
    Unwritten,
    /// `your ZONE`: the zone of the player the parent's `you` names.
    Your,
    /// `their ZONE`: the zone of the player(s) the parent's plural or
    /// singular-`they` antecedent names.
    Their,
    /// `a ZONE`: any one zone of that kind.
    Indefinite,
    /// `the battlefield`: the shared zone (CR 400.1).
    Definite,
}

/// `anywhere other than [HOLDER] ZONE (or ZONE)*` (CR 400.1): every zone but
/// the excluded ones. The complement is a typed zone set, not an enumeration
/// of the remaining zones: a consumer tests membership by exclusion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardZoneComplementNode {
    pub excluded: Vec<CardZoneName>,
    pub holder: ZoneHolderWord,
}

/// A typed set of card zones: listed zones (`graveyards or libraries`) or
/// the complement of excluded zones (`anywhere other than their hands`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardZoneSetNode {
    Listed(Vec<CardZoneName>),
    AllExcept(CardZoneComplementNode),
}

/// `anywhere other than` at the cursor. Lexical lookahead only.
pub(in crate::oracle::canonical) fn zone_complement_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["anywhere", "other", "than"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// Reads `anywhere other than [your|their|a|the] ZONE ((or|and|,) ZONE)*`.
/// One holder determiner governs the coordinated zones; `the` is admitted
/// only before `battlefield` (CR 400.1). A zone the shared atom does not
/// register fails explicitly.
pub(in crate::oracle::canonical) fn recognize_card_zone_complement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardZoneComplementNode> {
    cursor.enter("zone-complement.introducer");
    cursor.consume_phrase(&["anywhere", "other", "than"])?;
    cursor.enter("zone-complement.holder");
    let holder = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("your") => ZoneHolderWord::Your,
        Some("their") => ZoneHolderWord::Their,
        Some("a") => ZoneHolderWord::Indefinite,
        Some("the") => ZoneHolderWord::Definite,
        _ => ZoneHolderWord::Unwritten,
    };
    if holder != ZoneHolderWord::Unwritten {
        let word = cursor.peek().expect("checked holder").to_owned();
        cursor.consume(&word)?;
    }
    let mut excluded = Vec::new();
    loop {
        cursor.enter("zone-complement.zone");
        let zone = recognize_card_zone_atom(cursor)?;
        // CR 400.1: `the battlefield` is the one shared zone written with
        // the definite article; a personal zone takes its holder.
        cursor.require(
            (holder == ZoneHolderWord::Definite) == (zone == CardZoneName::Battlefield),
            "`the` before the battlefield, and no `the` before another zone",
        )?;
        cursor.require(!excluded.contains(&zone), "distinct excluded zones")?;
        excluded.push(zone);
        cursor.enter("zone-complement.connector-or-complete");
        let continues = cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("or") || raw.eq_ignore_ascii_case("and"))
            && cursor.peek_ahead(1).is_some_and(|raw| {
                matches!(
                    raw.to_ascii_lowercase().as_str(),
                    "graveyard"
                        | "graveyards"
                        | "library"
                        | "libraries"
                        | "exile"
                        | "hand"
                        | "hands"
                )
            });
        if !continues {
            break;
        }
        let word = cursor.peek().expect("checked connector").to_owned();
        cursor.consume(&word)?;
    }
    cursor.enter("zone-complement.complete");
    Ok(CardZoneComplementNode { excluded, holder })
}

/// A zone list or, after `anywhere other than`, its complement.
pub(in crate::oracle::canonical) fn recognize_card_zone_set(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardZoneSetNode> {
    if zone_complement_starts(cursor) {
        return recognize_card_zone_complement(cursor).map(CardZoneSetNode::AllExcept);
    }
    recognize_card_zone_list(cursor).map(CardZoneSetNode::Listed)
}

#[cfg(test)]
#[path = "zone_list_tests.rs"]
mod tests;

/// One registered zone; leaves all list connectors to its caller.
pub(in crate::oracle::canonical) fn recognize_card_zone_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardZoneName> {
    let token = cursor
        .peek_token()
        .cloned()
        .ok_or_else(|| cursor.fail("a registered card zone"))?;
    let zone = match token.raw.to_ascii_lowercase().as_str() {
        "graveyard" | "graveyards" => CardZoneName::Graveyard,
        "library" | "libraries" => CardZoneName::Library,
        "exile" => CardZoneName::Exile,
        "hand" | "hands" => CardZoneName::Hand,
        "battlefield" => CardZoneName::Battlefield,
        _ => {
            return Err(cursor.fail("graveyard, library, exile or hand (singular or plural)"));
        }
    };
    cursor.require(
        token.token_type == "zoneWord"
            || (zone == CardZoneName::Exile && token.token_type == "actionWord"),
        "a lexically registered zone, not an unresolved word",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok(zone)
}
