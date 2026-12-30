#!/usr/bin/env python3
"""Git pre-push input: validate each exact branch update, all ancestry."""
from pathlib import Path
import subprocess
import sys

guard = Path(__file__).resolve().with_name("assert_main_authors.py")
zero = "0" * 40

def main():
    for line in sys.stdin:
        fields = line.split()
        if len(fields) != 4:
            print("invalid pre-push record", file=sys.stderr)
            return 2
        _, local, remote_ref, old = fields
        if not remote_ref.startswith("refs/heads/"):
            continue
        if local == zero:
            if remote_ref == "refs/heads/main":
                print("main deletion denied", file=sys.stderr)
                return 1
            continue
        code = subprocess.run([sys.executable, str(guard), f"{old}..{local}"]).returncode
        if code:
            return code
    return 0

if __name__ == "__main__":
    sys.exit(main())
