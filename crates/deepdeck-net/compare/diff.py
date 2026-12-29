"""What differs between the two sides of one pair, by cause: `diff.py <folder> [--more CAUSE] [--groups 9]`.

The levels are read in order (small functions, cards, graph, net, walk, readers); the first that differs is told in
detail, the others in one line each: what comes after a wrong net says nothing. In the net, a difference is laid to
the builder pass that made, or last touched, that part of the move in Python; the groups come in the order of the
passes, then place, move, arc, guard, weight. It fits a page; `--more <number>` lists one group's cases.

`py1.*` (a second Python run under another hash seed), when there, says what Python does not decide itself.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from array import array
from collections import Counter, defaultdict
from collections.abc import Iterator
from typing import Any

LEVELS = ("small", "cards", "graph", "net", "walk", "readers")
WIDTH = 168
RANKS = ("table", "kind", "place", "move", "arc", "guard", "weight", "told", "order")
ARCS = {"inputs": "input", "reads": "read", "outputs": "output"}
CASES = 200
"""Cases kept a group; the count goes on."""

Row = tuple[str, str, str, str, str]
"""Kind, key, rank, json, passes."""


def rows(path: str) -> Iterator[Row]:
    with open(path, encoding="utf-8") as file:
        for line in file:
            kind, key, rank, value, *told = line.rstrip("\n").split("\t")
            yield kind, json.loads(f'"{key}"') if "\\" in key else key, rank, value, told[0] if told else ""


def paired(a: Iterator[Row], b: Iterator[Row]) -> Iterator[tuple[Row | None, Row | None]]:
    """The rows of two sorted files, side by side."""
    x, y = next(a, None), next(b, None)
    while x is not None or y is not None:
        if y is None or x is not None and x[:2] < y[:2]:
            yield x, None
            x = next(a, None)
        elif x is None or y[:2] < x[:2]:
            yield None, y
            y = next(b, None)
        else:
            yield x, y
            x, y = next(a, None), next(b, None)


def short(x: Any, width: int = 70) -> str:
    said = x if isinstance(x, str) else json.dumps(x, ensure_ascii=False)
    return said if len(said) <= width else said[:width - 1] + "…"


def zone(place: str) -> str:
    return place.split(":", 1)[0]


def listed(a: list[Any], b: list[Any]) -> tuple[list[Any], list[Any]]:
    """What each list has more than the other."""
    left, right = list(a), []
    for item in b:
        if item in left:
            left.remove(item)
        else:
            right.append(item)
    return left, right


def around(a: Any, b: Any) -> tuple[Any, Any]:
    """The first part that differs of two values."""
    while type(a) is type(b):
        if isinstance(a, dict):
            key = next((k for k in [*a, *b] if a.get(k) != b.get(k) or (k in a) != (k in b)), None)
            if key is None or key not in a or key not in b:
                return ({key: a[key]} if key in a else "—"), ({key: b[key]} if key in b else "—")
            a, b = a[key], b[key]
        elif isinstance(a, list):
            at = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), None)
            if at is None:
                n = min(len(a), len(b))
                return (a[n] if len(a) > n else f"{n} items"), (b[n] if len(b) > n else f"{n} items")
            a, b = a[at], b[at]
        else:
            break
    return a, b


class Groups:
    """The differences of one level, by cause."""

    def __init__(self, order: list[str]) -> None:
        self.at = {name: i for i, name in enumerate(order)}
        self.held: dict[tuple[int, int, str, str], list[Any]] = {}

    def add(self, by: str, rank: str, cause: str, key: str, py: Any, rs: Any) -> None:
        group = self.held.setdefault((self.at.get(by, len(self.at)), RANKS.index(rank), by, cause), [0, []])
        group[0] += 1
        if len(group[1]) < CASES:
            group[1].append((key, py, rs))

    def sorted(self) -> list[tuple[str, str, int, list[Any]]]:
        return [(key[2], key[3], *self.held[key]) for key in sorted(self.held)]


def steady(x: Any) -> Any:
    """A value whose lists are in one order, whatever theirs was."""
    if isinstance(x, dict):
        return {k: steady(v) for k, v in x.items()}
    return sorted((steady(v) for v in x), key=json.dumps) if isinstance(x, list) and len(x) > 1 and not isinstance(x[0], str) else x


def pass_of(told: str, field: str) -> str:
    """The pass that last touched this part of a move, or made it."""
    made, *changes = told.split(",")
    touched = [c.split(":", 1)[1] for c in changes if c.split(":", 1)[0] == field]
    return touched[0] if touched else made


def a_move(groups: Groups, key: str, a: dict[str, Any], b: dict[str, Any], told: str) -> None:
    """Every cause for which one move differs."""
    for field in sorted({*a, *b}):
        x, y = a.get(field), b.get(field)
        if x == y:
            continue
        if field in ARCS or field in {"guards", "resets", "transfers", "generic"}:
            by, what = pass_of(told, field if field != "generic" else "rest"), ARCS.get(field, field.rstrip("s"))
        else:
            by, what = pass_of(told, "provenance" if field == "provenance" else "rest"), field
        if field in ARCS:
            left, right = listed(x or [], y or [])
            if not left and not right:
                groups.add(by, "order", f"{what} arcs in another order", key, short(x), short(y))
            for arc in left:
                other = next((o for o in right if o[0] == arc[0]), None)
                if other is None:
                    groups.add(by, "arc", f"{what} arc missing in Rust ({zone(arc[0])})", key, arc, None)
                else:
                    right.remove(other)
                    groups.add(by, "weight", f"{what} arc's weight ({zone(arc[0])})", key, arc, other)
            for arc in right:
                groups.add(by, "arc", f"{what} arc only in Rust ({zone(arc[0])})", key, None, arc)
        elif field == "guards":
            left, right = listed(x or [], y or [])
            if not left and not right:
                groups.add(by, "order", "guards in another order", key, short(x), short(y))
            for g in left:
                other = next((o for o in right if o[:2] == g[:2]), None)
                if other is None:
                    groups.add(by, "guard", f"guard missing in Rust ({zone(g[0])} {g[1]})", key, g, None)
                else:
                    right.remove(other)
                    part = "right side" if other[3] == g[3] else "family"
                    groups.add(by, "guard", f"guard's {part} ({zone(g[0])} {g[1]})", key, g, other)
            for g in right:
                groups.add(by, "guard", f"guard only in Rust ({zone(g[0])} {g[1]})", key, None, g)
        elif field == "provenance":
            for name in sorted({*(x or {}), *(y or {})}):
                p, r = (x or {}).get(name, "—"), (y or {}).get(name, "—")
                if p != r:
                    groups.add(by, "told", f"provenance.{name}", key, *around(p, r))
        else:
            groups.add(by, "move", f"the move's {what}", key, x, y)


def the_net(folder: str, noise: set[tuple[str, str]], say: list[str]) -> tuple[Groups, int]:
    with open(f"{folder}/py.passes.json", encoding="utf-8") as file:
        passes = json.load(file)
    groups = Groups(["start", *passes["order"]])
    dropped = passes["dropped"]
    missing: dict[int, tuple[str, str]] = {}
    extra: list[tuple[str, int, dict[str, Any]]] = []
    makers: dict[str, Counter[str]] = defaultdict(Counter)
    merged: dict[str, str] = {}
    counts: Counter[str] = Counter()
    ranks: dict[str, tuple[array[int], array[int]]] = {k: (array("q"), array("q")) for k in "KPT"}

    def body(value: dict[str, Any]) -> int:
        return hash(json.dumps({k: v for k, v in value.items() if k != "label"}, sort_keys=True))

    for x, y in paired(rows(f"{folder}/py.net.tsv"), rows(f"{folder}/rs.net.tsv")):
        kind, key = (x or y)[:2]  # type: ignore[index]
        counts[f"py{kind}"] += x is not None
        counts[f"rs{kind}"] += y is not None
        if x is not None and kind == "T":
            makers[key.split(":", 1)[0]][x[4].split(",", 1)[0]] += 1
            if '"merged":' in x[3]:
                merged.update(dict.fromkeys(json.loads(x[3])["provenance"].get("merged") or [], key))
        if x is not None and y is not None:
            if kind in ranks:
                ranks[kind][0].append(int(x[2]))
                ranks[kind][1].append(int(y[2]))
            if x[3] == y[3]:
                counts[f"same{kind}"] += 1
                continue
        a, b = (json.loads(r[3]) if r else None for r in (x, y))
        if (kind, key) in noise:
            a, b = steady(a), steady(b)
            if a == b:
                counts["noise"] += 1
                continue
        if kind == "!":
            groups.add("start", "table", "the net could not be built", key, a, b)
        elif kind == "N":
            table = key.split("|", 1)[0]
            how = "missing in Rust" if b is None else "only in Rust" if a is None else "differs"
            groups.add("numbers.attach", "table", f"table {table}: {how}", key, *around(a, b))
        elif kind == "V":
            if a is None or b is None or a["id"] != b["id"]:
                groups.add("numbers.attach", "move", "derived moves: another list", key, a and a["id"], b and b["id"])
            else:
                a_move(groups, f"{key} {a['id']}", a["move"], b["move"], "numbers.attach")
        elif kind in "KP":
            by, what = (x[4] if x else ""), {"K": "kind", "P": "place"}[kind]
            if a is None or b is None:
                name = zone(key) if kind == "P" else key.split("|")[0]
                groups.add(by or "start", what, f"{what} {'missing' if b is None else 'only'} in Rust ({name})", key, a, b)
            else:
                for field in sorted({*a, *b}):
                    if a.get(field) != b.get(field):
                        groups.add(by, what, f"{what}'s {field}", key, a.get(field), b.get(field))
        elif b is None and a is not None and x is not None:
            missing[body(a)] = (key, x[4])
            groups.add(x[4].split(",", 1)[0], "move", f"move missing in Rust ({zone(key)})", key, a["label"], None)
        elif a is None and b is not None:
            extra.append((key, body(b), {"kind": b["kind"], "label": b["label"]}))
        elif a is not None and b is not None and x is not None:
            counts["changed"] += 1
            a_move(groups, key, a, b, x[4])
    for key, content, told in extra:
        if content in missing:
            other, by = missing[content]
            groups.add(by.split(",", 1)[0], "move", f"the same move under another id ({zone(key)})", key, other, key)
        elif key in merged:
            groups.add("merge_duplicates", "move", "not merged in Rust", key, f"merged into {merged[key]}", told["label"])
        elif key in dropped:
            groups.add(dropped[key], "move", "dropped in Python, kept in Rust", key, None, told["label"])
        else:
            made = makers[key.split(":", 1)[0]].most_common(1)
            groups.add(made[0][0] if made else "start", "move", f"move only in Rust ({zone(key)}; pass guessed)", key, None, told["label"])
    for kind, name in (("K", "kinds"), ("P", "places"), ("T", "moves")):
        a_ranks, b_ranks = ranks[kind]
        order = sorted(range(len(a_ranks)), key=a_ranks.__getitem__)
        breaks = [i for i, j in zip(order, order[1:]) if b_ranks[i] > b_ranks[j]]
        if breaks:
            by = "start"
            at = a_ranks[breaks[0]]
            first = next(((r[1], r[4]) for r in rows(f"{folder}/py.net.tsv") if r[0] == kind and int(r[2]) == at), ("?", ""))
            by = first[1].split(",", 1)[0] or by
            groups.add(by, "order", f"{name} listed in another order ({len(breaks)} breaks)", first[0], f"rank {at}", f"rank {b_ranks[breaks[0]]}")
    say.append(f"net: moves {counts['pyT']} in Python, {counts['rsT']} in Rust, {counts['sameT']} the same, {counts['changed']} changed; "
               f"places {counts['pyP']}/{counts['rsP']}, kinds {counts['pyK']}/{counts['rsK']}"
               + (f"; {counts['noise']} the same but for an order Python does not decide itself" if counts["noise"] else ""))
    return groups, sum(g[0] for g in groups.held.values())


def the_rest(folder: str, level: str, noise: set[tuple[str, str]], say: list[str]) -> tuple[Groups, int]:
    """A level of questions and answers: by question field, then by what kind of difference."""
    groups = Groups([])
    names = {"S": "function", "C": "card", "G": "graph", "W": "position", "D": "decision", "L": "deck's lines", "R": "reader", "X": "game", "!": "stopped"}
    n = same = stopped = 0
    for x, y in paired(rows(f"{folder}/py.{level}.tsv"), rows(f"{folder}/rs.{level}.tsv")):
        n += 1
        if x is not None and y is not None and x[3] == y[3]:
            same += 1
            continue
        kind, key = (x or y)[:2]  # type: ignore[index]
        if (kind, key) in noise:
            same += 1
            continue
        a, b = (json.loads(r[3]) if r else None for r in (x, y))
        what = names.get(kind, kind)
        if a and b and "raised" in a and "raised" in b and reason(a["raised"]) == reason(b["raised"]):
            same += 1  # both stop, for the same reason
            stopped += 1
            continue
        if a is None or b is None:
            groups.add(what, "table", f"{what}: {'missing' if b is None else 'only'} in Rust", key, short(a), short(b))
            continue
        if kind == "S":
            groups.add(what, "table", f"{a[0]}", key, a[1], b[1])
            continue
        if kind == "G":
            a, b = ({"": v} if not isinstance(v, dict) else v for v in (a, b))
            what = key.split("|", 1)[0]
        for field in [f for f in dict.fromkeys([*a, *b]) if a.get(f) != b.get(f)]:
            p, r = a.get(field), b.get(field)
            fails = [isinstance(v, dict) and "raised" in v for v in (p, r)]
            if all(fails):
                groups.add(what, "order", f"{what}.{field}: both stop", key, p, r)
            elif any(fails):
                said = short(r["raised"] if fails[1] else p["raised"], 60)
                groups.add(what, "table", f"{what}.{field}: {'Rust' if fails[1] else 'Python'} stops: {said}", key, short(p), short(r))
            elif isinstance(p, list) and isinstance(r, list) and p and listed(p, r) == ([], []):
                groups.add(what, "order", f"{what}.{field}: another order", key, *around(p, r))
            elif kind in "WD" and field in {"fire", "settle", "held", "order"} and only_order(p, r):
                groups.add(what, "order", f"{what}.{field}: the same marking, its keys in another order", key, "", "")
            else:
                more = f" of a {p[0].split(':', 1)[0]}" if field == "fire" and p and r else ""
                groups.add(what, "move", f"{what}.{field}{more}", key, *around(p, r))
    say.append(f"{level}: {n} asked, {same} the same" + (f" ({stopped} where both stop for the same reason)" if stopped else ""))
    return groups, n - same


def reason(said: str) -> str:
    """Why a side stopped, without the kind of error Python names or the line Rust does."""
    return re.sub(r"^(\w+(Error|Exception): |crates/\S+:\d+ )", "", said)


def only_order(p: Any, r: Any) -> bool:
    return isinstance(p, str) or isinstance(p, list) and isinstance(r, list) and len(p) == len(r) and p[:-1] == r[:-1]


def unsure(folder: str, level: str) -> set[tuple[str, str]]:
    """What Python answers differently under two hash seeds."""
    other = f"{folder}/py1.{level}.tsv"
    if not os.path.exists(other):
        return set()
    # (the walks draw their moves from the net: they are compared key by key, and stay the same if the net does)
    return {(x or y)[:2] for x, y in paired(rows(f"{folder}/py.{level}.tsv"), rows(other)) if x is None or y is None or x[3] != y[3]}  # type: ignore[index,misc]


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("folder")
    parser.add_argument("--groups", type=int, default=9)
    parser.add_argument("--more", type=int, default=0, help="the cases of this group (its number)")
    parser.add_argument("--level", default="", help="look at this level whatever the ones before say")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")  # type: ignore[union-attr]
    say: list[str] = []
    shown: tuple[str, Groups] | None = None
    for level in [args.level] if args.level else LEVELS:
        if not all(os.path.exists(f"{args.folder}/{side}.{level}.tsv") for side in ("py", "rs")):
            say.append(f"{level}: not compared")
            continue
        noise = unsure(args.folder, level)
        groups, wrong = (the_net(args.folder, noise, say) if level == "net" else the_rest(args.folder, level, noise, say))
        if wrong and shown is None:
            shown = level, groups
    print(f"{os.path.basename(os.path.abspath(args.folder))}")
    print("\n".join(line[:WIDTH] for line in say))
    if shown is None:
        compared = any(not line.endswith("not compared") for line in say)
        print("no difference" if compared else "nothing compared")
        return 0 if compared else 1
    level, groups = shown
    held = groups.sorted()
    if args.more:
        by, cause, count, cases = held[args.more - 1]
        print(f"\n{level} {args.more}. {by} — {cause}: {count}")
        for key, py, rs in cases[:18]:
            print(f"  {short(key, WIDTH - 2)}\n    py {short(py, WIDTH - 7)}\n    rs {short(rs, WIDTH - 7)}")
        return 1
    print(f"\n{level}: {sum(g[2] for g in held)} differences, {len(held)} causes" + (f"; the first pass that differs: {held[0][0]}" if level == "net" else ""))
    for i, (by, cause, count, cases) in enumerate(held[:args.groups], 1):
        key, py, rs = cases[0]
        print(f"{i}. [{by}] {cause}: {count}"[:WIDTH])
        print(f"     {short(key, WIDTH - 5)}")
        print(f"     py {short(py, WIDTH - 8)}")
        print(f"     rs {short(rs, WIDTH - 8)}")
    if len(held) > args.groups:
        rest = held[args.groups:]
        print(f"… {len(rest)} more causes, {sum(g[2] for g in rest)} differences, from {len({g[0] for g in rest})} passes (--groups, --more)")
    return 1


if __name__ == "__main__":
    sys.exit(main())
