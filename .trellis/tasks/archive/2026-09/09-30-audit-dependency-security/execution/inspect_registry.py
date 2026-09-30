"""Save public registry evidence for the reviewed dependency candidates."""

import concurrent.futures
import datetime
import json
import pathlib
import urllib.parse
import urllib.request

OUTPUT = pathlib.Path(__file__).parent / "registry"
OUTPUT.mkdir(exist_ok=True)
NPM = {
    "vitest": "4.1.11",
    "@vitest/mocker": "4.1.11",
    "baseline-browser-mapping": "2.11.0",
    "browserslist": "4.28.7",
    "nanoid": "3.3.18",
    "postcss": "8.5.23",
    "postcss-selector-parser": "6.1.3",
}
CRATES = {
    "rustls": "0.23.45",
    "quinn-proto": "0.11.15",
    "anyhow": "1.0.103",
    "event-listener": "5.4.2",
    "memmap2": "0.9.11",
    "chacha20": "0.10.1",
    "quick-xml": "0.41.0",
    "tauri-winrt-notification": None,
    "notify-rust": None,
    "plist": None,
    "rusty-s3": None,
    "fontdb": None,
    "proc-macro-error": None,
    "glib": None,
    "urlpattern": None,
}


def inspect(job):
    ecosystem, name, candidate = job
    if ecosystem == "npm":
        url = "https://registry.npmjs.org/" + urllib.parse.quote(name, safe="")
    else:
        path = name[:2] + "/" + name[2:4] + "/" + name
        url = "https://index.crates.io/" + path
    request = urllib.request.Request(url, headers={"User-Agent": "PromptHub-dependency-audit/1.0"})
    try:
        with urllib.request.urlopen(request, timeout=45) as response:
            raw = response.read().decode("utf-8")
        filename = ecosystem + "-" + name.replace("/", "-").replace("@", "") + ".json"
        (OUTPUT / filename).write_text(raw, encoding="utf-8")
        if ecosystem == "npm":
            data = json.loads(raw)
            selected = data["versions"].get(candidate)
            result = {
                "candidate": selected and {key: selected.get(key) for key in
                    ("version", "engines", "dependencies", "peerDependencies")},
                "latest": data["dist-tags"].get("latest"),
                "recent_stable": [v for v in data["versions"] if "-" not in v][-8:],
            }
        else:
            versions = [json.loads(line) for line in raw.splitlines() if line]
            stable = [v for v in versions if "-" not in v["vers"] and not v.get("yanked")]
            selected = next((v for v in versions if v["vers"] == candidate), None)
            result = {"candidate": selected, "recent_stable": stable[-4:]}
        return {"ecosystem": ecosystem, "name": name, "url": url, **result}
    except Exception as error:
        return {"ecosystem": ecosystem, "name": name, "url": url, "error": str(error)}


jobs = [("npm", name, version) for name, version in NPM.items()]
jobs += [("cargo", name, version) for name, version in CRATES.items()]
with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
    results = list(pool.map(inspect, jobs))
summary = {"retrieved_at": datetime.datetime.now(datetime.timezone.utc).isoformat(), "packages": results}
(OUTPUT / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
for package in results:
    if package["ecosystem"] == "cargo" and "error" not in package:
        for item in [package.get("candidate"), *package["recent_stable"]]:
            if item:
                item["deps"] = [d for d in item["deps"] if d["kind"] != "dev"]
    print(json.dumps(package))
