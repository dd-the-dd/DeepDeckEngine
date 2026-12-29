//! Port of `castability.py`: the colours a fetch land finds. The simulator and `can_pay` serve odds with mana, which v5's
//! search for a deck's lines never asks (`_PieceSearch.curve` waives every cost).

use deepdeck_net::cards::cast_profile::{land_color_of, subtypes};
use deepdeck_net::{Ir, Map, Set, Sym};

fn joined(mut letters: Vec<char>) -> Sym {
    letters.sort_unstable();
    letters.dedup();
    letters.into_iter().collect::<String>().into()
}

/// Fetch land name -> the colours of the deck's lands it can find ("" for none).
pub fn fetch_colors(cards: &[Ir]) -> Map<Sym, Sym> {
    let line = |c: &Ir| {
        if c.get("typeLine").truthy() {
            c.get("typeLine").py_str()
        } else {
            String::new()
        }
    };
    let mut land_types: Map<Sym, Sym> = Map::default();
    for card in cards
        .iter()
        .filter(|c| c.get("profile").get("isLand").truthy())
    {
        let types = subtypes(&line(card));
        let colours = joined(
            types
                .iter()
                .filter_map(|t| land_color_of(t))
                .flat_map(str::chars)
                .collect(),
        );
        for t in types {
            land_types.insert(t, colours);
        }
    }
    cards
        .iter()
        .filter(|c| {
            c.get("profile").get("isLand").truthy()
                && c.get("profile").get("mana").get("fetch").truthy()
        })
        .map(|c| {
            let fetch: Set<Sym> = c
                .get("profile")
                .get("mana")
                .get("fetch")
                .items()
                .iter()
                .filter_map(Ir::sym)
                .collect();
            (
                c.get("name").py_str().into(),
                joined(
                    fetch
                        .iter()
                        .filter_map(|t| land_types.get(t))
                        .flat_map(|colours| colours.as_str().chars())
                        .collect(),
                ),
            )
        })
        .collect()
}
