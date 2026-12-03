//! The engine's access to the process's `CardDefinitionSource`.
//!
//! An engine reads its own source (`GameEngine::card_source`); validation
//! without an engine (rule executability) reads the process's source.

use super::*;

pub(in crate::engine) fn process_card_source() -> &'static Arc<dyn CardDefinitionSource> {
    // The private unit tests run every scenario with the Oracle compiler,
    // as the server does.
    #[cfg(test)]
    crate::model::install_oracle_card_source();
    card_source::card_definition_source()
}
