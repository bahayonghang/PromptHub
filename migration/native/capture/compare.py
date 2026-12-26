"""Compare archived Tauri and native Windows v2 captures, without starting either product."""
import argparse
import json
from pathlib import Path
import re
import sys

from score import METHOD, NATIVE, NATIVE_METHOD, dataset
from native_reference import Invalid, reference, require


# Frozen #19 inputs, including seed, reference commit, action order and expected pages.
# Only these source pins normalize checkout CRLF. Headers and archives bind exact bytes.
FIXTURES = {25: "da396cca05d623aa73b7b8226f515d0383118326abf2acac453edd472b10ccd8",
            10000: "4a0dd3534d750adbbc8cc2a63cf97dcb7ca73ef9e39650895ad670f683ef5f34"}
ABSOLUTE_MS = {
    **{f"echo-{case}": 50 for case in ("zero", "broad", "narrow", "ime")},
    **{f"search-{case}": 200 for case in ("zero", "broad", "narrow", "ime")},
    "folder": 150, "tag": 150, "favorite": 150, "scroll": 20,
    "list-grid": None, "grid-list": None,
}


def score_pair(baseline, candidate):
    hz = baseline["frequency"]
    measurements = []
    for old, new in zip(baseline["metrics"][1:], candidate["metrics"][1:], strict=True):
        name = old["case"]
        require(new["case"] == name, "unmatched case")
        limit = ABSOLUTE_MS[name]
        violations = []
        if limit is not None and new["p95Ticks"] * 1000 > limit * hz:
            violations.append("absolute")
        if 10 * new["p95Ticks"] > 11 * old["p95Ticks"]:
            violations.append("relative")
        measurements.append({"case": name, "reference": old, "native": new, "absoluteLimitMs": limit,
                             "relativeLimitPercent": 110, "violations": violations,
                             "withinBudget": not violations})
    require({m["case"] for m in measurements} == ABSOLUTE_MS.keys(), "missing case")
    idle = {**candidate["idle"], "presentLimit": 1, "withinBudget": candidate["idle"]["presents"] <= 1}
    density = []
    for window, minimum in zip(candidate["windows"], (10, 6), strict=True):
        count = len(window["rows"])
        density.append({"width": window["width"], "height": window["height"], "completeRows": count,
                        "minimumRows": minimum, "withinBudget": count >= minimum})
    return {
        **{key: baseline[key] for key in ("size", "frequency", "manifestSha256", "snapshotSha256",
                                         "schema", "seed", "generator", "generatorSha256")},
        "fixtureVersion": 1,
        "archives": {"reference": baseline["archive"], "native": candidate["archive"]},
        "windows": {"reference": baseline["windows"], "native": candidate["windows"]},
        "startupMs": {"reference": baseline["metrics"][0]["value"], "native": candidate["metrics"][0]["value"]},
        "idle": idle, "density": density, "metrics": measurements,
        "withinBudget": all(m["withinBudget"] for m in (*measurements, *density, idle)),
    }


def compare(args):
    from fixtures.generate import generator_digest

    build = reference(NATIVE)
    require(re.fullmatch("[0-9a-f]{40}", args.native_commit) and args.native_commit != build,
            "invalid candidate commit")
    digests = (args.reference_exe_sha256, args.native_exe_sha256, args.native_helper_sha256, args.recorder_sha256)
    require(all(re.fullmatch("[0-9a-f]{64}", digest) for digest in digests)
            and len(set(digests)) == len(digests), "invalid or reused artifact digest")
    generator = generator_digest()
    environment = frequency = None
    datasets = []
    for size, legacy, native in ((25, args.reference_small, args.native_small),
                                 (10000, args.reference_large, args.native_large)):
        baseline, env = dataset(Path(legacy[0]), size, args.reference_exe_sha256, build,
                                fixture_pin=FIXTURES[size])
        candidate, other = dataset(Path(native[0]), size, args.native_exe_sha256, build,
                                   fixture_pin=FIXTURES[size], native_commit=args.native_commit,
                                   helper_sha256=args.native_helper_sha256)
        require(baseline["archive"]["sha256"] == legacy[1] and candidate["archive"]["sha256"] == native[1],
                "archive digest mismatch")
        require(baseline["manifestSha256"] == candidate["manifestSha256"]
                and baseline["generatorSha256"] == generator, "fixture or generator mismatch")
        if environment is None:
            environment, frequency = env, baseline["frequency"]
        require(environment == env and other == {**env, "webview": "none"}
                and env["recorderSha256"] == args.recorder_sha256
                and frequency == baseline["frequency"] == candidate["frequency"], "mismatched environments")
        datasets.append(score_pair(baseline, candidate))
    within = all(data["withinBudget"] for data in datasets)
    return {
        "schemaVersion": 1, "captureVersion": 2, "os": "windows", "architecture": "x86_64",
        "package": "release", "operator": None, "signOff": None, "withinBudget": within,
        "status": "pending-human-review" if within else "budget-miss",
        "reference": {"commit": build, "exeSha256": args.reference_exe_sha256, "method": METHOD,
                      "environment": environment},
        "native": {"commit": args.native_commit, "exeSha256": args.native_exe_sha256, "method": NATIVE_METHOD,
                   "helperSha256": args.native_helper_sha256, "environment": other},
        "percentile": "pooled-nearest-rank", "warmups": 10, "runs": 3, "actionsPerRun": 100,
        "scrollSecondsPerRun": 10, "invalidActions": 0, "datasets": datasets,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for side in ("reference", "native"):
        for size in ("small", "large"):
            parser.add_argument(f"--{side}-{size}", nargs=2, metavar=("JSONL", "SHA256"), required=True)
        parser.add_argument(f"--{side}-exe-sha256", required=True)
    parser.add_argument("--native-helper-sha256", required=True)
    parser.add_argument("--native-commit", required=True)
    parser.add_argument("--recorder-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = compare(args)
        with args.output.open("x", encoding="utf-8") as stream:
            json.dump(report, stream, indent=2, allow_nan=False)
            stream.write("\n")
    except Invalid as error:
        parser.exit(2, f"Invalid comparison: {error}\n")
    except (ValueError, KeyError, TypeError, IndexError, OSError, OverflowError, RecursionError):
        parser.exit(2, "Invalid input or unavailable output; no comparison accepted\n")
    if not report["withinBudget"]:
        for data in report["datasets"]:
            misses = [f'{m["case"]} ({", ".join(m["violations"])})'
                      for m in data["metrics"] if not m["withinBudget"]]
            misses.extend(f'density {w["width"]}x{w["height"]}' for w in data["density"] if not w["withinBudget"])
            if not data["idle"]["withinBudget"]:
                misses.append("idle")
            if misses:
                print(f'{data["size"]} budget miss: {", ".join(misses)}', file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
