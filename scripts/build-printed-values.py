#!/usr/bin/env python3
"""Build `data/printed-values/printed-values-v1.tsv` from a local card snapshot.

    python scripts/build-printed-values.py --snapshot PATH/default-cards.json

The snapshot is a Scryfall `oracle_cards` or `default_cards` bulk file (JSON
array or JSON lines) you already have: this script downloads nothing. The same
snapshot always gives the same bytes. Run it again when a set is released.

One line per card face that prints a value: its English name, a tab, then its
power and toughness (`2/3`, `*/1+*`), its loyalty (`L4`, `LX`) or its defense
(`D5`). Nothing else of the card is written. Faces of one name that print
different values keep one line each: the engine then trusts what it is sent.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

OUTPUT = Path(__file__).resolve().parents[1] / "data" / "printed-values" / "printed-values-v1.tsv"
# Tokens state their values where they are created; the others are not deck cards.
NOT_CARDS = {
    "token", "double_faced_token", "emblem", "art_series", "front_card", "planar", "scheme", "vanguard",
}


def cards(path: Path):
    with path.open(encoding="utf-8") as snapshot:
        for number, line in enumerate(snapshot, 1):
            line = line.strip().lstrip("[").rstrip(",")
            if line.endswith("}]"):
                line = line[:-1]
            if line in ("", "]"):
                continue
            if not (line.startswith("{") and line.endswith("}")):
                raise SystemExit(f"{path}:{number}: expected one card per line")
            yield json.loads(line)


def printed(face: dict, type_line: str) -> str | None:
    words = set(type_line.replace("\u2014", " ").split())
    # The snapshot repeats the creature's values on some of its spell parts.
    if words & {"Instant", "Sorcery"}:
        return None
    power, toughness = face.get("power"), face.get("toughness")
    values = []
    if power is not None and toughness is not None:
        values.append(f"{power}/{toughness}")
    if face.get("loyalty") is not None:
        values.append(f"L{face['loyalty']}")
    if face.get("defense") is not None:
        values.append(f"D{face['defense']}")
    if len(values) > 1 or any("\t" in value or value.count("/") > 1 for value in values):
        raise SystemExit(f"{face['name']}: unexpected printed values {values}")
    return values[0] if values else None


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--snapshot", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=OUTPUT)
    options = parser.parse_args()

    lines: set[str] = set()
    for card in cards(options.snapshot):
        if card["layout"] in NOT_CARDS:
            continue
        for face in card.get("card_faces") or [card]:
            value = printed(face, face.get("type_line") or card.get("type_line") or "")
            if value is not None:
                lines.add(f"{face['name']}\t{value}\n")
    if len(lines) < 15_000:
        raise SystemExit(f"only {len(lines)} faces print a value: the snapshot is not complete")
    options.output.parent.mkdir(parents=True, exist_ok=True)
    options.output.write_text("".join(sorted(lines)), encoding="utf-8", newline="\n")
    print(f"{len(lines)} faces, {options.output.stat().st_size} bytes: {options.output}")


if __name__ == "__main__":
    main()
