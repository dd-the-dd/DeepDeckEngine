//! The catalog's ordinary-card identity and Alchemy spellbooks never guess:
//! an unknown name is refused, a catalog of game pieces cannot decide, and
//! an empty or absent spellbook is absent.
use super::{
    CatalogCardIdentity, holds_ordinary_cards, ordinary_card_identity_in, read_catalog,
    spellbook_in,
};
use std::fs;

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
