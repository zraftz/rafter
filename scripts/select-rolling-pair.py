#!/usr/bin/env python3
"""Resolve the commit pair for Rafter's release rolling-upgrade check."""

import argparse
import re
import subprocess
import sys

INITIAL_BASELINE = "53f472c5f152312e985f18f80768488e2b6f4756"
COMMIT = re.compile(r"[0-9a-f]{40}")
RELEASE_TAG = re.compile(
    r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
)


def git(*arguments):
    result = subprocess.run(["git", *arguments], capture_output=True, text=True)
    if result.returncode:
        raise ValueError(result.stderr.strip() or f"git {' '.join(arguments)} failed")
    return result.stdout.strip()


def resolve(ref):
    return git("rev-parse", "--verify", f"{ref}^{{commit}}")


def commit(value, label):
    if not COMMIT.fullmatch(value):
        raise ValueError(f"{label} must be a full lowercase Git SHA")
    return resolve(value)


def version(tag):
    match = RELEASE_TAG.fullmatch(tag)
    if match is None:
        return None
    major, minor, patch, prerelease = match.groups()
    parts = []
    for part in prerelease.split(".") if prerelease else ():
        if part.isdigit():
            if len(part) > 1 and part.startswith("0"):
                return None
            parts.append((0, int(part)))
        else:
            parts.append((1, part))
    return int(major), int(minor), int(patch), prerelease is None, tuple(parts)


def previous_tag(candidate, release):
    previous = []
    for tag in git("tag", "--merged", candidate).splitlines():
        value = version(tag)
        if value is not None and (release is None or value < release):
            previous.append((value, tag))
    for _, tag in sorted(previous, reverse=True):
        revision = resolve(f"refs/tags/{tag}")
        if revision != candidate:
            return tag, revision
    return None


def select(baseline_sha, candidate_sha, tag):
    candidate = commit(candidate_sha, "candidate")
    release = None
    if tag:
        release = version(tag)
        if release is None:
            raise ValueError(f"unsupported release tag {tag!r}; use vMAJOR.MINOR.PATCH[-PRERELEASE]")
        if resolve(f"refs/tags/{tag}") != candidate:
            raise ValueError(f"release tag {tag!r} does not point to the selected candidate")
    if baseline_sha:
        baseline = commit(baseline_sha, "baseline")
        source = "explicit baseline"
    else:
        prior = previous_tag(candidate, release)
        if prior:
            source, baseline = prior
        else:
            source = "initial tested baseline"
            baseline = commit(INITIAL_BASELINE, source)
    if baseline == candidate:
        raise ValueError(f"{source} and candidate resolve to the same commit; select a distinct baseline")
    if subprocess.run(["git", "merge-base", "--is-ancestor", baseline, candidate]).returncode:
        raise ValueError(f"{source} is not an ancestor of the candidate; select a reachable baseline")
    print(f"Rolling release range from {source} ({baseline[:12]}) to {tag or candidate[:12]}", file=sys.stderr)
    print(f"baseline={baseline}")
    print(f"candidate={candidate}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", default="", help="explicit baseline commit SHA")
    parser.add_argument("--candidate", required=True, help="candidate commit SHA")
    parser.add_argument("--tag", default="", help="release tag whose commit matches the candidate")
    args = parser.parse_args()
    try:
        select(args.baseline, args.candidate, args.tag)
    except (OSError, ValueError) as error:
        parser.exit(1, f"select-rolling-pair: {error}\n")


if __name__ == "__main__":
    main()
