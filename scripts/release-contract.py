#!/usr/bin/env python3
"""Validate and retain the evidence for a supported Rafter release pair."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tomllib


COMPONENTS = {"rafter", "rafter-app", "rafter-runtime", "rafter-starter", "rafter-transport"}
MANIFEST_FIELDS = {"schema", "wire_format", "storage_format", "revisions"}
COMMIT = re.compile(r"[0-9a-f]{40}")
MANIFEST_PATH = re.compile(r"releases/[A-Za-z0-9][A-Za-z0-9._-]*\.json")
TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?")
BUNDLE_NAME = f"rafter-supported-pair-{platform.system().lower()}-{platform.machine()}.tar.gz"
NODE_NAMES = {"node-1", "node-2", "node-3"}
REPLICA_REQUIRED = {
    "application.state", "hard-state", "log", "peer-control.state",
    "snapshots", "transport-sessions",
}
REPLICA_OPTIONAL = {"log.compact", ".rafter-storage.lock", "transport-sessions.lock"}
SNAPSHOT_NAME = re.compile(r"(?:current\.snapshot|snapshot-[0-9-]+\.rfsn)")


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def read_manifest(path):
    manifest = json.loads(path.read_text())
    if not isinstance(manifest, dict) or manifest.keys() != MANIFEST_FIELDS:
        raise ValueError(f"{path} must contain {', '.join(sorted(MANIFEST_FIELDS))}")
    for field in ("schema", "wire_format", "storage_format"):
        if type(manifest[field]) is not int or manifest[field] != 1:
            raise ValueError(f"{path} must use {field} version 1 during the rollback window")
    revisions = manifest["revisions"]
    if not isinstance(revisions, dict) or revisions.keys() != COMPONENTS or any(
        not isinstance(sha, str) or not COMMIT.fullmatch(sha) for sha in revisions.values()
    ):
        raise ValueError(f"{path} must pin all five components to full lowercase commit SHAs")
    return manifest


def checked_manifest(value):
    if not MANIFEST_PATH.fullmatch(value):
        raise ValueError("manifest must be a tracked releases/<name>.json path")
    path = Path(value)
    if path.resolve() != Path.cwd() / path or not path.is_file():
        raise ValueError(f"{path} must be a regular file in the release checkout")
    if git("show", f"HEAD:{path.as_posix()}") != path.read_text().strip():
        raise ValueError(f"{path} differs from the checked-out release manifest")
    return read_manifest(path)


def require_ancestor(older, newer):
    if git("rev-parse", "--verify", f"{older}^{{commit}}") != older:
        raise ValueError(f"{older} must identify a commit in Rafter history")
    if subprocess.run(["git", "merge-base", "--is-ancestor", older, newer], check=False).returncode:
        raise ValueError(f"{older} is not an ancestor of {newer}")


def prepare(args):
    baseline = checked_manifest(args.baseline_manifest)
    candidate = checked_manifest(args.candidate_manifest)
    before, after = (m["revisions"]["rafter"] for m in (baseline, candidate))
    if args.baseline_sha and before != args.baseline_sha:
        raise ValueError("baseline manifest does not name the intended baseline commit")
    if args.candidate_sha and after != args.candidate_sha:
        raise ValueError("candidate manifest does not name the intended candidate commit")
    if baseline["revisions"] == candidate["revisions"]:
        raise ValueError("a supported pair must name two different component stacks")
    require_ancestor(before, after)
    require_ancestor(after, "HEAD")

    if args.release_tag:
        if not args.candidate_sha:
            raise ValueError("publication requires an explicit target kernel commit")
        version = tomllib.loads(git("show", f"{after}:Cargo.toml"))["package"]["version"]
        if not TAG.fullmatch(args.release_tag) or args.release_tag != f"v{version}":
            raise ValueError(f"release tag must match the candidate kernel version v{version}")

    manifests = args.evidence / "manifests"
    manifests.mkdir(parents=True)
    for name, manifest in (("baseline", baseline), ("candidate", candidate)):
        (manifests / f"{name}.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"baseline={before}")
    print(f"candidate={after}")
    canonical_pair = json.dumps([baseline, candidate], sort_keys=True, separators=(",", ":"))
    print(f"pair_sha256={hashlib.sha256(canonical_pair.encode()).hexdigest()}")
    print("supported_pair=true")
    print(f"starter_sha={candidate['revisions']['rafter-starter']}")
    print(f"release_tag={args.release_tag}")


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def fixture_files(root):
    if root.is_symlink() or not root.is_dir() or {p.name for p in root.iterdir()} != NODE_NAMES:
        raise ValueError(f"{root} must contain exactly three replica directories")
    for node in sorted(root.iterdir()):
        if node.is_symlink() or not node.is_dir():
            raise ValueError(f"expected a real replica directory at {node}")
        names = {entry.name for entry in node.iterdir()}
        if not REPLICA_REQUIRED <= names or names - REPLICA_REQUIRED - REPLICA_OPTIONAL:
            raise ValueError(f"{node} must contain only the v1 replica files")
        for entry in sorted(node.iterdir()):
            if entry.name == "snapshots":
                if entry.is_symlink() or not entry.is_dir():
                    raise ValueError(f"{entry} must be a snapshot directory")
                yield entry
                for snapshot in sorted(entry.iterdir()):
                    if (not SNAPSHOT_NAME.fullmatch(snapshot.name) or
                            snapshot.is_symlink() or not snapshot.is_file()):
                        raise ValueError(f"{snapshot} is not a retained v1 snapshot file")
                    yield snapshot
            else:
                if entry.is_symlink() or not entry.is_file():
                    raise ValueError(f"{entry} must be a regular replica file")
                yield entry


def pair_files(evidence, side):
    manifest_path = evidence / "manifests" / f"{side}.json"
    manifest = read_manifest(manifest_path)
    build_dir = evidence / "builds" / side
    receipt_path = build_dir / "receipt.json"
    binary_path = build_dir / "rafter-starter"
    lock_path = build_dir / "sources" / "rafter-starter" / "Cargo.lock"
    receipt = json.loads(receipt_path.read_text())
    if (
        receipt.get("schema") != 1
        or receipt.get("variant") != side
        or receipt.get("wire_format") != manifest["wire_format"]
        or receipt.get("storage_format") != manifest["storage_format"]
        or receipt.get("revisions") != manifest["revisions"]
        or receipt.get("binary") != binary_path.name
        or receipt.get("binary_sha256") != digest(binary_path)
        or receipt.get("lockfile_sha256") != digest(lock_path)
    ):
        raise ValueError(f"{side} build does not match its manifest, binary and lockfile")
    yield manifest_path, f"{side}/manifest.json"
    yield receipt_path, f"{side}/receipt.json"
    yield lock_path, f"{side}/Cargo.lock"
    yield binary_path, f"{side}/rafter-starter"
    fixture_root = evidence / "fixtures" / side
    for fixture in fixture_files(fixture_root):
        yield fixture, f"{side}/replicas/{fixture.relative_to(fixture_root).as_posix()}"


def package(args):
    assets = args.evidence / "release-assets"
    startup_path = args.evidence / "planned" / "startup-compatibility.json"
    startup = json.loads(startup_path.read_text())
    if not isinstance(startup, dict):
        raise ValueError("startup evidence must be a JSON object")
    exit_code = startup.get("exit_code")
    files_checked = startup.get("files_checked")
    if (
        startup.get("manifest_version") != 2
        or startup.get("torn_log_tail_bytes") != 3
        or type(exit_code) is not int
        or exit_code <= 0
        or type(files_checked) is not int
        or files_checked <= 0
        or startup.get("changed_paths") != []
    ):
        raise ValueError("startup evidence must show refusal of v2 without changes to the replica")
    files = [
        ("pair.txt", "qualification/pair.txt"),
        ("planned/tls/cluster-id", "qualification/cluster-id"),
        ("planned/startup-compatibility.json", "qualification/planned/startup-compatibility.json"),
        ("planned/rolling.log", "qualification/planned/rolling.log"),
        ("planned/traffic-summary.json", "qualification/planned/traffic-summary.json"),
        ("clean/rolling.log", "qualification/clean/rolling.log"),
        ("clean/traffic-summary.json", "qualification/clean/traffic-summary.json"),
        ("crash/rolling.log", "qualification/crash/rolling.log"),
        ("crash/traffic-summary.json", "qualification/crash/traffic-summary.json"),
    ]
    cluster_id = args.evidence / "planned" / "tls" / "cluster-id"
    if not re.fullmatch(r"[0-9a-f]{32}\n?", cluster_id.read_text()):
        raise ValueError("expected the synthetic fixture cluster ID")
    entries = [(args.evidence / path, dest) for path, dest in files]
    for side in ("baseline", "candidate"):
        entries.extend(pair_files(args.evidence, side))
    assets.mkdir()
    bundle = assets / BUNDLE_NAME
    with tarfile.open(bundle, "w:gz") as output:
        for source, name in entries:
            snapshot_dir = name.endswith("/snapshots") and source.is_dir()
            if source.is_symlink() or not (source.is_file() or snapshot_dir):
                raise ValueError(f"expected a regular qualification file at {source}")
            output.add(source, arcname=name, recursive=False)
    startup_proof = assets / "startup-compatibility.json"
    shutil.copyfile(startup_path, startup_proof)
    (assets / "SHA256SUMS").write_text(
        "".join(f"{digest(path)}  {path.name}\n" for path in (bundle, startup_proof))
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    prepare_parser = commands.add_parser("prepare", help="validate a pair and resolve its CI inputs")
    prepare_parser.add_argument("--baseline-manifest", required=True)
    prepare_parser.add_argument("--candidate-manifest", required=True)
    prepare_parser.add_argument("--baseline-sha", default="")
    prepare_parser.add_argument("--candidate-sha", default="")
    prepare_parser.add_argument("--release-tag", default="")
    prepare_parser.add_argument("--evidence", type=Path, required=True)
    prepare_parser.set_defaults(run=prepare)
    package_parser = commands.add_parser("package", help="retain the qualified binaries and fixtures")
    package_parser.add_argument("--evidence", type=Path, required=True)
    package_parser.set_defaults(run=package)
    args = parser.parse_args()
    try:
        args.run(args)
    except (KeyError, OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"release-contract: {error}\n")


if __name__ == "__main__":
    main()
