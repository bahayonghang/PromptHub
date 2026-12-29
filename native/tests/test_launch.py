"""Exercise just dev without building or opening a desktop."""

from contextlib import redirect_stdout
from io import StringIO
import os
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
DATA = 'PROMPTHUB_TEST_APP_DATA_ROOT'
INSTALL = 'PROMPTHUB_TEST_INSTALL_ROOT'


class LaunchTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        result = subprocess.run(
            ['just', '--dry-run', '--no-deps', 'dev'], cwd=ROOT,
            capture_output=True, encoding='utf-8', check=True,
        )
        cls.recipe = compile(result.stderr, 'just dev', 'exec')

    def setUp(self):
        self.calls = []
        self.output = StringIO()

    def launch(self, inherited, status=0):
        def desktop(args, *, env):
            self.calls.append((args, env.copy(), self.output.getvalue()))
            return subprocess.CompletedProcess(args, status)

        with (patch.dict(os.environ, inherited, clear=True),
              patch.object(subprocess, 'run', desktop), redirect_stdout(self.output)):
            exec(self.recipe, {})

    def test_rejects_even_an_empty_data_override_before_dispatch(self):
        for value in ('', 'inherited-root'):
            with self.assertRaisesRegex(SystemExit, DATA):
                self.launch({DATA: value})
            self.assertFalse(self.calls)

    def test_warns_before_opening_the_existing_library_with_the_release_binary(self):
        self.launch({INSTALL: 'wrong-installation'})
        [(args, env, before)] = self.calls
        desktop = 'prompthub-native.exe' if os.name == 'nt' else 'prompthub-native'
        self.assertEqual(args, [str(Path('target/release') / desktop), '--existing-library'])
        self.assertNotIn(DATA, env)
        self.assertNotIn(INSTALL, env)
        self.assertIn('write', before.lower())
        self.assertIn('upgrade', before.lower())
        self.assertIn('schema', before.lower())
        self.assertNotIn('activated', self.output.getvalue().lower())

    def test_acknowledged_activation_reports_how_to_quit_the_owner(self):
        self.launch({}, status=73)
        [(_, _, before)] = self.calls
        after = self.output.getvalue()[len(before):].lower()
        self.assertIn('activated', after)
        self.assertIn('quit', after)
        self.assertIn('tray', after)

    def test_failure_is_not_reported_as_activation_or_retried(self):
        with self.assertRaises(SystemExit) as failure:
            self.launch({}, status=1)
        self.assertNotIn(failure.exception.code, (0, None))
        self.assertEqual(len(self.calls), 1)
        self.assertNotIn('activated', self.output.getvalue().lower())
