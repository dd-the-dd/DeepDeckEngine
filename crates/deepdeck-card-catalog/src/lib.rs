use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const CATALOG_SCHEMA_VERSION: &str = "card-catalog/v1";
const CATALOG_PATH_ENV: &str = "MTG_CARD_CATALOG_PATH";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPrinting {
    pub set_code: String,
    pub collector_number: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_digital: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_promo: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_token: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_game_piece: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_cost: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_value: Option<f64>,
    /// Color letters of a token game piece whose colors are printed on the
    /// token itself (it has no mana cost), in Scryfall notation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toughness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_tokens: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_game_pieces: Option<Vec<Value>>,
    pub url_front: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_back: Option<String>,
}

impl CatalogPrinting {
    /// Full color names of a token printed with colors, in catalog order.
    pub fn color_names(&self) -> Vec<&'static str> {
        self.colors
            .iter()
            .flatten()
            .filter_map(|letter| match letter.as_str() {
                "W" => Some("white"),
                "U" => Some("blue"),
                "B" => Some("black"),
                "R" => Some("red"),
                "G" => Some("green"),
                _ => None,
            })
            .collect()
    }

    /// The color-indicator marker that gives a catalog token its printed
    /// colors; the engine reads the same marker for every colored object.
    pub fn color_indicator_rule(&self) -> Option<Value> {
        let symbols = self.colors.iter().flatten().cloned().collect::<Vec<_>>();
        (!symbols.is_empty()).then(|| {
            serde_json::json!({
                "kind": "rulesMarker",
                "text": format!("Color indicator: {}.", symbols.join(", ")),
                "colorIndicator": symbols,
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct StoredCardCatalog {
    cards: HashMap<String, Vec<CatalogPrinting>>,
    sets: BTreeMap<String, String>,
    /// Alchemy spellbooks (digital-only): the normalized name of a card to
    /// the exact names of the cards of its spellbook, in catalog order.
    /// Optional: a catalog without spellbook data has no entry here, and an
    /// effect that reads a spellbook is then not executable.
    #[serde(default)]
    spellbooks: HashMap<String, Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardLookupRequest {
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub include_game_pieces: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardLookupResponse {
    pub schema_version: &'static str,
    pub cards: BTreeMap<String, Vec<CatalogPrinting>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub game_pieces: Vec<Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSetCatalogResponse {
    pub schema_version: &'static str,
    pub sets: BTreeMap<String, String>,
}

fn find_project_root_from(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(|candidate| {
        candidate
            .join("data/cards-minimized.json")
            .is_file()
            .then(|| candidate.to_path_buf())
    })
}

fn catalog_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(CATALOG_PATH_ENV) {
        return Ok(PathBuf::from(path));
    }
    if let Ok(current) = std::env::current_dir()
        && let Some(root) = find_project_root_from(&current)
    {
        return Ok(root.join("data/cards-minimized.json"));
    }
    find_project_root_from(Path::new(env!("CARGO_MANIFEST_DIR")))
        .map(|root| root.join("data/cards-minimized.json"))
        .ok_or_else(|| CATALOG_NOT_LOCATED.to_string())
}

const CATALOG_NOT_LOCATED: &str = "could not locate data/cards-minimized.json";

static FIXTURE_FALLBACK_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Test support: a fixture catalog consulted only when no
/// `data/cards-minimized.json` can be located. Unit tests of a crate that
/// reads the catalog register `fixtures/card-catalog/named-tokens.json` here
/// (before the catalog moved into this crate it was a `#[cfg(test)]` fallback
/// of the root crate's own copy). The first registration wins.
pub fn register_fixture_fallback_catalog(path: PathBuf) {
    let _ = FIXTURE_FALLBACK_PATH.set(path);
}

fn fixture_fallback_catalog() -> Option<&'static StoredCardCatalog> {
    static CATALOG: OnceLock<Option<StoredCardCatalog>> = OnceLock::new();
    let path = FIXTURE_FALLBACK_PATH.get()?;
    CATALOG
        .get_or_init(|| path.is_file().then(|| read_catalog(path).ok()).flatten())
        .as_ref()
}

fn read_catalog(path: &Path) -> Result<StoredCardCatalog, String> {
    let contents = fs::read(path)
        .map_err(|error| format!("could not read card catalog {}: {error}", path.display()))?;
    serde_json::from_slice(&contents)
        .map_err(|error| format!("invalid card catalog {}: {error}", path.display()))
}

fn catalog() -> Result<&'static StoredCardCatalog, String> {
    static CATALOG: OnceLock<Result<StoredCardCatalog, String>> = OnceLock::new();
    match CATALOG.get_or_init(|| catalog_path().and_then(|path| read_catalog(&path))) {
        Ok(catalog) => Ok(catalog),
        Err(error) if error == CATALOG_NOT_LOCATED => {
            fixture_fallback_catalog().ok_or_else(|| error.clone())
        }
        Err(error) => Err(error.clone()),
    }
}

fn builtin_game_pieces() -> &'static StoredCardCatalog {
    static CATALOG: OnceLock<StoredCardCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/builtin-game-pieces.json"))
            .expect("built-in game-piece catalog must be valid")
    })
}

/// Tokens whose definition is part of a keyword action (CR 701), such as the
/// Jace planeswalker token of `empower Jace`. They are consulted after the
/// external and built-in catalogs and never feed the parser-free runtime
/// artifact, which only compiles the built-in game pieces.
fn keyword_action_tokens() -> &'static StoredCardCatalog {
    static CATALOG: OnceLock<StoredCardCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/keyword-action-tokens.json"))
            .expect("keyword-action token catalog must be valid")
    })
}

/// Dungeons are outside the deck and sideboard (AFR release notes). Keep their
/// rules in the embedded public Oracle catalog, not handwritten Engine effects.
/// Public because the Oracle-compiling model also compiles in the contract
/// crate, which reaches this module through the parser crate.
pub fn builtin_dungeon_printings() -> Result<Vec<(&'static str, &'static CatalogPrinting)>, String>
{
    [
        "Lost Mine of Phandelver",
        "Tomb of Annihilation",
        "Dungeon of the Mad Mage",
        "Undercity",
    ]
    .into_iter()
    .map(|name| {
        builtin_game_pieces()
            .cards
            .get(&name.to_lowercase())
            .and_then(|values| values.first())
            .filter(|printing| printing.is_game_piece == Some(true))
            .map(|printing| (name, printing))
            .ok_or_else(|| format!("Embedded dungeon {name} is missing"))
    })
    .collect()
}

fn select_named_token_printing<'a>(
    catalog: &'a StoredCardCatalog,
    name: &str,
) -> Option<&'a CatalogPrinting> {
    let normalized = name.trim().to_lowercase();
    catalog.cards.get(&normalized)?.iter().find(|printing| {
        printing.is_token.unwrap_or(false)
            && printing.is_game_piece.unwrap_or(false)
            && printing
                .oracle_text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
    })
}

/// Returns the catalog definition of a named token game piece.
///
/// Token rules deliberately come from the same Oracle catalog as ordinary
/// cards. The engine must not maintain a second, handwritten list of Clue,
/// Treasure, Blood, Food, and other predefined token abilities.
pub fn named_token_printing(name: &str) -> Result<Option<&'static CatalogPrinting>, String> {
    match catalog() {
        Ok(catalog) => Ok(select_named_token_printing(catalog, name)
            .or_else(|| select_named_token_printing(builtin_game_pieces(), name))
            .or_else(|| select_named_token_printing(keyword_action_tokens(), name))),
        Err(error) if catalog_path().is_ok() => Err(error),
        Err(_) => Ok(select_named_token_printing(builtin_game_pieces(), name)
            .or_else(|| select_named_token_printing(keyword_action_tokens(), name))),
    }
}

/// Returns a deterministic ordinary-card printing for effects such as conjure.
pub fn named_card_printing(name: &str) -> Result<Option<&'static CatalogPrinting>, String> {
    let normalized = name.trim().to_lowercase();
    Ok(catalog()?.cards.get(&normalized).and_then(|printings| {
        printings
            .iter()
            .find(|printing| is_ordinary_printing(printing))
    }))
}

/// What the card catalog knows of an ordinary card name (CR 201.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogCardIdentity {
    /// An ordinary-card printing has exactly this name.
    Known,
    /// The catalog holds ordinary cards and none has this name.
    Unknown,
    /// No catalog of ordinary cards is available (no catalog file, or a
    /// catalog of game pieces only): the identity cannot be decided here.
    Unavailable,
}

fn is_ordinary_printing(printing: &CatalogPrinting) -> bool {
    !printing.is_token.unwrap_or(false)
        && !printing.is_game_piece.unwrap_or(false)
        && printing.type_line.is_some()
}

fn ordinary_card_identity_in(
    catalog: &StoredCardCatalog,
    holds_ordinary_cards: bool,
    name: &str,
) -> CatalogCardIdentity {
    if !holds_ordinary_cards {
        return CatalogCardIdentity::Unavailable;
    }
    let normalized = name.trim().to_lowercase();
    let known = catalog
        .cards
        .get(&normalized)
        .is_some_and(|printings| printings.iter().any(is_ordinary_printing));
    if known {
        CatalogCardIdentity::Known
    } else {
        CatalogCardIdentity::Unknown
    }
}

fn holds_ordinary_cards(catalog: &StoredCardCatalog) -> bool {
    catalog
        .cards
        .values()
        .any(|printings| printings.iter().any(is_ordinary_printing))
}

/// The identity of an ordinary card name in the local catalog, for readers
/// that must not accept a card the catalog does not know (conjure). The
/// answer never guesses: without a catalog of ordinary cards it is
/// `Unavailable`, and the consumer decides how to fail.
pub fn ordinary_card_identity(name: &str) -> CatalogCardIdentity {
    static HOLDS_ORDINARY: OnceLock<bool> = OnceLock::new();
    match catalog() {
        Ok(catalog) => {
            let holds = *HOLDS_ORDINARY.get_or_init(|| holds_ordinary_cards(catalog));
            ordinary_card_identity_in(catalog, holds, name)
        }
        Err(_) => CatalogCardIdentity::Unavailable,
    }
}

fn spellbook_in<'a>(catalog: &'a StoredCardCatalog, name: &str) -> Option<&'a [String]> {
    catalog
        .spellbooks
        .get(&name.trim().to_lowercase())
        .map(Vec::as_slice)
        .filter(|cards| !cards.is_empty())
}

/// The exact names of the cards of `name`'s Alchemy spellbook, when the
/// local catalog carries that spellbook (imported by
/// `scripts/import-alchemy-spellbooks.py`). `None` when the catalog or the
/// spellbook is absent: a reader of the spellbook is then not executable.
pub fn spellbook_card_names(name: &str) -> Option<&'static [String]> {
    spellbook_in(catalog().ok()?, name)
}

/// Returns the exact normalized names backed by at least one ordinary-card
/// printing. Consumers may build read-only indexes from this catalog-owned
/// name set; the catalog remains the single source of truth.
// This source file is also compiled into the standalone runtime crate, where
// Oracle name resolution is intentionally absent.
pub fn ordinary_card_names() -> Result<Vec<&'static str>, String> {
    Ok(catalog()?
        .cards
        .iter()
        .filter(|(_, printings)| {
            printings.iter().any(|printing| {
                !printing.is_token.unwrap_or(false)
                    && !printing.is_game_piece.unwrap_or(false)
                    && printing.type_line.is_some()
            })
        })
        .map(|(name, _)| name.as_str())
        .collect())
}

/// Returns every exact normalized name backed by an Oracle-defined token game
/// piece. The external catalog and the built-in fallback are one logical
/// catalog; callers may build indexes but must not add token-name lists.
pub fn named_token_names() -> Result<Vec<&'static str>, String> {
    fn collect(catalog: &'static StoredCardCatalog, names: &mut Vec<&'static str>) {
        names.extend(catalog.cards.iter().filter_map(|(name, printings)| {
            printings
                .iter()
                .any(|printing| {
                    printing.is_token.unwrap_or(false)
                        && printing.is_game_piece.unwrap_or(false)
                        && printing
                            .oracle_text
                            .as_deref()
                            .is_some_and(|text| !text.trim().is_empty())
                })
                .then_some(name.as_str())
        }));
    }

    let mut names = Vec::new();
    if let Ok(external) = catalog() {
        collect(external, &mut names);
    }
    collect(builtin_game_pieces(), &mut names);
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

pub fn builtin_named_token_names() -> Vec<&'static str> {
    let mut names = builtin_game_pieces()
        .cards
        .iter()
        .filter_map(|(name, _)| {
            select_named_token_printing(builtin_game_pieces(), name).map(|_| name.as_str())
        })
        .collect::<Vec<_>>();
    names.sort_unstable();
    names
}

pub fn builtin_named_token_printing(name: &str) -> Option<&'static CatalogPrinting> {
    select_named_token_printing(builtin_game_pieces(), name)
}

fn game_piece_value(name: &str, printing: &CatalogPrinting) -> Value {
    let mut value = serde_json::to_value(printing).expect("catalog printing serializes");
    if let Some(object) = value.as_object_mut() {
        object.insert("name".to_string(), Value::String(name.to_string()));
        object.insert(
            "imageUrl".to_string(),
            Value::String(printing.url_front.clone()),
        );
        object.insert(
            "urlBack".to_string(),
            Value::String(printing.url_front.clone()),
        );
    }
    value
}

fn lookup_catalog(
    catalog: &StoredCardCatalog,
    request: CardLookupRequest,
) -> Result<CardLookupResponse, String> {
    if request.names.len() > 1_000 {
        return Err("card lookup accepts at most 1000 names".to_string());
    }
    let mut cards = BTreeMap::new();
    for requested_name in request.names {
        let normalized = requested_name.trim().to_lowercase();
        if cards.contains_key(&requested_name) {
            continue;
        }
        if let Some(printings) = catalog.cards.get(&normalized) {
            cards.insert(requested_name, printings.clone());
        }
    }
    let game_pieces = request
        .include_game_pieces
        .then(|| {
            catalog
                .cards
                .iter()
                .flat_map(|(name, printings)| {
                    printings.iter().filter_map(|printing| {
                        printing
                            .is_game_piece
                            .unwrap_or(false)
                            .then(|| game_piece_value(name, printing))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(CardLookupResponse {
        schema_version: CATALOG_SCHEMA_VERSION,
        cards,
        game_pieces,
    })
}

pub fn card_sets() -> Result<CardSetCatalogResponse, String> {
    let catalog = catalog()?;
    Ok(CardSetCatalogResponse {
        schema_version: CATALOG_SCHEMA_VERSION,
        sets: catalog.sets.clone(),
    })
}

pub fn lookup_cards(request: CardLookupRequest) -> Result<CardLookupResponse, String> {
    lookup_catalog(catalog()?, request)
}

#[cfg(test)]
mod tests {
    use super::{
        CardLookupRequest, CatalogCardIdentity, holds_ordinary_cards, lookup_catalog,
        ordinary_card_identity_in, read_catalog, select_named_token_printing, spellbook_in,
    };
    use std::fs;

    #[test]
    fn lookup_returns_only_requested_cards_and_optional_game_pieces() {
        let directory =
            std::env::temp_dir().join(format!("mtg-card-catalog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("catalog fixture directory");
        let path = directory.join("cards.json");
        fs::write(
            &path,
            r#"{
                "cards": {
                    "island": [{"setCode":"lea","collectorNumber":"287","urlFront":"island.jpg"}],
                    "goblin": [{"setCode":"tst","collectorNumber":"1","isGamePiece":true,"urlFront":"goblin.jpg"}]
                },
                "sets": {"lea":"Limited Edition Alpha"}
            }"#,
        )
        .expect("catalog fixture");
        let catalog = read_catalog(&path).expect("catalog parses");

        let response = lookup_catalog(
            &catalog,
            CardLookupRequest {
                names: vec!["Island".to_string()],
                include_game_pieces: true,
            },
        )
        .expect("lookup succeeds");

        assert_eq!(response.cards.len(), 1);
        assert!(response.cards.contains_key("Island"));
        assert_eq!(response.game_pieces.len(), 1);
        assert_eq!(response.game_pieces[0]["name"], "goblin");
        fs::remove_dir_all(directory).expect("catalog fixture cleanup");
    }

    #[test]
    fn named_token_lookup_requires_an_oracle_backed_token_game_piece() {
        let directory =
            std::env::temp_dir().join(format!("mtg-token-catalog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("catalog fixture directory");
        let path = directory.join("cards.json");
        fs::write(
            &path,
            r#"{
                "cards": {
                    "blood": [{
                        "setCode":"tvow",
                        "collectorNumber":"17",
                        "isToken":true,
                        "isGamePiece":true,
                        "typeLine":"Token Artifact - Blood",
                        "oracleText":"{1}, {T}, Discard a card, Sacrifice this token: Draw a card.",
                        "urlFront":"blood.jpg"
                    }],
                    "blank": [{
                        "setCode":"tst",
                        "collectorNumber":"1",
                        "isToken":true,
                        "isGamePiece":true,
                        "urlFront":"blank.jpg"
                    }],
                    "not a token": [{
                        "setCode":"tst",
                        "collectorNumber":"2",
                        "oracleText":"{T}: Add {C}.",
                        "urlFront":"card.jpg"
                    }]
                },
                "sets": {}
            }"#,
        )
        .expect("catalog fixture");
        let catalog = read_catalog(&path).expect("catalog parses");

        let blood = select_named_token_printing(&catalog, "Blood").expect("Blood token");
        assert_eq!(
            blood.oracle_text.as_deref(),
            Some("{1}, {T}, Discard a card, Sacrifice this token: Draw a card.")
        );
        assert!(select_named_token_printing(&catalog, "blank").is_none());
        assert!(select_named_token_printing(&catalog, "not a token").is_none());
        fs::remove_dir_all(directory).expect("catalog fixture cleanup");
    }
    #[test]
    fn ordinary_identity_and_spellbooks_never_guess() {
        let directory =
            std::env::temp_dir().join(format!("mtg-identity-catalog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("catalog fixture directory");
        let ordinary = directory.join("ordinary.json");
        fs::write(
            &ordinary,
            r#"{
                "cards": {
                    "midnight clock": [{"setCode":"eld","collectorNumber":"54","typeLine":"Artifact","urlFront":"c.jpg"}],
                    "clue": [{"setCode":"t","collectorNumber":"1","isToken":true,"isGamePiece":true,"typeLine":"Token Artifact - Clue","urlFront":"t.jpg"}]
                },
                "sets": {},
                "spellbooks": {"tome of gadwick": ["Midnight Clock"], "empty book": []}
            }"#,
        )
        .expect("ordinary catalog fixture");
        let catalog = read_catalog(&ordinary).expect("catalog parses");
        let holds = holds_ordinary_cards(&catalog);
        assert!(holds);
        assert_eq!(
            ordinary_card_identity_in(&catalog, holds, "Midnight Clock"),
            CatalogCardIdentity::Known
        );
        // A token game piece is no ordinary card; an unknown name is refused.
        assert_eq!(
            ordinary_card_identity_in(&catalog, holds, "Clue"),
            CatalogCardIdentity::Unknown
        );
        assert_eq!(
            ordinary_card_identity_in(&catalog, holds, "Midnight Clok"),
            CatalogCardIdentity::Unknown
        );
        assert_eq!(
            spellbook_in(&catalog, "Tome of Gadwick").map(<[String]>::len),
            Some(1)
        );
        assert!(spellbook_in(&catalog, "Empty Book").is_none());
        assert!(spellbook_in(&catalog, "Midnight Clock").is_none());

        // A game-piece-only catalog cannot decide an ordinary card's name.
        let pieces = directory.join("pieces.json");
        fs::write(
            &pieces,
            r#"{"cards": {"clue": [{"setCode":"t","collectorNumber":"1","isToken":true,"isGamePiece":true,"typeLine":"Token Artifact - Clue","urlFront":"t.jpg"}]}, "sets": {}}"#,
        )
        .expect("piece catalog fixture");
        let catalog = read_catalog(&pieces).expect("catalog parses");
        let holds = holds_ordinary_cards(&catalog);
        assert!(!holds);
        assert_eq!(
            ordinary_card_identity_in(&catalog, holds, "Midnight Clock"),
            CatalogCardIdentity::Unavailable
        );
        fs::remove_dir_all(directory).expect("catalog fixture cleanup");
    }
}
