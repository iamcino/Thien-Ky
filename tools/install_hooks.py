#!/usr/bin/env python3
import subprocess
import sys

def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()

if git("config", "user.name") != "Cino" or git("config", "user.email") != "duongtheson@proton.me":
    sys.exit("Set the repository's normal Cino identity first; no commit overrides.")
subprocess.run(["git", "config", "core.hooksPath", ".githooks"], check=True)
print("Installed .githooks; identity read-back: Cino <duongtheson@proton.me>")
