"""The Python side of the comparison: `dump_python.py <pair.json> <folder> <levels>` (`run.py` runs it).

The frozen reference is read from outside (`PYTHONPATH`), never changed: the passes of `NetBuilder.build` are
wrapped here, to tell which one made, changed or dropped each move, place and kind. Levels, each a file
`<name>.<level>.tsv` (`canon.py`): `small`, `cards`, `graph`, `net`, `walk`, `readers`. The levels that need a
question asked (`small`, `walk`, `readers`) leave it in `ask.<level>.tsv` for the Rust side.
"""

from __future__ import annotations

import argparse
import importlib.util
import inspect
import itertools
import json
import random
import re
import struct
import sys
import time
import zlib
from collections import Counter
from collections.abc import Callable, Iterable, Mapping
from typing import Any

import deepdeck_examples.effect_graph as package

INF = float("inf")
DERIVED = 17
LARGE = 15_000
"""Moves beyond which a net gets fewer walks and no relaxation (v5 asks it nothing)."""
HELPERS = {"protections", "_presence_rhs", "_tally_rhs"}
SAME = {"mana_ability": "abilities", "activated": "abilities", "equip": "abilities", "basic_mana": "abilities",
        "trigger": "triggers"}


def use_kernel(path: str) -> None:
    """The compiled kernel of another folder (the same `.pyx`), as if it were built in place."""
    name = "deepdeck_examples.effect_graph._netkernel"
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    package._netkernel = module  # type: ignore[attr-defined]


def answer(work: Callable[[], Any]) -> Any:
    try:
        return work()
    except Exception as error:  # an answer too: Rust stops there as well, or it is a difference
        return {"raised": f"{type(error).__name__}: {error}"[:200]}


def exact(x: Any) -> Any:
    """A count for Rust to read: a whole number as it is, any other by its bits."""
    x = float(x)
    return x if abs(x) < 1e15 and x == int(x) and (x or struct.pack(">d", x) == bytes(8)) else struct.pack(">d", x).hex()


# ---- the builder's passes, watched from outside


class Passes:
    """What each pass of the build under way did: found by comparing the net's tables between two passes."""

    def __init__(self) -> None:
        self.order: list[str] = []
        self.reset(None)

    def reset(self, net: Any) -> None:
        self.net, self.now, self.depth = net, "start", 0
        self.seen: dict[str, tuple[Any, ...]] = {}
        self.moves: dict[str, list[str]] = {}
        self.dropped: dict[str, str] = {}
        self.places: dict[str, str] = {}
        self.kinds: dict[Any, str] = {}
        self.late: dict[int, str] = {}
        self.counts: dict[str, Counter[str]] = {}

    @staticmethod
    def print_of(t: Any) -> tuple[Any, ...]:
        def held(items: Any) -> int:
            return hash(tuple(map(id, items)))
        return (id(t.provenance), hash((t.kind, t.card, t.label, t.max_fires, t.urgent, t.priority, t.batch, id(t.generic))),
                held(t.inputs), held(t.reads), held(t.outputs), held(t.guards), held(t.resets), held(t.transfers))

    FIELDS = ("provenance", "rest", "inputs", "reads", "outputs", "guards", "resets", "transfers")

    def look(self) -> None:
        """Whatever changed since the last look was done by `now`."""
        net, now = self.net, self.now
        if net is None:
            return
        told = self.counts.setdefault(now, Counter())
        seen, moves = self.seen, self.moves
        listed = dict.items(net.transitions)
        for tid, t in listed:
            is_now, was = self.print_of(t), seen.get(tid)
            if was == is_now:
                continue
            seen[tid] = is_now
            if was is None:
                moves[tid] = [now]
                told["made"] += 1
            else:
                moves[tid] += [f"{field}:{now}" for field, a, b in zip(self.FIELDS, was, is_now) if a != b]
                told["changed"] += 1
        if len(seen) > len(listed):
            for tid in [tid for tid in seen if not dict.__contains__(net.transitions, tid)]:
                del seen[tid], moves[tid]
                self.dropped[tid] = now
                told["dropped"] += 1
        for table, made in ((net.places, self.places), (net.kinds, self.kinds)):
            if len(table) != len(made):
                for key in [key for key in table if key not in made]:
                    made[key] = now
                for key in [key for key in made if key not in table]:
                    del made[key]

    def enter(self, name: str) -> None:
        name = SAME.get(name, name)
        if name != self.now:
            self.look()
            self.now = name
        if name not in self.order:
            self.order.append(name)

    def wrap(self, name: str, work: Callable[..., Any]) -> Callable[..., Any]:
        def inside(*args: Any, **more: Any) -> Any:
            if self.depth == 0:
                self.enter(name)
            self.depth += 1
            try:
                return work(*args, **more)
            finally:
                self.depth -= 1
        return inside

    def watch(self) -> None:
        from deepdeck_examples.effect_graph import petri_builder
        plain = petri_builder.NetBuilder
        source = inspect.getsource(plain.build)
        names = [n for n in dict.fromkeys(re.findall(r"\bself\.(\w+)\(", source)) if n not in HELPERS]

        def build(builder: Any) -> Any:
            self.reset(builder.net)
            net = plain.build(builder)
            self.look()
            for table, told in (("_presence_guards", "late:presence"), ("_count_guards", "late:count"), ("_tally_guards", "late:tally")):
                self.late.update((id(row[0]), told) for row in getattr(builder, table))
            self.seen = {}
            return net

        watched = {name: self.wrap(name, getattr(plain, name)) for name in names}
        petri_builder.NetBuilder = type("NetBuilder", (plain,), {**watched, "build": build})
        petri_builder.add_control_net = self.wrap("add_control_net", petri_builder.add_control_net)
        petri_builder.merge_duplicates = self.wrap("merge_duplicates", petri_builder.merge_duplicates)
        petri_builder.numbers.attach = self.wrap("numbers.attach", petri_builder.numbers.attach)

    def told(self, tid: str, t: Any) -> str:
        late = {f"guards:{self.late[id(g)]}" for g in t.guards if id(g) in self.late}
        return ",".join([*self.moves.get(tid, ["?"]), *sorted(late)])


# ---- the levels


def small(ask: Out, out: Out) -> None:
    rng = random.Random(11)
    floats = [0.0, -0.0, 0.5, 1.5, 2.5, 1e16, 1e15, 123456789012345680.0, 1e-5, 0.0001, 1e22, 1e23, 5e-324, 1.7976931348623157e308, 0.1 + 0.2]
    for _ in range(3000):
        floats += [rng.randint(-10**6, 10**6) / rng.choice((2, 3, 7, 8, 1000)), rng.gauss(0, 1), rng.random() * 10.0 ** rng.randint(-20, 20)]
    texts = ["", "a", "it's", 'say "x"', "both ' and \"", "back\\slash", "tab\tline\n", "é — ·", "\x7f\xa0\xad", "日本", "\U0001f600"]
    asks: list[list[Any]] = []
    for x in floats:
        asks += [["repr", exact(x)], ["g", exact(x)], ["+g", exact(x)], ["round", exact(x), rng.randint(0, 6)]]
        if abs(x) < 1e15:
            asks.append(["roundInt", exact(x)])
        asks.append(["//f", exact(x), exact(rng.choice((1.0, 2.0, 3.0, 0.5, -2.0)))])
    for _ in range(500):
        a, b = rng.randint(-50, 50), rng.choice([-7, -3, -1, 1, 2, 5, 9])
        asks += [["//", a, b], ["%", a, b]]
    for each in texts:
        asks += [["crc", each], ["reprText", each], ["json", each]]
    for i in range(1000):
        seed: Any = rng.choice([i, -i, i * 10**9 + 7, 2**32, f"seed {i}", "é"])
        draws = []
        for _ in range(12):
            n = rng.choice((1, 2, 7, 21, 60, 300))
            draws.append(rng.choice((["random"], ["bits", rng.randint(1, 64)], ["below", n], ["choice", n], ["shuffle", n],
                                     ["sample", n, rng.randint(0, n)], ["weighted", [exact(rng.random()) for _ in range(rng.randint(1, 6))]])))
        asks.append(["random", seed, draws])

    def back(x: Any) -> float:
        return struct.unpack(">d", bytes.fromhex(x))[0] if isinstance(x, str) else float(x)

    def drawn(r: random.Random, draw: list[Any]) -> Any:
        items = list(range(draw[1])) if len(draw) > 1 and isinstance(draw[1], int) else []
        if draw[0] == "random":
            return r.random()
        if draw[0] == "bits":
            return str(r.getrandbits(draw[1]))
        if draw[0] == "below":
            return r._randbelow(draw[1])  # type: ignore[attr-defined]
        if draw[0] == "choice":
            return r.choice(items)
        if draw[0] == "shuffle":
            r.shuffle(items)
            return items
        if draw[0] == "sample":
            return r.sample(items, draw[2])
        return r.choices(range(len(draw[1])), [back(w) for w in draw[1]])[0]

    def one(op: str, *args: Any) -> Any:
        if op == "random":
            r = random.Random(args[0])
            return [drawn(r, d) for d in args[1]]
        if op in {"crc", "reprText", "json"}:
            return {"crc": lambda s: zlib.crc32(s.encode()), "reprText": repr, "json": json.dumps}[op](args[0])
        a = back(args[0])
        return {"round": lambda: round(a, args[1]), "roundInt": lambda: round(a), "repr": lambda: repr(a), "g": lambda: f"{a:g}",
                "+g": lambda: f"{a:+g}", "//": lambda: args[0] // args[1], "%": lambda: args[0] % args[1],
                "//f": lambda: a // back(args[1])}[op]()

    for i, asked in enumerate(asks):
        ask.put("S", f"{i:06}", asked)
        out.put("S", f"{i:06}", [asked[0], answer(lambda: one(*asked))])


def cards(a: list[Any], b: list[Any], out: Out) -> None:
    from deepdeck_examples.effect_graph.cast_profile import cast_profile
    from deepdeck_examples.effect_graph.game_pieces import inline_tokens, named_tokens
    from deepdeck_examples.effect_graph.repeated_process import processes
    by_name: dict[str, Any] = {}
    for card in [*a, *b]:
        by_name.setdefault(str(card.get("name")), card)
    for name, card in sorted(by_name.items()):
        rules = card.get("rules")
        out.put("C", name, {
            "profile": answer(lambda: cast_profile(card)), "inline": answer(lambda: inline_tokens(rules)),
            "named": answer(lambda: named_tokens(rules)), "processes": answer(lambda: list(processes(card))),
            "json": crc([json.dumps(rules, sort_keys=True)]), "repr": crc([repr(rules)])})


def graph(a: list[Any], b: list[Any], out: Out) -> None:
    from deepdeck_examples.effect_graph.graph import build_effect_graph
    rows: list[tuple[str, Any]] = []
    for name, part in build_effect_graph(a, b).items():
        if isinstance(part, Mapping) and part:
            rows += [(f"{name}|{key}", v) for key, v in part.items()]
        elif isinstance(part, (list, tuple)) and part:
            rows += [(f"{name}|{i:06}" if v.get("id") is None else f"{name}|{v['id']}", v) for i, v in enumerate(part)]
        else:
            rows.append((name, part))
    ranked(out, "G", rows)


def ranked(out: Out, kind: str, rows: Iterable[tuple[str, Any]], told: Mapping[str, str] | None = None) -> None:
    held = sorted(((key, i, value) for i, (key, value) in enumerate(rows)), key=lambda row: (row[0], row[1]))
    for key, i, value in held:
        out.put(kind, key, value, i, None if told is None else told.get(key, "?"))


def a_kind(info: Mapping[str, Any]) -> dict[str, Any]:
    out = {k: v for k, v in info.items() if k in {"power", "toughness"} or v and k not in {"colors", "mayAttack", "turnOf"}}
    out["keywords"] = sorted(info["keywords"])
    if not out["keywords"]:
        del out["keywords"]
    if "colorsSet" in out:
        out["colorsSet"] = sorted(out["colorsSet"])
    if info.get("mayAttack") is not None:
        out["mayAttack"] = info["mayAttack"]
    if "turnOf" in info:
        out["turnOf"] = "nobody" if info["turnOf"] is None else info["turnOf"]
    if info.get("colors") is not None:
        out["colors"] = sorted(info["colors"])
    return out


def tables(net: Any) -> list[tuple[str, Any]]:
    out: list[tuple[str, Any]] = [("players", net.players)]

    def put(table: str, held: Mapping[Any, Any], show: Callable[[Any], Any] = lambda v: v) -> None:
        for key, v in held.items():
            out.append((f"{table}|{key if isinstance(key, str) else '|'.join(map(str, key))}", show(v)))

    def full(held: Mapping[Any, Any]) -> dict[Any, Any]:
        return {k: v for k, v in held.items() if v}

    put("pairs", net.pairs)
    put("resolvers", full(net.resolvers), lambda moves: [t.id for t in moves])
    put("counterGrants", full(net.counter_grants))
    put("equipment", net.equipment)
    put("poisonKeywords", net.poison_keywords)
    put("asks", full(net.asks))
    put("arrivals", full(net.arrivals))
    put("shields", full(net.shields))
    put("counted", net.counted)
    put("countedPer", net.counted_per)
    put("countUnborn", {f"{i:06}": row for i, row in enumerate(net.count_unborn)})
    put("castCounts", net.cast_counts)
    put("firedOnce", net.fired_once)
    put("wished", net.wished)
    put("families", net.families)
    put("unclassified", net.unclassified)
    put("unread", net.unread)
    put("aimless", dict.fromkeys(net.aimless, True))
    put("baseKinds", dict.fromkeys(net.builder_base_kinds, True))
    put("cards", net.cards, lambda c: {
        "presence": arcs(c["presence"]), "power": c["power"], "creature": c["creature"], "land": c["land"], "rules": len(c["rules"]),
        "gated": [[p, guard(g), arcs(held)] for p, g, held in c.get("gated", [])]})
    return out


def the_net(net: Any, passes: Passes, out: Out) -> None:
    from deepdeck_examples.effect_graph.numbers import optimistic
    from deepdeck_examples.effect_graph.petri_net import NAMING
    ranked(out, "K", ((f"{s}|{k}", a_kind(info)) for (s, k), info in net.kinds.items()),
           {f"{s}|{k}": made for (s, k), made in passes.kinds.items()})
    ranked(out, "N", tables(net))
    for rank, p in sorted(enumerate(net.places.values()), key=lambda row: row[1].id):
        out.put("P", p.id, {"kind": p.kind, "side": p.side, "label": p.label, "conserved": p.conserved}, rank, passes.places.get(p.id, "?"))
    listed = sorted(enumerate(dict.values(net.transitions)), key=lambda row: row[1].id)
    for rank, t in listed:
        out.put("T", t.id, move(t), rank, passes.told(t.id, t))
    for _, t in listed:
        if not t.provenance.get("openNumber") and zlib.crc32(t.id.encode()) % DERIVED:
            continue
        try:
            made = list(net.transitions.payments(t))
            made += [x for name in dict(t.provenance.get("names") or ()) if (x := net.transitions.payment(f"{t.id}{NAMING}{name}"))]
            made += itertools.islice(net.transitions.numbers.larger(t), 2)
            rows = [(x.id, move(x)) for x in made]
            best = optimistic(net, t)
            rows += [("~optimistic", move(best))] if best is not None else []
        except Exception as error:
            rows = [("!", {"raised": f"{type(error).__name__}: {error}"[:200]})]
        for i, (name, value) in enumerate(rows):
            out.put("V", f"{t.id} >{i:02}", {"id": name, "move": value})


def dealt(net: Any, decks: Mapping[str, list[Any]], rng: random.Random) -> dict[str, float]:
    """A start: hands and libraries named, a few lands and creatures in play, any main phase or attack."""
    from deepdeck_examples.effect_graph.petri import initial_marking
    active = rng.choice(net.players)
    m = initial_marking(net, active=active, step=rng.choice(("main1", "main1", "main1", "upkeep", "declareAttackers", "main2")),
                        life=rng.choice((20, 20, 12, 5)))

    def add(place: str, n: float = 1) -> None:
        if place in net.places:
            m[place] = m.get(place, 0) + n

    for side in net.players:
        main = [str(c.get("name")) for c in decks[side] if not c.get("isSideboard") and c.get("section") != "sideboard"]
        rng.shuffle(main)
        cards = {name: net.cards.get(f"{side}:{name}") or {} for name in main}
        play = [n for n in main if cards[n].get("land")][:rng.randint(0, 5)]
        play += [n for n in main if cards[n].get("creature") and not cards[n].get("land") and (side, n) in net.kinds][:rng.randint(0, 3)]
        for name in play:
            main.remove(name)
            add(f"bf:{side}:{name}")
            add(f"perms:{side}")
            add(f"{'lands' if cards[name].get('land') else 'creatures'}:{side}")
        hand, main = main[:7], main[7:]
        dead, main = main[:rng.randint(0, 6)], main[6:]
        for zone, held in (("hand", hand), ("gy", dead), ("lib", main)):
            for name in held:
                add(f"{zone}:{side}:{name}")
            m[f"{zone}:{side}"] = len(held)
        m[f"libSize:{side}"] = len(main)
        for color in rng.sample("WUBRGC", 2):
            n = rng.choice((0, 0, 1, 3))
            if n:
                add(f"mana:{side}:{color}", n)
                add(f"mana:{side}", n)
    return {p: v for p, v in m.items() if v}


def decision(decks: Mapping[str, list[Any]], rng: random.Random) -> dict[str, Any]:
    """The view of a position no game reached: enough of the Engine's shape for the reader."""
    count = itertools.count(1)

    def cards(who: str, held: Iterable[Any], **more: Any) -> list[dict[str, Any]]:
        return [{"instanceId": f"{who}-{next(count)}", "controller": who, "owner": who, "tapped": rng.random() < .3,
                 "summoningSick": rng.random() < .3, "definition": c, **more} for c in held]

    players, step = [], rng.choice(("precombatMain", "postcombatMain", "declareAttackers", "declareBlockers", "end", "upkeep"))
    turn = rng.randint(1, 9)
    events = []
    for who, side in (("p1", "me"), ("p2", "opponent")):
        main = [c for c in decks[side] if not c.get("isSideboard") and c.get("section") != "sideboard"]
        rng.shuffle(main)
        lasting = [c for c in main if not any(k in str(c.get("typeLine")) for k in ("Instant", "Sorcery"))]
        play = lasting[:rng.randint(0, 9)]
        rest = [c for c in main if not any(c is x for x in play)]
        n = rng.randint(0, 7)
        player = {"id": who, "life": rng.randint(1, 25), "libraryCount": max(0, len(rest) - n - 8), "battlefield": cards(who, play),
                  "graveyard": cards(who, rest[n:n + rng.randint(0, 8)]), "landPlaysRemaining": rng.randint(0, 1),
                  "exile": cards(who, rest[-1:] if rng.random() < .3 else []), "manaPool": {rng.choice("WUBRG"): rng.randint(1, 3)} if rng.random() < .3 else {}}
        player |= {"hand": cards(who, rest[:n])} if side == "me" else {"handCount": n}
        for c in player["battlefield"]:
            if "Creature" in str(c["definition"].get("typeLine")) and rng.random() < .2:
                c["counters"] = {"+1/+1": rng.randint(1, 3)}
        players.append(player)
        if rng.random() < .4:
            events.append({"kind": "damageDealt", "playerId": who, "turnNumber": turn, "detail": {"amount": rng.randint(1, 4)}})
        events.append({"kind": "cardDrawn", "playerId": who, "turnNumber": turn, "detail": {"count": 1}})
    active = rng.randint(0, 1)
    bodies = [c for c in players[active]["battlefield"] if "Creature" in str(c["definition"].get("typeLine"))]
    combat = {"attackers": [{"attackerId": c["instanceId"], "defenderId": players[1 - active]["id"]} for c in bodies[:2]]
              if step.startswith("declare") else [], "blockers": []}
    return {"playerId": "p1", "observation": {"turnNumber": turn, "step": step, "activePlayer": active, "combat": combat,
                                              "players": players, "events": events, "stack": []}}


def read(found: Any) -> dict[str, Any]:
    return {"h": found.h, "hmax": found.hmax, "actions": found.actions, "passes": found.passes, "plan": [[t, n] for t, n in found.plan.items()],
            "cards": found.relevant_cards, "layers": found.layers, "jumps": found.jumps, "capped": found.capped_by}


def walk(net: Any, decks: Mapping[str, list[Any]], args: argparse.Namespace, ask: Out, out: Out) -> None:
    """Decisions first, then random walks: each step is asked again of Rust from Python's own position, so one
    difference is told once."""
    from deepdeck_examples.effect_graph.petri import known_library_depth, marking_from_decision
    from deepdeck_examples.effect_graph.prune import Pruned
    from deepdeck_examples.effect_graph.relaxed import Relaxation
    asked = [decision(decks, random.Random(i)) for i in range(args.decisions)]
    if args.recorded:
        with open(args.recorded, encoding="utf-8") as file:
            asked += [json.loads(line) for line in file if line.strip()]
    for i, each in enumerate(asked):
        each = json.loads(json.dumps(each))
        ask.put("D", f"{i:05}", each)
        told = {"depth": answer(lambda: known_library_depth(each["observation"]))}
        m = answer(lambda: dict(marking_from_decision(net, each, decks={"me": decks["me"]})))
        out.put("D", f"{i:05}", {**told, **(m if "raised" in m else {"marking": delta({}, m), "order": order_of(m)})})
    large = len(net.transitions) > LARGE
    relaxed: dict[str, Any] = {}

    def of(q: str) -> Any:
        if q not in relaxed:
            relaxed[q] = Relaxation(net, q)
        return relaxed[q]

    for w in range(args.walks or (4 if large else 20)):
        rng = random.Random(1000 + w)
        m = dealt(net, decks, rng)
        pruned = None
        for s in range(args.steps or (25 if large else 60)):
            key = f"{w:03}.{s:03}"
            ready = net.enabled_transitions(m)
            passes = [t for t in ready if t.kind == "pass"]
            pick = rng.choice(passes if passes and rng.random() < .35 else ready) if ready else None
            question: dict[str, Any] = {"m": [[p, exact(v)] for p, v in m.items()]}
            settled, held = net.settle(m), answer(lambda: net.resolve_held(m))
            told = {"enabled": [t.id for t in ready], "settle": [delta(m, settled), order_of(settled)],
                    "held": held if "raised" in held else [delta(m, held), order_of(held)]}
            after = None
            if pick is not None:
                question["pick"] = pick.id
                after = net.fire(m, pick.id)
                told["fire"] = [pick.id, delta(m, after), order_of(after)]
            if s % 20 == 0:
                question["slow"], told["slow"] = True, 0
            if s == 0:
                question["prune"] = True
                pruned = Pruned(net, [m], strangers=True)
                told["prune"] = [pruned.dropped, crc(sorted(dict.keys(pruned.net.transitions)))]
            told["covers"] = pruned is not None and pruned.covers(m)
            if s % 10 == 0 and (not large or args.relax):
                question["relax"] = True
                found = answer(lambda: of("me").evaluate(m))
                told["relax"] = found if isinstance(found, dict) else read(found)
                theirs = answer(lambda: of("opponent").evaluate(m))
                told["relaxTheirs"] = theirs if isinstance(theirs, dict) else read(theirs)
                body = [t for t in getattr(found, "plan", {}) if t in of("me").compiled][:3]
                grows = [p for t in body for p, _ in net.transitions[t].outputs][:3]
                if body and grows:
                    question["pumps"] = [["pump", body, grows]]
                    of("me").set_pumps([("pump", body, grows)])
                    pumped = answer(lambda: of("me").evaluate(m))
                    told["relaxPumped"] = pumped if isinstance(pumped, dict) else read(pumped)
                    of("me").set_pumps([])
            if s % args.read_every == 0:
                question["read"] = True
            ask.put("W", key, question)
            out.put("W", key, told)
            if after is None or any(after.get(f"{end}:{q}") for end in ("Victory", "Lost") for q in net.players):
                break
            m = net.settle(after)


def readers(net: Any, decks: Mapping[str, list[Any]], asks: str, args: argparse.Namespace, ask: Out, out: Out) -> None:
    """v5's readers on positions of the walks, then whole games under given deals. No clock ends a reading."""
    from deepdeck_examples.effect_graph.adversarial import AndOrSearch, Landmarks
    from deepdeck_examples.effect_graph.deck_lines import DeckLines, Potential
    from deepdeck_examples.effect_graph.relaxed import Relaxation
    from deepdeck_examples.effect_graph.scenarios import Line
    from deepdeck_examples.effect_graph.search import Step
    from deepdeck_examples.effect_graph.turn_tree import TurnTree
    from deepdeck_examples.effect_graph.win_share import WinShare

    main = [c for c in decks["me"] if not c.get("isSideboard") and c.get("section") != "sideboard"]
    lines = DeckLines.of_deck(decks["me"], seconds=args.line_seconds)
    ask.put("O", "lines", {"seconds": args.line_seconds})

    def push(p: Any) -> Any:
        return None if p is None else [p.life, p.poison, p.mill]

    for i, line in enumerate(lines.lines):
        out.put("L", f"{i:04}", {
            "goal": line.goal, "impact": line.impact, "family": line.family, "once": push(line.once), "perTurn": push(line.per_turn),
            "body": None if line.body is None else [line.body.card, line.body.power, "infect" in line.body.keywords, line.body.toxic],
            "needs": [[[[w.card, w.mana, w.delay, w.finds] for w in need.ways], need.stays, sorted(need.binned)] for need in line.needs]})
    out.put("L", "deck", {"lands": sorted(lines.lands), "costs": lines.costs, "cardCost": lines.card_cost, "cardWorth": lines.card_worth,
                          "finders": {k: sorted(v) for k, v in lines.finders.items()},
                          "tutors": [[t.card, sorted(t.finds), t.to_play, t.mana, t.chapter, t.waits] for t in lines.tutors]})
    if lines.seconds >= args.line_seconds:
        print(f"python: the search for the lines was cut at {args.line_seconds} s: L may differ")

    def seat() -> Any:
        e = WinShare(AndOrSearch(net, "me", relaxation=Relaxation(net, "me", compiled=False),
                                 opponent_relaxation=Relaxation(net, "opponent", compiled=False)))
        e.potential = Potential(net, lines, land_finders=True, clock=True, development=True)
        e.block_sets = 2
        return e

    e = seat()

    def moved(moves: Iterable[Any]) -> list[Any]:
        return [[[[s.transition, s.times] for s in steps], sum_of(end)] for steps, end in moves]

    def one(m: dict[str, float]) -> dict[str, Any]:
        def seen() -> Any:
            s = e.potential.seen(m)
            zones = {z: {k: v for k, v in getattr(s, z).items() if v} for z in ("play", "hand", "graveyard", "library", "lore")}
            return {**zones, "unseen": s.unseen, "unknown": s.unknown, "mana": s.mana}

        def reading() -> Any:
            r = e.read(m)
            return {"value": r.value, "taken": r.taken, "bounded": r.bounded, "line": r.line()}

        return {"moves": answer(lambda: moved(e.s.all_my_moves.moves(m))), "replies": answer(lambda: moved(e.replies("opponent").moves(m))),
                "allOut": answer(lambda: moved([x] if (x := e.s.all_out_attack(m)) else [])),
                "blocks": answer(lambda: moved(e.s.block_sets(m, Landmarks()))), "seen": answer(seen),
                "share": answer(lambda: [e.potential.share(m, m, q) for q in ("me", "opponent")]), "read": answer(reading)}

    positions = []
    with open(asks, encoding="utf-8") as file:
        for row in file:
            kind, key, _, value = row.rstrip("\n").split("\t")
            if kind == "W" and '"read":true' in value:
                positions.append((key, json.loads(value)["m"]))
    for key, held in positions[:args.reads]:
        m = {p: v if not isinstance(v, str) else struct.unpack(">d", bytes.fromhex(v))[0] for p, v in held}
        ask.put("R", key, {"m": held})
        out.put("R", key, one(m))

    tree = TurnTree(e, Counter(), main, [c for c in decks["opponent"] if c.get("name")])
    tree.combats = 0
    games = [(key, held) for key, held in positions if key.endswith(".000")][:args.games]
    for key, held in games:
        rng = random.Random(key)
        m = {p: v if not isinstance(v, str) else struct.unpack(">d", bytes.fromhex(v))[0] for p, v in held}
        hidden = Counter({p: int(v) for p, v in m.items() if p.startswith(("hand:opponent:", "lib:opponent:"))})
        root = {p: v for p, v in m.items() if p not in hidden}
        order = {side: [p.split(":", 2)[2] for p, v in m.items() if p.startswith(f"lib:{side}:") for _ in range(int(v))]
                 for side in ("me", "opponent")}
        for names in order.values():
            rng.shuffle(names)
        starts = [()] + [tuple(steps) for steps, _ in answer(lambda: e.s.all_my_moves.moves(root))[:3]]
        for i, steps in enumerate(starts):
            at = f"{key}.{i}"
            ask.put("X", at, {"m": [[p, exact(v)] for p, v in root.items()], "hidden": [[p, n] for p, n in hidden.items()], "order": order,
                              "steps": [[s.transition, s.times] for s in steps], "turns": args.turns})

            def game() -> Any:
                played = tree.suite(Line(steps, root, ""), root, (hidden, order), args.turns)
                while played.avance():
                    pass
                return {"values": played.valeurs(), "ends": [delta(root, end) for end in played.bouts],
                        "orders": played.ordres, "steps": [sum_of(x) for x in played.etapes]}
            out.put("X", at, answer(game))
    assert Step


def main() -> None:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("pair")
    parser.add_argument("folder")
    parser.add_argument("levels")
    parser.add_argument("--name", default="py", help="the start of the files' names")
    parser.add_argument("--kernel", default="", help="a compiled _netkernel of the same source (else the plain Python)")
    parser.add_argument("--no-passes", action="store_true", help="do not follow the builder's passes (a little faster)")
    parser.add_argument("--walks", type=int, default=0)
    parser.add_argument("--steps", type=int, default=0)
    parser.add_argument("--decisions", type=int, default=30)
    parser.add_argument("--recorded", default="", help="recorded decisions, one JSON object a line")
    parser.add_argument("--relax", action="store_true", help="the relaxation on a large net too")
    parser.add_argument("--read-every", type=int, default=12)
    parser.add_argument("--reads", type=int, default=40)
    parser.add_argument("--games", type=int, default=4)
    parser.add_argument("--turns", type=int, default=3)
    parser.add_argument("--line-seconds", type=float, default=60.0)
    args = parser.parse_args()
    wants = set(args.levels.split(","))
    if args.kernel:
        use_kernel(args.kernel)
    with open(args.pair, encoding="utf-8") as file:
        pair = json.load(file)
    a, b = pair["a"], pair["b"]

    def out(level: str) -> Out:
        return Out(f"{args.folder}/{args.name}.{level}.tsv")

    def ask(level: str) -> Out:
        # (the second Python run asks the same questions: its file is its own)
        return Out(f"{args.folder}/{'ask' if args.name == 'py' else args.name + '.ask'}.{level}.tsv")

    open_files: list[Out] = []

    def run(work: Callable[..., None], *given: Any) -> None:
        open_files.extend(x for x in given if isinstance(x, Out))
        work(*given)
        while open_files:
            open_files.pop().close()

    if "small" in wants:
        run(small, ask("small"), out("small"))
    if "cards" in wants:
        run(cards, a, b, out("cards"))
    if "graph" in wants:
        run(graph, a, b, out("graph"))
    if not wants & {"net", "walk", "readers"}:
        return
    from deepdeck_examples.effect_graph import netkernel, petri_builder
    passes = Passes()
    if not args.no_passes and "net" in wants:
        passes.watch()
    started = time.perf_counter()
    net = petri_builder.build_petri_net(a, b)
    print(f"python: {len(net.transitions)} moves, {len(net.places)} places, {time.perf_counter() - started:.1f} s to build"
          f"{' (its passes followed)' if passes.order else ''}")
    if "net" in wants:
        run(the_net, net, passes, out("net"))
        with open(f"{args.folder}/{args.name}.passes.json", "w", encoding="utf-8") as file:
            json.dump({"order": passes.order, "counts": passes.counts, "dropped": passes.dropped}, file)
    passes.reset(None)
    if args.kernel:
        netkernel.ENABLED = True
        netkernel.attach(net, wanted=True)
    decks = {"me": a, "opponent": b}
    if "walk" in wants:
        run(walk, net, decks, args, ask("walk"), out("walk"))
    if "readers" in wants:
        run(readers, net, decks, f"{args.folder}/{'ask' if args.name == 'py' else args.name + '.ask'}.walk.tsv", args,
            ask("readers"), out("readers"))


if __name__ == "__main__":
    from canon import Out, arcs, crc, delta, guard, move, order_of, sum_of
    main()
else:
    from canon import Out  # noqa: F401
