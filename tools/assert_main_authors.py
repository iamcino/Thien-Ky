#!/usr/bin/env python3
"""Full ancestry guard. 0 clean, 1 foreign identity, 2 bad usage/git error."""
import re
import subprocess
import sys

EMAILS = {
    "duongtheson@proton.me", "iamcino@yahoo.com", "dtson.us@gmail.com",
    "bmt.cino@gmail.com", "techlab.cino@gmail.com", "iamcino@live.com",
}
NOREPLY = "3177672+iamcino@users.noreply.github.com"
ALLOWED = {("Cino", email) for email in EMAILS | {NOREPLY}}
ALLOWED |= {("iamcino", "iamcino@yahoo.com"), ("iamcino", NOREPLY)}
WEB_FLOW = ("web-flow", "noreply@github.com")
ZERO = "0" * 40

def git(*args):
    return subprocess.run(["git", *args], check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE).stdout.decode("utf-8", errors="strict")

def commit(ref):
    if not re.fullmatch(r"(?:HEAD|[0-9a-fA-F]{7,40})", ref):
        raise ValueError(f"invalid commit endpoint: {ref!r}")
    return git("rev-parse", "--verify", "--end-of-options", ref + "^{commit}").strip()

def revisions(argv):
    if len(argv) == 2 and argv[0] == "--all-history":
        return commit(argv[1])
    if len(argv) == 1 and re.fullmatch(r"(?:HEAD|[0-9a-fA-F]{7,40})\.\.(?:HEAD|[0-9a-fA-F]{7,40})", argv[0]):
        start, end = argv[0].split("..")
        hi = commit(end)
        return hi if start == ZERO else commit(start) + ".." + hi
    raise ValueError("usage: assert_main_authors.py OLD..NEW | --all-history HEAD")

def main(argv):
    try:
        revs = revisions(argv)
        shas = git("rev-list", revs, "--").splitlines()
        violations = []
        for sha in shas:
            raw = git("show", "-s", "--format=%an%x00%ae%x00%cn%x00%ce", sha, "--")
            fields = raw.removesuffix("\n").split("\0")
            if len(fields) != 4:
                raise ValueError(f"malformed commit metadata {sha}")
            author = tuple(fields[:2])
            committer = tuple(fields[2:])
            if author not in ALLOWED or (committer not in ALLOWED and committer != WEB_FLOW):
                violations.append((sha, author, committer))
        if violations:
            for sha, author, committer in violations:
                print(f"rejected {sha}: author={author!r}, committer={committer!r}", file=sys.stderr)
            print(f"rejected: {len(violations)}/{len(shas)} commit(s)", file=sys.stderr)
            return 1
        print(f"clean: {len(shas)} commit(s), all owner-authored and approved committers")
        return 0
    except (ValueError, UnicodeError, OSError, subprocess.CalledProcessError) as exc:
        print(f"guard error: {exc}", file=sys.stderr)
        return 2

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
