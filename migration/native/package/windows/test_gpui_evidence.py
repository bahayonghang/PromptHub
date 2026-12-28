"""Synthetic package bytes and registry only; never launch a desktop."""
from hashlib import sha256
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import gpui_evidence as evidence
import test_audit


def digest(data):
    return sha256(data).hexdigest()


def bundle(root, files):
    payload = {name: digest(data) for name, data in files.items()}
    artifacts = []
    for kind, name in [('nsis', 'PromptHub-setup.exe'), ('msi', 'PromptHub.msi')]:
        data = kind.encode()
        (root / name).write_bytes(data)
        registration = {'scope': 'HKCU'} if kind == 'nsis' else {'scope': 'HKLM', 'ProductCode': test_audit.PRODUCT}
        artifacts.append(dict(package=kind, file=name, registration=registration, payload=payload.copy(),
                              size=len(data), sha256=digest(data)))
    pins = dict(adapter='gpui', profile='release', delivery='development', installationSha256=None,
                source='c'*40, exeSha256=payload[test_audit.EXE], helperSha256=payload[test_audit.HELPER],
                recorderSha256='d'*64)
    return pins, dict(schemaVersion=1, reference=False, version='1.0.0', artifacts=artifacts)


def save(root, manifest):
    data = json.dumps(manifest).encode()
    (root / 'manifest.json').write_bytes(data)
    return digest(data)


class PackageEvidence(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.pins, self.manifest = bundle(self.root, {test_audit.EXE: b'gpui', test_audit.HELPER: b'helper',
                                                     test_audit.LAUNCHER: b'launcher'})

    def test_package_receipt_is_not_discovery_or_timing(self):
        expected = save(self.root, self.manifest)
        report = evidence.packages(self.root, expected, self.pins)
        self.assertEqual(report['packages'], {'msi': digest(b'msi'), 'nsis': digest(b'nsis')})
        self.assertEqual(report['scope'], 'packages-only')
        self.assertNotIn(str(self.root), json.dumps(report))
        with self.assertRaises(ValueError):
            evidence.packages(self.root, '0'*64, self.pins)
        (self.root / 'PromptHub.msi').write_bytes(b'bad')
        with self.assertRaises(ValueError):
            evidence.packages(self.root, expected, self.pins)

    def test_rejects_reference_web_incomplete_duplicate_and_mixed_deliveries(self):
        nsis, msi = self.manifest['artifacts']
        mixed = msi | {'payload': msi['payload'] | {test_audit.HELPER: '1'*64}}
        for pins, changes in [(self.pins | {'adapter': 'web'}, {}), (self.pins, {'reference': True}),
                              (self.pins, {'artifacts': [nsis]}), (self.pins, {'artifacts': [nsis, nsis]}),
                              (self.pins, {'artifacts': [nsis, mixed]})]:
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                evidence.packages(self.root, save(self.root, self.manifest | changes), pins)

    def test_matrix_keeps_baseline_misses_and_rejects_cross_build_or_reused_runs(self):
        report = evidence.packages(self.root, save(self.root, self.manifest), self.pins)
        cells = {}
        for kind in ('development', 'nsis', 'msi'):
            pair = self.pins | dict(delivery=kind, installationSha256=None if kind == 'development' else digest(kind.encode()))
            for size in (0, 25, 10000):
                run = f'{kind}-{size}'
                cells[kind, size] = dict(environment={'machine': 'lab'},
                                         baseline=dict(traces={'before-' + run: 'a'}, passed=False),
                                         candidate=dict(traces={run: 'b'}, pair=pair, passed=True, dispatch='linked'))
        rows = evidence.matrix(report, cells)['rows']
        self.assertEqual({r['delivery']: r['packageSha256'] for r in rows},
                         {'development': None, 'nsis': digest(b'nsis'), 'msi': digest(b'msi')})
        self.assertTrue(all(row['comparison']['baseline']['passed'] is False for row in rows))
        last = cells['msi', 10000]['candidate']
        for changes in [dict(pair=last['pair'] | {'source': 'a'*40}), dict(traces={'nsis-25': 'b'})]:
            with patch.dict(last, changes), self.assertRaises(ValueError):
                evidence.matrix(report, cells)

    def test_no_partial_or_unlinked_timing_matrix(self):
        report = evidence.packages(self.root, save(self.root, self.manifest), self.pins)
        with self.assertRaises(ValueError):
            evidence.matrix(report, {})
        cells = {(kind, size): {'candidate': {'passed': None, 'dispatch': 'unverified'}}
                 for kind in ('development', 'nsis', 'msi') for size in (0, 25, 10000)}
        with self.assertRaises(ValueError):
            evidence.matrix(report, cells)


class Discovery(unittest.TestCase):
    def test_private_receipt_requires_the_registered_pair_not_just_package_bytes(self):
        case = test_audit.AuditTests()
        self.addCleanup(case.doCleanups)
        case.setUp()
        case.files[test_audit.LAUNCHER] = b'launcher'
        (case.root / test_audit.LAUNCHER).write_bytes(b'launcher')
        pins, manifest = bundle(Path.cwd(), case.files)
        expected = save(Path.cwd(), manifest)
        for kind in ('nsis', 'msi'):
            if kind == 'msi':
                case.use_msi()
            related = [] if kind == 'nsis' else [test_audit.PRODUCT]
            with self.subTest(kind=kind), patch.object(evidence.audit, 'related_products', return_value=related):
                def discover():
                    return evidence.discover(Path.cwd(), expected, pins, kind, case.root)
                private, installed = discover()
                self.assertEqual(json.loads(private)['desktop'], str(case.root / test_audit.EXE))
                self.assertEqual(installed['installationSha256'], digest(private))
                self.assertEqual(installed['delivery'], kind)
                for name in ('PROMPTHUB_TEST_INSTALL_ROOT', 'PROMPTHUB_TEST_APP_DATA_ROOT', 'WEBVIEW2_BROWSER_EXECUTABLE_FOLDER'):
                    with patch.dict(os.environ, {name: 'forbidden'}), self.assertRaises(ValueError):
                        discover()
                with patch.dict(case.row, {'InstallLocation': str(Path.cwd())}), self.assertRaises(ValueError):
                    discover()
                helper = case.root / test_audit.HELPER
                helper.write_bytes(b'other build')
                with self.assertRaises(ValueError):
                    discover()
                helper.write_bytes(case.files[test_audit.HELPER])
