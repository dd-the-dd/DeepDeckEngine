"""One pair through both sides, then what differs: `run.py <data> <pair> [--levels ...] [--twice] [-- dump options]`.

`<data>` is a local folder, never in a repository (`pairs.py` makes it). Every side is its own process under a memory
cap (`capMb` of the pair: 1,024, or 4,096 for the heavy ones), one after the other. `run.py <data> list` shows the
pairs. This program does not queue: give it to the machine's queue.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import shutil
import subprocess
import sys
import time
from ctypes import wintypes
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
ENGINE = HERE.parents[2]
LEVELS = "small,cards,graph,net,walk,readers"


class Limits(ctypes.Structure):
    """JOBOBJECT_EXTENDED_LIMIT_INFORMATION."""

    _fields_ = [("perProcessTime", ctypes.c_int64), ("perJobTime", ctypes.c_int64), ("flags", wintypes.DWORD),
                ("minimumSet", ctypes.c_size_t), ("maximumSet", ctypes.c_size_t), ("activeProcesses", wintypes.DWORD),
                ("affinity", ctypes.c_size_t), ("priority", wintypes.DWORD), ("scheduling", wintypes.DWORD),
                ("io", ctypes.c_uint64 * 6), ("processMemory", ctypes.c_size_t), ("jobMemory", ctypes.c_size_t),
                ("peakProcess", ctypes.c_size_t), ("peakJob", ctypes.c_size_t)]


LATE = 1460
"""The code given to a command stopped for its time."""


def capped(command: list[str], megabytes: int, env: dict[str, str], minutes: float) -> tuple[int, float, float]:
    """(exit code, seconds, peak megabytes) of a command that may not hold more than this much memory nor run longer (`LATE`)."""
    started = time.perf_counter()
    if os.name != "nt":
        try:
            code = subprocess.run(command, env=env, check=False, timeout=60 * minutes).returncode
        except subprocess.TimeoutExpired:
            code = LATE
        return code, time.perf_counter() - started, 0.0
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateJobObjectW.restype = wintypes.HANDLE
    kernel.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    kernel.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
    kernel.QueryInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    job = kernel.CreateJobObjectW(None, None)
    limits = Limits()
    limits.flags = 0x200 | 0x2000  # JOB_MEMORY (a venv's python.exe starts a child), KILL_ON_JOB_CLOSE
    limits.jobMemory = megabytes << 20
    if not kernel.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
        raise ctypes.WinError(ctypes.get_last_error())
    process = subprocess.Popen(command, env=env)
    if not kernel.AssignProcessToJobObject(job, int(process._handle)):  # type: ignore[attr-defined]
        process.kill()
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        try:
            code = process.wait(60 * minutes)
        except subprocess.TimeoutExpired:
            code = LATE  # closing the job ends it
        kernel.QueryInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits), None)
    finally:
        kernel.CloseHandle(job)
    return code, time.perf_counter() - started, limits.peakJob / (1 << 20)


def the_pair(data: Path, asked: dict[str, Any]) -> str:
    """The pair's two lists, cut as it says, in a file of its own."""
    with open(data / "decks.json", encoding="utf-8") as file:
        decks = json.load(file)

    def cut(side: dict[str, Any]) -> list[Any]:
        cards = decks[side["deck"]]
        if side.get("only"):
            cards = [c for c in cards if c["name"] in side["only"]]
        if side.get("cards"):
            kept = list(dict.fromkeys(c["name"] for c in cards))[:side["cards"]]
            cards = [c for c in cards if c["name"] in kept]
        return cards

    folder = data / "out" / asked["name"]
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / "pair.json"
    with open(path, "w", encoding="utf-8") as file:
        json.dump({"a": cut(asked["a"]), "b": cut(asked["b"])}, file, ensure_ascii=False)
    return str(path)


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("data", type=Path)
    parser.add_argument("pair")
    parser.add_argument("--levels", default=LEVELS)
    parser.add_argument("--side", choices=("both", "py", "rs"), default="both", help="rs: Python's files are kept from before")
    parser.add_argument("--twice", action="store_true", help="Python again under another hash seed (one that turns {me, opponent} round), to know what it does not decide")
    parser.add_argument("--bin", type=Path, default=Path(os.environ.get("CARGO_TARGET_DIR", ENGINE / "target")) / "release" / "examples")
    parser.add_argument("more", nargs="*", help="after --: options of dump_python.py")
    args = parser.parse_args()
    with open(args.data / "pairs.json", encoding="utf-8") as file:
        told = json.load(file)
    if args.pair == "list":
        for p in told["pairs"]:
            print(f"{p['name']:28} {p.get('capMb', 1024):5} MB  {p.get('note', '')}")
        return 0
    asked = next((p for p in told["pairs"] if p["name"] == args.pair), None)
    if asked is None:
        parser.error(f"no pair {args.pair!r} (list)")
    cap, minutes, folder = asked.get("capMb", 1024), asked.get("minutes", 90), args.data / "out" / asked["name"]
    if shutil.disk_usage(args.data).free < 3 << 30:
        parser.error("less than 3 GB left on the disk")
    pair = the_pair(args.data, asked)
    env = {**os.environ, "PYTHONPATH": str(Path(told["reference"]) / "src"), "PYTHONDONTWRITEBYTECODE": "1", "PYTHONIOENCODING": "utf8",
           "RUST_MIN_STACK": str(64 << 20)}
    kernel = ["--kernel", told["kernel"]] if told.get("kernel") else []

    def go(name: str, command: list[str], more: dict[str, str] | None = None) -> bool:
        code, seconds, peak = capped(command, cap, {**env, **(more or {})}, minutes)
        print(f"{name}: {seconds:.0f} s, {peak:.0f} MB at most" + (f", stopped with {code} (cap {cap} MB, {minutes} min)" if code else ""), flush=True)
        return code == 0

    fine = True
    if args.side != "rs":
        for old in folder.glob("*.tsv"):
            old.unlink()
        dump = [told["python"], str(HERE / "dump_python.py"), pair, str(folder), args.levels, *kernel, *args.more]
        fine = go("python", dump, {"PYTHONHASHSEED": "0"})
        if fine and args.twice:
            go("python again", [*dump, "--name", "py1", "--no-passes"], {"PYTHONHASHSEED": "3"})
    if fine and args.side != "py":
        for old in folder.glob("rs.*.tsv"):
            old.unlink()
        net = ",".join(level for level in args.levels.split(",") if level != "readers")
        suffix = ".exe" if os.name == "nt" else ""
        fine = not net or go("rust", [str(args.bin / f"net_dump{suffix}"), pair, str(folder), net])
        if fine and "readers" in args.levels.split(","):
            fine = go("rust readers", [str(args.bin / f"reader_dump{suffix}"), pair, str(folder)])
    if args.side == "py":
        return 0 if fine else 1
    if not fine:
        print("a side stopped: nothing compared")
        return 1
    return subprocess.run([sys.executable, str(HERE / "diff.py"), str(folder)], check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
