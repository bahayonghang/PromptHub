"""Validate Windows captures and publish Tauri references. No desktop or product dependencies."""
import argparse
from collections import defaultdict
from hashlib import sha256
import json
from pathlib import Path
import re
import sys


NATIVE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(NATIVE))
from native_reference import Invalid, reference, require, unique

METHOD = "uia-sendinput-dxgi-v2"
NATIVE_METHOD = "nsh-uia-sendinput-dxgi-v2"
CASES = {"startup", "search-zero", "search-broad", "search-narrow", "search-ime",
         "folder", "tag", "favorite", "list-grid", "grid-list", "scroll"}


def integer(value, minimum=0):
    require(type(value) is int and value >= minimum, "invalid integer")
    return value


def page(observed, expected):
    require(observed == expected, "wrong result page, order, count, layout or anchor")
    if expected is not None:
        integer(observed["total"])


def measure(sample, before, after, hz, *, search):
    """First matching desktop image, not time of the later UIA observation."""
    page(sample["before"], before)
    page(sample["after"], after)
    require(sample["valid"] is True and integer(sample["dropped"]) == 0, "invalid or dropped action")
    start = previous = integer(sample["input"], 1)
    proof = sample.get("proof")
    require(type(proof) is list and len(proof) == 3, "missing settled observations")
    uia, first, confirmed = map(integer, proof)
    end = integer(sample["end"])
    require(start < uia < first < confirmed <= end and 4 * (confirmed - first) >= hz,
            "invalid observation order or stability interval")
    result = echo = None
    for stamp, match, glyph in sample["frames"]:
        require(integer(stamp) > previous, "reused or unordered frame")
        require(type(match) is bool and type(glyph) is bool, "missing frame classification")
        require(match or result is None, "stale page")
        require(glyph or echo is None, "stale glyph")
        require(search or not glyph, "unexpected glyph")
        if glyph and echo is None:
            echo = stamp - start
        if match and result is None:
            result = stamp - start
        previous = stamp
    require(result is not None and (not search or echo is not None and echo <= result), "missing presentation")
    require(start + result <= first and previous <= end, "presentation outside verified interval")
    return result, echo


def _nearest_rank(count):
    return (95 * count + 99) // 100


def rank95(values):
    return sorted(values)[_nearest_rank(len(values)) - 1]


def motion(sample, expected, hz, *, warm):
    page(sample["before"], expected)
    page(sample["after"], expected)
    require(sample["valid"] is True and integer(sample["dropped"]) == 0, "invalid trace")
    start = integer(sample["input"], 1)
    end = integer(sample["end"], start + hz)
    duration = hz if warm else 10 * hz
    limit = integer(sample["range"], 1)
    commands, frames = sample["inputs"], sample["frames"]
    require(commands and len(frames) >= 2, "empty trace")
    require(commands[0][0] == start, "missing initial scroll")
    last = start - 1
    signs = set()
    for stamp, direction in commands:
        require(0 < integer(stamp) - last <= hz // 10 and stamp <= end, "wheel gap")
        require(type(direction) is int and direction in (-1, 1), "invalid direction")
        signs.add(direction)
        last = stamp
    require(len(signs) == 2 and last >= start + duration - hz // 10, "missing reversal or input")
    intervals = []
    directions = set()
    previous = None
    command_index = 0
    last_input = {}
    for stamp, offset in frames:
        require(start < integer(stamp) <= end, "motion outside trace")
        require(limit <= 5 * integer(offset) <= 4 * limit, "outside middle range")
        if previous is not None:
            require(0 < stamp - previous <= hz // 10 and 0 < abs(offset - prior) <= 64,
                    "idle, untrackable or missing motion")
            while command_index < len(commands) and commands[command_index][0] <= stamp:
                time, sign = commands[command_index]
                last_input[sign] = time
                command_index += 1
            # Allow scroll inertia at reversals, never an unsolicited jump.
            require(stamp - last_input.get(1 if offset > prior else -1, -hz) <= hz // 5,
                    "motion in wrong direction")
            intervals.append(stamp - previous)
            directions.add(offset > prior)
        previous, prior = stamp, offset
    require(frames[0][0] - start <= hz // 10 and -hz // 50 <= frames[-1][0] - last <= hz // 10,
            "motion not driven")
    # Stop at the first interval crossing the target; trailing fast frames dilute p95.
    require(len(directions) == 2 and frames[-2][0] < frames[0][0] + duration <= frames[-1][0],
            "incomplete or padded movement")
    return intervals


def fields(obj, names):
    require(type(obj) is dict and obj.keys() == set(names.split()), "unexpected or missing fields")


def environment(env, *, native=False):
    numbers = "winBuild cpuCount memoryMiB gpuVendor gpuDevice refreshHz dpi width height"
    fields(env, f"os arch webview machine recorderSha256 dotnet {numbers}")
    for key in numbers.split():
        integer(env[key], 1)
    require(env["os"] == "windows" and env["arch"] == "x86_64"
            and env["refreshHz"] == 60 and env["dpi"] == 96
            and env["width"] >= 1280 and env["height"] >= 900, "wrong display or platform")
    require(re.fullmatch(r"[0-9a-f]{32}", env["machine"])
            and re.fullmatch(r"[0-9a-f]{64}", env["recorderSha256"])
            and re.fullmatch(r"10\.[0-9]{1,5}\.[0-9]{1,5}", env["dotnet"]), "invalid environment ID")
    require(env["webview"] == "none" if native else
            re.fullmatch(r"[0-9]{1,6}(?:\.[0-9]{1,6}){3}", env["webview"]), "invalid WebView version")


def windows(observations, expected, *, native=False):
    require(len(observations) == 2, "missing window")
    for entry, dims in zip(observations, [(1200, 800), (800, 600)]):
        fields(entry, "width height offset rows controls")
        require((integer(entry["width"]), integer(entry["height"])) == dims
                and integer(entry["offset"]) == 0, "wrong window or initial offset")
        controls = entry["controls"]
        fields(controls, "search list grid folder tag favorites")
        for name, state in controls.items():
            fields(state, "visible actionable")
            visible, actionable = state["visible"], state["actionable"]
            require(type(visible) is bool and type(actionable) is bool and (visible or not actionable),
                    "invalid control state")
            if name in ("search", "list", "grid"):
                require(actionable, "missing library control")
        rows = entry["rows"]
        require(rows and [r["id"] for r in rows] == expected["pageIds"][:len(rows)], "wrong visible IDs")
        for row in rows:
            fields(row, "id open copy favorite")
            require(all(type(row[k]) is bool for k in ("open", "copy", "favorite")), "missing action")
            if native:
                # Every eleventh v1 record starts locked. Its body cannot be copied.
                locked = int(row["id"][2:]) % 11 == 0
                require(row["open"] and row["favorite"] and row["copy"] != locked,
                        "incorrect native row controls")
    return observations


def read_manifest(native, size, build):
    raw = (native / "fixtures" / "v1" / f"{size}.json").read_bytes()
    manifest = json.loads(raw, object_pairs_hook=unique)
    cases = manifest["cases"]
    require(integer(manifest["version"]) == 1 and integer(manifest["schema"]) == 8
            and integer(manifest["size"]) == size and manifest["reference"] == build
            and re.fullmatch("[0-9a-f]{64}", manifest["snapshotSha256"])
            and len(cases) == len(CASES) and {c["id"] for c in cases} == CASES, "wrong fixture")
    return manifest, raw


def idle_observation(idle, last, end, hz):
    fields(idle, "start end foreground dropped presents")
    start = integer(idle["start"], last + 1)
    stop = integer(idle["end"])
    require(stop <= end and 60 * hz <= stop - start <= 61 * hz, "invalid idle duration")
    require(idle["foreground"] is True and integer(idle["dropped"]) == 0, "lost idle observation")
    return {"durationTicks": stop - start, "foreground": True, "dropped": 0,
            "presents": integer(idle["presents"])}


def dataset(path, size, exe, build, *, fixture_pin=None, native_commit=None, helper_sha256=None):
    manifest, raw = read_manifest(NATIVE, size, build)
    if fixture_pin is not None:
        require(sha256(raw.replace(b"\r\n", b"\n")).hexdigest() == fixture_pin, "changed v1 fixture")
    native = native_commit is not None
    cases = manifest["cases"]
    identity = {"size": size, "manifestSha256": sha256(raw).hexdigest(),
                "snapshotSha256": manifest["snapshotSha256"]}
    digest = sha256()
    metrics = defaultdict(list)
    last = 0
    with path.open("rb") as stream:
        def read():
            line = stream.readline()
            require(line, "truncated recording")
            digest.update(line)
            return json.loads(line, object_pairs_hook=unique)

        header = read()
        env = header["environment"]
        environment(env, native=native)
        hz = integer(header["frequency"], 1000)
        expected = {**identity, "frequency": hz, "environment": env, "version": 2,
                    "method": METHOD, "build": build, "exeSha256": exe}
        if native:
            expected.update(method=NATIVE_METHOD, build=native_commit, reference=build,
                            helperSha256=helper_sha256)
        require(header == expected, "build, capture or fixture mismatch")
        integer(header["size"])
        integer(header["version"])
        for case in cases:
            name, steps = case["id"], case["actions"]
            cold, scroll = name == "startup", name == "scroll"
            after = steps[-1]["expected"]
            before = None if cold else steps[-2]["expected"]
            runs = (1,) if cold else (10, 1, 1, 1) if scroll else (10, 100, 100, 100)
            for run, count in enumerate(runs):
                for index in range(1, count+1):
                    record = read()
                    extra = "proof windows" if cold else "range inputs" if scroll else "proof"
                    fields(record, "case actionId run index before after input valid dropped frames end " + extra)
                    require(record["case"] == name and record["actionId"] == steps[-1]["id"]
                            and integer(record["run"]) == run and integer(record["index"]) == index
                            and integer(record["input"]) > last, "missing, duplicate or mismatched action")
                    last = integer(record["end"])
                    if scroll:
                        intervals = motion(record, after, hz, warm=run == 0)
                        if run:
                            metrics[name].extend(intervals)
                        continue
                    delay, echo = measure(record, before, after, hz, search=name.startswith("search-"))
                    if cold:
                        identity["windows"] = windows(record["windows"], after, native=native)
                        identity["startupMs"] = 1000 * delay / hz
                    elif run:
                        metrics[name].append(delay)
                        if echo is not None:
                            metrics[name.replace("search-", "echo-")].append(echo)
        trailer = read()
        fields(trailer, "complete end idle" if native else "complete end")
        require(trailer["complete"] is True and integer(trailer["end"]) >= last, "incomplete recording")
        if native:
            identity["idle"] = idle_observation(trailer["idle"], last, trailer["end"], hz)
        require(not stream.read(1), "unexpected extra action")
    results = [{"case": "startup", "value": identity.pop("startupMs"), "unit": "ms",
                "sampleCount": 1, "p95": None, "valid": True}]
    for key, values in metrics.items():
        ticks = rank95(values)
        metric = {"case": key, "sampleCount": len(values), "p95": ticks * 1000 / hz,
                  "unit": "ms", "valid": True}
        if fixture_pin is not None:
            # Comparisons use integer QPC ticks; ms are presentation only.
            metric.update(p95Ticks=ticks, rank=_nearest_rank(len(values)))
        results.append(metric)
    return {
        **identity, "seed": manifest["seed"], "schema": manifest["schema"], "frequency": hz,
        "generator": manifest["generator"], "generatorSha256": manifest["generatorSha256"],
        "archive": {"id": "sha256:" + digest.hexdigest(), "sha256": digest.hexdigest()},
        "metrics": results,
    }, env


def publish(small, large, exe):
    require(re.fullmatch("[0-9a-f]{64}", exe), "invalid build digest")
    build = reference(NATIVE)
    first, env = dataset(small, 25, exe, build)
    second, other = dataset(large, 10000, exe, build)
    require(env == other and first["frequency"] == second["frequency"], "mismatched environments")
    return {
        "schemaVersion": 1, "valid": True, "commit": build, "exeSha256": exe, "method": METHOD,
        "os": "windows", "architecture": "x86_64", "package": "release",
        "operator": None, "signOff": None, "status": "pending-human-review",
        "environment": env, "percentile": "pooled-nearest-rank",
        "warmups": 10, "runs": 3, "actionsPerRun": 100, "scrollSecondsPerRun": 10,
        "invalidActions": 0, "datasets": [first, second],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--small", type=Path, required=True)
    parser.add_argument("--large", type=Path, required=True)
    parser.add_argument("--exe-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        result = publish(args.small, args.large, args.exe_sha256)
        with args.output.open("x", encoding="utf-8") as stream:
            json.dump(result, stream, indent=2, allow_nan=False)
            stream.write("\n")
    except Invalid as error:
        sys.exit(f"Invalid reference: {error}")
    except (ValueError, KeyError, TypeError, IndexError, OSError, OverflowError, RecursionError):
        sys.exit("Invalid input or unavailable output; no reference accepted")


if __name__ == "__main__":
    main()
