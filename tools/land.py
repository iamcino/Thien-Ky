#!/usr/bin/env python3
"""Owner's local squash landing; no merge, rewrite or force push."""
from pathlib import Path
import subprocess
import sys

def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()

def main():
    if git("branch", "--show-current") != "main":
        sys.exit("Run from local main after owner-authorized squash.")
    if git("status", "--porcelain"):
        sys.exit("Working tree is dirty.")
    if git("config", "user.name") != "Cino" or git("config", "user.email") != "duongtheson@proton.me":
        sys.exit("Wrong local identity.")
    head = git("rev-parse", "HEAD")
    line = git("ls-remote", "origin", "refs/heads/main")
    old = line.split()[0] if line else "0" * 40
    if line:
        subprocess.run(["git", "fetch", "origin", "main"], check=True)
        if git("rev-parse", "FETCH_HEAD") != old:
            sys.exit("Remote advanced; recheck before land.")
        subprocess.run(["git", "merge-base", "--is-ancestor", old, head], check=True)
    guard = Path(__file__).resolve().with_name("assert_main_authors.py")
    subprocess.run([sys.executable, str(guard), f"{old}..{head}"], check=True)
    subprocess.run(["git", "push", "origin", "HEAD:refs/heads/main"], check=True)
    if git("ls-remote", "origin", "refs/heads/main").split()[0] != head:
        sys.exit("Remote head differs after push.")
    print("Verified remote main:", head)

if __name__ == "__main__":
    main()
