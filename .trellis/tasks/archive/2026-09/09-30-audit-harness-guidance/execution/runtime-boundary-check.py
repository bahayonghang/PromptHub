"""Compare task tests against the working runtime and an isolated HEAD runtime."""

from __future__ import annotations

import ast
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[4]
EVIDENCE = Path(__file__).resolve().parent
ADAPTER_EVIDENCE = ROOT / '.trellis/tasks/09-30-audit-harness-contracts/execution'
ADAPTER = '.trellis/scripts/common/cli_adapter.py'
TESTS = (
    '.trellis/scripts/tests/test_cli_adapter.py',
    '.trellis/scripts/tests/test_workflow_phase.py',
    '.trellis/scripts/tests/test_harness_contracts.py',
)
CHECKER = 'scripts/check-harness-contracts.py'


def git(*args: str) -> bytes:
    return subprocess.run(['git', *args], cwd=ROOT, check=True, capture_output=True).stdout


def digest(content: bytes) -> str:
    return hashlib.sha256(content).hexdigest()


def write_receipt(path: Path, content: bytes) -> None:
    if path.exists():
        raise RuntimeError(f'Refusing to replace existing receipt: {path}')
    path.write_bytes(content)


def task_adapter(head: str, current: str) -> str:
    for name in ('build_run_command', 'build_resume_command'):
        old_method = next(node for node in ast.walk(ast.parse(head))
                          if isinstance(node, ast.FunctionDef) and node.name == name)
        new_method = next(node for node in ast.walk(ast.parse(current))
                          if isinstance(node, ast.FunctionDef) and node.name == name)
        old_doc = ast.get_source_segment(head, old_method.body[0])
        new_doc = ast.get_source_segment(current, new_method.body[0])
        assert old_doc is not None and new_doc is not None and head.count(old_doc) == 1
        head = head.replace(old_doc, new_doc, 1)
    newline = chr(10)
    old_run = newline.join((
        '            cmd = ["grok", "-p", prompt]',
        '            if skip_permissions:',
        '                cmd.append("--yolo")',
    ))
    assert head.count(old_run) == 1
    head = head.replace(old_run, old_run.replace('--yolo', '--always-approve'), 1)
    old_comment = newline.join((
        '            # Headless single-prompt; sub-agents are the built-in',
        '            # coder/explore/plan agents dispatched in-session.',
    ))
    assert head.count(old_comment) == 1
    head = head.replace(old_comment,
                        '            # Ask When Needed still prompts for risky actions and plans.', 1)
    assert 'return ["grok", "--resume", session_id]' in head
    assert '"dsh"' not in head
    return head


def run_suite(root: Path, phase: str, boundary: str) -> dict:
    command = [sys.executable, '-B', '-X', 'utf8', '-m', 'unittest', 'discover',
               '-s', '.trellis/scripts/tests', '-p', 'test_*.py']
    result = subprocess.run(command, cwd=root, capture_output=True, text=True,
                            encoding='utf-8', errors='replace', check=False)
    output = result.stdout + result.stderr
    receipt = EVIDENCE / f'delivery-{phase}-{boundary}.txt'
    write_receipt(receipt, (output + chr(10) + f'Exit code: {result.returncode}' + chr(10)).encode())
    count = re.search(r'Ran ([0-9]+) tests?', output)
    failures = re.search(r'failures=([0-9]+)', output)
    errors = re.search(r'errors=([0-9]+)', output)
    return {
        'boundary': boundary, 'exit_code': result.returncode,
        'methods': int(count.group(1)) if count else None,
        'failure_entries': int(failures.group(1)) if failures else 0,
        'error_entries': int(errors.group(1)) if errors else 0,
        'receipt': receipt.name,
    }


def main() -> None:
    phase = sys.argv[1]
    assert phase in ('before', 'after')
    head_revision = git('rev-parse', 'HEAD').decode().strip()
    head_adapter = git('show', f'HEAD:{ADAPTER}').decode('utf-8')
    current_adapter = (ROOT / ADAPTER).read_text(encoding='utf-8')
    isolated_adapter = task_adapter(head_adapter, current_adapter).encode('utf-8')
    adapter_receipt = ADAPTER_EVIDENCE / 'delivery-task-only-cli-adapter.py'
    if adapter_receipt.exists():
        assert adapter_receipt.read_bytes() == isolated_adapter
    else:
        write_receipt(adapter_receipt, isolated_adapter)
    files = git('ls-tree', '-r', '--name-only', 'HEAD', '.trellis/scripts',
                '.trellis/workflow.md', '.trellis/config.yaml', '.trellis/.version').decode().splitlines()
    overlay_hashes = {path: digest((ROOT / path).read_bytes()) for path in (*TESTS, CHECKER)}
    metadata = {
        'phase': phase, 'head_revision': head_revision, 'python': sys.version,
        'head_runtime_version': git('show', 'HEAD:.trellis/.version').decode().strip(),
        'current_runtime_version': (ROOT / '.trellis/.version').read_text().strip(),
        'task_only_adapter_sha256': digest(isolated_adapter),
        'current_adapter_sha256': digest((ROOT / ADAPTER).read_bytes()),
        'head_workflow_sha256': digest(git('show', 'HEAD:.trellis/workflow.md')),
        'current_workflow_sha256': digest((ROOT / '.trellis/workflow.md').read_bytes()),
        'overlay_sha256': overlay_hashes,
    }
    with tempfile.TemporaryDirectory(prefix='prompthub-harness-delivery-') as directory:
        isolated = Path(directory)
        for path in files:
            destination = isolated / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(git('show', f'HEAD:{path}'))
        (isolated / ADAPTER).write_bytes(isolated_adapter)
        for path in (*TESTS, CHECKER):
            destination = isolated / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes((ROOT / path).read_bytes())
        results = [run_suite(ROOT, phase, 'current-runtime'),
                   run_suite(isolated, phase, 'head-runtime')]
    metadata['results'] = results
    for path, expected in overlay_hashes.items():
        assert digest((ROOT / path).read_bytes()) == expected, f'Concurrent edit: {path}'
    assert digest((ROOT / ADAPTER).read_bytes()) == metadata['current_adapter_sha256']
    assert digest((ROOT / '.trellis/workflow.md').read_bytes()) == metadata['current_workflow_sha256']
    write_receipt(EVIDENCE / f'delivery-{phase}-metadata.json',
                  (json.dumps(metadata, indent=2) + chr(10)).encode())
    print(json.dumps(metadata, indent=2))
    if phase == 'after' and any(result['exit_code'] != 0 for result in results):
        raise SystemExit(1)


if __name__ == '__main__':
    main()
