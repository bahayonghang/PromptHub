"""Exercise both real host startup adapters and the shipped launcher, without windows."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
import os
from pathlib import Path
from queue import Queue
import shutil
import subprocess
import sys
import tempfile
from threading import Thread
import tomllib

ROOT = Path(__file__).resolve().parents[2]
VERSION = tomllib.loads((ROOT / 'Cargo.toml').read_text(encoding='utf-8'))['workspace']['package']['version']
APP = 'com.prompthub.desktop'


class Host:
    def __init__(self, stack, binary, test, cwd, base):
        env = os.environ.copy()
        if base is None:
            env.pop('PROMPTHUB_TEST_APP_DATA_ROOT', None)
        else:
            env['PROMPTHUB_TEST_APP_DATA_ROOT'] = str(base)
        self.process = subprocess.Popen(
            [binary, '--exact', test, '--ignored', '--nocapture'], cwd=cwd, env=env,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding='utf-8',
        )
        stack.callback(self.close)
        self.lines = Queue()
        Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.process.stdout:
            if 'PH_TEST ' in line:
                self.lines.put(line.split('PH_TEST ', 1)[1].strip())
        self.lines.put('unexpected exit')

    def send(self, command):
        self.process.stdin.write(command + '\n')
        self.process.stdin.flush()

    def expect(self, expected):
        if self.lines.get(timeout=30) != expected:
            raise AssertionError(f'Host did not report {expected}')

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait(timeout=10)
        self.process.stdin.close()
        self.process.stdout.close()

    def finish(self):
        if self.process.wait(timeout=10) != 0:
            raise AssertionError('Host failed to exit cleanly')

    def stop(self, check_released=None):
        self.send('stop')
        self.expect('released')
        if check_released:
            check_released()
        self.send('exit')
        self.finish()


def main(args):
    with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
        stage = Path(directory).resolve()
        if stage.is_relative_to(ROOT):
            raise ValueError('Use a temporary directory outside the checkout')
        cwd = stage / 'unrelated working directory'
        cwd.mkdir()
        install = stage / 'PromptHub'
        install.mkdir()
        shutil.copy2(args.desktop, install / args.desktop.name)
        shutil.copy2(args.helper, install / ('prompthub-helper.exe' if os.name == 'nt' else 'prompthub-helper'))
        skill = stage / 'skills' / 'prompthub'
        shutil.copytree(ROOT / 'skills/prompthub', skill)
        launcher = skill / 'scripts/invoke.py'
        mismatch = stage / 'other-release.py'
        source = launcher.read_text(encoding='utf-8')
        mismatch.write_text(source.replace(f'HELPER_VERSION = "{VERSION}"', 'HELPER_VERSION = "0.0.0"'), encoding='utf-8')
        samples = json.loads((skill / 'references/protocol-v1.json').read_text(encoding='utf-8'))['actions']
        base = stage / 'application'
        base.mkdir()

        def invoke(action, payload=None, code=0, script=launcher):
            wire = {'protocolVersion': 1, 'action': action, 'input': payload or {}}
            result = subprocess.run(
                [sys.executable, '-B', script], cwd=cwd, capture_output=True, timeout=65,
                env=dict(os.environ, PROMPTHUB_TEST_INSTALL_ROOT=str(install), PROMPTHUB_TEST_APP_DATA_ROOT=str(base)),
                input=json.dumps(wire).encode(),
            )
            if result.returncode != code or result.stderr:
                raise AssertionError(f'{action} exited {result.returncode}, expected {code}')
            reply = json.loads(result.stdout)
            assert reply['ok'] == (code == 0)
            return reply['data' if code == 0 else 'error']

        def examples(mode):
            created = None
            for case in samples:
                request = case['request']
                action = request['action']
                payload = request['input'].copy()
                if 'id' in payload:
                    payload['id'] = created
                data = invoke(action, payload)
                expected = case['response']['data']
                if action == 'status':
                    expected = dict(expected, mode=mode, helperVersion=VERSION)
                elif action == 'create':
                    created = data['id']
                    assert created
                if created:
                    expected = json.loads(json.dumps(expected).replace(samples[1]['response']['data']['id'], created))
                assert data == expected, f'Example failed: {mode} {action}'
            return created

        def host(kind, root):
            if kind == 'legacy':
                return Host(stack, args.legacy_test, 'tests::desktop_probe', cwd, root)
            test = 'existing_library_probe' if kind == 'live' else 'desktop_probe'
            return Host(stack, args.native_test, test, cwd, root)

        def start(kind, root=None):
            instance = host(kind, root or base)
            instance.expect('waiting')
            instance.send('start')
            instance.expect('owner')
            return instance

        for root in (None, base):
            identities = []
            for kind in ('legacy', 'native'):
                instance = host(kind, root)
                instance.expect('waiting')
                instance.send('identity')
                identities.append(json.loads(instance.lines.get(timeout=10)))
                instance.finish()
            assert identities[0] == identities[1]
            app, version, path = identities[0]
            assert (app, version) == (APP, VERSION)
            assert Path(path).is_absolute()
            if root is None:
                assert Path(path).name == APP
            else:
                assert Path(path).samefile(root)

        assert invoke('status', code=1)['code'] == 'VALIDATION'
        assert not (base / 'data').exists()
        seed = stage / 'seed'
        seed.mkdir()
        start('legacy', seed).stop()
        selected = seed / 'data'
        pointer = base / 'data/data-path.json'
        pointer.parent.mkdir()
        pointer.write_text(json.dumps({'dataPath': str(selected), 'updatedAt': '2026-01-01T00:00:00Z'}), encoding='utf-8')

        def reject_mismatch():
            before = invoke('search')
            error = invoke('create', samples[1]['request']['input'], 1, mismatch)
            assert error['details']['reason'] == 'versionMismatch'
            assert invoke('search') == before

        def contend(owner, kind):
            other = host(kind, base / 'data' / '..')
            other.expect('waiting')
            other.send('start')
            other.expect('activated')
            other.finish()
            owner.send('activation')
            owner.expect('activated')
            owner.send('activation')
            owner.expect('quiet')

        native = start('live')
        reject_mismatch()
        created = examples('online')
        native.send('private')
        private = native.lines.get(timeout=45)
        assert private.startswith('private:')
        hidden = private.removeprefix('private:')

        def check_visibility():
            for keyword, expected in [('Writing', [created]), ('Synthetic', []), ('fixture', [])]:
                hits = invoke('search', {'keyword': keyword})
                assert hits['total'] == len(expected)
                assert [row['id'] for row in hits['items']] == expected
            page = invoke('search', {'limit': 1})
            assert page['total'] == 1 and not page['hasMore']
            assert [row['id'] for row in page['items']] == [created]
            assert invoke('search', {'limit': 1, 'offset': 1})['items'] == []
            for action, fields in [('get', {}), ('tags.add', {'tags': ['a']}),
                                   ('tags.set', {'tags': [], 'expectedVersion': 1})]:
                absent = invoke(action, dict(fields, id='absent'), 1)
                assert absent['code'] == 'NOT_FOUND'
                assert invoke(action, dict(fields, id=hidden), 1) == absent

        # Exercise the desktop and the shipped helper on the same live owner.
        # An unlocked desktop must not confer authority on a helper request.
        for command, locked in [('browse', False), ('lock', True), ('unlock', False)]:
            native.send(command)
            native.expect(f'visible:{created}:{hidden}:{str(locked).lower()}')
            assert invoke('status')['mode'] == 'online'
            check_visibility()
        native.send('activation')
        native.expect('quiet')
        contend(native, 'legacy')
        def append(tag):
            return invoke('tags.add', {'id': created, 'tags': [tag]})

        with ThreadPoolExecutor(2) as pool:
            receipts = list(pool.map(append, ['first', 'second']))
        assert sorted(x['currentVersion'] for x in receipts) == [4, 5]
        current = invoke('get', {'id': created})
        assert sorted(current['tags']) == ['first', 'second']
        update = {'id': created, 'tags': current['tags'], 'expectedVersion': 5}
        assert invoke('tags.set', update)['currentVersion'] == 5
        assert invoke('tags.set', dict(update, expectedVersion=4), 1)['code'] == 'CONFLICT'
        native.send('pending')
        native.expect('pending')
        assert invoke('tags.add', {'id': created, 'tags': ['denied']}, 1)['code'] == 'CONFLICT'
        assert invoke('get', {'id': created}) == current
        native.send('disconnect')
        native.expect('disconnected')
        assert invoke('create', samples[1]['request']['input'], 1)['details']['reason'] == 'desktopUnavailable'

        def check_released():
            assert invoke('status')['mode'] == 'offline'
            assert invoke('get', {'id': created}) == current
            check_visibility()

        native.stop(check_released)
        reject_mismatch()
        legacy = start('legacy')
        contend(legacy, 'live')
        assert invoke('get', {'id': created}) == current
        assert invoke('tags.add', {'id': created, 'tags': ['legacy']})['currentVersion'] == 6
        legacy.close()
        recovered = start('live')
        recovered.send('browse')
        recovered.expect(f'visible:{created}:{hidden}:true')
        check_visibility()
        assert invoke('get', {'id': created})['currentVersion'] == 6

        # Hold an admitted editor draft across an actual helper commit.
        def begin_edit(version):
            recovered.send('edit')
            recovered.send(created)
            recovered.expect(f'draft:{version}')

        begin_edit(6)
        assert append('while-editing')['currentVersion'] == 7
        recovered.send('save')
        recovered.expect('saved:8')
        merged = invoke('get', {'id': created})
        assert merged['userPrompt'] == current['userPrompt'] + ' edited'
        assert sorted(merged['tags']) == ['first', 'legacy', 'second', 'while-editing']
        assert merged['currentVersion'] == 8

        for attempt, receipt in [('unchanged', 'saved:8'), ('invalid', 'rejected')]:
            begin_edit(8)
            recovered.send(attempt)
            recovered.expect(receipt)
            assert invoke('get', {'id': created}) == merged

        # Release both saves without depending on which writer reaches SQLite first.
        begin_edit(8)
        with ThreadPoolExecutor(1) as pool:
            adding = pool.submit(append, 'during-save')
            recovered.send('save')
            saved = recovered.lines.get(timeout=30)
            version = adding.result()['currentVersion']
        assert (version, saved) in [(9, 'saved:10'), (10, 'saved:9')]
        final = invoke('get', {'id': created})
        assert final['currentVersion'] == 10
        assert final['userPrompt'] == merged['userPrompt'] + ' edited'
        assert final['tags'] == merged['tags'] + ['during-save']

        replace = {'id': created, 'tags': ['replacement'], 'expectedVersion': 8}
        assert invoke('tags.set', replace, 1)['code'] == 'CONFLICT'
        assert invoke('get', {'id': created}) == final
        replace['expectedVersion'] = 10
        assert invoke('tags.set', replace)['currentVersion'] == 11
        expected = dict(final, tags=['replacement'], currentVersion=11)
        assert invoke('get', {'id': created}) == expected
        recovered.stop()
        legacy = start('legacy')
        assert invoke('get', {'id': created}) == expected
        legacy.stop()
        assert not (base / 'data/prompthub.db').exists()

        # Repeat both orders without a redirect, using the same helper and app root.
        base = stage / 'default'
        base.mkdir()
        legacy = start('legacy')
        first = invoke('create', samples[1]['request']['input'])
        contend(legacy, 'live')
        legacy.stop()
        for _ in range(2):
            live = start('live')
            assert invoke('status')['mode'] == 'online'
            assert invoke('get', {'id': first['id']})['id'] == first['id']
            contend(live, 'legacy')
            live.stop()
        assert not (base / 'data/data-path.json').exists()
        assert invoke('status')['mode'] == 'offline'

        # Use a fresh library so published counts and offsets remain exact.
        base = stage / 'simultaneous'
        base.mkdir()
        hosts = [host(kind, base) for kind in ('legacy', 'native')]
        for instance in hosts:
            instance.expect('waiting')
        for instance in hosts:
            instance.send('start')
        outcomes = [instance.lines.get(timeout=15) for instance in hosts]
        assert sorted(outcomes) == ['activated', 'owner']
        hosts[outcomes.index('activated')].finish()
        winner = hosts[outcomes.index('owner')]
        winner.send('activation')
        winner.expect('activated')
        winner.stop()
        examples('offline')
        print(f'{APP} {VERSION}: paired ownership, activation and six online/offline launcher examples passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('desktop', 'helper', 'legacy-test', 'native-test'):
        parser.add_argument('--' + name, type=Path, required=True)
    main(parser.parse_args())
