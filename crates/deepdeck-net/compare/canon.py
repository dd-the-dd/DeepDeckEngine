"""One text for one value, the same as `deepdeck-agent-v5/examples/canon/mod.rs` writes: numbers as floats, `-0.0` as `0.0`, keys sorted.

A record is a line `kind TAB key TAB rank TAB json` (Python adds a column: the builder passes that made it). A file is
sorted by kind, then key; `rank` is the place the thing had in its own table.
"""

from __future__ import annotations

import json
import zlib
from collections.abc import Iterable, Mapping
from typing import Any

from deepdeck_examples.effect_graph.petri_net import Expr, Guard, Least, Lin, Transition, Unless


def number(x: Any) -> str:
    x = float(x) + 0.0
    return "Infinity" if x == float("inf") else "-Infinity" if x == float("-inf") else "NaN" if x != x else repr(x)


def weight(e: Any) -> str:
    if isinstance(e, Lin):
        parts = [number(e.const)] if e.const or not e.terms else []
        parts += [f"{number(coef)}*[{place}]{'!' if tax else ''}" for coef, place, tax in e.terms]
        return " + ".join(parts) + (f" (floor {number(e.floor)})" if e.floor else "")
    if isinstance(e, Unless):
        return f"unless [{e.place}] then ({weight(e.inner)})"
    if isinstance(e, Least):
        return f"least({weight(e.a)} | {weight(e.b)})"
    return repr(e)


def plain(x: Any) -> Any:
    """`x` as JSON may hold it."""
    if x is None or isinstance(x, (bool, str)):
        return x
    if isinstance(x, (int, float)):
        return float(x) + 0.0
    if isinstance(x, Mapping):
        return {k if isinstance(k, str) else repr(k): plain(v) for k, v in x.items()}
    if isinstance(x, (set, frozenset)):
        return [plain(v) for v in sorted(x, key=str)]
    if isinstance(x, Expr):
        return weight(x)
    if isinstance(x, Transition):
        return f"<{x.id}>"
    if isinstance(x, Guard):
        return guard(x)
    if isinstance(x, Iterable):
        return [plain(v) for v in x]
    return f"<{type(x).__name__}>"


def text(x: Any) -> str:
    return json.dumps(plain(x), sort_keys=True, separators=(",", ":"))


def arcs(held: Iterable[tuple[str, Any]]) -> list[list[str]]:
    return [[place, weight(w)] for place, w in held]


def guard(g: Any) -> list[str]:
    return [g.place, g.op, weight(g.rhs), g.family]


def move(t: Any) -> dict[str, Any]:
    out: dict[str, Any] = {"kind": t.kind, "label": t.label}
    if t.side is not None:
        out["side"] = t.side
    if t.card is not None:
        out["card"] = t.card
    for key in ("inputs", "reads", "outputs"):
        if getattr(t, key):
            out[key] = arcs(getattr(t, key))
    if t.generic is not None:
        out["generic"] = [t.generic[0], weight(t.generic[1])]
    if t.guards:
        out["guards"] = [guard(g) for g in t.guards]
    if t.resets:
        out["resets"] = list(t.resets)
    if t.transfers:
        out["transfers"] = [list(pair) for pair in t.transfers]
    if t.max_fires is not None:
        out["maxFires"] = t.max_fires
    if t.urgent:
        out["urgent"] = True
    if t.priority:
        out["priority"] = t.priority
    if t.batch:
        out["batch"] = True
    if t.provenance:
        out["provenance"] = t.provenance
    return out


def crc(lines: Iterable[str]) -> str:
    return f"{zlib.crc32(chr(10).join(lines).encode('utf-8')):08x}"


def order_of(marking: Mapping[str, float]) -> str:
    """The order of a marking's keys."""
    return crc(p for p, v in marking.items() if v)


def sum_of(marking: Mapping[str, float]) -> str:
    """The position itself, whatever its keys' order."""
    return crc(f"{p}={number(v)}" for p, v in sorted(marking.items()) if v)


def delta(before: Mapping[str, float], after: Mapping[str, float]) -> dict[str, float]:
    return {p: after.get(p, 0.0) for p in {**before, **after} if after.get(p, 0.0) != before.get(p, 0.0)}


class Out:
    """The file of one level."""

    def __init__(self, path: str) -> None:
        self.file = open(path, "w", encoding="utf-8", newline="\n", buffering=1 << 20)

    def put(self, kind: str, key: str, value: Any, rank: int = 0, told: str | None = None) -> None:
        row = [kind, json.dumps(key)[1:-1], str(rank), text(value)]
        self.file.write("\t".join(row if told is None else [*row, told]) + "\n")

    def close(self) -> None:
        self.file.close()
