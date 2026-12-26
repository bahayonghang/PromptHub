"""Generate a new synthetic library, or compare two fresh runs to the v1 pins."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tarfile
import tempfile
from contextlib import ExitStack, closing


HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from native_reference import reference

REFERENCE = reference(HERE.parent)
SIZES = (25, 10000)


def generator_digest():
    """Pin the source independently of checkout line endings."""
    digest = hashlib.sha256()
    for name in ('generate.py', 'native_fixture.rs', '../native_reference.py'):
        digest.update((HERE / name).read_text('utf-8').encode('utf-8'))
    return digest.hexdigest()


def run_reference(requests):
    """Run only the dedicated integration target, not a checkout binary."""
    with tempfile.TemporaryDirectory(prefix='ph-v1-build-') as work:
        archive = Path(work) / 'reference.tar'
        subprocess.run([
            'git', '--no-replace-objects', 'archive', '--format=tar', '-o', archive,
            REFERENCE, 'src-tauri', 'skills/prompthub/evals',
        ], cwd=HERE.parents[2], check=True)
        with tarfile.open(archive) as source:
            source.extractall(work, filter='data')
        crate = Path(work) / 'src-tauri'
        shutil.copyfile(HERE / 'native_fixture.rs', crate / 'tests/native_fixture.rs')
        env = os.environ.copy()
        env.pop('TAURI_CONFIG', None)
        # Never route build outputs into this checkout or a normal app target.
        target = Path(env.get('CARGO_TARGET_DIR', crate / 'target')).resolve()
        temp = Path(tempfile.gettempdir()).resolve()
        if not target.is_relative_to(temp) or any((p / '.git').exists() for p in (target, *target.parents)):
            target = crate / 'target'
        env['CARGO_PROFILE_TEST_DEBUG'] = '0'
        env['PROMPTHUB_NATIVE_FIXTURES'] = json.dumps(requests)
        subprocess.run([
            'cargo', '+1.90.0', 'test', '--locked', '--quiet', '--test', 'native_fixture',
            '--target-dir', target,
            '--config', 'profile.test.package.scrypt.opt-level=3',
            '--config', 'profile.test.package.salsa20.opt-level=3',
        ], cwd=crate, env=env, check=True, stdout=sys.stderr)


def verify_database(path, size):
    # Inspect only our own closed, newly created file. Never accept a DB argument.
    with closing(sqlite3.connect(path.as_uri() + '?immutable=1', uri=True)) as db:
        def scalar(sql):
            return db.execute(sql).fetchone()[0]

        if scalar('PRAGMA user_version') != 8 or scalar('PRAGMA integrity_check') != 'ok':
            raise ValueError('not an intact v8 library')
        if db.execute('PRAGMA foreign_key_check').fetchone():
            raise ValueError('invalid fixture references')
        if scalar('SELECT count(*) FROM prompts') != size:
            raise ValueError('incorrect library size')
        if scalar('''SELECT count(*) FROM prompts p LEFT JOIN prompts_fts_docsize f
                     ON p.rowid=f.id WHERE (f.id IS NULL) != p.is_private'''):
            raise ValueError('private or missing FTS entry')
        for table in ('prompts', 'prompt_versions'):
            if scalar(f'''SELECT count(*) FROM {table} WHERE is_private=1 AND
                       (user_prompt NOT GLOB 'ENC::*' OR description NOT GLOB 'ENC::*')'''):
                raise ValueError('plaintext in private fixture row')
        if scalar('SELECT count(*) FROM prompt_versions WHERE is_private=1') != 2 * (size // 11):
            raise ValueError('private revision count mismatch')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument('--size', type=int, choices=SIZES, help='print a new isolated app root')
    modes.add_argument('--check', action='store_true', help='verify two fresh generations per size')
    modes.add_argument('--propose', action='store_true', help='print unpinned manifests for review only')
    args = parser.parse_args()
    temp = Path(tempfile.gettempdir()).resolve()
    if any((p / '.git').exists() for p in (temp, *temp.parents)):
        parser.error('set the system temporary directory outside Git')
    sizes = (args.size,) if args.size else SIZES * 2
    with ExitStack() as cleanup:
        requests = []
        for size in sizes:
            root = tempfile.mkdtemp(prefix='prompthub-native-v1-', dir=temp)
            cleanup.callback(shutil.rmtree, root)
            requests.append((root, size))
        run_reference(requests)
        generator = generator_digest()
        report = {}
        proposals = {}
        for directory, size in requests:
            root = Path(directory)
            db = root / 'data/prompthub.db'
            verify_database(db, size)
            output = root / 'manifest.json'
            manifest = json.loads(output.read_bytes())
            output.unlink()
            manifest.update(
                reference=REFERENCE,
                generator=f'python migration/native/fixtures/generate.py --size {size}',
                generatorSha256=generator,
            )
            if args.propose:
                expected = proposals.setdefault(size, manifest)
            else:
                expected = json.loads((HERE / 'v1' / f'{size}.json').read_bytes())
            if manifest != expected:
                raise ValueError(f'{size}: logical data or action results differ from baseline')
            report.setdefault(size, []).append(manifest['snapshotSha256'])
            if args.size:
                marker = {key: manifest[key] for key in ('version', 'size', 'schema', 'seed', 'snapshotSha256')}
                with db.open('rb') as handle:
                    marker['databaseSha256'] = hashlib.file_digest(handle, 'sha256').hexdigest()
                (root / 'fixture.json').write_text(json.dumps(marker), encoding='utf-8')
                print(root)
                cleanup.pop_all()
                return
        print(json.dumps(proposals if args.propose else report))


if __name__ == '__main__':
    main()
