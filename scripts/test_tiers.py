#!/usr/bin/env python3
"""Decide when each Rust test runs: at every merge (unit) or once a week (acceptance).

Every test is a unit test unless `tests/acceptance-tests.txt` lists it, so a new
test always runs somewhere. The kinds are read from the compiled binaries
(`--list`), not from the sources: `run` fails when the unit tests and the
acceptance tests of a binary do not add up to all it holds, when a line of the
list names no test, or when a test that was asked for did not report.

  test_tiers.py tested                        is this commit of main green already?
  test_tiers.py plan  [--changed-since REV]   the jobs of ci.yml, as job outputs
  test_tiers.py plan-acceptance               the jobs of acceptance.yml
  test_tiers.py check                         the list, the groups and the workflow agree
  test_tiers.py run unit [PACKAGE...]         unit tests of these packages
  test_tiers.py run acceptance GROUP          one group of acceptance tests
  test_tiers.py gate                          the verdict of ci.yml's jobs (reads NEEDS)
  test_tiers.py report DIRECTORY              what the weekly run found broken
"""

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ACCEPTANCE_LIST = ROOT / "tests" / "acceptance-tests.txt"
ACCEPTANCE_WORKFLOW = ROOT / ".github" / "workflows" / "acceptance.yml"

# One CI job each. Every workspace package that has tests is in exactly one.
UNIT_GROUPS = {
    "parser": ["deepdeck-oracle", "deepdeck-parser-fixture-runner"],
    "engine": [
        "deepdeck-engine-runtime",
        "deepdeck-engine-state",
        "deepdeck-card-domain",
        "deepdeck-card-catalog",
        "deepdeck-card-compiler",
        "deepdeck-oracle-engine-contracts",
        "deepdeck-contract-fixture-runner",
        "deepdeck-runtime-fixture-runner",
    ],
    "net": ["deepdeck-net"],
    "agent": ["deepdeck-agent-v5"],
    "server": ["mtg-engine"],
}
# The JSON fixtures the three runners play (scripts/run-fixture-gates.ps1).
FIXTURE_PACKAGES = {
    "deepdeck-parser-fixture-runner",
    "deepdeck-contract-fixture-runner",
    "deepdeck-runtime-fixture-runner",
}
# Text that no Rust test reads; the inventories that read docs/ always run.
PROSE = re.compile(r"^(docs/|\.claude/|\.agents/|[^/]+\.md$|LICENSE$|\.git-blame-ignore-revs$)")

SLOW_UNIT_SECONDS = 2.0
TOO_SLOW_UNIT_SECONDS = 10.0
# Windows refuses a command line over 32,767 characters.
COMMAND_LINE = 24_000


def cargo_metadata():
    output = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8",
    ).stdout
    return {package["name"]: package for package in json.loads(output)["packages"]}


def package_directory(package):
    return Path(package["manifest_path"]).resolve().parent.relative_to(ROOT).as_posix()


# --- which packages a change reaches ---------------------------------------


def dependency_graph(packages):
    """For each package, the workspace packages its code or its tests need."""
    directories = {package_directory(p): name for name, p in packages.items()}
    graph = {}
    for name, package in packages.items():
        # Normal, build and development dependencies all reach the tests.
        needs = {d["name"] for d in package["dependencies"] if d["name"] in packages}
        # Tests also read files of other packages: `../../other-package/tests/x.json`.
        directory = package_directory(package)
        roots = ["src", "tests"] if directory == "." else [directory]
        for root in roots:
            for extension in ("rs", "json"):
                for source in (ROOT / root).rglob(f"*.{extension}"):
                    text = source.read_text(encoding="utf-8", errors="replace")
                    for other in re.findall(r"(?:crates|\.\.)/(deepdeck-[a-z0-9-]+)/", text):
                        if f"crates/{other}" in directories:
                            needs.add(directories[f"crates/{other}"])
        graph[name] = needs - {name}
    return graph


def affected_packages(changed, packages, graph):
    """The packages a list of changed files can break; all of them when in doubt."""
    directories = {package_directory(p): name for name, p in packages.items()}
    touched = set()
    for path in changed:
        if PROSE.match(path):
            continue
        crate = "/".join(path.split("/")[:2])
        if crate in directories:
            touched.add(directories[crate])
        elif path.startswith(("src/", "tests/")) and path != "tests/acceptance-tests.txt":
            touched.add(directories["."])
        else:
            return set(packages), f"`{path}` can change any test"
    affected = set(touched)
    while True:
        reached = {name for name, needs in graph.items() if needs & affected} - affected
        if not reached:
            break
        affected |= reached
    if not touched:
        return affected, "no file a test reads"
    return affected, "changed: " + ", ".join(sorted(touched))


def plan(arguments):
    packages = cargo_metadata()
    if arguments.changed_since:
        diff = subprocess.run(
            ["git", "-c", "core.quotepath=off", "diff", "--no-renames", "--name-only",
             arguments.changed_since, "HEAD"],
            cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8",
        ).stdout
        affected, reason = affected_packages(diff.split("\n")[:-1], packages, dependency_graph(packages))
    else:
        affected, reason = set(packages), "not a pull request"
    unit = [
        {"group": group, "packages": " ".join(p for p in members if p in affected)}
        for group, members in UNIT_GROUPS.items()
        if affected & set(members)
    ]
    output("unit", unit)
    output("fixtures", bool(affected & FIXTURE_PACKAGES))
    skipped = sorted(set(packages) - affected)
    summary(f"### Tests to run\n\n{reason}\n\n- run: {', '.join(sorted(affected)) or 'none'}\n"
            f"- left out, nothing they use changed: {', '.join(skipped) or 'none'}\n")


def tested(_):
    """On main: the green pull request that already ran on these very files.

    It ran only what it changed, so the commit before must be green on main too.
    """
    repository = os.environ["GITHUB_REPOSITORY"]
    tree, parent = git("rev-parse", "HEAD^{tree}"), git("rev-parse", "HEAD^1")
    before = github(f"repos/{repository}/actions/workflows/ci.yml/runs"
                    f"?head_sha={parent}&branch=main&status=success&per_page=1")
    if not before["workflow_runs"]:
        print(f"{parent} is not green on main: run everything.")
        return
    for artifact in github(f"repos/{repository}/actions/artifacts?name=green-tree-{tree}")["artifacts"]:
        origin = artifact["workflow_run"]
        # A fork could name an artifact as it likes.
        if origin["head_repository_id"] != origin["repository_id"]:
            continue
        found = github(f"repos/{repository}/actions/runs/{origin['id']}")
        if found["conclusion"] == "success" and found["path"].split("@")[0] == ".github/workflows/ci.yml":
            output("run", found["id"])
            summary(f"These very files were green in [the pull request's run]({found['html_url']}): "
                    "nothing runs twice.")
            return
    print(f"No green pull request has the files of {tree}: run everything.")


def git(*arguments):
    return subprocess.run(["git", *arguments], cwd=ROOT, check=True, stdout=subprocess.PIPE,
                          encoding="utf-8").stdout.strip()


def github(path):
    return json.loads(subprocess.run(["gh", "api", path], check=True, stdout=subprocess.PIPE,
                                     encoding="utf-8").stdout)


def output(name, value):
    value = value if isinstance(value, str) else json.dumps(value)
    with open(os.environ.get("GITHUB_OUTPUT", os.devnull), "a", encoding="utf-8") as file:
        file.write(f"{name}={value}\n")


# --- the two kinds ----------------------------------------------------------


def acceptance_groups():
    """{group: (package, {target: [test or `module::`]})}, from the reviewed list."""
    groups = {}
    current = None
    for number, line in enumerate(ACCEPTANCE_LIST.read_text(encoding="utf-8").splitlines(), 1):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        header = re.fullmatch(r"\[([a-z0-9-]+)\] (\S+)", line)
        if header:
            if header[1] in groups:
                sys.exit(f"{ACCEPTANCE_LIST.name}:{number}: group {header[1]} is there twice")
            current = {}
            groups[header[1]] = (header[2], current)
            continue
        words = line.split()
        if current is None or len(words) != 2:
            sys.exit(f"{ACCEPTANCE_LIST.name}:{number}: expected `[group] package` or `target test`")
        current.setdefault(words[0], []).append(words[1])
    return groups


def matches(entry, test):
    return test.startswith(entry) if entry.endswith("::") else test == entry


def check(_):
    packages = cargo_metadata()
    errors = []
    grouped = [name for members in UNIT_GROUPS.values() for name in members]
    for name, package in packages.items():
        tested = any(target["test"] for target in package["targets"])
        if grouped.count(name) != (1 if tested else 0):
            errors.append(f"{name}: in {grouped.count(name)} unit groups, expected {1 if tested else 0}")
    errors += [f"{name}: not a workspace package" for name in grouped if name not in packages]
    groups = acceptance_groups()
    owners = {}
    for group, (package, targets) in groups.items():
        for target, entries in targets.items():
            for entry in entries:
                if (package, target, entry) in owners:
                    errors.append(f"{entry}: in {owners[package, target, entry]} and {group}")
                owners[package, target, entry] = group
        if package not in packages:
            errors.append(f"[{group}]: {package} is not a workspace package")
    workflow = ACCEPTANCE_WORKFLOW.read_text(encoding="utf-8")
    offered = re.search(r"options: \[([^\]]*)\]", workflow)
    offered = [option.strip() for option in offered[1].split(",")] if offered else []
    if offered != ["all", *groups]:
        errors.append(f"{ACCEPTANCE_WORKFLOW.name} offers {offered}, the list has {['all', *groups]}")
    if errors:
        sys.exit("\n".join(errors))
    print(f"{len(grouped)} packages in {len(UNIT_GROUPS)} unit groups; "
          f"{len(owners)} lines in {len(groups)} acceptance groups.")


def plan_acceptance(arguments):
    """The weekly jobs: every group, and on Windows every unit test too."""
    groups = list(acceptance_groups()) if arguments.group == "all" else [arguments.group]
    jobs = []
    for system in ["ubuntu-latest"] + (["windows-latest"] if arguments.windows else []):
        for group in groups:
            jobs.append({"kind": "acceptance", "names": group, "label": f"{group} ({system})",
                         "file": f"acceptance-{group}-{system}", "os": system, "wrappers": False})
        if system == "windows-latest" and arguments.group == "all":
            for group, members in UNIT_GROUPS.items():
                jobs.append({"kind": "unit", "names": " ".join(members), "label": f"unit {group} ({system})",
                             "file": f"unit-{group}-{system}", "os": system, "wrappers": group == "engine"})
    output("jobs", jobs)
    output("labels", [job["label"] for job in jobs])


# --- running ----------------------------------------------------------------


def build(selection):
    """Compile the test binaries; [(package, target, executable)]."""
    command = ["cargo", "test", "--locked", "--no-run", "--message-format=json-render-diagnostics"]
    process = subprocess.run(command + selection, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if process.returncode:
        sys.exit(process.returncode)
    names = {str(Path(p["manifest_path"]).resolve()): name for name, p in cargo_metadata().items()}
    binaries = []
    for line in process.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("executable") and message["profile"]["test"]:
            target = message["target"]
            kind = target["kind"][0]
            label = {"test": target["name"], "bin": f"bin:{target['name']}"}.get(kind, "lib")
            package = names[str(Path(message["manifest_path"]).resolve())]
            binaries.append((package, label, message["executable"]))
    return sorted(set(binaries))


def test_environment(package_root):
    environment = dict(os.environ)
    environment["CARGO_MANIFEST_DIR"] = str(package_root)
    # libtest reports the time of each test only behind an unstable flag; the
    # toolchain is pinned, and nothing is compiled with this variable.
    environment["RUSTC_BOOTSTRAP"] = "1"
    return environment


def list_tests(executable, package_root):
    output = subprocess.run(
        [executable, "--list", "--format", "terse"], cwd=package_root, check=True,
        env=test_environment(package_root), stdout=subprocess.PIPE, encoding="utf-8",
    ).stdout
    return [line[: -len(": test")] for line in output.splitlines() if line.endswith(": test")]


def selections(chosen, others):
    """The shortest libtest arguments that run exactly the chosen tests."""
    if not others:
        return [[]]
    skip = [word for test in others for word in ("--skip", test)]
    if sum(len(word) + 3 for word in skip) < COMMAND_LINE:
        return [["--exact", *skip]]
    parts, size = [[]], 0
    for test in chosen:
        if size + len(test) + 3 > COMMAND_LINE:
            parts.append([])
            size = 0
        parts[-1].append(test)
        size += len(test) + 3
    return [["--exact", *part] for part in parts]


RESULT = re.compile(r"^test (.+?)(?: - should panic(?: .*)?)? \.\.\. (ok|FAILED|ignored)\b.*?(?:<([\d.]+)s>)?$")


def run_binary(executable, package_root, arguments):
    """{test: (outcome, seconds)}, as reported."""
    outcomes = {}
    process = subprocess.Popen(
        [executable, *arguments, "-Z", "unstable-options", "--report-time"], cwd=package_root,
        env=test_environment(package_root), stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        encoding="utf-8", errors="replace",
    )
    for line in process.stdout:
        found = RESULT.match(line.rstrip())
        if found:
            outcomes[found[1]] = (found[2], float(found[3] or 0))
        if not found or found[2] != "ok":
            print(line, end="", flush=True)
    process.wait()
    return outcomes, process.returncode


def run(arguments):
    packages = cargo_metadata()
    groups = acceptance_groups()
    unit = arguments.kind == "unit"
    if unit:
        names = arguments.names or [n for members in UNIT_GROUPS.values() for n in members]
        selection = [word for name in names for word in ("-p", name)] + ["--tests"]
    else:
        if len(arguments.names) != 1 or arguments.names[0] not in groups:
            sys.exit(f"choose one group: {', '.join(groups)}")
        package, targets = groups[arguments.names[0]]
        names = [package]
        selection = ["-p", package]
        for target in targets:
            selection += ["--lib"] if target == "lib" else ["--test", target]
    if arguments.jobs:
        selection += ["-j", str(arguments.jobs)]

    started = time.monotonic()
    binaries = build(selection)
    compiled = time.monotonic() - started
    errors, outcomes = [], []
    counts = {"unit": 0, "acceptance": 0, "all": 0}

    if unit:
        built = {(package, target) for package, target, _ in binaries}
        for name in names:
            for target in packages[name]["targets"]:
                kind = target["kind"][0]
                # A tool behind a Cargo feature never had tests in CI.
                if target["test"] and kind != "example" and not target.get("required-features"):
                    label = {"test": target["name"], "bin": f"bin:{target['name']}"}.get(kind, "lib")
                    if (name, label) not in built:
                        errors.append(f"{name} {label}: its tests were not compiled")

    started = time.monotonic()
    for package, target, executable in binaries:
        package_root = Path(packages[package]["manifest_path"]).parent
        tests = list_tests(executable, package_root)
        wanted = {}
        for group, (owner, targets) in groups.items():
            if owner == package:
                for entry in targets.get(target, []):
                    found = [test for test in tests if matches(entry, test)]
                    if not found:
                        errors.append(f"{ACCEPTANCE_LIST.name}: [{group}] {target} {entry} names no test")
                    for test in found:
                        if test in wanted:
                            errors.append(f"{ACCEPTANCE_LIST.name}: {test} is listed twice")
                        wanted[test] = group
        chosen = [t for t in tests if (t not in wanted if unit else wanted.get(t) == arguments.names[0])]
        others = sorted(set(tests) - set(chosen))
        units = [test for test in tests if test not in wanted]
        counts["unit"] += len(units)
        counts["acceptance"] += len(wanted)
        counts["all"] += len(tests)
        if len(units) + len(wanted) != len(tests) or len(set(tests)) != len(tests):
            errors.append(f"{package} {target}: {len(units)} unit + {len(wanted)} acceptance "
                          f"is not {len(tests)} tests")
        if not chosen:
            continue
        print(f"::group::{package} {target}: {len(chosen)} of {len(tests)} tests", flush=True)
        reported, code = {}, 0
        for part in selections(chosen, others):
            part_reported, part_code = run_binary(executable, package_root, part)
            reported.update(part_reported)
            code = code or part_code
        print("::endgroup::", flush=True)
        if set(reported) - set(chosen):
            errors.append(f"{package} {target}: ran tests nobody asked for")
        failed = False
        for test in chosen:
            outcome, seconds = reported.get(test, ("no result", 0.0))
            failed |= outcome in ("FAILED", "no result")
            outcomes.append({"package": package, "target": target, "test": test,
                             "outcome": outcome, "seconds": seconds})
        if code and not failed:
            errors.append(f"{package} {target}: exit code {code} without a failed test")
    ran = time.monotonic() - started

    if unit:
        documented = [name for name in names
                      if any(target["doctest"] for target in packages[name]["targets"])]
        if documented:
            words = [word for name in documented for word in ("-p", name)]
            if subprocess.run(["cargo", "test", "--locked", "--doc", *words], cwd=ROOT).returncode:
                errors.append("documentation tests failed")

    broken = [o for o in outcomes if o["outcome"] in ("FAILED", "no result")]
    slowest = sorted(outcomes, key=lambda o: -o["seconds"])[:10]
    if unit:
        for outcome in outcomes:
            if outcome["seconds"] >= SLOW_UNIT_SECONDS:
                advice = (f"{outcome['test']} took {outcome['seconds']:.1f} s: a unit test stays under "
                          f"about {SLOW_UNIT_SECONDS:.0f} s. Make it smaller, or list it in "
                          f"tests/{ACCEPTANCE_LIST.name}")
                # One slow machine must not turn main red.
                if outcome["seconds"] >= TOO_SLOW_UNIT_SECONDS and sys.platform == "linux":
                    errors.append(advice)
                else:
                    print(f"::warning::{advice}")

    label = f"{arguments.kind} tests: {arguments.label or ' '.join(names)}"
    lines = [f"### {label}\n", f"{len(outcomes)} run, {len(broken)} broken; compiled in {compiled:.0f} s, "
             f"ran in {ran:.0f} s."]
    if unit:
        lines.append(f"\nThe binaries hold {counts['all']} tests: {counts['unit']} unit and "
                     f"{counts['acceptance']} acceptance (weekly).")
    lines += [f"- {promise(o)}: {o['outcome']}" for o in broken]
    lines += [f"- error: {error}" for error in errors]
    lines += ["\nSlowest: " + "; ".join(f"{o['test']} {o['seconds']:.1f} s" for o in slowest)]
    summary("\n".join(lines) + "\n")
    if arguments.results:
        Path(arguments.results).parent.mkdir(parents=True, exist_ok=True)
        Path(arguments.results).write_text(json.dumps({
            "kind": arguments.kind, "label": arguments.label or " ".join(names), "counts": counts,
            "compiled": compiled, "ran": ran, "errors": errors, "outcomes": outcomes,
        }), encoding="utf-8")
    sys.exit(1 if broken or errors else 0)


def promise(outcome):
    words = outcome["test"].split("::")[-1].replace("_", " ")
    return f"**{words}** `{outcome['package']} {outcome['target']} {outcome['test']}`"


# --- verdicts ---------------------------------------------------------------


def summary(text):
    print(text, flush=True)
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as file:
            file.write(text + "\n")


def gate(arguments):
    """Each planned job succeeded, and only the jobs that were not planned were skipped."""
    needs = json.loads(os.environ["NEEDS"])
    outputs = needs["plan"].get("outputs", {})
    again = not outputs.get("tested")
    planned = {"plan": True, "checks": again, "unit": again and outputs.get("unit") != "[]",
               "fixtures": again and outputs.get("fixtures") != "false"}
    bad = []
    for job, need in needs.items():
        expected = "success" if planned[job] else "skipped"
        if need["result"] != expected:
            bad.append(f"{job}: {need['result']}, expected {expected}")
    totals = {"unit": 0, "acceptance": 0, "all": 0}
    results = [json.loads(path.read_text(encoding="utf-8"))
               for path in Path(arguments.results).rglob("*.json")] if arguments.results else []
    for result in results:
        for kind in totals:
            totals[kind] += result["counts"][kind]
    if totals["unit"] + totals["acceptance"] != totals["all"]:
        bad.append(f"the two kinds do not add up: {totals}")
    if not again and not bad:
        summary("### Unit tests\n\nThese files were already green in their pull request.")
        return
    summary(f"### Unit tests\n\n{totals['all']} tests in the binaries that were built: {totals['unit']} unit, "
            f"{totals['acceptance']} acceptance (weekly).\n\n" + ("\n".join(f"- {b}" for b in bad) or "All green."))
    sys.exit(1 if bad else 0)


def report(arguments):
    results = [json.loads(path.read_text(encoding="utf-8")) for path in sorted(Path(arguments.directory).rglob("*.json"))]
    broken, errors = {}, []
    for result in results:
        for outcome in result["outcomes"]:
            if outcome["outcome"] in ("FAILED", "no result"):
                broken.setdefault(promise(outcome), []).append(result["label"])
        errors += [f"{result['label']}: {error}" for error in result["errors"]]
    expected = json.loads(os.environ.get("EXPECTED", "[]"))
    reported = {result["label"] for result in results}
    errors += [f"{label}: no result, it did not compile or was stopped" for label in expected if label not in reported]
    if not expected:
        errors.append("the groups could not be listed")
    if os.environ.get("TESTS", "success") != "success" and not broken and not errors:
        errors.append("a job is red outside its tests: read its log")
    count = sum(len(result["outcomes"]) for result in results)
    lines = ["## Acceptance tests\n", f"{count} runs of tests in {len(results)} jobs, {len(broken)} broken promises."]
    if broken or errors:
        lines.append("\n### Broken promises\n")
        lines += [f"- {name}: {', '.join(where)}" for name, where in sorted(broken.items())]
        lines += [f"- {error}" for error in errors]
        lines.append("\n### Merges since the last green weekly run\n")
        green = os.environ.get("LAST_GREEN", "").strip()
        since = [f"{green}..HEAD"] if green else ["-30", "HEAD"]
        if not green:
            lines.append("No weekly run was green yet: the last 30 merges.\n")
        log = subprocess.run(["git", "log", "--first-parent", "--format=- %h %s (%cs)", *since],
                             cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
        lines.append(log or "None: the same commit was green, so look for a test that depends on time or chance.")
    lines.append("\n| group | compiled | ran |\n|---|---|---|")
    lines += [f"| {r['label']} | {r['compiled']:.0f} s | {r['ran']:.0f} s |" for r in results]
    summary("\n".join(lines) + "\n")
    sys.exit(1 if broken or errors else 0)


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    planner = commands.add_parser("plan")
    planner.add_argument("--changed-since")
    planner.set_defaults(action=plan)
    commands.add_parser("tested").set_defaults(action=tested)
    weekly = commands.add_parser("plan-acceptance")
    weekly.add_argument("--group", default="all")
    weekly.add_argument("--windows", action="store_true")
    weekly.set_defaults(action=plan_acceptance)
    commands.add_parser("check").set_defaults(action=check)
    runner = commands.add_parser("run")
    runner.add_argument("kind", choices=["unit", "acceptance"])
    runner.add_argument("names", nargs="*", help="packages (unit) or one group (acceptance)")
    runner.add_argument("--label")
    runner.add_argument("--results")
    runner.add_argument("--jobs", type=int)
    runner.set_defaults(action=run)
    gater = commands.add_parser("gate")
    gater.add_argument("--results")
    gater.set_defaults(action=gate)
    reporter = commands.add_parser("report")
    reporter.add_argument("directory")
    reporter.set_defaults(action=report)
    arguments = parser.parse_args()
    arguments.action(arguments)


if __name__ == "__main__":
    main()
