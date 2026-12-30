//! A print of the whole net of each fixture, order included: a change that adds a mechanic leaves those of the decks without
//! it as they were. Run by hand on the two commits (`cargo test --test rules net_prints -- --ignored --nocapture`), the lines
//! compared.

use super::*;
use deepdeck_net::build::builder::build_short_net;
use sha2::{Digest, Sha256};

#[test]
#[ignore = "a measure to compare between two commits"]
fn net_prints() {
    let mut files: Vec<_> =
        std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
            .expect("the fixtures")
            .map(|file| file.expect("a file").path())
            .filter(|path| path.to_string_lossy().ends_with("_ir.json"))
            .collect();
    files.sort();
    for path in files {
        let text = std::fs::read_to_string(&path).expect("a fixture");
        let deck = Cards::read(&text).four_of_all();
        for (form, build) in [
            (
                "agent",
                build_petri_net as fn(&[Ir], &[Ir], _, _, _, &Breath) -> PetriNet,
            ),
            ("compact", build_short_net),
        ] {
            let net = build(&deck, &deck, false, 0, None, &Breath::default());
            let print = Sha256::digest(net.to_ir().json(false).as_bytes());
            let name = path.file_name().expect("a name").to_string_lossy();
            println!(
                "NET|{name}|{form}|{} moves|{print:x}",
                net.transitions.len()
            );
        }
    }
}
