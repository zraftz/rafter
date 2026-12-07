#!/usr/bin/env python3
"""Test release pair selection against real Git tags."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
SELECTOR = REPO / "scripts/select-rolling-pair.py"


class ReleasePairTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="rafter-release-tags-")
        self.addCleanup(directory.cleanup)
        self.repo = Path(directory.name) / "repo"
        subprocess.run(
            ["git", "clone", "--quiet", "--shared", "--no-tags", REPO, self.repo],
            check=True,
        )
        # Use existing ancestors so the fixtures do not depend on Git signing
        # configuration or write new commits.
        self.seed, self.first, self.second, self.third, self.candidate, self.later = (
            self.git("rev-parse", revision)
            for revision in ("53f472c", "874846e", "395831a", "e854958", "460c391", "a31a61f")
        )

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def tag(self, name, revision):
        self.git("update-ref", f"refs/tags/{name}", revision)

    def select(self, candidate, *, baseline="", tag=""):
        return subprocess.run(
            [sys.executable, SELECTOR, "--candidate", candidate, "--baseline", baseline, "--tag", tag],
            cwd=self.repo,
            capture_output=True,
            text=True,
        )

    def assert_pair(self, result, baseline, candidate):
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(), [f"baseline={baseline}", f"candidate={candidate}"])

    def assert_refused(self, result, reason):
        self.assertEqual(result.returncode, 1)
        self.assertIn(reason, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_initial_seed_and_explicit_full_sha(self):
        self.assert_pair(self.select(self.candidate), self.seed, self.candidate)
        self.assert_pair(self.select(self.candidate, baseline=self.first), self.first, self.candidate)
        self.assert_refused(self.select(self.candidate, baseline=self.seed[:7]), "full lowercase Git SHA")
        self.assert_refused(self.select(self.candidate[:7]), "full lowercase Git SHA")
        self.assert_refused(self.select(self.candidate, baseline=self.candidate), "same commit")
        self.assert_refused(self.select(self.candidate, baseline=self.later), "not an ancestor")

    def test_annotated_prerelease_ordering_and_alias(self):
        self.tag("v0.2.9", self.seed)
        self.tag("v0.3.0-rc.2", self.first)
        self.tag("v0.3.0-rc.10", self.second)
        self.tag("v0.3.0-rc.2.1", self.third)
        self.tag("v0.3.0-rc.10.1", self.candidate)
        self.git(
            "-c", "tag.gpgsign=false", "-c", "user.name=Fixture", "-c",
            "user.email=fixture@example.invalid", "tag", "-a", "v0.3.0-rc.11",
            "-m", "fixture", self.candidate,
        )
        annotation = self.git("rev-parse", "refs/tags/v0.3.0-rc.11")
        self.assertNotEqual(annotation, self.candidate)
        self.assert_pair(
            self.select(annotation, tag="v0.3.0-rc.11"), self.second, self.candidate,
        )

    def test_stable_versions_and_reachability(self):
        self.tag("v0.2.9", self.seed)
        self.tag("v0.2.10", self.first)
        self.tag("v0.3.0-rc.10", self.second)
        self.tag("v0.3.0", self.candidate)
        self.tag("v0.2.99", self.later)
        self.assert_pair(
            self.select(self.candidate, tag="v0.3.0"), self.second, self.candidate,
        )
        self.assert_pair(self.select(self.later), self.candidate, self.later)

    def test_invalid_release_tags(self):
        self.tag("v0.3.0", self.candidate)
        self.assert_refused(
            self.select(self.candidate, tag="v0.3.0-rc.01"), "unsupported release tag",
        )
        self.assert_refused(
            self.select(self.later, tag="v0.3.0"), "does not point to the selected candidate",
        )


if __name__ == "__main__":
    unittest.main()
