#!/usr/bin/env python3
"""Package the actual built foundation CLI, no product release claim."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
if subprocess.check_output(["git", "status", "--porcelain"], text=True).strip():
    raise SystemExit("Refuse to package dirty source")
binary = Path("target/release/thien-ky" + (".exe" if os.name == "nt" else ""))
output = subprocess.check_output([str(binary.resolve()), "capabilities"], text=True, encoding="utf-8").strip()
if "engine=false" not in output:
    raise SystemExit("Unexpected foundation CLI")
dist = Path("artifacts/foundation")
dist.mkdir(parents=True, exist_ok=False)
shutil.copy2(binary, dist / binary.name)
sha = hashlib.sha256((dist / binary.name).read_bytes()).hexdigest()
(dist / "build.json").write_text(json.dumps({
    "head": head, "binary": binary.name, "sha256": sha,
    "bytes": binary.stat().st_size, "scope": "foundation CLI only; not a playable engine",
    "capabilities": output
}, indent=2) + "\n", encoding="utf-8")
print("Packaged", binary.name, sha, head)
