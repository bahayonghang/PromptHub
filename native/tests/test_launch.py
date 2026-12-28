"""Exercise just's resolved launch scripts without building or opening a desktop."""

from contextlib import redirect_stdout
from io import StringIO
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
DATA = 'PROMPTHUB_TEST_APP_DATA_ROOT'
INSTALL = 'PROMPTHUB_TEST_INSTALL_ROOT'


class LaunchTests(unittest.TestCase):
    def setUp(self):
        stage = tempfile.TemporaryDirectory()
        self.addCleanup(stage.cleanup)
        self.root = Path(stage.name).resolve()
        self.calls = []
        self.output = StringIO()

    def launch(self, recipe, inherited, status=0):
        # Resolve aliases with just itself. Only evaluate the Python recipe,
        # with the process boundary intercepted and no inherited account data.
        result = subprocess.run(
            ['just', '--dry-run', '--no-deps', recipe], cwd=ROOT,
            capture_output=True, encoding='utf-8', check=True,
        )

        def desktop(args, *, env, check=False):
            self.calls.append((args, env.copy(), self.output.getvalue()))
            child = subprocess.CompletedProcess(args, status)
            if check:
                child.check_returncode()
            return child

        with (patch.dict(os.environ, inherited, clear=True),
              patch.object(tempfile, 'tempdir', str(self.root)),
              patch.object(subprocess, 'run', desktop), redirect_stdout(self.output)):
            exec(compile(result.stderr, recipe, 'exec'), {})

    def test_aliases_retain_distinct_roots_and_discard_inherited_selection(self):
        inherited = self.root / 'previous'
        inherited.mkdir()
        seen = set()
        for alias in ('dev', 'gpui-dev', 'gdev', 'dev'):
            self.launch(alias, {DATA: str(inherited)})
            args, env, before = self.calls[-1]
            root = Path(env[DATA])
            self.assertEqual(root.parent, self.root)
            self.assertTrue(root.is_dir())
            self.assertNotEqual(root, inherited)
            self.assertNotIn(root, seen)
            self.assertIn(str(root), before)
            self.assertIn('--dev-temporary', args)
            self.assertIn('just dev-live', before)
            seen.add(root)
        self.assertEqual(len(self.calls), 4)
        self.assertTrue(all(path.is_dir() for path in seen))

    def test_live_rejects_even_an_empty_override_before_dispatch(self):
        for value in ('', str(self.root)):
            with self.assertRaisesRegex(SystemExit, DATA):
                self.launch('dev-live', {DATA: value})
            self.assertFalse(self.calls)
            self.assertFalse(list(self.root.iterdir()))

    def test_live_warns_before_dispatch_and_reports_acknowledged_activation_once(self):
        self.launch('dev-live', {INSTALL: 'wrong-installation'}, status=73)
        [(args, env, before)] = self.calls
        self.assertNotIn(DATA, env)
        self.assertNotIn(INSTALL, env)
        self.assertIn('--dev-live', args)
        self.assertIn('write', before.lower())
        self.assertIn('upgrade', before.lower())
        self.assertIn('schema', before.lower())
        after = self.output.getvalue()[len(before):].lower()
        self.assertIn('activated', after)
        self.assertIn('quit', after)
        self.assertIn('tray', after)
        self.assertFalse(list(self.root.iterdir()))

    def test_live_failure_is_not_reported_as_activation_or_retried(self):
        with self.assertRaises(SystemExit) as failure:
            self.launch('dev-live', {}, status=1)
        self.assertNotEqual(failure.exception.code, 0)
        self.assertEqual(len(self.calls), 1)
        self.assertNotIn('activated', self.output.getvalue().lower())
