//! Where the engine obtains card definitions that are not in the game state.
//!
//! The rules engine never compiles Oracle text. When an effect names a card
//! or token that no game object carries (a named token, a conjured card, a
//! token described by a card's related parts, an outside-game dungeon), it
//! asks a `CardDefinitionSource`. The parser-free default reads the embedded
//! game-piece artifact; `deepdeck-card-compiler` provides a source that
//! compiles Oracle text.
//!
//! Each process has one installed source, which validation code without an
//! engine (rule executability) reads too. A process installs it before its
//! first use; until then the embedded artifact answers.

use crate::CardDefinition;
use serde_json::Value;
use std::sync::{Arc, OnceLock};

/// A provider of card definitions the game state does not carry.
pub trait CardDefinitionSource: Send + Sync {
    /// A short stable name of this source, for diagnostics.
    fn name(&self) -> &'static str;

    /// The named token (Treasure, Clue, ...), if this source knows it.
    fn compile_named_token_definition(&self, name: &str) -> Result<Option<CardDefinition>, String>;

    /// The named card an effect conjures, if this source knows it.
    fn compile_named_card_definition(&self, name: &str) -> Result<Option<CardDefinition>, String>;

    /// The token described by a card's related-token part.
    fn compile_related_token_definition(
        &self,
        token: &Value,
    ) -> Result<Option<CardDefinition>, String>;

    /// The outside-game dungeons a player can venture into.
    fn builtin_dungeon_definitions(&self) -> Result<&[CardDefinition], String>;

    /// The exact card names of a spellbook (Alchemy: the cards a `draft` or a
    /// conjure from a spellbook selects among), keyed by the name of the card
    /// it belongs to or by its own name. `Ok(None)` when this source knows no
    /// such spellbook; a source without spellbook data answers an error.
    fn spellbook_card_names(&self, _book: &str) -> Result<Option<Vec<String>>, String> {
        Err(SPELLBOOK_DATA_UNAVAILABLE.to_string())
    }
}

const SPELLBOOK_DATA_UNAVAILABLE: &str = "this card definition source carries no spellbook data";

const ORACLE_COMPILATION_DISABLED: &str =
    "Oracle compilation is unavailable in the parser-free engine runtime";

/// The parser-free source: built-in named tokens from the embedded artifact.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmbeddedArtifactSource;

impl CardDefinitionSource for EmbeddedArtifactSource {
    fn name(&self) -> &'static str {
        "embedded-artifact"
    }

    fn compile_named_token_definition(&self, name: &str) -> Result<Option<CardDefinition>, String> {
        let normalized = name.trim().to_ascii_lowercase();
        Ok(crate::game_piece_artifact::embedded_artifact()?
            .definitions
            .remove(&normalized))
    }

    fn compile_named_card_definition(&self, _name: &str) -> Result<Option<CardDefinition>, String> {
        Err(ORACLE_COMPILATION_DISABLED.to_string())
    }

    fn compile_related_token_definition(
        &self,
        _token: &Value,
    ) -> Result<Option<CardDefinition>, String> {
        Err(ORACLE_COMPILATION_DISABLED.to_string())
    }

    /// The parser-free runtime cannot compile the embedded dungeon Oracle
    /// text. Venturing then uses only the outside-game pieces already
    /// supplied by the game state, exactly as a caller-provided setup defines
    /// them.
    fn builtin_dungeon_definitions(&self) -> Result<&[CardDefinition], String> {
        Ok(&[])
    }
}

static INSTALLED: OnceLock<Arc<dyn CardDefinitionSource>> = OnceLock::new();
static EMBEDDED: OnceLock<Arc<dyn CardDefinitionSource>> = OnceLock::new();

/// Install the process's card definition source. The first installation
/// wins; installing again returns the name of the source already installed
/// as the error, unless it is the same source.
pub fn install_card_definition_source(
    source: Arc<dyn CardDefinitionSource>,
) -> Result<(), &'static str> {
    let name = source.name();
    let installed = INSTALLED.get_or_init(|| source);
    if installed.name() == name {
        Ok(())
    } else {
        Err(installed.name())
    }
}

/// The installed source, or the embedded artifact when none is installed.
pub fn card_definition_source() -> &'static Arc<dyn CardDefinitionSource> {
    INSTALLED.get().unwrap_or_else(|| {
        EMBEDDED.get_or_init(|| Arc::new(EmbeddedArtifactSource) as Arc<dyn CardDefinitionSource>)
    })
}
