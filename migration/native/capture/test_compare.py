"""Synthetic offline comparisons. No product, desktop or archived recordings."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_score import records
from compare import FIXTURES
from score import NATIVE, dataset, idle_observation
from native_reference import Invalid, reference


COMMIT = "b" * 40
ROLES = ("reference-small", "reference-large", "native-small", "native-large")


def recording(size, native):
    for line in records(size):
        row = json.loads(line)
        if "environment" in row:
            if native:
                row.update(method="nsh-uia-sendinput-dxgi-v2", reference=row["build"], build=COMMIT,
                           exeSha256="c" * 64, helperSha256="d" * 64)
                row["environment"]["webview"] = "none"
        elif "complete" in row:
            if native:
                start = row["end"]
                row.update(end=start + 61000, idle={"start": start, "end": start + 60000,
                           "foreground": True, "dropped": 0, "presents": 1})
        elif native and row["case"] == "startup":
            for window, count in zip(row["windows"], (10, 6)):
                window["rows"] = [{"id": key, "open": True, "copy": True, "favorite": True}
                                  for key in row["after"]["pageIds"][:count]]
        elif row["run"] and row["case"] != "scroll":
            search = row["case"].startswith("search-")
            switch = row["case"] in ("list-grid", "grid-list")
            # A 330 ms switch exactly meets 110% of a 300 ms reference; no absolute limit.
            delay = (330 if native else 300) if switch else 200 if search else 150
            row["frames"] = [[row["input"] + 50, False, search], [row["input"] + delay, True, search]]
        yield json.dumps(row).encode() + b"\n"


class ComparisonTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.root = Path(directory.name)
        cls.paths = {}
        for role in ROLES:
            path = cls.root / (role + ".jsonl")
            path.write_bytes(b"".join(recording(25 if role.endswith("small") else 10000,
                                                role.startswith("native"))))
            cls.paths[role] = path

    def invoke(self, *, approvals=None, **paths):
        output = self.root / (self._testMethodName + ".json")
        args = [sys.executable, "-B", str(Path(__file__).with_name("compare.py")),
                "--reference-exe-sha256", "a" * 64, "--native-exe-sha256", "c" * 64,
                "--native-helper-sha256", "d" * 64, "--native-commit", COMMIT,
                "--recorder-sha256", "2" * 64, "--output", str(output)]
        for role, path in (self.paths | paths).items():
            if path is None:
                continue
            digest = sha256(path.read_bytes()).hexdigest() if path.exists() else "0" * 64
            args.extend(["--" + role, str(path), (approvals or {}).get(role, digest)])
        return subprocess.run(args, capture_output=True, text=True), output

    def test_four_matched_archives_score_exact_boundaries_without_qualification(self):
        process, output = self.invoke()
        self.assertEqual(process.returncode, 0, process.stderr)
        report = json.loads(output.read_bytes())
        self.assertEqual(report["status"], "pending-human-review")
        self.assertIsNone(report["signOff"])
        self.assertIsNone(report["operator"])
        self.assertNotIn("native-small.jsonl", output.read_text())
        self.assertEqual(report["native"]["commit"], COMMIT)
        self.assertEqual(report["native"]["helperSha256"], "d" * 64)
        self.assertEqual([d["size"] for d in report["datasets"]], [25, 10000])
        for data, suffix in zip(report["datasets"], ("small", "large")):
            for side in ("reference", "native"):
                path = self.paths[side + "-" + suffix]
                self.assertEqual(data["archives"][side]["id"], "sha256:" + sha256(path.read_bytes()).hexdigest())
            self.assertEqual(data["seed"], "1735689600000")
            self.assertEqual(data["fixtureVersion"], 1)
            self.assertEqual(report["captureVersion"], 2)
            self.assertEqual(data["startupMs"], {"native": 234, "reference": 234})
            self.assertEqual(data["idle"]["presents"], 1)
            metrics = {m["case"]: m for m in data["metrics"]}
            self.assertEqual(len(metrics), 14)
            self.assertTrue(all(m["withinBudget"] for m in metrics.values()))
            for case in ("grid-list", "list-grid"):
                self.assertEqual(metrics[case]["native"]["rank"], 285)
                self.assertEqual(metrics[case]["native"]["p95"], 330)
                self.assertIsNone(metrics[case]["absoluteLimitMs"])
            self.assertEqual(metrics["echo-ime"]["native"]["p95"], 50)
            self.assertEqual(metrics["search-ime"]["native"]["p95"], 200)
            self.assertEqual(metrics["tag"]["native"]["p95"], 150)
            self.assertEqual(metrics["scroll"]["native"]["sampleCount"], 1500)
            self.assertEqual(metrics["scroll"]["native"]["p95"], 20)

    def test_misses_are_local_to_case_and_size_and_keep_diagnostics(self):
        changed = self.root / "miss.jsonl"
        faster = self.root / "faster.jsonl"
        with faster.open("wb") as output:
            for line in self.paths["reference-large"].read_bytes().splitlines():
                row = json.loads(line)
                if row.get("case") == "folder" and row["run"]:
                    row["frames"][-1][0] = row["input"] + 136
                output.write(json.dumps(row).encode() + b"\n")
        with changed.open("wb") as output:
            for line in self.paths["native-large"].read_bytes().splitlines():
                row = json.loads(line)
                case = row.get("case")
                if "idle" in row:
                    row["idle"]["presents"] = 2
                elif case == "startup":
                    for window in row["windows"]:
                        window["rows"].pop()
                elif row.get("run") == 3:
                    if case == "scroll":
                        # 100 slower intervals in this trace, still exactly ten seconds.
                        for i, frame in enumerate(row["frames"][:200]):
                            frame[0] += min(i, 200 - i)
                    elif case in ("list-grid", "grid-list", "search-ime", "tag"):
                        # 15 slow actions do not move rank 285, 16 do.
                        if row["index"] <= (15 if case == "list-grid" else 16):
                            for frame in row["frames"]:
                                frame[0] += 1
                output.write(json.dumps(row).encode() + b"\n")
        process, path = self.invoke(**{"native-large": changed, "reference-large": faster})
        self.assertEqual(process.returncode, 1, process.stderr)
        report = json.loads(path.read_bytes())
        self.assertEqual(report["status"], "budget-miss")
        small, large = report["datasets"]
        self.assertTrue(small["withinBudget"])
        self.assertFalse(large["withinBudget"])
        self.assertFalse(large["idle"]["withinBudget"])
        self.assertEqual([w["completeRows"] for w in large["density"] if not w["withinBudget"]], [9, 5])
        self.assertEqual({m["case"]: m["violations"] for m in large["metrics"] if not m["withinBudget"]},
                         {"grid-list": ["relative"], "echo-ime": ["absolute"], "search-ime": ["absolute"],
                          "tag": ["absolute"], "scroll": ["absolute"], "folder": ["relative"]})
        self.assertIn("10000", process.stderr)
        self.assertIn("grid-list", process.stderr)

    def test_unavailable_substituted_or_unmatched_archives_never_publish(self):
        altered = self.root / "altered.jsonl"
        lines = self.paths["native-small"].read_bytes().splitlines(keepends=True)
        header = json.loads(lines[0])
        changed = {**header["environment"], "machine": "3" * 32}
        altered.write_bytes(json.dumps({**header, "environment": changed}).encode() + b"\n" + b"".join(lines[1:]))
        for role, path in (("native-small", altered), ("reference-small", None),
                           ("reference-large", self.root / "absent.jsonl"),
                           ("native-large", self.paths["native-small"]),
                           ("native-small", self.paths["reference-small"])):
            with self.subTest(role=role, path=path):
                process, output = self.invoke(**{role: path})
                self.assertEqual(process.returncode, 2, process.stderr)
                self.assertFalse(output.exists())

    def test_changed_bytes_need_their_own_archive_approval(self):
        edited = self.root / "changed.jsonl"
        source = self.paths["reference-small"].read_bytes()
        edited.write_bytes(source.replace(b"\n", b"\r\n"))
        process, output = self.invoke(approvals={"reference-small": sha256(source).hexdigest()},
                                      **{"reference-small": edited})
        self.assertEqual(process.returncode, 2, process.stderr)
        self.assertIn("archive digest", process.stderr)
        self.assertFalse(output.exists())

    def test_native_is_not_complete_without_idle(self):
        partial = self.root / "partial.jsonl"
        lines = self.paths["native-small"].read_bytes().splitlines(keepends=True)
        trailer = json.loads(lines[-1])
        del trailer["idle"]
        partial.write_bytes(b"".join(lines[:-1]) + json.dumps(trailer).encode() + b"\n")
        process, output = self.invoke(**{"native-small": partial})
        self.assertEqual(process.returncode, 2, process.stderr)
        self.assertFalse(output.exists())

    def test_native_parser_rejects_bad_pin_identity_actions_and_unusable_rows(self):
        original = self.paths["native-small"].read_bytes().splitlines(keepends=True)
        path = self.root / "malformed.jsonl"
        env = json.loads(original[0])["environment"]
        windows = json.loads(original[1])["windows"]
        windows[0]["rows"][0]["copy"] = False
        for pos, key, value in (
            (0, "reference", "f" * 40), (0, "build", COMMIT[:7]), (0, "method", "uia-sendinput-dxgi-v2"),
            (0, "helperSha256", "e" * 64), (0, "exeSha256", "a" * 64), (0, "version", 2.0),
            (0, "manifestSha256", "1" * 64), (0, "snapshotSha256", "2" * 64),
            (0, "environment", {**env, "webview": "140.0.100.1"}), (0, "body", "private"),
            (1, "windows", windows), (2, "dropped", 1), (12, "frames", []), (12, "index", 2),
        ):
            with self.subTest(key=key):
                row = json.loads(original[pos])
                row[key] = value
                line = json.dumps(row).encode() + b"\n"
                path.write_bytes(b"".join(original[:pos] + [line] + original[pos + 1:]))
                with self.assertRaises(Invalid):
                    dataset(path, 25, "c" * 64, reference(NATIVE), fixture_pin=FIXTURES[25],
                            native_commit=COMMIT, helper_sha256="d" * 64)

    def test_idle_must_be_a_separate_complete_foreground_interval(self):
        idle = dict(start=101, end=61101, presents=0, dropped=0, foreground=True)
        self.assertEqual(idle_observation(idle, 100, 61101, 1000)["durationTicks"], 61000)
        for bad in ({"start": 100, "end": 60100}, {"end": 60100}, {"end": 61102},
                    {"foreground": 1}, {"foreground": False}, {"dropped": 1}, {"presents": True},
                    {"presents": -1}, {"extra": 0}):
            with self.subTest(bad=bad), self.assertRaises(Invalid):
                idle_observation(idle | bad, 100, 62000, 1000)
        with self.assertRaises(Invalid):
            idle_observation(idle, 100, 61100, 1000)
