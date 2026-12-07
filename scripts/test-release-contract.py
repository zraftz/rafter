#!/usr/bin/env python3
"""Exercise release identity binding and fixture retention."""

import argparse
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile
import sys
import tempfile
import unittest
from unittest.mock import patch


sys.dont_write_bytecode = True
SPEC = importlib.util.spec_from_file_location(
    "release_contract", Path(__file__).with_name("release-contract.py")
)
CONTRACT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CONTRACT)


def manifest(kernel, starter):
    revisions = dict.fromkeys(CONTRACT.COMPONENTS, "c" * 40)
    revisions.update({"rafter": kernel * 40, "rafter-starter": starter * 40})
    return {"schema": 1, "wire_format": 1, "storage_format": 1, "revisions": revisions}


class ManifestTests(unittest.TestCase):
    def test_reject_future_storage_format_and_floating_ref(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "manifest.json"
            newer = manifest("a", "e")
            newer["storage_format"] = 2
            path.write_text(json.dumps(newer))
            with self.assertRaisesRegex(ValueError, "rollback window"):
                CONTRACT.read_manifest(path)
            newer["storage_format"] = 1
            newer["revisions"]["rafter"] = "main"
            path.write_text(json.dumps(newer))
            with self.assertRaisesRegex(ValueError, "full lowercase commit"):
                CONTRACT.read_manifest(path)

    def test_prepare_binds_candidate_and_tag(self):
        with tempfile.TemporaryDirectory() as temp:
            args = argparse.Namespace(
                baseline_manifest="releases/baseline.json",
                candidate_manifest="releases/candidate.json",
                baseline_sha="", candidate_sha="e" * 40,
                release_tag="v0.0.2-alpha.2", evidence=Path(temp),
            )
            with patch.object(CONTRACT, "checked_manifest", side_effect=[manifest("a", "c"), manifest("b", "d")]):
                with self.assertRaisesRegex(ValueError, "intended candidate"):
                    CONTRACT.prepare(args)
            args.candidate_sha = "b" * 40
            with (
                patch.object(CONTRACT, "checked_manifest", side_effect=[manifest("a", "c"), manifest("b", "d")]),
                patch.object(CONTRACT, "require_ancestor"),
                patch.object(CONTRACT, "git", return_value='[package]\nversion = "0.0.2-alpha.1"'),
            ):
                with self.assertRaisesRegex(ValueError, "candidate kernel version"):
                    CONTRACT.prepare(args)
            with (
                patch.object(CONTRACT, "checked_manifest", side_effect=[manifest("a", "c"), manifest("b", "d")]),
                patch.object(CONTRACT, "require_ancestor") as ancestor,
                patch.object(CONTRACT, "git", return_value='[package]\nversion = "0.0.2-alpha.2"'),
                contextlib.redirect_stdout(io.StringIO()) as output,
            ):
                CONTRACT.prepare(args)
            ancestor.assert_any_call("a" * 40, "b" * 40)
            ancestor.assert_any_call("b" * 40, "HEAD")
            self.assertIn(f"candidate={'b' * 40}\n", output.getvalue())
            self.assertIn(f"starter_sha={'d' * 40}\n", output.getvalue())
            self.assertEqual(CONTRACT.read_manifest(args.evidence / "manifests/candidate.json"), manifest("b", "d"))


class RetentionTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for mode in ("planned", "clean", "crash"):
            self.file(f"{mode}/rolling.log", "passed")
            self.file(f"{mode}/traffic-summary.json", "{}")
        self.file("pair.txt", "baseline fixture pair")
        self.file("planned/startup-compatibility.json", json.dumps({
            "manifest_version": 2, "torn_log_tail_bytes": 3, "exit_code": 1,
            "files_checked": 9, "changed_paths": [],
        }))
        self.file("planned/tls/cluster-id", "a" * 32 + "\n")
        self.file("planned/tls/node-1-key.pem", "private fixture material")
        for side, kernel in (("baseline", "a"), ("candidate", "b")):
            release = manifest(kernel, "d")
            self.file(f"manifests/{side}.json", json.dumps(release))
            binary = self.file(f"builds/{side}/rafter-starter", "test binary")
            lock = self.file(f"builds/{side}/sources/rafter-starter/Cargo.lock", "test lock")
            receipt = {
                "schema": 1, "variant": side, "revisions": release["revisions"],
                "wire_format": 1, "storage_format": 1,
                "binary": binary.name, "binary_sha256": CONTRACT.digest(binary),
                "lockfile_sha256": CONTRACT.digest(lock),
            }
            self.file(f"builds/{side}/receipt.json", json.dumps(receipt))
            for node in range(1, 4):
                fixture = f"fixtures/{side}/node-{node}"
                for name in CONTRACT.REPLICA_REQUIRED - {"snapshots"}:
                    self.file(f"{fixture}/{name}", "synthetic state")
                (self.root / fixture / "snapshots").mkdir()

    def file(self, name, value):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value)
        return path

    def test_retains_verified_binaries_and_only_replica_fixtures(self):
        CONTRACT.package(argparse.Namespace(evidence=self.root))
        bundle = self.root / "release-assets" / CONTRACT.BUNDLE_NAME
        with tarfile.open(bundle) as archive:
            names = archive.getnames()
        self.assertNotIn("planned/tls/node-1-key.pem", names)
        self.assertFalse(any(name.endswith(".pem") for name in names))
        self.assertIn("qualification/cluster-id", names)
        self.assertIn("qualification/planned/startup-compatibility.json", names)
        self.assertIn("baseline/rafter-starter", names)
        self.assertIn("candidate/replicas/node-3/application.state", names)
        self.assertIn("baseline/replicas/node-1/snapshots", names)
        proof = bundle.with_name("startup-compatibility.json")
        self.assertEqual(proof.read_bytes(), (self.root / "planned" / proof.name).read_bytes())
        checksums = bundle.with_name("SHA256SUMS").read_text()
        self.assertIn(CONTRACT.digest(bundle), checksums)
        self.assertIn(CONTRACT.digest(proof), checksums)

    def test_rejects_a_mutating_incompatible_startup(self):
        self.file("planned/startup-compatibility.json", json.dumps({
            "manifest_version": 2, "torn_log_tail_bytes": 3, "exit_code": 1,
            "files_checked": 9, "changed_paths": ["log"],
        }))
        with self.assertRaisesRegex(ValueError, "without changes"):
            CONTRACT.package(argparse.Namespace(evidence=self.root))

    def test_rejects_a_mismatched_build_or_unexpected_replica_file(self):
        self.file("builds/baseline/rafter-starter", "modified")
        with self.assertRaisesRegex(ValueError, "build does not match"):
            CONTRACT.package(argparse.Namespace(evidence=self.root))
        self.file("builds/baseline/rafter-starter", "test binary")
        self.file("fixtures/baseline/node-1/tls.key", "private fixture material")
        with self.assertRaisesRegex(ValueError, "only the v1 replica files"):
            CONTRACT.package(argparse.Namespace(evidence=self.root))


if __name__ == "__main__":
    unittest.main()
