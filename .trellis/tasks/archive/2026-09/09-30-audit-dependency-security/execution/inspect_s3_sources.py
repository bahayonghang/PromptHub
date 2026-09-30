"""Save selected published rusty-s3 source files without archive extraction."""

import io
import json
import pathlib
import tarfile
import urllib.request

root = pathlib.Path(__file__).parent / "registry"
for version in ["0.9.1", "0.10.0"]:
    url = f"https://static.crates.io/crates/rusty-s3/rusty-s3-{version}.crate"
    with urllib.request.urlopen(url, timeout=45) as response:
        data = response.read()
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        names = [member.name for member in archive.getmembers() if member.isfile()]
        (root / f"rusty-s3-{version}-files.json").write_text(
            json.dumps({"url": url, "files": names}, indent=2), encoding="utf-8"
        )
        for suffix in ["Cargo.toml", "CHANGELOG.md", "LICENSE", "src/lib.rs",
                       "src/actions/mod.rs", "src/actions/head_bucket.rs",
                       "src/actions/head_object.rs",
                       "src/actions/list_objects_v2.rs", "src/actions/get_object.rs",
                       "src/actions/put_object.rs", "src/actions/delete_object.rs",
                       "src/bucket.rs", "src/credentials/mod.rs"]:
            name = f"rusty-s3-{version}/{suffix}"
            if name in names:
                raw = archive.extractfile(name).read().decode()
                destination = root / (f"rusty-s3-{version}-" + suffix.replace("/", "-"))
                destination.write_text(raw, encoding="utf-8")
                if suffix == "CHANGELOG.md":
                    print(raw[:10000])
    print(f"saved source evidence for {version}")
