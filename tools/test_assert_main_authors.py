"""Synthetic identity fixtures ONLY: not real branch commits."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

GUARD = Path(__file__).resolve().with_name("assert_main_authors.py")
OWNER = ("Cino", "duongtheson@proton.me")
EMAILS = ["duongtheson@proton.me", "iamcino@yahoo.com", "dtson.us@gmail.com",
          "bmt.cino@gmail.com", "techlab.cino@gmail.com", "iamcino@live.com"]
NOREPLY = "3177672+iamcino@users.noreply.github.com"

class GuardTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = self.temp.name
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", OWNER[0])
        self.git("config", "user.email", OWNER[1])
        self.tree = self.git("mktree", data="")
        self.root = self.make(OWNER)
        self.git("update-ref", "refs/heads/main", self.root)

    def git(self, *args, env=None, data=None):
        return subprocess.run(["git", *args], cwd=self.path, env=env, input=data,
                              capture_output=True, text=True, check=True).stdout.strip()

    def make(self, author, committer=OWNER, parents=()):
        env = os.environ.copy()
        for role, pair in [("AUTHOR", author), ("COMMITTER", committer)]:
            env["GIT_" + role + "_NAME"], env["GIT_" + role + "_EMAIL"] = pair
        args = [arg for parent in parents for arg in ("-p", parent)]
        return self.git("commit-tree", self.tree, *args, "-m", "synthetic fixture", env=env)

    def check(self, expected, *args, sha=None):
        result = subprocess.run([sys.executable, str(GUARD), *args], cwd=self.path,
                                capture_output=True, text=True, encoding="utf-8")
        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
        if sha:
            self.assertIn(sha, result.stderr)
        return result

    def test_six_owner_pairs(self):
        tip = self.root
        for email in EMAILS:
            tip = self.make(("Cino", email), ("Cino", email), (tip,))
        self.assertIn("6 commit(s)", self.check(0, f"{self.root}..{tip}").stdout)

    def test_web_squash_and_approved_aliases(self):
        tip = self.root
        for pair in [("iamcino", "iamcino@yahoo.com"), ("iamcino", NOREPLY), ("Cino", NOREPLY)]:
            tip = self.make(pair, ("web-flow", "noreply@github.com"), (tip,))
        self.check(0, f"{self.root}..{tip}")

    def test_reject_wrong_pairs_and_bot_committer(self):
        cases = [(("Stranger", OWNER[1]), OWNER), (("Cino", "third@example.com"), OWNER),
                 (("iamcino", OWNER[1]), OWNER), (("app/bot", "bot@example.com"), OWNER),
                 (("Cino", OWNER[1]), ("app/bot", "bot@example.com")),
                 (("Stranger", OWNER[1]), ("web-flow", "noreply@github.com"))]
        for author, committer in cases:
            with self.subTest(author=author, committer=committer):
                tip = self.make(author, committer, (self.root,))
                self.check(1, f"{self.root}..{tip}", sha=tip)

    def test_merge_ancestry(self):
        side = self.make(("Foreign", "other@example.com"), OWNER, (self.root,))
        main = self.make(OWNER, OWNER, (self.root,))
        merge = self.make(OWNER, OWNER, (main, side))
        self.check(1, f"{main}..{merge}", sha=side)

    def test_zero_range_bootstrap_and_empty(self):
        self.assertIn("1 commit(s)", self.check(0, f"{'0'*40}..{self.root}").stdout)
        self.assertIn("1 commit(s)", self.check(0, "--all-history", self.root).stdout)
        self.assertIn("0 commit(s)", self.check(0, f"{self.root}..{self.root}").stdout)
        bad = self.make(("Bad", "bad@example.com"), OWNER, (self.root,))
        self.check(1, f"{'0'*40}..{bad}", sha=bad)

    def test_invalid_ranges(self):
        for args in [(), ("--all",), ("HEAD...HEAD",), ("HEAD..bogus",),
                     ("f"*40 + "..HEAD",), ("HEAD..",), ("HEAD..HEAD", "extra")]:
            self.check(2, *args)

if __name__ == "__main__":
    unittest.main()
