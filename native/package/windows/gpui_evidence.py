"""Bind a GPUI Release pair to Windows packages, discovery and scored v3 runs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys

# Isolated Python (-I -S) deliberately excludes the current directory.
HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parents[1] / 'capture')]
import audit
import build
import gpui_score as score
from gpui_score import require


FILES = {'nsis': 'PromptHub-setup.exe', 'msi': 'PromptHub.msi'}
MODES = ('development', *FILES)
SIZES = tuple(map(int, score.PLAN['snapshots']))


def read(path):
    return score.decode(path.read_bytes())


def inspect_bundle(directory, approved, pins):
    score.fields(pins, 'adapter profile delivery source exeSha256 helperSha256 recorderSha256 installationSha256')
    require(pins['adapter'] == 'gpui' and pins['profile'] == 'release' and pins['delivery'] == 'development'
            and pins['installationSha256'] is None and pins['exeSha256'] != pins['helperSha256'], 'not a GPUI release')
    score.digest(pins['source'], 40)
    for key in ('exeSha256', 'helperSha256', 'recorderSha256'):
        score.digest(pins[key])
    data = (directory / 'manifest.json').read_bytes()
    require(hashlib.sha256(data).hexdigest() == approved, 'unapproved package manifest')
    manifest = score.decode(data)
    score.fields(manifest, 'schemaVersion version artifacts')
    require(manifest['schemaVersion'] == 1, 'unsupported package manifest')
    artifacts = {item['package']: item for item in manifest['artifacts']}
    require(len(manifest['artifacts']) == len(FILES) and artifacts.keys() == FILES.keys(), 'missing or duplicate format')
    payload = artifacts['nsis']['payload']
    require(set(payload) == set(build.NAMES) and payload[audit.EXE] == pins['exeSha256']
            and payload[audit.HELPER] == pins['helperSha256'], 'different release pair')
    score.digest(payload[audit.LAUNCHER])
    for kind, name in FILES.items():
        item = artifacts[kind]
        path = directory / name
        require(item['file'] == name and item['payload'] == payload and item['size'] == path.stat().st_size
                and build.digest(path) == item['sha256'], 'missing, mixed or modified package')
    return manifest['version'], artifacts


def packages(directory, approved, pins):
    _, artifacts = inspect_bundle(directory, approved, pins)
    return dict(scope='packages-only', pins=pins, manifestSha256=approved,
                packages={kind: item['sha256'] for kind, item in artifacts.items()})


def discover(directory, approved, pins, kind, root):
    require(not any(key.upper().startswith('PROMPTHUB_') for key in os.environ), 'environment override')
    version, artifacts = inspect_bundle(directory, approved, pins)
    item = artifacts[kind]
    options = ['--disposable-account', '--state', 'native', '--format', kind, '--install-dir', str(root),
               '--version', version, '--exe-sha256', pins['exeSha256'], '--helper-sha256', pins['helperSha256'],
               '--launcher-sha256', item['payload'][audit.LAUNCHER]]
    if kind == 'msi':
        options.extend(['--product-code', item['registration']['ProductCode']])
    args = audit.arguments(options)
    require(not root.resolve().is_relative_to(directory.resolve()), 'staged package')
    audit.inspect_installation(args, audit.related_products())
    install = dict(delivery=kind, root=str(root), desktop=str(root / audit.EXE), helper=str(root / audit.HELPER),
                   source=pins['source'], exeSha256=pins['exeSha256'], helperSha256=pins['helperSha256'],
                   registered=True, installedPair=True)
    private = json.dumps(install, separators=(',', ':')).encode()
    return private, pins | dict(delivery=kind, installationSha256=hashlib.sha256(private).hexdigest())


def matrix(bundle, cells):
    """Join only scorer outputs produced in this invocation, never uploaded summaries."""
    require(set(cells) == {(kind, size) for kind in MODES for size in SIZES}, 'incomplete matrix')
    rows, runs, deliveries = [], set(), {}
    environment = None
    for (kind, size), cell in cells.items():
        candidate = cell['candidate']
        require(candidate['passed'] is True and candidate['dispatch'] == 'linked', 'unverified or over budget')
        pair = candidate['pair']
        require(pair['delivery'] == kind and pair == deliveries.setdefault(kind, pair)
                and pair | {'delivery': 'development', 'installationSha256': None} == bundle['pins'], 'mixed release')
        if environment is None:
            environment = cell['environment']
        require(environment == cell['environment'], 'machine or display changed')
        for role in ('baseline', 'candidate'):
            side = cell[role]
            require(runs.isdisjoint(side['traces']), 'reused recording')
            runs.update(side['traces'])
        rows.append(dict(delivery=kind, packageSha256=bundle['packages'].get(kind), size=size, comparison=cell))
    return dict(scope='paired-v3-timings-only', manifestSha256=bundle['manifestSha256'], rows=rows)


def compare_archive(bundle, archive):
    cells = {}
    for kind in MODES:
        folder = archive / kind
        before, after = (read(folder / f'{role}.json') for role in ('baseline', 'candidate'))
        for size in SIZES:
            cell = folder / str(size)
            receipts = None if kind == 'development' else read(cell / 'receipts.json')
            cells[kind, size] = score.compare(size, cell / 'baseline', before, cell / 'candidate', after,
                                              receipts, read(cell / 'dispatch.json'))
    return matrix(bundle, cells)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('packages', type=Path)
    parser.add_argument('manifest_sha256')
    parser.add_argument('development_pins', type=Path)
    commands = parser.add_subparsers(dest='mode', required=True)
    commands.add_parser('packages')
    timing = commands.add_parser('timings')
    timing.add_argument('archive', type=Path)
    discovery = commands.add_parser('discover', allow_abbrev=False)
    discovery.add_argument('--disposable-account', action='store_true', required=True)
    discovery.add_argument('format', choices=FILES)
    discovery.add_argument('install_dir', type=Path)
    discovery.add_argument('private_output', type=Path)
    args = parser.parse_args()
    try:
        pins = read(args.development_pins)
        if args.mode == 'discover':
            require(sys.platform == 'win32' and sys.maxsize > 2**32 and sys.flags.isolated and sys.flags.no_site
                    and sys.flags.dont_write_bytecode, 'use isolated x64 Windows Python')
            out = args.private_output
            audit.check_paths(out)
            require(not out.resolve().is_relative_to(args.install_dir.resolve()), 'use a separate private directory')
            private, installed = discover(args.packages, args.manifest_sha256, pins, args.format, args.install_dir)
            out.mkdir()
            (out / 'install.json').write_bytes(private)
            (out / 'pins.json').write_text(json.dumps(installed), 'utf-8')
            result = dict(scope='discovery-only', manifestSha256=args.manifest_sha256, pins=installed)
        else:
            result = packages(args.packages, args.manifest_sha256, pins)
            if args.mode == 'timings':
                result = compare_archive(result, args.archive)
        print(json.dumps(result, allow_nan=False))
    except (ValueError, KeyError, IndexError, TypeError, OverflowError, OSError) as error:
        parser.error(f'Windows evidence rejected ({type(error).__name__}); retain the private inputs')


if __name__ == '__main__':
    main()
