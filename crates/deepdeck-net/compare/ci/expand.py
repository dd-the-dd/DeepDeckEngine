"""`expand.py <lists.json> <folder>`: the decks and the plan `pairs.py` reads, from lists written for this check (nobody plays them)."""

import json
import sys
from pathlib import Path

told = json.loads(Path(sys.argv[1]).read_text("utf-8"))
folder = Path(sys.argv[2])
folder.mkdir(parents=True, exist_ok=True)
decks = {name: {"cards": [told["cards"][card] for card, copies in cards.items() for _ in range(copies)]} for name, cards in told["lists"].items()}
(folder / "lists.json").write_text(json.dumps(decks, ensure_ascii=False), "utf-8")
(folder / "plan.json").write_text(json.dumps(told["pairs"]), "utf-8")
