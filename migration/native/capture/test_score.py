"""Synthetic protocol tests. No input, desktop, library or published evidence."""
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from score import measure, motion, publish, rank95, read_manifest, windows
from native_reference import Invalid, reference


INITIAL = {"layout": "list", "total": 2, "anchor": "PH00001", "pageIds": ["PH00001", "PH00002"]}
EXPECTED = {"layout": "list", "total": 1, "anchor": "PH00002", "pageIds": ["PH00002"]}


def action():
    return {
        "before": INITIAL.copy(), "after": EXPECTED.copy(), "input": 1000, "valid": True,
        "dropped": 0, "frames": [[1016, False, True], [1234, True, True]], "end": 1600,
        "proof": [1270, 1300, 1550],
    }


class RecorderTests(unittest.TestCase):
    def test_valid_bit_and_matching_count_do_not_excuse_wrong_page(self):
        sample = action()
        sample["after"].update(anchor="PH00001", pageIds=["PH00001"])
        with self.assertRaisesRegex(Invalid, "page"):
            measure(sample, INITIAL, EXPECTED, 1000, search=True)
        self.assertEqual(measure(action(), INITIAL, EXPECTED, 1000, search=True), (234, 16))

    def test_no_repair_or_replacement_of_lost_or_stale_results(self):
        for bad in [
            {"frames": []}, {"frames": [[1100, True, False]]}, {"dropped": 1},
            {"valid": False}, {"end": 1250}, {"frames": [[990, True, True]]},
            {"frames": [[1100, True, True], [1200, False, True], [1300, True, True]]},
            {"after": {**EXPECTED, "anchor": None}}, {"after": {**EXPECTED, "layout": "grid"}},
            {"after": {**EXPECTED, "total": True}},
        ]:
            with self.subTest(bad=bad), self.assertRaises(Invalid):
                measure({**action(), **bad}, INITIAL, EXPECTED, 1000, search=True)

    def test_only_dxgi_presentations_verified_by_settled_observations_count(self):
        sample = action()
        sample["frames"].append([1520, True, True])
        self.assertEqual(measure(sample, INITIAL, EXPECTED, 1000, search=True), (234, 16))
        for proof in (None, [], [1270, 1300], [1000, 1300, 1550], [1301, 1300, 1550],
                      [1100, 1200, 1550], [1270, 1300, 1549], [1270, 1300, 1601]):
            invalid = sample.copy()
            if proof is None:
                del invalid["proof"]
            else:
                invalid["proof"] = proof
            with self.subTest(proof=proof), self.assertRaises(Invalid):
                measure(invalid, INITIAL, EXPECTED, 1000, search=True)

    def test_nearest_rank_is_pooled_without_interpolation(self):
        self.assertEqual(rank95(list(range(300, 0, -1))), 285)
        self.assertEqual(rank95(list(range(1, 22))), 20)

    def test_minimum_window_reports_offscreen_controls_without_claiming_them(self):
        observations = window_states()
        result = windows(observations, INITIAL)
        self.assertEqual(result[1]["controls"]["tag"], {"visible": False, "actionable": False})
        for name, bad in [("tag", {"visible": False, "actionable": True}),
                          ("search", {"visible": True, "actionable": False}),
                          ("grid", {"visible": False, "actionable": False}),
                          ("folder", {"visible": 1, "actionable": True}), ("favorites", {})]:
            observations = window_states()
            observations[1]["controls"][name] = bad
            with self.subTest(name=name), self.assertRaises(Invalid):
                windows(observations, INITIAL)

    def test_inventory_pin_must_be_exact_and_match_the_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            native = Path(tmp)
            inventory = native / "inventory.json"
            fixture = native / "fixtures" / "v1" / "25.json"
            fixture.parent.mkdir(parents=True)
            source = Path(__file__).parents[1] / "fixtures" / "v1" / "25.json"
            raw = source.read_bytes()
            manifest = json.loads(raw)
            pin = manifest["reference"]
            inventory.write_text(json.dumps({"commit": pin}))
            fixture.write_bytes(raw)
            self.assertEqual(read_manifest(native, 25, reference(native))[0]["reference"], pin)
            for bad in ("a"*40, pin[:7], pin.upper(), pin+"\n", None):
                inventory.write_text(json.dumps({"commit": bad}))
                with self.subTest(bad=bad), self.assertRaises(Invalid):
                    read_manifest(native, 25, reference(native))
            inventory.write_text(f'{{"commit":"{pin}","commit":"{pin}"}}')
            with self.assertRaises(Invalid):
                reference(native)
            inventory.write_text(json.dumps({"commit": pin}))
            for key, value in [("reference", "b"*40), ("version", True), ("schema", 8.0),
                               ("size", 25.0), ("snapshotSha256", "not-a-digest")]:
                fixture.write_text(json.dumps({**manifest, key: value}))
                with self.subTest(key=key), self.assertRaises(Invalid):
                    read_manifest(native, 25, reference(native))

    def test_publication_is_all_or_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            small, large = [Path(tmp) / f"{size}.jsonl" for size in (25, 10000)]
            small.write_bytes(b"".join(records(25)))
            large.write_bytes(b"".join(records(10000)))
            summary = publish(small, large, "a" * 64)
            first, second = summary["datasets"]
            self.assertEqual(first["archive"]["sha256"], sha256(small.read_bytes()).hexdigest())
            for dataset in (first, second):
                metrics = {m["case"]: m for m in dataset["metrics"]}
                self.assertIsNone(metrics["startup"]["p95"])
                self.assertEqual(metrics["startup"]["value"], 234)
                for key in ("list-grid", "grid-list", "folder", "tag", "favorite", "search-ime"):
                    self.assertEqual(metrics[key], {"case": key, "unit": "ms", "sampleCount": 300,
                                                    "valid": True, "p95": 234})
                self.assertEqual(metrics["echo-narrow"]["p95"], 16)
                self.assertEqual(metrics["scroll"]["sampleCount"], 1500)
                self.assertEqual(metrics["scroll"]["p95"], 20)
            with self.assertRaises(Invalid):
                publish(small, large, "b" * 64)
            lines = small.read_bytes().splitlines(keepends=True)
            for pos, field, bad in [
                (0, "snapshotSha256", "c" * 64), (0, "body", "never copy raw text"),
                (0, "build", "f" * 40), (0, "manifestSha256", "d" * 64), (0, "version", 1),
                (0, "environment", {**json.loads(lines[0])["environment"], "refreshHz": 59}),
                (0, "environment", {**json.loads(lines[0])["environment"], "machine": "1234"}),
                (0, "environment", {**json.loads(lines[0])["environment"], "machine": "2" * 32}),
                (1, "windows", []), (2, "valid", False), (12, "case", "grid-list"),
                (12, "actionId", "unknown"), (12, "run", 2), (12, "input", 1000),
            ]:
                mutation = json.loads(lines[pos])
                mutation[field] = bad
                encoded = json.dumps(mutation).encode() + b"\n"
                small.write_bytes(b"".join(lines[:pos] + [encoded] + lines[pos + 1:]))
                with self.subTest(field=field), self.assertRaises(Invalid):
                    publish(small, large, "a" * 64)
            for tampered in (lines[:2] + lines[3:], lines[:-1], lines + lines[-1:]):
                small.write_bytes(b"".join(tampered))
                with self.assertRaises(Invalid):
                    publish(small, large, "a" * 64)

    def test_scroll_requires_real_motion_and_continuous_reversals_inside_range(self):
        trace = moving(1000)
        self.assertEqual(motion(trace, INITIAL, 1000, warm=False), [20] * 500)
        for change in [
            {"frames": trace["frames"][:-2]}, {"inputs": []}, {"range": 500},
            {"frames": trace["frames"] + [[11035, 396]]},
            {"inputs": [[t, 1] for t, _ in trace["inputs"]]},
            {"inputs": [[t, -d] for t, d in trace["inputs"]]},
            {"inputs": trace["inputs"] + [[11045, 1]]},
            {"frames": trace["frames"][:15] + trace["frames"][25:]},
            {"frames": [[t, 500] for t, _ in trace["frames"]]},
            {"frames": [[t, p + 500 * (i % 2)] for i, (t, p) in enumerate(trace["frames"])]},
        ]:
            with self.subTest(fields=list(change)), self.assertRaises(Invalid):
                motion({**trace, **change}, INITIAL, 1000, warm=False)


def moving(start, warm=False):
    duration = 1000 if warm else 10000
    return {
        "before": INITIAL.copy(), "after": INITIAL.copy(), "input": start,
        "valid": True, "dropped": 0, "end": start + duration + 50, "range": 1000,
        "inputs": [[t, 1 if (t-start) % 1000 < 500 else -1]
                   for t in range(start, start + duration, 20)],
        "frames": [[start + 15 + i, 500 - abs(i % 1000 - 500) // 5]
                   for i in range(0, duration + 1, 20)],
    }


def window_states():
    observations = []
    for w, h in ((1200, 800), (800, 600)):
        controls = {name: {"visible": True, "actionable": True}
                    for name in ("search", "list", "grid", "folder", "tag", "favorites")}
        if w == 800:
            controls["tag"] = {"visible": False, "actionable": False}
        observations.append({"width": w, "height": h, "offset": 0, "controls": controls,
                             "rows": [{"id": "PH00001", "copy": False, "favorite": True, "open": True}]})
    return observations


def records(size):
    raw = (Path(__file__).parents[1] / "fixtures" / "v1" / f"{size}.json").read_bytes()
    manifest = json.loads(raw)
    header = {
        "version": 2, "size": size, "method": "uia-sendinput-dxgi-v2", "frequency": 1000,
        "build": "4223c27d85e8c1bfb6db522704b8c10c7ef28c08", "exeSha256": "a"*64,
        "manifestSha256": sha256(raw).hexdigest(), "snapshotSha256": manifest["snapshotSha256"],
        "environment": {"machine": "1"*32, "os": "windows", "arch": "x86_64",
                        "recorderSha256": "2"*64, "dotnet": "10.0.15",
                        "winBuild": 26100, "cpuCount": 12, "memoryMiB": 16384,
                        "gpuVendor": 123, "gpuDevice": 1, "refreshHz": 60, "dpi": 96,
                        "width": 1920, "height": 1080, "webview": "140.0.100.1"},
    }
    yield json.dumps(header).encode() + b"\n"
    t = 1000
    for case in manifest["cases"]:
        name, steps = case["id"], case["actions"]
        final = steps[-1]
        cold = name == "startup"
        scroll = name == "scroll"
        for run in range(1 if cold else 4):
            for index in range(1, (1 if cold else 10 if run == 0 else 1 if scroll else 100) + 1):
                item = moving(t, warm=run == 0) if scroll else action()
                if not scroll:
                    delay = 500 if run == 0 and not cold else 234
                    search = name.startswith("search-")
                    item.update(input=t, end=t+900, frames=[[t+16, False, search], [t+delay, True, search]],
                                proof=[t+550, t+600, t+850])
                item.update(case=name, run=run, index=index, actionId=final["id"],
                            before=None if cold else steps[-2]["expected"], after=final["expected"])
                if cold:
                    item["windows"] = window_states()
                t = item["end"] + 1000
                yield json.dumps(item).encode() + b"\n"
    yield json.dumps({"complete": True, "end": t}).encode() + b"\n"
