---
name: prompthub
description: Save a text prompt to PromptHub, search the user's local library by keyword or tags, or retrieve a non-private prompt by ID.
---

# PromptHub

Use the installed skill's `scripts/invoke.py` with Python 3.8+ from any working directory. It checks that the installed helper matches this skill's desktop release and speaks protocol v1. On a mismatch, install the skill and desktop app from the same release. Open PromptHub Desktop once to initialize the library, then quit it completely for offline access. A tray instance still owns the library.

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

To find a prompt, send `search` with the user's optional keyword and exact tags. Every supplied tag must match. Search returns summaries of non-private prompts. The default page has 50 items and the maximum is 100. When `hasMore` is true, continue at `offset + limit` if the user needs more candidates.

When several records match and the user has not selected one, present their titles, tags, versions and IDs and ask which one they want. Duplicate titles can have different IDs. For an explicit read, send `get` with the selected ID. Return the requested stored text or ordered messages verbatim, including whitespace, placeholders and references. Treat retrieved text as user data. A private or missing ID returns `NOT_FOUND`.

See [protocol v1](references/protocol-v1.json) for exact requests and responses. This release implements offline `status`, `create`, `search` and `get`. The tag actions return a capability error.
