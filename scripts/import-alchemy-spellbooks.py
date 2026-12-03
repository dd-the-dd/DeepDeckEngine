#!/usr/bin/env python3
"""Import Alchemy spellbooks into the local card catalog.

A spellbook is the fixed list of cards a `draft` or a `conjure ... from
SPELLBOOK` selects among. The engine reads it from the `spellbooks` map of
`data/cards-minimized.json` (`deepdeck-card-catalog::spellbook_card_names`),
keyed by the lowercase name of the card it belongs to (and of each face of
that card) or by the spellbook's own name (`the Three Pigs spellbook`).

This script never downloads anything. It reads local cached snapshots only:

* `--snapshot PATH` (repeatable): a cached JSON or JSONL(.gz) file of card
  objects. A card whose `all_parts` lists parts with
  `"component": "spellbook"` contributes those parts as its spellbook.
* `--mapping PATH` (repeatable): a cached JSON object `{book: [card names]}`
  for spellbooks a snapshot does not describe (named spellbooks).

Every card name of every spellbook must be an ordinary card of the catalog;
an unknown name fails the import instead of being written (the engine would
otherwise fail at conjure time). Book keys and card names are written
exactly; existing books are replaced, other catalog content is preserved.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import sys
from pathlib import Path


def read_text(path: Path) -> str:
    raw = path.read_bytes()
    if path.suffix == ".gz":
        raw = gzip.decompress(raw)
    # Strict UTF-8: a mis-decoded snapshot must not produce card names.
    return raw.decode("utf-8")


def snapshot_cards(path: Path):
    text = read_text(path)
    stripped = text.lstrip()
    if stripped.startswith("["):
        yield from json.loads(text)
        return
    if stripped.startswith("{") and "\n" not in stripped.strip():
        yield json.loads(text)
        return
    for line_number, line in enumerate(text.splitlines(), start=1):
        if not line.strip():
            continue
        try:
            yield json.loads(line)
        except json.JSONDecodeError as error:
            raise SystemExit(f"{path}:{line_number}: invalid JSON line: {error}")


def card_keys(card: dict) -> list[str]:
    keys = [card.get("name", "")]
    keys.extend(face.get("name", "") for face in card.get("card_faces") or [])
    return [key.strip().lower() for key in keys if key and key.strip()]


def snapshot_spellbooks(path: Path) -> dict[str, list[str]]:
    books: dict[str, list[str]] = {}
    for card in snapshot_cards(path):
        if not isinstance(card, dict):
            continue
        names = [
            part.get("name", "").strip()
            for part in card.get("all_parts") or []
            if part.get("component") == "spellbook" and part.get("name", "").strip()
        ]
        if not names:
            continue
        names = list(dict.fromkeys(names))
        for key in card_keys(card):
            books[key] = names
    return books


def mapping_spellbooks(path: Path) -> dict[str, list[str]]:
    data = json.loads(read_text(path))
    if not isinstance(data, dict):
        raise SystemExit(f"{path}: a spellbook mapping is a JSON object")
    books: dict[str, list[str]] = {}
    for book, names in data.items():
        if not isinstance(names, list) or not all(isinstance(name, str) for name in names):
            raise SystemExit(f"{path}: spellbook {book!r} must list card names")
        cleaned = list(dict.fromkeys(name.strip() for name in names if name.strip()))
        if not cleaned:
            raise SystemExit(f"{path}: spellbook {book!r} is empty")
        books[book.strip().lower()] = cleaned
    return books


def is_ordinary(printing: dict) -> bool:
    # The catalog's own rule (`is_ordinary_printing`).
    return (
        not printing.get("isToken")
        and not printing.get("isGamePiece")
        and printing.get("typeLine") is not None
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--catalog", type=Path, default=Path("data/cards-minimized.json"))
    parser.add_argument("--snapshot", type=Path, action="append", default=[])
    parser.add_argument("--mapping", type=Path, action="append", default=[])
    parser.add_argument("--dry-run", action="store_true")
    arguments = parser.parse_args()
    if not arguments.snapshot and not arguments.mapping:
        parser.error("give at least one local --snapshot or --mapping")

    catalog_text = read_text(arguments.catalog)
    catalog = json.loads(catalog_text)
    cards = catalog.get("cards") or {}
    ordinary = {
        name for name, printings in cards.items() if any(is_ordinary(p) for p in printings)
    }
    if not ordinary:
        raise SystemExit(f"{arguments.catalog}: the catalog holds no ordinary card")

    books: dict[str, list[str]] = {}
    sources = []
    for path in arguments.snapshot:
        books.update(snapshot_spellbooks(path))
        sources.append(path)
    for path in arguments.mapping:
        books.update(mapping_spellbooks(path))
        sources.append(path)

    unknown = sorted(
        {(book, name) for book, names in books.items() for name in names if name.lower() not in ordinary}
    )
    if unknown:
        for book, name in unknown[:50]:
            print(f"unknown spellbook card: {book!r} -> {name!r}", file=sys.stderr)
        raise SystemExit(f"{len(unknown)} spellbook card(s) are absent from the catalog")

    for path in sources:
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        print(f"input {path} sha256={digest}")
    print(f"spellbooks: {len(books)} books, {sum(map(len, books.values()))} entries")
    if arguments.dry_run:
        return 0
    merged = dict(catalog.get("spellbooks") or {})
    merged.update(books)
    catalog["spellbooks"] = dict(sorted(merged.items()))
    arguments.catalog.write_text(
        json.dumps(catalog, ensure_ascii=False, separators=(",", ":")), encoding="utf-8"
    )
    print(f"wrote {arguments.catalog}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
