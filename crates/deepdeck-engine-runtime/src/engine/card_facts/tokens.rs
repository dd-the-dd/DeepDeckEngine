use super::super::*;

pub(in crate::engine) fn named_token_rules(name: &str) -> Option<Vec<Value>> {
    definition_source::process_card_source()
        .compile_named_token_definition(name)
        .ok()
        .flatten()
        .map(|definition| definition.into_printed_rules())
}

pub(in crate::engine) fn source_linked_token_definition(
    source: &CardDefinition,
    name: &str,
    card_source: &dyn CardDefinitionSource,
) -> Option<CardDefinition> {
    source.printed_rules().iter().find_map(|rule| {
        let compiled = rule["relatedTokenDefinitions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|definition| {
                serde_json::from_value::<CardDefinition>(definition.clone()).ok()
            })
            .find(|definition| definition.name.eq_ignore_ascii_case(name));
        compiled.or_else(|| {
            rule["relatedTokenOracle"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|token| {
                    token
                        .get("displayName")
                        .or_else(|| token.get("name"))
                        .and_then(Value::as_str)
                        .is_some_and(|token_name| token_name.eq_ignore_ascii_case(name))
                })
                .and_then(|token| {
                    card_source
                        .compile_related_token_definition(token)
                        .ok()
                        .flatten()
                })
        })
    })
}
