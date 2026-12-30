use super::super::{ChildOutcome, MachineFailure, MachineResult, OracleTokenCursor};
use super::{
    EffectDurationNode, GrantedKeyword, ResourcePaymentNode, TargetListNode,
    recognize_controlled_object_set, recognize_target_list,
    recognize_trailing_or_supplied_duration,
};
use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};
use crate::oracle::characteristic_vocabulary::lookup_landwalk_word;

mod compiled_keyword;
mod landwalk;
mod printed_abilities;
mod quoted_ability;
mod reminder;

pub(in crate::oracle::canonical) use landwalk::{
    QualifiedLandwalkNode, qualified_landwalk_starts, recognize_qualified_landwalk,
};

use reminder::recognize_optional_keyword_reminder;

pub(in crate::oracle::canonical) use printed_abilities::PRINTED_ABILITIES_BELOW_RULE;

pub(in crate::oracle::canonical) use quoted_ability::{
    GRANTED_OBJECT_TYPE_LINE, QuotedAbilityNode, granting_source_name,
    quoted_ability_grantee_type_line, quoted_ability_starts, quoted_sentence_just_closed,
    recognize_quoted_ability, recognize_quoted_ability_list, recognize_quoted_single_item,
    with_quoted_ability_holder_name, with_source_as_quoted_ability_grantee,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TemporaryKeywordGrantObjectsNode {
    Targets(TargetListNode),
    ControlledSet(super::ObjectSetNode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TemporaryKeywordGrantNode<
    Subject = TemporaryKeywordGrantObjectsNode,
> {
    pub objects: Subject,
    pub keywords: Vec<GrantedKeyword>,
    /// Quoted abilities of the granted objects (CR 113.1), compiled recursively.
    pub abilities: Vec<QuotedAbilityNode>,
    pub duration: EffectDurationNode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum KeywordAtomNode {
    Parameterless(GrantedKeyword),
    Ward {
        cost: super::WardCostNode,
    },
    /// `protection from QUALITY …` (CR 702.16a), a parameterized atom.
    Protection {
        qualities: Vec<super::ProtectionQuality>,
    },
    /// A keyword parameterized by one mana cost (morph, dash, plot, warp).
    ManaCost(super::ManaCostKeywordNode),
    /// `nonbasic landwalk`, `snow swampwalk` (CR 702.14c): landwalk whose
    /// land is a typed predicate rather than one land subtype.
    Landwalk(QualifiedLandwalkNode),
    /// One complete rule granted to another object: a quoted ability, or a
    /// rule of a parameterized keyword compiled for the granted object
    /// (`toxic 1`, `bushido 2`). Produced only by a parent that grants
    /// abilities to another object.
    Quoted(QuotedAbilityNode),
}

/// Keywords and complete quoted abilities of one grant, each in Oracle order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct GrantedAbilityListNode {
    pub keywords: Vec<GrantedKeyword>,
    pub abilities: Vec<QuotedAbilityNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct KeywordListNode {
    pub keywords: Vec<KeywordAtomNode>,
}

pub(in crate::oracle::canonical) fn parameterless_keyword_from_oracle_word(
    raw: &str,
) -> Option<GrantedKeyword> {
    Some(match raw.to_ascii_lowercase().as_str() {
        "assist" => GrantedKeyword::Assist,
        "banding" => GrantedKeyword::Banding,
        "cascade" => GrantedKeyword::Cascade,
        "changeling" => GrantedKeyword::Changeling,
        "cipher" => GrantedKeyword::Cipher,
        "convoke" => GrantedKeyword::Convoke,
        "deathtouch" => GrantedKeyword::Deathtouch,
        "defender" => GrantedKeyword::Defender,
        "delve" => GrantedKeyword::Delve,
        "devoid" => GrantedKeyword::Devoid,
        "exalted" => GrantedKeyword::Exalted,
        "fear" => GrantedKeyword::Fear,
        "flanking" => GrantedKeyword::Flanking,
        "flash" => GrantedKeyword::Flash,
        "flying" => GrantedKeyword::Flying,
        "fuse" => GrantedKeyword::Fuse,
        "haste" => GrantedKeyword::Haste,
        "hexproof" => GrantedKeyword::Hexproof,
        "horsemanship" => GrantedKeyword::Horsemanship,
        "improvise" => GrantedKeyword::Improvise,
        "indestructible" => GrantedKeyword::Indestructible,
        "infect" => GrantedKeyword::Infect,
        "intimidate" => GrantedKeyword::Intimidate,
        "lifelink" => GrantedKeyword::Lifelink,
        "menace" => GrantedKeyword::Menace,
        "myriad" => GrantedKeyword::Myriad,
        "persist" => GrantedKeyword::Persist,
        "prowess" => GrantedKeyword::Prowess,
        "reach" => GrantedKeyword::Reach,
        "shadow" => GrantedKeyword::Shadow,
        "shroud" => GrantedKeyword::Shroud,
        "skulk" => GrantedKeyword::Skulk,
        "storm" => GrantedKeyword::Storm,
        "sunburst" => GrantedKeyword::Sunburst,
        "trample" => GrantedKeyword::Trample,
        "undying" => GrantedKeyword::Undying,
        "vigilance" => GrantedKeyword::Vigilance,
        "wither" => GrantedKeyword::Wither,
        // CR 702.14a: `[type]walk` with a land subtype from the shared vocabulary.
        other => GrantedKeyword::Landwalk(lookup_landwalk_word(other)?),
    })
}

pub(in crate::oracle::canonical) fn recognize_parameterless_keyword(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<GrantedKeyword> {
    cursor.enter("keyword-list.item");
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a supported parameterless keyword"))?;
    let normalized = raw.to_ascii_lowercase();
    let keyword = if normalized == "double" {
        cursor.consume_phrase(&["double", "strike"])?;
        GrantedKeyword::DoubleStrike
    } else if normalized == "first" {
        cursor.consume_phrase(&["first", "strike"])?;
        GrantedKeyword::FirstStrike
    } else if normalized == "umbra" {
        cursor.consume_phrase(&["umbra", "armor"])?;
        GrantedKeyword::UmbraArmor
    } else if normalized == "split" {
        cursor.consume_phrase(&["split", "second"])?;
        GrantedKeyword::SplitSecond
    } else {
        let keyword = parameterless_keyword_from_oracle_word(raw)
            .ok_or_else(|| cursor.fail("a supported parameterless keyword"))?;
        cursor.advance_to(cursor.position() + 1)?;
        keyword
    };
    Ok(keyword)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeywordResourceCommitment {
    None,
    Failed,
}

pub(in crate::oracle::canonical) enum KeywordListRecognition {
    Parsed(KeywordListNode),
    FailedParameterizedResource(MachineFailure),
    Failed(MachineFailure),
}

/// `Ward {N}` or `Ward—COST` (CR 702.21a). The dash introduces the shared
/// imperative cost sequence the targeting player pays (`ward_cost`); every
/// mana or life part keeps the fixed runtime bounds of the printed mana form.
fn recognize_ward_resource_cost(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::WardCostNode> {
    cursor.enter("keyword.ward.keyword");
    cursor.consume("ward")?;
    cursor.enter("keyword.ward.cost");
    let cost = if cursor.peek() == Some("—") {
        cursor.consume("—")?;
        let cost = super::recognize_ward_cost_sequence(cursor, super::ActingSubject::CONTROLLER)?;
        // `Ward—[cost].` is a sentence: its period precedes the reminder.
        if cursor.peek() == Some(".") && cursor.peek_ahead(1) == Some("(") {
            cursor.consume(".")?;
        }
        cost
    } else {
        cursor.require(
            cursor
                .peek_token()
                .is_some_and(|token| token.token_type == "manaSymbol"),
            "a mana cost for Ward",
        )?;
        super::WardCostNode::resource(super::recognize_resource_payment(cursor)?)
    };
    cursor.enter("keyword.ward.cost-supported");
    if let super::WardCostNode::Program(program) = &cost {
        require_ward_cost_bounds(cursor, program)?;
    }
    Ok(cost)
}

/// Every mana part is a fixed runtime mana value and every life part a
/// fixed amount fitting the runtime's life arithmetic.
fn require_ward_cost_bounds(
    cursor: &OracleTokenCursor<'_>,
    cost: &super::ResolutionCostNode,
) -> MachineResult<()> {
    use super::ResolutionCostNode as Cost;
    match cost {
        Cost::Sequence(parts) => parts
            .iter()
            .try_for_each(|part| require_ward_cost_bounds(cursor, part)),
        Cost::Payment(ResourcePaymentNode::Mana(mana)) => require_ward_mana_bounds(cursor, mana),
        // Each written mana part of a scaled cost is bounded like a plain
        // mana payment; the count is read when the cost is paid.
        Cost::ScaledMana { base, per, .. } => {
            if let Some(base) = base {
                require_ward_mana_bounds(cursor, base)?;
            }
            require_ward_mana_bounds(cursor, per)
        }
        Cost::Payment(ResourcePaymentNode::Life(life)) => cursor.require(
            life.fixed_amount()
                .is_some_and(|amount| (0..=i64::from(i32::MAX)).contains(&amount)),
            "a fixed nonnegative life amount fitting i32 for Ward",
        ),
        Cost::Payment(ResourcePaymentNode::PlayerCounters(_)) => {
            Err(cursor.fail("a mana or life Ward payment"))
        }
        // No mana or life amount to bound: the part's own grammar fixed it.
        Cost::Sacrifice { .. }
        | Cost::SacrificeSource
        | Cost::ReturnToHand { .. }
        | Cost::ExilePermanent { .. }
        | Cost::DiscardCard { .. }
        | Cost::DiscardHand
        | Cost::Blight { .. }
        | Cost::TapObjects(_)
        | Cost::ChosenObjects(_)
        | Cost::RemoveSourceCounters { .. }
        | Cost::ExileCard { .. }
        | Cost::KeywordAction(_)
        | Cost::Mill { .. }
        | Cost::ExileGraveyardTop { .. }
        | Cost::PutGraveyardCardsInLibrary { .. } => Ok(()),
    }
}

fn require_ward_mana_bounds(
    cursor: &OracleTokenCursor<'_>,
    mana: &super::ManaCostNode,
) -> MachineResult<()> {
    if let Err(error) = mana.fixed_runtime_mana_value() {
        let expected = match error {
            super::FixedRuntimeManaCostError::Variable => {
                "a fixed Ward mana cost without an unbound casting variable"
            }
            super::FixedRuntimeManaCostError::UnsupportedSymbol => {
                "supported whole-mana symbols in a Ward cost"
            }
            super::FixedRuntimeManaCostError::AmountOutOfRange => {
                "a complete Ward mana value fitting a nonnegative i32"
            }
        };
        return Err(cursor.fail(expected));
    }
    Ok(())
}

/// One list item. In a grant context (`quoted_type_line`), a parameterized
/// keyword compiles to the rules it grants, so one item may stand for several
/// granted rules (a template keyword's definition).
///
/// `preceding` are the atoms of the same list already read: a reminder after
/// this atom may explain the whole list read so far (`Flying, first strike
/// (...)`).
fn recognize_keyword_atoms(
    cursor: &mut OracleTokenCursor<'_>,
    allow_parameterized: bool,
    quoted_type_line: Option<&str>,
    resource_commitment: &mut KeywordResourceCommitment,
    preceding: &[KeywordAtomNode],
) -> MachineResult<Vec<KeywordAtomNode>> {
    if quoted_type_line.is_some() && printed_abilities::printed_abilities_below_starts(cursor) {
        // The abilities printed below this one on the card (CR 702.165a):
        // a symbolic item the card composition resolves.
        let node = printed_abilities::recognize_printed_abilities_below(cursor)
            .inspect_err(|_| *resource_commitment = KeywordResourceCommitment::Failed)?;
        return Ok(vec![KeywordAtomNode::Quoted(node)]);
    }
    if let Some(type_line) = quoted_type_line
        && let Some(head) = compiled_keyword::compiled_keyword_head(cursor)
    {
        // The lexeme followed by its parameter commits the granted keyword.
        let rules = compiled_keyword::recognize_compiled_keyword(cursor, head, type_line)
            .inspect_err(|_| *resource_commitment = KeywordResourceCommitment::Failed)?;
        return Ok(rules.into_iter().map(KeywordAtomNode::Quoted).collect());
    }
    if let Some(type_line) = quoted_type_line
        && !typed_atom_reader_claims(cursor, allow_parameterized)
        && let Some(head) = compiled_keyword::catalog_keyword_head(cursor)
    {
        // Any other CR 702 keyword ability (`equip {1}`, `rampage 2`): its
        // printed keyword line is the item, compiled for the granted object.
        let rules = compiled_keyword::recognize_compiled_keyword(cursor, head, type_line)
            .inspect_err(|_| *resource_commitment = KeywordResourceCommitment::Failed)?;
        return Ok(rules.into_iter().map(KeywordAtomNode::Quoted).collect());
    }
    recognize_keyword_atom(
        cursor,
        allow_parameterized,
        quoted_type_line,
        resource_commitment,
        preceding,
    )
    .map(|atom| vec![atom])
}

/// Whether a typed reader of [`recognize_keyword_atom`] owns the item at
/// the cursor: a quote, Ward, a mana-cost keyword, protection, a qualified
/// landwalk or a parameterless keyword. Lookahead only.
fn typed_atom_reader_claims(cursor: &OracleTokenCursor<'_>, allow_parameterized: bool) -> bool {
    quoted_ability_starts(cursor)
        || (allow_parameterized
            && (cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("ward"))
                || super::mana_cost_keyword_starts(cursor)
                || super::protection_starts(cursor)
                || qualified_landwalk_starts(cursor)))
        || recognize_parameterless_keyword(&mut cursor.clone()).is_ok()
}

fn recognize_keyword_atom(
    cursor: &mut OracleTokenCursor<'_>,
    allow_parameterized: bool,
    quoted_type_line: Option<&str>,
    resource_commitment: &mut KeywordResourceCommitment,
    preceding: &[KeywordAtomNode],
) -> MachineResult<KeywordAtomNode> {
    if let Some(type_line) = quoted_type_line
        && quoted_ability_starts(cursor)
    {
        // A quote that holds one keyword grants that keyword (CR 702.21a
        // ward, CR 113.1): it shares the unquoted atom's grant instead of
        // being compiled as an opaque granted ability.
        match recognize_quoted_single_item(cursor, |trial| {
            let mut commitment = KeywordResourceCommitment::None;
            match recognize_keyword_atom(trial, allow_parameterized, None, &mut commitment, &[]) {
                Ok(atom) => ChildOutcome::Matched(atom),
                Err(failure) if matches!(commitment, KeywordResourceCommitment::Failed) => {
                    ChildOutcome::Committed(failure)
                }
                Err(failure) => ChildOutcome::NoMatch(failure),
            }
        }) {
            ChildOutcome::Matched(atom) => return Ok(atom),
            // A parameterized keyword head committed inside the quote: its
            // diagnostic is the quote's, not the opaque-ability fallback's.
            ChildOutcome::Committed(failure) => {
                *resource_commitment = KeywordResourceCommitment::Failed;
                return Err(failure);
            }
            ChildOutcome::NoMatch(_) => {}
        }
        return recognize_quoted_ability(cursor, type_line).map(KeywordAtomNode::Quoted);
    }
    if allow_parameterized
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("ward"))
    {
        let cost = match recognize_ward_resource_cost(cursor) {
            Ok(cost) => cost,
            Err(failure) => {
                *resource_commitment = KeywordResourceCommitment::Failed;
                return Err(failure);
            }
        };
        let atom = KeywordAtomNode::Ward { cost };
        recognize_optional_keyword_reminder(cursor, &atom, preceding)?;
        return Ok(atom);
    }
    if allow_parameterized && super::mana_cost_keyword_starts(cursor) {
        // A keyword name followed by its mana cost commits the atom.
        let node = super::recognize_mana_cost_keyword(cursor).inspect_err(|_| {
            *resource_commitment = KeywordResourceCommitment::Failed;
        })?;
        return Ok(KeywordAtomNode::ManaCost(node));
    }
    if allow_parameterized && super::protection_starts(cursor) {
        // `protection from` commits this parameterized atom (CR 702.16a).
        let qualities = super::recognize_protection_keyword(cursor).inspect_err(|_| {
            *resource_commitment = KeywordResourceCommitment::Failed;
        })?;
        let atom = KeywordAtomNode::Protection { qualities };
        recognize_optional_keyword_reminder(cursor, &atom, preceding)?;
        return Ok(atom);
    }
    if allow_parameterized && qualified_landwalk_starts(cursor) {
        // The land characteristics before the walk word commit the atom.
        let node = recognize_qualified_landwalk(cursor).inspect_err(|_| {
            *resource_commitment = KeywordResourceCommitment::Failed;
        })?;
        let atom = KeywordAtomNode::Landwalk(node);
        recognize_optional_keyword_reminder(cursor, &atom, preceding)?;
        return Ok(atom);
    }
    if allow_parameterized && quoted_type_line.is_some() && super::hexproof_from_starts(cursor) {
        // `hexproof from QUALITIES` (CR 702.11d): the granted object gets
        // the keyword rule a printed `hexproof from` line lowers to.
        let qualities = super::recognize_hexproof_from_qualities(cursor).inspect_err(|_| {
            *resource_commitment = KeywordResourceCommitment::Failed;
        })?;
        return Ok(KeywordAtomNode::Quoted(granted_keyword_rule(
            serde_json::json!({
                "kind": "hexproofFrom",
                "from": super::lower_protection_qualities(&qualities),
            }),
        )));
    }
    let atom = KeywordAtomNode::Parameterless(recognize_parameterless_keyword(cursor)?);
    recognize_optional_keyword_reminder(cursor, &atom, preceding)?;
    Ok(atom)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeywordListState {
    Item,
    SeparatorOrComplete,
    Complete,
}

fn recognize_keyword_atom_list(
    cursor: &mut OracleTokenCursor<'_>,
    allow_parameterized: bool,
) -> MachineResult<KeywordListNode> {
    recognize_keyword_atom_list_with_commitment(
        cursor,
        allow_parameterized,
        &mut KeywordResourceCommitment::None,
    )
}

fn recognize_keyword_atom_list_with_commitment(
    cursor: &mut OracleTokenCursor<'_>,
    allow_parameterized: bool,
    resource_commitment: &mut KeywordResourceCommitment,
) -> MachineResult<KeywordListNode> {
    recognize_keyword_atom_list_in_context(
        cursor,
        allow_parameterized,
        None,
        resource_commitment,
        false,
    )
}

fn recognize_keyword_atom_list_in_context(
    cursor: &mut OracleTokenCursor<'_>,
    allow_parameterized: bool,
    quoted_type_line: Option<&str>,
    resource_commitment: &mut KeywordResourceCommitment,
    effect_owns_connector: bool,
) -> MachineResult<KeywordListNode> {
    recognize_keyword_atom_list_with_choice(
        cursor,
        allow_parameterized,
        quoted_type_line,
        resource_commitment,
        effect_owns_connector,
        false,
    )
}

/// The same list; `allow_choice` admits one `your choice of K, K, or K`
/// atom (CR 608.2d), which only a resolving grant's parent can lower.
fn recognize_keyword_atom_list_with_choice(
    cursor: &mut OracleTokenCursor<'_>,
    allow_parameterized: bool,
    quoted_type_line: Option<&str>,
    resource_commitment: &mut KeywordResourceCommitment,
    effect_owns_connector: bool,
    allow_choice: bool,
) -> MachineResult<KeywordListNode> {
    let mut state = KeywordListState::Item;
    let mut keywords = Vec::new();
    loop {
        state = match state {
            KeywordListState::Item if allow_choice && keyword_choice_starts(cursor) => {
                let options = recognize_keyword_choice(cursor)?;
                keywords.push(KeywordAtomNode::Quoted(keyword_choice_node(&options)));
                KeywordListState::SeparatorOrComplete
            }
            KeywordListState::Item => {
                let atoms = recognize_keyword_atoms(
                    cursor,
                    allow_parameterized,
                    quoted_type_line,
                    resource_commitment,
                    &keywords,
                )?;
                keywords.extend(atoms);
                KeywordListState::SeparatorOrComplete
            }
            KeywordListState::SeparatorOrComplete => {
                cursor.enter("keyword-list.separator-or-complete");
                if effect_owns_connector
                    && (cursor.peek() == Some(",")
                        || cursor
                            .peek()
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("and")))
                {
                    let mut trial = cursor.clone();
                    if trial.peek() == Some(",") {
                        trial.consume(",")?;
                    }
                    if trial
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                    {
                        trial.consume("and")?;
                    }
                    // A quoted ability after the separator is an item of
                    // this list (CR 113.1): its own failure is the list's,
                    // never a connector handed back to the parent effect.
                    let quoted_item = quoted_type_line.is_some() && quoted_ability_starts(&trial);
                    if !quoted_item
                        && recognize_keyword_atoms(
                            &mut trial,
                            allow_parameterized,
                            quoted_type_line,
                            &mut KeywordResourceCommitment::None,
                            &keywords,
                        )
                        .is_err()
                    {
                        state = KeywordListState::Complete;
                        continue;
                    }
                }
                // A printed keyword line may join its keywords with
                // semicolons (`Flying; fear`, CR 702.1). A semicolon is a
                // list separator only when another keyword atom follows it;
                // otherwise it belongs to the enclosing text.
                if cursor.peek() == Some(";") && {
                    let mut trial = cursor.clone();
                    trial.consume(";").is_ok()
                        && recognize_keyword_atoms(
                            &mut trial,
                            allow_parameterized,
                            quoted_type_line,
                            &mut KeywordResourceCommitment::None,
                            &keywords,
                        )
                        .is_ok()
                } {
                    cursor.consume(";")?;
                    KeywordListState::Item
                } else if cursor.peek().is_some_and(|raw| raw == ",") {
                    cursor.consume(",")?;
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                    {
                        cursor.consume("and")?;
                    }
                    KeywordListState::Item
                } else if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                {
                    cursor.consume("and")?;
                    KeywordListState::Item
                } else {
                    KeywordListState::Complete
                }
            }
            KeywordListState::Complete => {
                cursor.enter("keyword-list.complete");
                cursor.require(!keywords.is_empty(), "one or more keyword atoms")?;
                return Ok(KeywordListNode { keywords });
            }
        };
    }
}

pub(in crate::oracle::canonical) fn recognize_keyword_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<GrantedKeyword>> {
    let list = recognize_keyword_atom_list(cursor, false)?;
    list.keywords
        .into_iter()
        .map(|keyword| match keyword {
            KeywordAtomNode::Parameterless(keyword) => Ok(keyword),
            KeywordAtomNode::Ward { .. }
            | KeywordAtomNode::Protection { .. }
            | KeywordAtomNode::ManaCost(_)
            | KeywordAtomNode::Landwalk(_)
            | KeywordAtomNode::Quoted(_) => {
                Err(cursor.fail("a parameterless keyword in a granted-keyword list"))
            }
        })
        .collect()
}

/// The effect-owned parameterless keyword list a `lose(s) KEYWORDS` frame
/// removes (CR 613.1f): a trailing `and`/`,` that does not introduce another
/// keyword belongs to the parent effect.
pub(in crate::oracle::canonical) fn recognize_effect_owned_keyword_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<GrantedKeyword>> {
    recognize_keyword_atom_list_in_context(
        cursor,
        false,
        None,
        &mut KeywordResourceCommitment::None,
        true,
    )?
    .keywords
    .into_iter()
    .map(|atom| match atom {
        KeywordAtomNode::Parameterless(keyword) => Ok(keyword),
        KeywordAtomNode::Ward { .. }
        | KeywordAtomNode::Protection { .. }
        | KeywordAtomNode::ManaCost(_)
        | KeywordAtomNode::Landwalk(_)
        | KeywordAtomNode::Quoted(_) => Err(cursor.fail("a parameterless lost keyword")),
    })
    .collect()
}

pub(in crate::oracle::canonical) fn recognize_standalone_keyword_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<KeywordListNode> {
    recognize_keyword_atom_list(cursor, true)
}

/// Keywords and complete quoted abilities granted to another object
/// (CR 113.1). A parameterized keyword carries its whole payload: Ward's
/// cost, protection's qualities, or a count/template keyword's compiled rules
/// become complete keyword rules of the granted object.
///
/// A resolving grant (`gains KEYWORDS until end of turn`) may also offer one
/// `your choice of K, K, or K` atom: it is carried as a [`KEYWORD_CHOICE_RULE`]
/// node that only the resolving keyword-grant lowering accepts; every other
/// consumer of quoted rules refuses that kind explicitly.
pub(in crate::oracle::canonical) fn recognize_granted_ability_list(
    cursor: &mut OracleTokenCursor<'_>,
    granted_type_line: &str,
) -> MachineResult<GrantedAbilityListNode> {
    let list = recognize_keyword_atom_list_with_choice(
        cursor,
        true,
        Some(granted_type_line),
        &mut KeywordResourceCommitment::None,
        false,
        true,
    )?;
    split_granted_atoms(cursor, list)
}

/// The kind of the node a `your choice of` atom is carried as inside a
/// granted list (CR 608.2d): `{"kind": KEYWORD_CHOICE_RULE, "options": [..]}`.
/// It is not a rule of the granted object; the resolving lowering turns it
/// into a `chooseOption` decision and one `grantKeyword` reading it.
pub(in crate::oracle::canonical) const KEYWORD_CHOICE_RULE: &str = "keywordChoice";

fn keyword_choice_node(options: &[GrantedKeyword]) -> QuotedAbilityNode {
    QuotedAbilityNode {
        rule: serde_json::json!({
            "kind": KEYWORD_CHOICE_RULE,
            "options": options
                .iter()
                .map(|keyword| keyword.canonical_name())
                .collect::<Vec<_>>(),
        }),
    }
}

fn keyword_choice_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["your", "choice", "of"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// `your choice of K ("," K)* [","] "or" K` (CR 608.2d): two or more
/// distinct parameterless keywords, one of which the controller chooses as
/// the grant resolves. Any other item (`a +1/+1 counter`, `protection from
/// red`) fails here: the choice is committed once `your choice of` is read.
fn recognize_keyword_choice(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<GrantedKeyword>> {
    cursor.enter("keyword-choice.introducer");
    cursor.consume_phrase(&["your", "choice", "of"])?;
    let mut options = Vec::new();
    loop {
        cursor.enter("keyword-choice.option");
        let keyword = recognize_parameterless_keyword(cursor)?;
        cursor.require(!options.contains(&keyword), "distinct keyword options")?;
        options.push(keyword);
        cursor.enter("keyword-choice.separator");
        let comma = cursor.peek() == Some(",");
        if comma {
            cursor.consume(",")?;
        }
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        {
            cursor.consume("or")?;
            cursor.enter("keyword-choice.last-option");
            let keyword = recognize_parameterless_keyword(cursor)?;
            cursor.require(!options.contains(&keyword), "distinct keyword options")?;
            options.push(keyword);
            break;
        }
        // `K, K, or K`: a comma continues the list; anything else must be
        // the `or` before the last option.
        cursor.require(comma, "`or` before the last keyword option")?;
    }
    cursor.enter("keyword-choice.complete");
    Ok(options)
}

/// The keyword rule a granted Ward or protection atom adds to the object
/// that gains it: the same `keywordAbility` a printed keyword line lowers to.
fn granted_keyword_rule(ability: serde_json::Value) -> QuotedAbilityNode {
    QuotedAbilityNode {
        rule: serde_json::json!({
            "kind": "keywordAbility",
            "source": super::super::self_ref(),
            "ability": ability,
        }),
    }
}

fn split_granted_atoms(
    cursor: &OracleTokenCursor<'_>,
    list: KeywordListNode,
) -> MachineResult<GrantedAbilityListNode> {
    let mut granted = GrantedAbilityListNode {
        keywords: Vec::new(),
        abilities: Vec::new(),
    };
    for atom in list.keywords {
        match atom {
            KeywordAtomNode::Parameterless(GrantedKeyword::Delve) => {
                return Err(cursor.fail(
                    "a keyword another object can gain (delve is read from the spell itself)",
                ));
            }
            KeywordAtomNode::Parameterless(keyword) => granted.keywords.push(keyword),
            KeywordAtomNode::Quoted(ability) => granted.abilities.push(ability),
            KeywordAtomNode::Ward { cost } => {
                granted
                    .abilities
                    .push(granted_keyword_rule(serde_json::json!({
                        "kind": "ward",
                        "cost": super::super::lower_ward_cost(cursor, &cost)?,
                    })))
            }
            KeywordAtomNode::Protection { qualities } => {
                granted
                    .abilities
                    .push(granted_keyword_rule(serde_json::json!({
                        "kind": "protection",
                        "from": super::lower_protection_qualities(&qualities),
                    })))
            }
            KeywordAtomNode::Landwalk(node) => {
                granted.abilities.push(granted_keyword_rule(node.ability()))
            }
            KeywordAtomNode::ManaCost(_) => {
                return Err(cursor.fail(
                    "a keyword another object can gain (a mana-cost keyword is read from the card itself)",
                ));
            }
        }
    }
    Ok(granted)
}

/// The effect-owned form of [`recognize_granted_ability_list`]: a trailing
/// `and`/`,` that does not introduce another atom belongs to the parent effect.
pub(in crate::oracle::canonical) fn recognize_effect_owned_granted_ability_list(
    cursor: &mut OracleTokenCursor<'_>,
    granted_type_line: &str,
) -> MachineResult<GrantedAbilityListNode> {
    let list = recognize_keyword_atom_list_in_context(
        cursor,
        true,
        Some(granted_type_line),
        &mut KeywordResourceCommitment::None,
        true,
    )?;
    split_granted_atoms(cursor, list)
}

/// The cursor after an effect-owned granted list starting `offset` tokens
/// ahead (`gains flying and loses trample`: the list `flying` ends before
/// `and loses`). The list leaves the connector and the verb unread for the
/// caller's own predicate coordination. Lookahead on a trial cursor only.
pub(in crate::oracle::canonical) fn after_effect_owned_granted_list<'tokens>(
    cursor: &OracleTokenCursor<'tokens>,
    offset: usize,
) -> Option<OracleTokenCursor<'tokens>> {
    let mut trial = cursor.clone();
    trial.advance_to(trial.position() + offset).ok()?;
    recognize_effect_owned_granted_ability_list(&mut trial, GRANTED_OBJECT_TYPE_LINE).ok()?;
    Some(trial)
}

/// The same granted list when the parent owns a following `, and VERB`
/// connector: a separator not followed by another keyword atom ends the list.
pub(in crate::oracle::canonical) fn recognize_granted_list_before_connector(
    cursor: &mut OracleTokenCursor<'_>,
    granted_type_line: &str,
) -> MachineResult<KeywordListNode> {
    recognize_keyword_atom_list_in_context(
        cursor,
        true,
        Some(granted_type_line),
        &mut KeywordResourceCommitment::None,
        true,
    )
}

/// Whether the stative grant `has|have KEYWORDS|"ABILITY" WINDOW` starts at
/// `offset` (the verb): the granted list reads and a written window
/// (`until`, `for as long as`) follows it (CR 611.2b). Without a window the
/// stative `has` is no resolving grant and this claims nothing. Lookahead
/// only, on a trial cursor.
pub(in crate::oracle::canonical) fn stative_grant_window_follows(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    let mut trial = cursor.clone();
    trial.advance_to(trial.position() + offset).is_ok()
        && trial.peek().is_some_and(|raw| {
            is_verb_form(raw, VerbLemma::Have, VerbForm::Base)
                || is_verb_form(raw, VerbLemma::Have, VerbForm::ThirdPersonSingular)
        })
        && trial.advance_to(trial.position() + 1).is_ok()
        && recognize_granted_ability_list(&mut trial, GRANTED_OBJECT_TYPE_LINE).is_ok()
        && super::effect_duration_starts(&trial)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TemporaryKeywordGrantState {
    Objects,
    OptionalAlso,
    Action,
    Keywords,
    Duration,
    Terminator,
    Complete,
}

/// Recognizes one temporary keyword grant clause without requiring end of
/// input. Modal and sequence parents can therefore retain ownership of the
/// following bullet or effect boundary while reusing the same selector,
/// keyword-list, and duration children.
pub(in crate::oracle::canonical) fn recognize_temporary_keyword_grant_clause(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<TemporaryKeywordGrantNode> {
    recognize_temporary_keyword_grant_subject(
        cursor,
        |cursor| {
            Ok(
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("target"))
                {
                    TemporaryKeywordGrantObjectsNode::Targets(recognize_target_list(cursor)?)
                } else {
                    TemporaryKeywordGrantObjectsNode::ControlledSet(
                        recognize_controlled_object_set(cursor)?,
                    )
                },
            )
        },
        true,
        None,
    )
}

/// Subject and action payload remain separate child contracts.
pub(in crate::oracle::canonical) fn recognize_temporary_keyword_grant_subject<'tokens, Subject>(
    cursor: &mut OracleTokenCursor<'tokens>,
    mut subject: impl FnMut(&mut OracleTokenCursor<'tokens>) -> MachineResult<Subject>,
    own_period: bool,
    preposed_duration: Option<&EffectDurationNode>,
) -> MachineResult<TemporaryKeywordGrantNode<Subject>> {
    let mut state = TemporaryKeywordGrantState::Objects;
    let mut objects = None;
    let mut keywords = None;
    let mut abilities = Vec::new();
    let mut duration = None;
    let mut stative = false;
    loop {
        state = match state {
            TemporaryKeywordGrantState::Objects => {
                cursor.enter("effect.keyword-grant.objects");
                objects = Some(subject(cursor)?);
                TemporaryKeywordGrantState::OptionalAlso
            }
            TemporaryKeywordGrantState::OptionalAlso => {
                cursor.enter("effect.keyword-grant.optional-also");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("also"))
                {
                    cursor.consume("also")?;
                }
                TemporaryKeywordGrantState::Action
            }
            TemporaryKeywordGrantState::Action => {
                cursor.enter("effect.keyword-grant.action");
                // Within a stated window (`For as long as STATE, it has
                // "..."`, `has trample for as long as ...`, CR 611.2b) the
                // stative `has|have` states the grant; the window is
                // required below.
                if cursor.peek().is_some_and(|raw| {
                    is_verb_form(raw, VerbLemma::Have, VerbForm::Base)
                        || is_verb_form(raw, VerbLemma::Have, VerbForm::ThirdPersonSingular)
                }) {
                    cursor.advance_to(cursor.position() + 1)?;
                    stative = true;
                } else {
                    let action = cursor.consume_type("actionWord")?;
                    cursor.require(
                        is_verb_form(&action.raw, VerbLemma::Gain, VerbForm::Base)
                            || is_verb_form(
                                &action.raw,
                                VerbLemma::Gain,
                                VerbForm::ThirdPersonSingular,
                            ),
                        "`gain` or `gains`",
                    )?;
                }
                TemporaryKeywordGrantState::Keywords
            }
            TemporaryKeywordGrantState::Keywords => {
                cursor.enter("effect.keyword-grant.keywords");
                let list = recognize_granted_ability_list(cursor, GRANTED_OBJECT_TYPE_LINE)?;
                keywords = Some(list.keywords);
                abilities = list.abilities;
                TemporaryKeywordGrantState::Duration
            }
            TemporaryKeywordGrantState::Duration => {
                cursor.enter("effect.keyword-grant.duration");
                // `It gains haste and "When this token dies, draw a card."
                // Sacrifice it ...`: the quoted ability's own period closed
                // the sentence without a duration (CR 611.2a).
                let closed_by_quote = preposed_duration.is_none()
                    && !abilities.is_empty()
                    && quoted_sentence_just_closed(cursor)
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.starts_with(|first: char| first.is_uppercase()));
                let stated = if closed_by_quote {
                    EffectDurationNode::Indefinite
                } else {
                    recognize_trailing_or_supplied_duration(cursor, preposed_duration)?
                };
                cursor.require(
                    !stative || stated != EffectDurationNode::Indefinite,
                    "a stated window for the stative grant `has` (`for as long as`, `until`)",
                )?;
                duration = Some(stated);
                TemporaryKeywordGrantState::Terminator
            }
            TemporaryKeywordGrantState::Terminator => {
                cursor.enter("effect.keyword-grant.terminator");
                if own_period && !quoted_sentence_just_closed(cursor) {
                    cursor.consume(".")?;
                }
                TemporaryKeywordGrantState::Complete
            }
            TemporaryKeywordGrantState::Complete => {
                cursor.enter("effect.keyword-grant.complete");
                return Ok(TemporaryKeywordGrantNode {
                    objects: cursor.require_value(objects, "keyword-grant recipients")?,
                    keywords: cursor.require_value(keywords, "one or more keyword atoms")?,
                    abilities,
                    duration: cursor.require_value(duration, "an effect duration")?,
                });
            }
        };
    }
}

/// Shared reminder attachment for parents that own a bound object collection.
/// The parent owns its terminator; the reminder child owns both parentheses.
pub(in crate::oracle::canonical) fn recognize_keyword_reminder_annotation(
    cursor: &mut OracleTokenCursor<'_>,
    keywords: &[GrantedKeyword],
    objects: &super::ObjectPredicate,
) -> MachineResult<()> {
    reminder::recognize_collection_keyword_annotation(cursor, keywords, objects)
}

/// A reminder of one keyword an effect grants (or gives the tokens it
/// creates), about the granted objects: `(It can't be blocked ...)`,
/// `(Attacking doesn't cause them to tap.)`, `(A creature with fear ...)`.
/// The reminder child owns both parentheses.
pub(in crate::oracle::canonical) fn recognize_granted_keyword_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    keywords: &[GrantedKeyword],
    plural: bool,
) -> MachineResult<()> {
    reminder::recognize_granted_keyword_reminder(cursor, keywords, plural)
}

/// Parameterized atoms retain their own cost and bound-annotation context.
pub(in crate::oracle::canonical) fn recognize_keyword_atom_reminder_annotation(
    cursor: &mut OracleTokenCursor<'_>,
    keywords: &[KeywordAtomNode],
    objects: &super::ObjectPredicate,
) -> MachineResult<()> {
    reminder::recognize_collection_keyword_atom_annotation(cursor, keywords, objects)
}

#[cfg(test)]
#[path = "resource_payment_keyword_tests.rs"]
mod resource_payment_tests;

/// Resource commitment comes from the actual child outcome, never a failure
/// state's spelling or the number of tokens that child happened to consume.
pub(in crate::oracle::canonical) fn try_recognize_standalone_keyword_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> KeywordListRecognition {
    let mut commitment = KeywordResourceCommitment::None;
    match recognize_keyword_atom_list_with_commitment(cursor, true, &mut commitment) {
        Ok(list) => KeywordListRecognition::Parsed(list),
        Err(failure) => match commitment {
            KeywordResourceCommitment::Failed => {
                KeywordListRecognition::FailedParameterizedResource(failure)
            }
            KeywordResourceCommitment::None => KeywordListRecognition::Failed(failure),
        },
    }
}

#[cfg(test)]
#[path = "keyword_grant/quoted_ability_tests.rs"]
mod quoted_ability_tests;
