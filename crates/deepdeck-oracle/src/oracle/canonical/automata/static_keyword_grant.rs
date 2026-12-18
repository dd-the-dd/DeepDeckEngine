use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ObjectControllerScope, ObjectSetNode, RiotKeywordNode, recognize_object_collection,
    recognize_riot_keyword,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct StaticRiotGrantNode {
    pub objects: ObjectSetNode,
    pub keyword: RiotKeywordNode,
    /// `other`: the grant excludes its own source (CR 109.4 reading of
    /// `Other ... you control`), owned by the shared collection child.
    pub exclude_source: bool,
}

/// Recognizes a persistent Riot grant to a controller-scoped permanent set.
/// Selector, controller relation, keyword and reminder remain independent
/// typed children.
pub(in crate::oracle::canonical) fn recognize_static_riot_grant(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<StaticRiotGrantNode> {
    cursor.enter("static-keyword-grant.objects");
    let collection = recognize_object_collection(cursor)?;
    cursor.require(
        collection.denotes_battlefield_permanents(),
        "an object set explicitly anchored in the battlefield-permanent domain",
    )?;
    let objects = ObjectSetNode {
        predicate: collection.predicate,
        controller: cursor.require_value(
            collection.controller,
            "a controller relation for the object set",
        )?,
    };
    cursor.require(
        objects.controller == ObjectControllerScope::AbilityController,
        "a permanent set controlled by the ability controller",
    )?;
    cursor.enter("static-keyword-grant.action");
    let action = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("have") || raw.eq_ignore_ascii_case("has"))
        .ok_or_else(|| cursor.fail("`have` or `has`"))?
        .to_string();
    cursor.consume(&action)?;
    cursor.enter("static-keyword-grant.keyword");
    let keyword = recognize_riot_keyword(cursor)?;
    cursor.enter("static-keyword-grant.complete");
    cursor.finish()?;
    Ok(StaticRiotGrantNode {
        objects,
        keyword,
        exclude_source: collection.exclude_source,
    })
}

#[cfg(test)]
#[path = "static_keyword_grant_tests.rs"]
mod tests;
