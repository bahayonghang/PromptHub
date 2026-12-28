// Windows-only development replay. No private key leaves the prepare process.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import {
  copyFileSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync,
  realpathSync, rmSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const prefix = 'prompthub-update-';
const temp = realpathSync(tmpdir());
const names = ['prompthub-native.exe', 'prompthub-helper.exe', 'invoke.py'];
const roles = ['desktop', 'helper', 'launcher'];
const hash = data => createHash('sha256').update(data).digest('hex');
const json = file => JSON.parse(readFileSync(file, 'utf8'));
const encode = value => Buffer.from(JSON.stringify(value));
const envFor = root => ({ ...process.env, PROMPTHUB_TEST_APP_DATA_ROOT: join(root, 'app') });

function run(command, args, options) {
  const child = spawnSync(command, args, { stdio: 'inherit', windowsHide: true, ...options });
  if (child.error) throw child.error;
  assert.equal(child.status, 0, `${command} failed (${child.status})`);
  return child.stdout;
}

function prepare(root) {
  const build = join(root, 'source');
  const vectors = join(root, 'vectors');
  mkdirSync(vectors);
  mkdirSync(join(root, 'app'));
  mkdirSync(join(root, 'feed'));
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const key = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('hex');
  const env = { ...envFor(root), PROMPTHUB_FIXTURE_ROOT: root, PROMPTHUB_FIXTURE_KEY: key };
  // Reuse only compiler artifacts. Never rewrite a manifest or launcher in the checkout.
  const nativeTarget = join(repo, 'native/target/update-replay');
  const helperTarget = join(repo, 'target/update-replay');
  const native = (...args) => run('rustup', ['run', '1.100.1', 'cargo', ...args], {
    cwd: join(build, 'native'), env: { ...env, CARGO_TARGET_DIR: nativeTarget },
  });
  for (const item of ['crates/core', 'crates/helper', 'native/src', 'native/assets',
    'native/Cargo.toml', 'native/build.rs', 'native/locales', 'native/rust-toolchain.toml']) {
    cpSync(join(repo, item), join(build, item), { recursive: true });
  }
  const current = readFileSync(join(build, 'native/Cargo.toml'), 'utf8').match(/^version = "(\d+\.\d+\.\d+)"/m)[1];
  const next = current.replace(/\d+$/, patch => String(Number(patch) + 1));
  const launcher = readFileSync(join(repo, 'skills/prompthub/scripts/invoke.py'), 'utf8');
  const marker = `HELPER_VERSION = "${current}"`;
  assert(launcher.includes(marker));
  function compile(version) {
    for (const path of ['Cargo.toml', 'Cargo.lock', 'native/Cargo.toml', 'native/Cargo.lock']) {
      const source = readFileSync(join(repo, path), 'utf8');
      const pattern = path.endsWith('.lock')
        ? /(^name = "prompthub(?:-core|-native|-helper)?"\r?\nversion = ")([^"\n]+)"/gm
        : /(^version = ")([^"\n]+)"/m;
      const edited = source.replace(pattern, (_, before, old) => {
        assert.equal(old, current);
        return `${before}${version}"`;
      });
      writeFileSync(join(build, path), edited);
    }
    // Both the full checkout and the standalone snapshot use the native-only
    // workspace. Reject new pins before running any build script.
    run('python', ['-I', '-B', '-c',
      "import runpy,sys; from pathlib import Path; runpy.run_path(sys.argv[1])['project_workspace'](Path(sys.argv[2]))",
      join(repo, 'migration/native/standalone.py'), build], { env: { ...env, CARGO_NET_OFFLINE: 'true' } });
    run('rustup', ['run', '1.90.0', 'cargo', 'build', '--release', '--locked', '--offline', '-q', '-p', 'prompthub-helper'], {
      cwd: build, env: { ...env, CARGO_TARGET_DIR: helperTarget },
    });
    native('build', '--release', '--locked', '--offline', '-q', '--features', 'update-fixture');
    return [readFileSync(join(nativeTarget, 'release', names[0])), readFileSync(join(helperTarget, 'release', names[1])),
      Buffer.from(launcher.replace(marker, `HELPER_VERSION = "${version}"`))];
  }
  function envelope(value, signer = privateKey) {
    const bytes = Buffer.isBuffer(value) ? value : encode(value);
    return Buffer.concat([sign(null, bytes, signer), bytes]);
  }
  function manifest(version, files) {
    const digest = createHash('sha256');
    const parts = files.map((file, i) => {
      digest.update(file);
      return { role: roles[i], version, size: file.length, sha256: hash(file) };
    });
    return { app: 'com.prompthub.desktop', version, channel: 'stable', os: 'windows', arch: 'x86_64',
      package: 'windows-x86_64-pair-v1', protocol: 1, size: files.reduce((n, b) => n + b.length, 0),
      sha256: digest.digest('hex'), parts };
  }
  function vector(name, header, bytes) {
    writeFileSync(join(vectors, `${name}.phs`), header);
    if (bytes) writeFileSync(join(vectors, `${name}.phu`), bytes);
  }
  // Build the candidate first, then return to the original version for the supervisor and test harness.
  const newFiles = compile(next);
  const oldFiles = compile(current);
  const initial = envelope(manifest(current, oldFiles));
  const id = hash(initial);
  const slot = join(root, id);
  mkdirSync(slot);
  names.forEach((name, i) => writeFileSync(join(slot, name), oldFiles[i]));
  writeFileSync(join(slot, 'release.phs'), initial);
  writeFileSync(join(root, 'current.json'), encode({ current: id, previous: null }));
  copyFileSync(join(nativeTarget, 'release/prompthub-start.exe'), join(root, 'prompthub-start.exe'));
  const valid = manifest(next, newFiles);
  const signed = envelope(valid);
  const archive = Buffer.concat(newFiles);
  vector('valid', signed, archive);
  vector('same', initial);
  vector('signature', envelope(valid, generateKeyPairSync('ed25519').privateKey));
  vector('malformed', envelope(Buffer.from('{')));
  vector('target', envelope({ ...valid, arch: 'aarch64' }));
  vector('untrusted-key', envelope({ ...valid, key }));
  vector('downgrade', envelope(manifest('0.0.1', oldFiles)));
  vector('interrupted', signed, archive.subarray(0, archive.length - 1));
  vector('swapped', signed, Buffer.concat([newFiles[1], newFiles[0], newFiles[2]]));
  archive[0] ^= 1;
  vector('tampered', signed, archive);
  for (const [i, name] of ['desktop', 'mixed', 'launcher'].entries()) {
    const mixed = newFiles.with(i, oldFiles[i]);
    vector(name, envelope(manifest(next, mixed)), Buffer.concat(mixed));
  }
  writeFileSync(join(root, 'feed/preview.phs'), envelope({ ...valid, channel: 'preview' }));
  native('test', '--release', '--locked', '--offline', '--features', 'update-fixture', '--lib',
    'update::activation::replay::disposable_windows_update', '--', '--ignored', '--exact', '--nocapture');
  assert.equal(json(join(root, 'current.json')).current, id);
  assert(existsSync(join(root, hash(signed), 'release.phs')), 'candidate did not pass the Rust replay');
  assert(!existsSync(join(root, 'request.json')), 'rollback did not finish');
  writeFileSync(join(root, 'replay.json'), encode({ current, next, old: id, nextId: hash(signed),
    desktop: [hash(oldFiles[0]), hash(newFiles[0])], helper: [hash(oldFiles[1]), hash(newFiles[1])] }));
  rmSync(build, { recursive: true });
}

function checkedRoot(raw) {
  assert(raw && !lstatSync(raw).isSymbolicLink());
  const root = realpathSync(raw);
  assert.equal(dirname(root), temp);
  assert(new RegExp(`^${prefix}[a-zA-Z0-9]{6}$`).test(basename(root)));
  assert.equal(readFileSync(join(root, '.replay'), 'utf8'), basename(root));
  assert(!lstatSync(join(root, 'app')).isSymbolicLink());
  return root;
}

function probe(root, mode) {
  assert(['online', 'offline'].includes(mode));
  const record = json(join(root, 'replay.json'));
  const state = json(join(root, 'current.json'));
  assert.equal(state.previous, null);
  assert([record.old, record.nextId].includes(state.current));
  const slot = join(root, state.current);
  const version = state.current === record.old ? record.current : record.next;
  const invoke = (action, input) => {
    const result = run('python', ['-I', '-B', join(slot, 'invoke.py')], { cwd: root,
      env: { ...envFor(root), PROMPTHUB_TEST_INSTALL_ROOT: slot }, timeout: 65000,
      stdio: 'pipe', input: encode({ protocolVersion: 1, action, input }) });
    const reply = JSON.parse(result);
    assert.equal(reply.ok, true);
    return reply.data;
  };
  const status = invoke('status', {});
  assert.equal(status.mode, mode);
  assert.equal(status.helperVersion, version);
  if (mode === 'online') assert.equal(json(join(root, 'owner.json')).version, version);
  const receipt = join(root, 'row.json');
  if (!existsSync(receipt)) {
    assert.equal(mode, 'online');
    assert.equal(version, record.current);
    // An uncertain write must not be retried by running the probe again.
    writeFileSync(join(root, 'create.attempted'), '', { flag: 'wx' });
    const created = invoke('create', { title: 'Restart probe', userPrompt: 'Synthetic release continuity' });
    writeFileSync(receipt, encode({ id: created.id }), { flag: 'wx' });
  }
  const row = invoke('get', json(receipt));
  assert(row.title === 'Restart probe' && row.userPrompt === 'Synthetic release continuity');
  console.log(`Launcher, helper ${version}, ${mode}, same-root read: passed`);
}

const [command, raw, mode] = process.argv.slice(2);
assert.equal(process.platform, 'win32');
assert.equal(process.arch, 'x64');
if (command === 'prepare') {
  const root = mkdtempSync(join(temp, prefix));
  assert(!root.startsWith(repo + '\\'));
  writeFileSync(join(root, '.replay'), basename(root));
  try {
    prepare(root);
    console.log(root);
  } catch (error) {
    console.error(`Disposable replay failed. Clean up only this tree: ${root}`);
    throw error;
  }
} else {
  const root = checkedRoot(raw);
  if (command === 'start') {
    run(join(root, 'prompthub-start.exe'), [], { cwd: root, env: envFor(root), windowsHide: false });
  } else if (command === 'probe') {
    probe(root, mode);
  } else if (command === 'select') {
    assert(['same', 'signature', 'malformed', 'target', 'downgrade', 'untrusted-key', 'interrupted',
      'swapped', 'tampered', 'mixed', 'launcher', 'desktop', 'valid'].includes(mode));
    const from = join(root, 'vectors', mode);
    const feed = join(root, 'feed');
    if (existsSync(`${from}.phu`)) {
      const header = JSON.parse(readFileSync(`${from}.phs`).subarray(64));
      assert.match(header.sha256, /^[0-9a-f]{64}$/);
      copyFileSync(`${from}.phu`, join(feed, `${header.sha256}.phu`));
    }
    copyFileSync(`${from}.phs`, join(feed, 'stable.phs'));
  } else if (command === 'clean') {
    if (existsSync(join(root, 'owner.json'))) {
      const { pid } = json(join(root, 'owner.json'));
      assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' }, 'exit the owner before cleanup');
    }
    rmSync(root, { recursive: true });
  } else {
    throw new Error('Use prepare, start <root>, probe <root> online|offline, select <root> <case> or clean <root>');
  }
}
