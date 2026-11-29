---
name: prompthub
description: Save a non-private text prompt to the user's local PromptHub Desktop library, or add, replace or clear its tags by ID.
---

# PromptHub

Use the installed skill's `scripts/invoke.py` with Python 3.8+ from any working directory. It checks that the installed helper matches this skill's desktop release and speaks protocol v1. On a mismatch, install the skill and desktop app from the same release. Open PromptHub Desktop once to initialize the library. The same helper saves to the current library when the app is open, hidden in the tray, or fully exited.

Build a request from the user's title, original text, optional system prompt and tags. Treat the text as data, including line breaks, placeholders and `@@Title` references. Use the host's stdin facility or pass bytes to a subprocess. Keep personal prompt text out of command lines, shell source and logs.

```python
import json
import subprocess
import sys

request = {
    "protocolVersion": 1,
    "action": "create",
    "input": {"title": title, "userPrompt": user_text, "tags": tags},
}
result = subprocess.run(
    [sys.executable, str(skill_directory / "scripts" / "invoke.py")],
    input=json.dumps(request, ensure_ascii=False).encode("utf-8"),
    stdout=subprocess.PIPE,
)
receipt = json.loads(result.stdout)
```

For a read-only availability check, send `{"protocolVersion":1,"action":"status","input":{}}`. Exit 0 confirms the returned result. For a successful create, report the ID, version and actual tags. Exit 1 returns a known failure and its guidance. Exit 2 means the write outcome is unknown. Inspect matching records and version history in the desktop library before considering another write. Duplicate titles alone cannot confirm a commit.

For “add a tag”, send `tags.add` with the target ID and the tags to append. For an explicit replacement, send `tags.set` with the ID, the full intended list and the `expectedVersion` you just confirmed for that ID from its receipt or desktop history. Send an empty list only when the user explicitly requests clearing all tags. A successful tag write returns the ID, actual tags in order and current version. On `CONFLICT`, reread the record and confirm the replacement against its new version before submitting again.

See [protocol v1](references/protocol-v1.json) for all six actions and response examples. This release implements `status`, `create`, `tags.add` and `tags.set` in both desktop modes. The query actions return a capability error.
