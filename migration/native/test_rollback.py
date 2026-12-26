"""Exercise the isolated retrieval CLI with disposable, non-executable archives."""

from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
REFERENCE = "4223c27d85e8c1bfb6db522704b8c10c7ef28c08"
CANDIDATE = "ab" * 20
TARGET = "windows-x86_64-msi"
LAUNCHER = "skills/prompthub/scripts/invoke.py"
SKILL = "skills/prompthub/SKILL.md"
SUFFIXES = {"nsis": "exe", "msi": "msi", "deb": "deb", "appimage": "AppImage",
            "app": "app.zip", "dmg": "dmg"}


def write_json(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    raw = json.dumps(data).encode()
    path.write_bytes(raw)
    return sha256(raw).hexdigest()


class Retrieval(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # The reference launcher differs from today's checkout. No network fetch.
        try:
            cls.launcher = subprocess.check_output(
                ["git", "show", f"{REFERENCE}:{LAUNCHER}"], cwd=HERE, stderr=subprocess.DEVNULL,
            )
        except (FileNotFoundError, subprocess.CalledProcessError):
            cls.launcher = None
        cls.skill = (HERE.parents[1] / SKILL).read_bytes().replace(b"\r\n", b"\n")

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.archive = self.root / "archive"
        self.index_path = self.root / "trusted" / "rollback.json"
        self.index = json.loads((HERE / "rollback.json").read_bytes())
        self.index["candidate"] = CANDIDATE
        self.sets = {row["id"]: row for row in self.index["sets"]}
        for row in self.sets.values():
            row.update(status="unavailable", buildId=None, manifestId=None, manifestSha256=None,
                       reason="No test archive", artifacts=[], verifiedLauncher=None,
                       evidenceIds=[], retrieval=None)
        self.evidence = json.loads((HERE / "evidence/index.json").read_bytes())
        self.installed = {row["fallback"]: row for row in self.evidence["installed"]}
        self.row = self.sets[TARGET]
        self.stage(self.row)

    def stage(self, row):
        target = row["id"]
        ext = ".exe" if row["os"] == "windows" else ""
        row.update(status="staged", buildId="reference-" + target, reason="Not qualified",
                   manifestId=f"{target}/manifest.json", evidenceIds=[target + "-receipt"])
        package = "PromptHub." + SUFFIXES[row["package"]]
        if row["package"] == "nsis":
            package = "package/" + package
        for role, name, raw in (
            ("package", package, target.encode()),
            ("desktop", "prompthub" + ext, b"desktop"),
            ("helper", "prompthub-helper" + ext, b"helper"),
            ("launcher", LAUNCHER, self.launcher or b"absent"),
            ("skill", SKILL, self.skill),
            ("instructions", "restore.txt", b"Verify first."),
        ):
            path = self.archive / target / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            row["artifacts"].append(dict(role=role, path=name, size=len(raw),
                                         sha256=sha256(raw).hexdigest()))
        self.receipt(row)

    def receipt(self, row, installed=False, **changes):
        key, = row["evidenceIds"]
        name = f"evidence/{key}.json"
        package = row["artifacts"][0]
        artifact = dict(package=row["package"], size=package["size"], sha256=package["sha256"],
                        payload={item["path"]: item["sha256"] for item in row["artifacts"][1:3]})
        data = dict(id=key, commit=REFERENCE, candidate=CANDIDATE, buildId=row["buildId"],
                    state="installed" if installed else "extracted-not-installed",
                    operatorSignOff="approved" if installed else None, artifact=artifact)
        data.update(changes)
        path = self.archive / row["id"] / name
        checksum = write_json(path, data)
        row["artifacts"][6:] = [dict(role="evidence", path=name, size=path.stat().st_size,
                                     sha256=checksum)]
        self.manifest(row)

    def manifest(self, row, **changes):
        data = {key: self.index[key] for key in ("schemaVersion", "commit", "candidate", "sourcePair")}
        data.update({key: row[key] for key in ("id", "os", "architecture", "package", "buildId",
                                              "evidenceIds", "artifacts")})
        data.update(toolchain="Test compiler", system="Test OS", capabilities=["offline"],
                    restore=["Verify first."])
        data.update(changes)
        row["manifestSha256"] = write_json(self.archive / row["manifestId"], data)

    def qualify(self, row, installed=True):
        self.receipt(row, installed)
        target = row["id"]
        native = "native-" + target
        retrieval = dict(target=target, candidate=CANDIDATE, buildId=row["buildId"],
                         manifestSha256=row["manifestSha256"], installedBuildId=native,
                         operatorRole="Test maintainer", environment="Isolated fixture",
                         evidenceIds=row["evidenceIds"], clean=True, verified=True, signOff="approved")
        row.update(status="verified", verifiedLauncher=LAUNCHER, reason=None, retrieval=retrieval)
        exe = sha256(native.encode()).hexdigest()
        slot = self.installed[target]
        slot.update(buildId=native, manifestId=native + "/manifest.json",
                    manifestSha256=sha256((native + "-manifest").encode()).hexdigest(),
                    summary=f"{exe}/{target}.json", signOff="approved", status="verified", reason=None)
        summary = {key: slot[key] for key in ("os", "architecture", "package", "buildId", "manifestId",
                                              "manifestSha256", "status", "signOff")}
        summary.update(schemaVersion=1, commit=REFERENCE, candidate=CANDIDATE, valid=True,
                       exeSha256=exe, rollback=retrieval)
        write_json(self.index_path.parent / "evidence/index.json", self.evidence)
        write_json(self.index_path.parent / "evidence" / slot["summary"], summary)

    def invoke(self, *args):
        write_json(self.index_path, self.index)
        return subprocess.run([sys.executable, "-ISB", HERE / "rollback.py", "--index",
                               self.index_path, "--archive", self.archive, *args], cwd=self.root,
                              capture_output=True, text=True, encoding="utf-8")

    def accepted(self, *args):
        if not self.launcher:
            self.skipTest("Pinned launcher not present in local Git history")
        result = self.invoke(*args)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def rejected(self, *args, reason=None):
        result = self.invoke(*args)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(result.stdout)
        self.assertNotIn("Traceback", result.stderr)
        self.assertNotIn(str(self.root), result.stderr)
        if reason:
            self.assertIn(reason, result.stderr)

    def stage_refused(self, reason):
        self.rejected("--target", TARGET, "--development", reason=reason)

    def test_staged_is_development_only_from_an_unrelated_directory(self):
        self.rejected("--target", TARGET)
        self.rejected("--all")
        self.rejected("--all", "--development")
        report = self.accepted("--target", TARGET, "--development")
        self.assertEqual(report["scope"], "development")
        self.assertEqual(report["candidate"], CANDIDATE)
        self.assertEqual(report["targets"], [TARGET])

    def test_verified_requires_a_matching_installed_run_for_each_format_and_architecture(self):
        self.qualify(self.row)
        self.rejected("--all")
        report = self.accepted("--target", TARGET)
        self.assertEqual(report["scope"], "verified")
        for key, row in self.sets.items():
            if key != TARGET:
                self.stage(row)
                self.qualify(row)
        report = self.accepted("--all")
        self.assertCountEqual(report["targets"], self.sets.keys())
        self.assertEqual(len(report["targets"]), 8)
        slot = self.installed["macos-aarch64-dmg"]
        path = self.index_path.parent / "evidence" / slot["summary"]
        summary = json.loads(path.read_bytes())
        summary["candidate"] = "c" * 40
        write_json(path, summary)
        self.rejected("--all")
        path.unlink()
        self.rejected("--target", "macos-aarch64-dmg")

    def test_extracted_receipt_is_not_an_installed_operator_run(self):
        self.qualify(self.row, installed=False)
        self.rejected("--target", TARGET, reason="no approved installed receipt")

    def test_staged_archive_rejects_a_foreign_receipt_even_with_updated_digests(self):
        self.receipt(self.row, candidate="c" * 40)
        self.stage_refused("wrong candidate")

    def test_bytes_and_tree_are_verified_before_success(self):
        path = self.archive / TARGET / "prompthub-helper.exe"
        path.write_bytes(b"broken")
        self.stage_refused("artifact digest mismatch")
        path.write_bytes(b"truncated")
        self.stage_refused("artifact length mismatch")
        path.unlink()
        self.stage_refused("missing or unexpected member")
        path.write_bytes(b"helper")
        (path.parent / "unlisted").mkdir()
        self.stage_refused("missing or unexpected member")

    def test_manifest_digest_and_strict_json_apply_before_content_checks(self):
        path = self.archive / self.row["manifestId"]
        raw = b'{"schemaVersion":1,' + path.read_bytes()[1:]
        path.write_bytes(raw)
        self.stage_refused("manifest digest mismatch")
        self.row["manifestSha256"] = sha256(raw).hexdigest()
        self.stage_refused("duplicate JSON field")

    def test_untrusted_index_cannot_redirect_the_launcher_or_weaken_the_protocol(self):
        item = next(item for item in self.row["artifacts"] if item["role"] == "launcher")
        raw = b"print('untrusted')"
        (self.archive / TARGET / LAUNCHER).write_bytes(raw)
        item.update(size=len(raw), sha256=sha256(raw).hexdigest())
        self.manifest(self.row)
        self.stage_refused("wrong reference skill or launcher")
        for field, value in (("protocolVersion", True), ("sqliteUserVersion", 9),
                             ("helperVersion", "1.0.1"), ("applicationVersion", "0.9.9")):
            with self.subTest(field=field):
                pair = self.index["sourcePair"]
                original = pair[field]
                pair[field] = value
                self.manifest(self.row)
                self.stage_refused("wrong")
                pair[field] = original

    def test_wrong_platform_stale_candidate_and_withheld_restore_steps_fail_closed(self):
        for key, value in (("architecture", "aarch64"), ("package", "nsis"),
                           ("candidate", REFERENCE), ("restore", []), ("capabilities", [" "])):
            with self.subTest(key=key):
                self.manifest(self.row, **{key: value})
                self.stage_refused(key)

    def test_artifact_role_path_and_id_must_be_owned_and_unambiguous(self):
        item = next(item for item in self.row["artifacts"] if item["role"] == "skill")
        for name in ("../SKILL.md", r"skills\\prompthub\\SKILL.md", "/SKILL.md",
                     "skills/prompthub/../launcher", "skills/prompthub/SKILL.md:stream",
                     "skills/prompthub/con.txt"):
            with self.subTest(name=name):
                item["path"] = name
                self.stage_refused("unsafe artifact path")
        item.update(path=SKILL, role="launcher")
        self.stage_refused("wrong artifact role")
        item["role"] = "skill"
        self.row["artifacts"].append(dict(item, path=SKILL.lower()))
        self.stage_refused("duplicate artifact")
        self.row["artifacts"].pop()
        self.row["evidenceIds"] *= 2
        self.stage_refused("duplicate ID")
        self.row["evidenceIds"].pop()
        self.index["sets"].append(self.row)
        self.stage_refused("duplicate target")

    def test_file_aliases_and_unowned_roots_are_refused(self):
        path = self.archive / TARGET / "restore.txt"
        alias = self.root / "outside.txt"
        os.link(path, alias)
        self.stage_refused("standalone file")
        alias.unlink()
        (self.archive / "extra").mkdir()
        self.stage_refused("unowned archive entry")

    def test_directory_links_do_not_authorize_access_outside_the_archive(self):
        directory = self.archive / TARGET / "skills"
        outside = self.root / "outside"
        directory.rename(outside)
        if os.name == "nt":
            subprocess.run(["cmd", "/d", "/c", "mklink", "/J", directory, outside],
                           check=True, capture_output=True)
        else:
            directory.symlink_to(outside, target_is_directory=True)
        self.stage_refused("reparse point" if os.name == "nt" else "plain directory")

    def test_ambiguous_or_relative_selectors_cannot_select_a_different_authority(self):
        self.rejected("--target", "linux-x86_64-deb", "--target", TARGET, "--development",
                      reason="repeated")
        self.rejected("--target", TARGET, "--development", "--archive", self.archive,
                      reason="repeated")
        self.rejected("--target", TARGET, "--development", "--index", self.index_path,
                      reason="repeated")
        self.archive = Path("archive")
        self.stage_refused("absolute local path")

    def test_installed_evidence_cannot_be_redirected_or_borrow_another_signoff(self):
        self.qualify(self.row)
        slot = self.installed[TARGET]
        slot["summary"] = "../other.json"
        write_json(self.index_path.parent / "evidence/index.json", self.evidence)
        self.rejected("--target", TARGET, reason="summary locator")
        self.row["retrieval"]["clean"] = 1
        self.rejected("--target", TARGET, reason="wrong clean")
        self.row["retrieval"].update(clean=True, target="linux-x86_64-deb")
        self.rejected("--target", TARGET, reason="wrong target")
