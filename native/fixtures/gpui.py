"""Create a new synthetic GPUI v3 app root. Never open an operator-supplied database."""

import argparse
from contextlib import closing, contextmanager, ExitStack
import hashlib
import json
from pathlib import Path
import re
import shutil
import sqlite3
import tempfile


STORAGE = Path(__file__).resolve().parents[2] / 'crates/core/src/storage'
PLAN = json.loads((Path(__file__).resolve().parents[1] / 'capture/gpui-v3.json').read_bytes())
STEPS = PLAN['querySteps']
SIZES = tuple(map(int, PLAN['snapshots']))
SEED = 1735689600000


def schema():
    # Use the product's fresh-database DDL and exact sync programs, never a
    # hand-maintained subset of the schema. Reject a changed source contract.
    core = (STORAGE / 'mod.rs').read_text('utf-8')
    fts = (STORAGE / 'fts.rs').read_text('utf-8')
    if 'pub const CURRENT_SCHEMA_VERSION: u32 = 10;' not in core:
        raise ValueError('expected schema v10')
    tables, = re.findall(r'const SCHEMA_SQL: &str = r#"(.*?)"#;', core, re.S)
    mirror, = re.findall(r'const FTS_SETUP: &str = r#"(.*?)"#;', fts, re.S)
    triggers, = re.findall(r'const SYNC_TRIGGERS: .*? = \[(.*?)\n\];', fts, re.S)
    insert, delete, update = re.findall(r'r#"(.*?)"#', triggers, re.S)
    return '\n'.join((tables, mirror, insert + ';', delete + ';', update + ';', 'PRAGMA user_version=10;'))


def populate(db, size):
    db.executescript('PRAGMA foreign_keys=ON;\n' + schema())
    with db:
        db.executemany('''INSERT INTO prompts(id,title,user_prompt,is_favorite,current_version,created_at,updated_at)
                          VALUES(?,?, 'Synthetic', ?, 1, ?, ?)''',
                       ((f'PH{i:05}', f'PH{i:05} ' + ('a ab' if i % STEPS['ab'] == 0 else 'a' if i % STEPS['a'] == 0 else 'x'),
                         i % STEPS['favorites'] == 0, SEED - i, SEED - i) for i in range(size, 0, -1)))
        db.execute('''INSERT INTO prompt_versions(id,prompt_id,title,user_prompt,is_favorite,version,source_action,created_at)
                      SELECT id||':1',id,title,user_prompt,is_favorite,1,'create',created_at FROM prompts''')


def verify(db, size):
    if (db.execute('PRAGMA integrity_check').fetchall() != [('ok',)] or db.execute('PRAGMA foreign_key_check').fetchone()
            or db.execute('PRAGMA user_version').fetchone() != (10,)
            or db.execute('SELECT count(*) FROM prompt_versions').fetchone() != (size,)):
        raise ValueError('invalid synthetic snapshot')
    results = {}
    for key, step in STEPS.items():
        source, args = 'prompts', ()
        if key == 'favorites':
            source += ' WHERE is_favorite=1'
        elif key != 'all':
            source += ' JOIN prompts_fts ON prompts.rowid=prompts_fts.rowid WHERE prompts_fts MATCH ?'
            args = (key,)
        total = db.execute('SELECT count(*) FROM ' + source, args).fetchone()[0]
        ids = [row[0] for row in db.execute('SELECT prompts.id FROM ' + source +
                                           ' ORDER BY updated_at DESC,id LIMIT 50', args)]
        if total != (size // step if step else 0) or ids != [f'PH{i * step:05}' for i in range(1, min(50, total) + 1)]:
            raise ValueError('synthetic query mismatch')
        results[key] = dict(total=total, ids=ids)
    digest = hashlib.sha256(b'gpui-v3:10\n')
    for table in ('prompts', 'prompt_versions'):
        for row in db.execute(f'SELECT * FROM {table} ORDER BY id'):
            digest.update(json.dumps(row, separators=(',', ':')).encode() + b'\n')
    if digest.hexdigest() != PLAN['snapshots'][str(size)]:
        raise ValueError('synthetic snapshot mismatch')
    return dict(version=3, schema=10, seed=SEED, size=size, snapshotSha256=digest.hexdigest(), results=results)


@contextmanager
def fixture(size, *, retain=False):
    if size not in SIZES:
        raise ValueError('unsupported size')
    temp = Path(tempfile.gettempdir()).resolve()
    if any((p / '.git').exists() for p in (temp, *temp.parents)):
        raise ValueError('system temp must be outside a checkout')
    with ExitStack() as cleanup:
        root = Path(tempfile.mkdtemp(prefix='prompthub-gpui-v3-', dir=temp))
        cleanup.callback(shutil.rmtree, root)
        path = root / 'data/prompthub.db'
        path.parent.mkdir()
        with closing(sqlite3.connect(path)) as db:
            populate(db, size)
        with closing(sqlite3.connect(path.as_uri() + '?immutable=1', uri=True)) as db:
            marker = verify(db, size)
        with path.open('rb') as file:
            marker['databaseSha256'] = hashlib.file_digest(file, 'sha256').hexdigest()
        (root / 'fixture.json').write_bytes(json.dumps(marker, separators=(',', ':')).encode())
        yield root
        if retain:
            cleanup.pop_all()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--size', type=int, choices=SIZES, required=True)
    with fixture(parser.parse_args().size, retain=True) as fresh:
        print(fresh)
