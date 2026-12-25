use super::super::{MachineResult, OracleTokenCursor};
use super::{ManaCostNode, recognize_mana_cost};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CleaveKeywordNode {
    pub cost: ManaCostNode,
}

/// Recognizes `Cleave COST` and its canonical reminder (CR 702.148a). The
/// reminder is documentary grammar: the text change it states (the words in
/// square brackets are removed) is applied by the card pipeline, which
/// compiles each bracketed paragraph of the face in both readings from its
/// one token stream (`cleave_paragraph.rs`), never by this keyword line.
pub(in crate::oracle::canonical) fn recognize_mana_cleave(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CleaveKeywordNode> {
    cursor.enter("keyword.cleave.keyword");
    cursor.consume("cleave")?;
    cursor.enter("keyword.cleave.cost");
    let cost = recognize_mana_cost(cursor)?;
    cursor.enter("keyword.cleave.reminder-or-complete");
    match cursor.peek() {
        None => {}
        Some("(") => {
            cursor.enter("keyword.cleave.reminder.cast-permission");
            cursor.consume("(")?;
            cursor.consume_phrase(&["you", "may", "cast", "this", "spell", "for", "its"])?;
            cursor.enter("keyword.cleave.reminder.cost-reference");
            cursor.consume_phrase(&["cleave", "cost", "."])?;
            cursor.enter("keyword.cleave.reminder.alternative-condition");
            cursor.consume_phrase(&["if", "you", "do", ","])?;
            cursor.enter("keyword.cleave.reminder.text-change");
            cursor.consume_phrase(&["remove", "the", "words", "in", "square", "brackets", "."])?;
            cursor.enter("keyword.cleave.reminder.close");
            cursor.consume(")")?;
        }
        _ => return Err(cursor.fail("a canonical Cleave reminder or end of input")),
    }
    cursor.enter("keyword.cleave.complete");
    cursor.finish()?;
    Ok(CleaveKeywordNode { cost })
}
