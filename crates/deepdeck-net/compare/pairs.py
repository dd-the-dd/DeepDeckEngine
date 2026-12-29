"""Makes the local data of the comparison: `pairs.py <data> <decks.json> --reference DIR --python EXE [--kernel PYD]`.

`<decks.json>`: `{name: {"cards": [...]}}`, one entry per copy, each card with its Engine `rules`. Lists of players stay
on this machine: `<data>` is refused inside a repository. The pairs go from a few cards to whole decks, small first.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

FIELDS = ("name", "typeLine", "manaCost", "manaValue", "colors", "colorIdentity", "power", "toughness", "loyalty", "oracleText", "layout",
          "faces", "rules", "isSideboard", "section", "isToken", "isGamePiece", "isCompanion", "transformedFrom")
"""What a card says to the net; pictures, prices and ids stay behind."""


def main() -> None:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("data", type=Path)
    parser.add_argument("decks", type=Path)
    parser.add_argument("--reference", required=True, help="the frozen Python tree")
    parser.add_argument("--python", required=True, help="the interpreter that runs it")
    parser.add_argument("--kernel", default="")
    parser.add_argument("--plan", type=Path, help="the pairs: a JSON list of {name, a, b, capMb, note} (else each deck against itself)")
    args = parser.parse_args()
    data = args.data.resolve()
    if any((folder / ".git").exists() for folder in (data, *data.parents)):
        sys.exit(f"{data} is in a repository: decklists stay out of it")
    data.mkdir(parents=True, exist_ok=True)
    held: dict[str, Any] = json.loads(args.decks.read_text("utf-8"))
    decks = {name: [{**{k: c[k] for k in FIELDS if c.get(k) not in (None, "")}, "quantity": 1} for c in deck["cards"]] for name, deck in held.items()}
    if args.plan:
        pairs = json.loads(args.plan.read_text("utf-8"))
        wanted = {side["deck"] for p in pairs for side in (p["a"], p["b"])}
        if missing := wanted - set(decks):
            sys.exit(f"no such deck: {sorted(missing)}")
        decks = {name: cards for name, cards in decks.items() if name in wanted}
    else:
        pairs = [{"name": name, "a": {"deck": name}, "b": {"deck": name}} for name in decks]
    (data / "decks.json").write_text(json.dumps(decks, ensure_ascii=False), "utf-8")
    (data / "pairs.json").write_text(json.dumps({"reference": args.reference, "python": args.python, "kernel": args.kernel, "pairs": pairs},
                                                ensure_ascii=False, indent=1), "utf-8")
    print(f"{len(pairs)} pairs, {len(decks)} decks in {data}")


if __name__ == "__main__":
    main()
