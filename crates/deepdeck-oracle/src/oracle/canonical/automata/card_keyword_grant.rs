//! `CARDS gain(s) KEYWORD [DURATION]` over cards outside the battlefield: a
//! keyword a card has in the zone it is in (CR 702.34a flashback). The
//! clause is the shared subject-verb frame: the cards are the shared card
//! operand (a declared card target, a named zone's cards, a bound card), the
//! verb is the lexicon's `gain` lemma, the keyword is a name from the shared
//! cost-keyword vocabulary (`KeywordAbilityName`), and the duration is the
//! shared effect duration or the sentence's preposed one.
//!
//! A cost keyword granted without its cost states the cost in a sentence of
//! its own (`The flashback cost is equal to its mana cost.`). That sentence
//! amends the grant of the sentence just closed through the sequence's
//! amendment frame (`recognize_granted_keyword_cost_amendment`); a grant
//! whose cost no sentence states is refused when it is lowered.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// The cost a granted cost keyword states (CR 702.34a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum GrantedKeywordCostNode {
    /// `equal to its|that card's mana cost`: each card's own mana cost
    /// (CR 202.1), read on the card that has the keyword.
    ManaCostOfCard,
}

/// A cost keyword granted to cards outside the battlefield. The cost is
/// `None` until the amendment sentence states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct GrantedCardKeywordNode {
    pub name: KeywordAbilityName,
    pub cost: Option<GrantedKeywordCostNode>,
}

/// `CARDS gain(s) KEYWORD [DURATION]`: the affected cards are fixed when the
/// effect resolves (CR 611.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardKeywordGrantNode {
    pub cards: CardOperandNode,
    pub keyword: GrantedCardKeywordNode,
    pub duration: EffectDurationNode,
}

/// The outcome of a card keyword grant attempt: the clause is claimed only
/// once the subject, the `gain` lemma and a cost-keyword name are read.
pub(in crate::oracle::canonical) enum CardKeywordGrantAttempt {
    NotClaimed,
    Recognized(CardKeywordGrantNode),
    FailedCommitted(super::super::MachineFailure),
}

/// The `gain` lemma at the cursor in either finite present agreement: a
/// singular (`target card gains`, `each card gains`) or plural (`cards
/// gain`) card subject. The lexicon reads the surface.
fn consume_gain(cursor: &mut OracleTokenCursor<'_>) -> bool {
    [VerbAgreement::ThirdPersonSingular, VerbAgreement::Base]
        .into_iter()
        .any(|agreement| {
            let mut trial = cursor.clone();
            if consume_lemma(&mut trial, VerbLemma::Gain, agreement).is_ok() {
                *cursor = trial;
                true
            } else {
                false
            }
        })
}

/// Reads `CARDS gain(s) KEYWORD [DURATION]` as one clause frame. The card
/// subject is read by the caller's shared card operand; the keyword cost
/// stays unstated for the amendment sentence. The closing period stays with
/// the sequence. `supplied_duration` is the sentence's preposed duration.
pub(in crate::oracle::canonical) fn try_recognize_card_keyword_grant(
    cursor: &mut OracleTokenCursor<'_>,
    supplied_duration: Option<&EffectDurationNode>,
    read_cards: impl FnOnce(&mut OracleTokenCursor<'_>) -> MachineResult<CardOperandNode>,
) -> CardKeywordGrantAttempt {
    let mut trial = cursor.clone();
    trial.enter("card-keyword-grant.cards");
    let Ok(cards) = read_cards(&mut trial) else {
        return CardKeywordGrantAttempt::NotClaimed;
    };
    trial.enter("card-keyword-grant.verb");
    if !consume_gain(&mut trial) {
        return CardKeywordGrantAttempt::NotClaimed;
    }
    trial.enter("card-keyword-grant.keyword");
    let Some(name) = trial.peek().and_then(KeywordAbilityName::from_oracle_word) else {
        return CardKeywordGrantAttempt::NotClaimed;
    };
    // Committed: the subject, the lemma and a cost-keyword name are read.
    match finish_card_keyword_grant(&mut trial, supplied_duration, cards, name) {
        Ok(node) => {
            *cursor = trial;
            CardKeywordGrantAttempt::Recognized(node)
        }
        Err(failure) => CardKeywordGrantAttempt::FailedCommitted(failure),
    }
}

fn finish_card_keyword_grant(
    cursor: &mut OracleTokenCursor<'_>,
    supplied_duration: Option<&EffectDurationNode>,
    cards: CardOperandNode,
    name: KeywordAbilityName,
) -> MachineResult<CardKeywordGrantNode> {
    let word = cursor
        .peek()
        .expect("a keyword name was peeked")
        .to_string();
    cursor.consume(&word)?;
    cursor.enter("card-keyword-grant.keyword.granted-runtime");
    // CR 702.34a: flashback is the cost keyword a card can be granted in
    // its zone with a runtime permission; another cost keyword (kicker,
    // cycling, awaken) granted to a card has no runtime yet.
    cursor.require(
        name == KeywordAbilityName::Flashback,
        "flashback, the cost keyword a card outside the battlefield can be granted",
    )?;
    cursor.enter("card-keyword-grant.cards.domain");
    let cards_supported = match &cards {
        CardOperandNode::Targets(targets) => targets.zone == CardZoneName::Graveyard,
        CardOperandNode::ZoneCollection(zone) => {
            zone.quantity.is_none()
                && zone.zone == CardZoneName::Graveyard
                && zone.additional_zones.is_empty()
        }
        CardOperandNode::Reference(_) => true,
        _ => false,
    };
    cursor.require(
        cards_supported,
        "declared graveyard card targets, every matching card of a graveyard, or a bound card",
    )?;
    cursor.enter("card-keyword-grant.duration");
    let duration = recognize_trailing_or_supplied_duration(cursor, supplied_duration)?;
    cursor.enter("card-keyword-grant.complete");
    Ok(CardKeywordGrantNode {
        cards,
        keyword: GrantedCardKeywordNode { name, cost: None },
        duration,
    })
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// True at `The KEYWORD cost is ...` opening a sentence: the subject of a
/// cost amendment, a cost-keyword name from the shared vocabulary.
pub(in crate::oracle::canonical) fn granted_keyword_cost_amendment_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "the")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| KeywordAbilityName::from_oracle_word(raw).is_some())
        && word_is(cursor, 2, "cost")
}

/// The width of `CARD gains suspend`, after an optional `if CARD doesn't
/// have suspend,`, closing its clause (CR 702.62b). Lookahead only.
fn suspend_grant_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let card_at = |offset: usize| {
        if word_is(cursor, offset, "it") {
            Some(offset + 1)
        } else {
            (word_is(cursor, offset, "that") && word_is(cursor, offset + 1, "card"))
                .then_some(offset + 2)
        }
    };
    let subject = if word_is(cursor, 0, "if") {
        let verb = card_at(1)?;
        if !(contraction_is(cursor, verb, "doesn", "t")
            && word_is(cursor, verb + 1, "have")
            && word_is(cursor, verb + 2, "suspend")
            && cursor.peek_ahead(verb + 3) == Some(","))
        {
            return None;
        }
        verb + 4
    } else {
        0
    };
    let verb = card_at(subject)?;
    let end = verb + 2;
    (word_is(cursor, verb, "gains")
        && word_is(cursor, verb + 1, "suspend")
        && cursor
            .peek_ahead(end)
            .is_none_or(|raw| matches!(raw, "." | "(")))
    .then_some(end)
}

/// `[If it doesn't have suspend,] it gains suspend` (CR 702.62b): the card
/// the preceding instruction exiled with time counters has suspend while it
/// stays that object. A card that already has suspend loses nothing by the
/// grant: either way its two exile abilities work once, so the condition
/// states no other branch. The lowering proves the exile and its counters.
pub(in crate::oracle::canonical) fn try_recognize_suspend_grant(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<CardKeywordGrantNode> {
    let width = suspend_grant_width(cursor)?;
    cursor.enter("card-keyword-grant.suspend");
    cursor.advance_to(cursor.position() + width).ok()?;
    Some(CardKeywordGrantNode {
        cards: CardOperandNode::Reference(CardCollectionReferenceNode::Selected),
        keyword: GrantedCardKeywordNode {
            name: KeywordAbilityName::Suspend,
            cost: None,
        },
        duration: EffectDurationNode::Indefinite,
    })
}

/// `exile that spell|the spell you cast with N time counters on it. If it
/// doesn't have suspend, it gains suspend.` (CR 702.62b) over the spell the
/// cast record binds: it leaves the stack for exile as a suspended card. The
/// two sentences are one action, because the exiled spell is a new object
/// (CR 400.7) only this procedure names. Returns the number of counters; any
/// other wording leaves the cursor untouched for the ordinary readers.
pub(in crate::oracle::canonical) fn try_recognize_event_spell_suspension(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<i64> {
    if !cursor
        .binding_environment()
        .is_some_and(|environment| environment.frame.event_spell)
        || !word_is(cursor, 0, "exile")
        || !word_is(cursor, 2, "spell")
    {
        return None;
    }
    let with = if word_is(cursor, 1, "that") {
        3
    } else if word_is(cursor, 1, "the") && word_is(cursor, 3, "you") && word_is(cursor, 4, "cast") {
        5
    } else {
        return None;
    };
    let count = cursor
        .peek_ahead(with + 1)
        .map(str::to_ascii_lowercase)
        .as_deref()
        .and_then(super::super::parse_number_word)
        .filter(|count| *count > 1)?;
    let closing = ["time", "counters", "on", "it", "."];
    if !word_is(cursor, with, "with")
        || !closing
            .iter()
            .enumerate()
            .all(|(index, word)| word_is(cursor, with + 2 + index, word))
    {
        return None;
    }
    let mut trial = cursor.clone();
    trial.enter("effect.exile.event-spell-suspension");
    trial
        .advance_to(trial.position() + with + 2 + closing.len())
        .ok()?;
    let width = suspend_grant_width(&trial)?;
    trial.advance_to(trial.position() + width).ok()?;
    *cursor = trial;
    Some(count)
}

/// The card keyword grant an amendment sentence amends: the last action of
/// the sentence just closed.
fn last_card_keyword_grant(
    effect: Option<&mut LocalEffectNode>,
) -> Option<&mut CardKeywordGrantNode> {
    match effect? {
        LocalEffectNode::CardAction(CardActionNode::GrantKeyword(grant)) => Some(grant),
        _ => None,
    }
}

/// `The KEYWORD cost is equal to its|that NOUN's mana cost.` as its own
/// sentence after a card keyword grant (CR 702.34a): the subject names the
/// keyword the preceding sentence granted without a cost; the possessive is
/// the anaphor of each granted card (a distributive singular, as in `each
/// card ... gains flashback`). The sentence terminator stays with the
/// enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_granted_keyword_cost_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("effect.granted-keyword-cost.antecedent");
    let grant = last_card_keyword_grant(antecedent).ok_or_else(|| {
        cursor.fail("a keyword grant in the preceding sentence to state the cost of")
    })?;
    cursor.require(
        grant.keyword.cost.is_none(),
        "a granted keyword whose cost no sentence has stated",
    )?;
    cursor.enter("effect.granted-keyword-cost.subject");
    cursor.consume("the")?;
    let named = cursor
        .peek()
        .and_then(KeywordAbilityName::from_oracle_word)
        .ok_or_else(|| cursor.fail("a cost keyword name"))?;
    cursor.require(
        named == grant.keyword.name,
        "the keyword the preceding sentence granted",
    )?;
    let word = cursor
        .peek()
        .expect("a keyword name was peeked")
        .to_string();
    cursor.consume(&word)?;
    cursor.consume("cost")?;
    cursor.enter("effect.granted-keyword-cost.copula");
    cursor.require(
        cursor.peek().and_then(copula_agreement) == Some(VerbAgreement::ThirdPersonSingular),
        "`is`, agreeing with the singular cost",
    )?;
    cursor.consume("is")?;
    cursor.enter("effect.granted-keyword-cost.value");
    cursor.consume_phrase(&["equal", "to"])?;
    cursor.enter("effect.granted-keyword-cost.possessor");
    if word_is(cursor, 0, "its") {
        cursor.consume("its")?;
    } else {
        cursor.consume("that")?;
        let possessive = cursor
            .peek()
            .filter(|raw| possessive_nominal(raw).is_some())
            .map(str::to_owned)
            .ok_or_else(|| cursor.fail("`its` or `that NOUN's`, the granted card"))?;
        cursor.consume(&possessive)?;
    }
    cursor.enter("effect.granted-keyword-cost.property");
    cursor.consume_phrase(&["mana", "cost"])?;
    grant.keyword.cost = Some(GrantedKeywordCostNode::ManaCostOfCard);
    Ok(())
}

// ---------------------------------------------------------------------------
// Keywords a card population has in its zone (`Each creature card in your
// hand has cycling {1}{U}.`, `Each nonland card in your graveyard has escape.
// The escape cost is equal to the card's mana cost plus exile three other
// cards from your graveyard.`).

/// A cost keyword a population is granted without a printed cost, whose
/// cost a sentence of its own states as each card's mana cost (CR 702.34a
/// flashback, 702.138a escape).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CardManaCostKeyword {
    Flashback,
    Escape,
}

impl CardManaCostKeyword {
    fn from_word(raw: &str) -> Option<Self> {
        Some(match raw.to_ascii_lowercase().as_str() {
            "flashback" => Self::Flashback,
            "escape" => Self::Escape,
            _ => return None,
        })
    }

    pub(in crate::oracle::canonical) const fn word(self) -> &'static str {
        match self {
            Self::Flashback => "flashback",
            Self::Escape => "escape",
        }
    }
}

/// The keyword a card population has (CR 702.1: a keyword may represent
/// several abilities).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PopulationKeywordNode {
    /// A keyword with its printed parameter (`cycling {1}{U}`, `unearth
    /// {2}{B}`, `flash`, `retrace`): its printed span is compiled by the
    /// ordinary ability pipeline as the abilities of the card that has it,
    /// exactly like a printed keyword line. `cost` keeps the raw tokens of the
    /// printed parameter, which a reminder restates.
    Compiled {
        lexeme: String,
        cost: Vec<String>,
        rules: Vec<serde_json::Value>,
    },
    /// A cost keyword whose cost the next sentence states as each card's
    /// own mana cost; `escape_exile` is escape's count of other cards exiled
    /// from the caster's graveyard. Complete once the amendment is read.
    CardManaCost {
        keyword: CardManaCostKeyword,
        stated: bool,
        escape_exile: Option<i64>,
    },
}

impl PopulationKeywordNode {
    fn lexeme(&self) -> &str {
        match self {
            Self::Compiled { lexeme, .. } => lexeme,
            Self::CardManaCost { keyword, .. } => keyword.word(),
        }
    }

    /// Whether the keyword still waits for the sentence stating its cost.
    pub(in crate::oracle::canonical) fn awaits_cost_amendment(&self) -> bool {
        matches!(self, Self::CardManaCost { stated: false, .. })
    }
}

/// The keyword after a population's `has|have`: a cost keyword closing its
/// sentence (its cost follows in an amendment), or a printed keyword span up
/// to the sentence end or its reminder, compiled by the ordinary pipeline as
/// one keyword line of a card of `granted_type_line`. A span the pipeline
/// does not compile canonically fails here with the inner diagnostic.
pub(in crate::oracle::canonical) fn recognize_population_keyword(
    cursor: &mut OracleTokenCursor<'_>,
    granted_type_line: &str,
) -> MachineResult<PopulationKeywordNode> {
    cursor.enter("card-population.keyword");
    if let Some(keyword) = cursor.peek().and_then(CardManaCostKeyword::from_word)
        && cursor.peek_ahead(1) == Some(".")
    {
        cursor.consume(keyword.word())?;
        return Ok(PopulationKeywordNode::CardManaCost {
            keyword,
            stated: false,
            escape_exile: None,
        });
    }
    let start = cursor.position();
    let remaining = cursor.token_slice(start, usize::MAX);
    let length = remaining
        .iter()
        .position(|token| token.raw == "." || token.raw == "(")
        .unwrap_or(remaining.len());
    cursor.require(length > 0, "a keyword after `has` or `have`")?;
    let span = &remaining[..length];
    let lexeme = span[0].raw.to_ascii_lowercase();
    let cost = span
        .iter()
        .skip_while(|token| !token.raw.starts_with('{'))
        .map(|token| token.raw.clone())
        .collect::<Vec<_>>();
    cursor.enter("card-population.keyword.compile");
    let mut text = source_text(span);
    if let Some(first) = text.get(0..1) {
        // A keyword line opens its line (`Cycling {2}`).
        let upper = first.to_ascii_uppercase();
        text.replace_range(0..1, &upper);
    }
    let result = crate::oracle::parse_oracle_card(crate::oracle::OracleCardParseRequest {
        card_name: "Granted Keyword Holder".to_string(),
        type_line: granted_type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(text),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    let rule = match result.abilities.as_slice() {
        [ability] if ability.status == "canonical" && ability.rule.is_some() => {
            ability.rule.clone().expect("checked canonical rule")
        }
        [ability] => {
            let inner = ability
                .diagnostics
                .first()
                .map(|diagnostic| diagnostic.message.as_str())
                .unwrap_or("not a canonical ability");
            return Err(cursor.fail(&format!(
                "one canonical keyword ability of each card of the population (inner: {inner})"
            )));
        }
        _ => return Err(cursor.fail("exactly one keyword ability for the granted keyword")),
    };
    let rules = crate::oracle::keyword_expansion_rules(&rule);
    cursor.require(
        !rules.is_empty(),
        "one or more rules for the granted keyword",
    )?;
    cursor.advance_to(start + length)?;
    Ok(PopulationKeywordNode::Compiled {
        lexeme,
        cost,
        rules,
    })
}

/// `The|Its KEYWORD cost is equal to its|that NOUN's|the card's mana cost
/// [plus exile N other cards from your graveyard]` as its own sentence after
/// a population granted that cost keyword (CR 702.34a, 702.138a). Escape
/// states its exile of other graveyard cards; flashback states none. The
/// sentence terminator stays with the parent.
pub(in crate::oracle::canonical) fn recognize_population_keyword_cost_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    granted: &mut PopulationKeywordNode,
) -> MachineResult<()> {
    cursor.enter("card-population.keyword-cost.antecedent");
    let PopulationKeywordNode::CardManaCost {
        keyword,
        stated,
        escape_exile,
    } = granted
    else {
        return Err(cursor.fail("a cost keyword the preceding sentence granted without a cost"));
    };
    cursor.require(
        !*stated,
        "a granted keyword whose cost no sentence has stated",
    )?;
    cursor.enter("card-population.keyword-cost.subject");
    if word_is(cursor, 0, "its") {
        cursor.consume("its")?;
    } else {
        cursor.consume("the")?;
    }
    cursor.consume(keyword.word())?;
    cursor.consume("cost")?;
    cursor.enter("card-population.keyword-cost.copula");
    cursor.consume("is")?;
    cursor.consume_phrase(&["equal", "to"])?;
    cursor.enter("card-population.keyword-cost.possessor");
    if word_is(cursor, 0, "its") {
        cursor.consume("its")?;
    } else if word_is(cursor, 0, "the") || word_is(cursor, 0, "that") {
        let determiner = cursor.peek().unwrap_or("the").to_owned();
        cursor.consume(&determiner)?;
        cursor.require(
            cursor
                .peek()
                .is_some_and(|raw| possessive_nominal(raw).is_some()),
            "`its`, `the card's` or `that card's`: each card of the population",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    } else {
        return Err(cursor.fail("`its`, `the card's` or `that card's`"));
    }
    cursor.enter("card-population.keyword-cost.property");
    cursor.consume_phrase(&["mana", "cost"])?;
    cursor.enter("card-population.keyword-cost.additional");
    match keyword {
        CardManaCostKeyword::Escape => {
            // CR 702.138a: escape's cost includes exiling other cards from
            // the caster's graveyard.
            cursor.consume_phrase(&["plus", "exile"])?;
            let count = cursor
                .peek()
                .and_then(|raw| {
                    raw.parse::<i64>()
                        .ok()
                        .or_else(|| super::super::parse_number_word(raw))
                })
                .filter(|count| *count > 0)
                .ok_or_else(|| cursor.fail("a positive count of other cards to exile"))?;
            cursor.advance_to(cursor.position() + 1)?;
            cursor.consume_phrase(&["other", "cards", "from", "your", "graveyard"])?;
            *escape_exile = Some(count);
        }
        CardManaCostKeyword::Flashback => {}
    }
    *stated = true;
    Ok(())
}

/// The reminder sentences of keywords a population has, about the cards of
/// the population (`that card`, `the card`, `cards`). `$COST` is the
/// keyword's printed cost, read token for token. Each schema is the full
/// parenthetical body; a keyword without a schema keeps no reminder.
fn population_reminder_schemas(lexeme: &str) -> &'static [&'static [&'static str]] {
    match lexeme {
        // CR 702.29a.
        "cycling" => &[&[
            "$COST", ",", "Discard", "that", "card", ":", "Draw", "a", "card", ".",
        ]],
        // CR 702.84a.
        "unearth" => &[
            &[
                "$COST",
                ":",
                "Return",
                "the",
                "card",
                "to",
                "the",
                "battlefield",
                ".",
                "The",
                "creature",
                "gains",
                "haste",
                ".",
                "Exile",
                "it",
                "at",
                "the",
                "beginning",
                "of",
                "the",
                "next",
                "end",
                "step",
                "or",
                "if",
                "it",
                "would",
                "leave",
                "the",
                "battlefield",
                ".",
                "Unearth",
                "only",
                "as",
                "a",
                "sorcery",
                ".",
            ],
            &[
                "$COST",
                ":",
                "Return",
                "the",
                "card",
                "from",
                "your",
                "graveyard",
                "to",
                "the",
                "battlefield",
                ".",
                "It",
                "gains",
                "haste",
                ".",
                "Exile",
                "it",
                "at",
                "the",
                "beginning",
                "of",
                "the",
                "next",
                "end",
                "step",
                "or",
                "if",
                "it",
                "would",
                "leave",
                "the",
                "battlefield",
                ".",
                "Unearth",
                "only",
                "as",
                "a",
                "sorcery",
                ".",
            ],
        ],
        // CR 702.138a.
        "escape" => &[&[
            "You",
            "may",
            "cast",
            "cards",
            "from",
            "your",
            "graveyard",
            "for",
            "their",
            "escape",
            "cost",
            ".",
        ]],
        // CR 702.34a.
        "flashback" => &[&[
            "You",
            "may",
            "cast",
            "a",
            "card",
            "from",
            "your",
            "graveyard",
            "for",
            "its",
            "flashback",
            "cost",
            ".",
            "Then",
            "exile",
            "it",
            ".",
        ]],
        // CR 702.81a.
        "retrace" => &[
            &[
                "You",
                "may",
                "cast",
                "cards",
                "with",
                "retrace",
                "from",
                "your",
                "graveyard",
                "by",
                "discarding",
                "a",
                "land",
                "card",
                "in",
                "addition",
                "to",
                "paying",
                "their",
                "other",
                "costs",
                ".",
            ],
            &[
                "You",
                "may",
                "cast",
                "permanent",
                "cards",
                "from",
                "your",
                "graveyard",
                "by",
                "discarding",
                "a",
                "land",
                "card",
                "in",
                "addition",
                "to",
                "paying",
                "their",
                "other",
                "costs",
                ".",
            ],
        ],
        // CR 702.133a.
        "jump-start" => &[&[
            "You",
            "may",
            "cast",
            "that",
            "card",
            "from",
            "your",
            "graveyard",
            "by",
            "discarding",
            "a",
            "card",
            "in",
            "addition",
            "to",
            "paying",
            "its",
            "other",
            "costs",
            ".",
            "Then",
            "exile",
            "it",
            ".",
        ]],
        // CR 702.185a.
        "warp" => &[&[
            "You",
            "may",
            "cast",
            "a",
            "card",
            "from",
            "your",
            "hand",
            "for",
            "its",
            "warp",
            "cost",
            ".",
            "Exile",
            "that",
            "permanent",
            "at",
            "the",
            "beginning",
            "of",
            "the",
            "next",
            "end",
            "step",
            ",",
            "then",
            "you",
            "may",
            "cast",
            "it",
            "from",
            "exile",
            "on",
            "a",
            "later",
            "turn",
            ".",
        ]],
        _ => &[],
    }
}

fn reminder_schema_matches(
    cursor: &mut OracleTokenCursor<'_>,
    schema: &[&str],
    cost: &[String],
) -> MachineResult<()> {
    for word in schema {
        if *word == "$COST" {
            cursor.require(!cost.is_empty(), "the keyword's printed cost")?;
            for symbol in cost {
                cursor.consume(symbol)?;
            }
        } else {
            cursor.consume(word)?;
        }
    }
    Ok(())
}

/// An optional `(REMINDER)` after a population's keyword: the registered
/// reminder of that keyword about the population's cards. It is never
/// skipped as arbitrary text: an unregistered or altered reminder fails.
pub(in crate::oracle::canonical) fn recognize_population_keyword_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    granted: &PopulationKeywordNode,
) -> MachineResult<()> {
    if cursor.peek() != Some("(") {
        return Ok(());
    }
    cursor.enter("card-population.keyword-reminder");
    cursor.consume("(")?;
    let cost = match granted {
        PopulationKeywordNode::Compiled { cost, .. } => cost.as_slice(),
        PopulationKeywordNode::CardManaCost { .. } => &[],
    };
    let schemas = population_reminder_schemas(granted.lexeme());
    cursor.require(
        !schemas.is_empty(),
        "a keyword whose reminder about a card population is registered",
    )?;
    let mut best: Option<super::super::MachineFailure> = None;
    for schema in schemas {
        let mut trial = cursor.clone();
        match reminder_schema_matches(&mut trial, schema, cost) {
            Ok(()) => {
                *cursor = trial;
                cursor.enter("card-population.keyword-reminder.close");
                return cursor.consume(")");
            }
            Err(failure) => {
                if best
                    .as_ref()
                    .is_none_or(|best| failure.token_index > best.token_index)
                {
                    best = Some(failure);
                }
            }
        }
    }
    Err(best.expect("at least one registered reminder was tried"))
}
