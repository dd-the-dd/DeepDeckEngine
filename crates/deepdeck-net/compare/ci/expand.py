"""`expand.py <lists.json> <folder> [reference]`: the decks and the plan `pairs.py` reads, from lists written for this check (nobody plays them).

With the reference's tree, one more pair for each of its rule fixtures named in `lists.json`: four of each of its cards and of each basic
land, against the same. A fixture that tree does not have yet is told and left out.
"""

import json
import sys
from pathlib import Path

told = json.loads(Path(sys.argv[1]).read_text("utf-8"))
folder = Path(sys.argv[2])
folder.mkdir(parents=True, exist_ok=True)
decks = {name: {"cards": [told["cards"][card] for card, copies in cards.items() for _ in range(copies)]} for name, cards in told["lists"].items()}
pairs = list(told["pairs"])
if len(sys.argv) > 3:
    basics = [told["cards"][land] for land in ("Plains", "Island", "Swamp", "Mountain", "Forest")]
    # (a pair, its fixture, the cards taken from it: None for all)
    asked = [(name, name, None) for name in told["fixtures"]] + [(name, *said) for name, said in told["chosen"].items()]
    for name, fixture, chosen in asked:
        path = Path(sys.argv[3]) / "tests" / "fixtures" / f"{fixture}_ir.json"
        if not path.exists():
            print(f"no fixture {fixture} in this reference")
            continue
        cards = json.loads(path.read_text("utf-8"))["cards"]
        if chosen:
            cards = {card: cards[card] for card in chosen}
        # a basic land of the fixture is its own
        held = [{"name": card, **said} for card, said in cards.items()] + [b for b in basics if b["name"] not in cards]
        decks[name] = {"cards": [card for card in held for _ in range(4)]}
        pairs.append({"name": name, "a": {"deck": name}, "b": {"deck": name}})
(folder / "lists.json").write_text(json.dumps(decks, ensure_ascii=False), "utf-8")
(folder / "plan.json").write_text(json.dumps(pairs), "utf-8")
(folder / "pairs.txt").write_text("".join(f"{p['name']}\n" for p in pairs), "utf-8")
