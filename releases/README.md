# Supported release pairs

The first supported pair covers one Raft group with three static voters, the
file-backed runtime, and wire and disk format v1. Use the same group and
replica identities and restore each replica to its own directory. Keep v1
writes and snapshots readable by both builds for the entire rollback window.
Application commands and snapshots must retain their meaning in both builds.
Retain the declared baseline binary until you end that rollback window.

Every release pair has two tracked JSON manifests. Each declares schema,
wire format, and storage format version 1 and pins the exact kernel, app,
runtime, starter, and transport Git commits. Use the baseline manifest from
the supported pair you are upgrading from. Treat the initial baseline as a
qualified source stack before the first published release. Its exact binary
and replica fixtures are retained alongside the first candidate's evidence.

## Qualify the pair

Run the **Rolling release qualification** workflow with the two manifest
paths. For example, after the first pair lands:

    gh workflow run rolling-release.yml --repo zraftz/rafter \
      -f baseline_manifest=releases/first-baseline.json \
      -f candidate_manifest=releases/first-candidate.json

The job builds both pinned stacks with locked dependencies. It exercises
clean-stop recovery, forced kills, and planned maintenance under read/write
load. The planned roll verifies the leadership handoff through a fresh quorum
operation and waits for an applied-index floor after each replacement. The
startup test uses an incompatible directory to prove refusal before repair.

Successful qualification retains a Linux x86-64 bundle with both tested
starter binaries, their verified manifests, build receipts, lockfiles,
synthetic replica directories, and qualification logs. The archived replica
directories are independent per-node captures taken at that node's shutdown.
Use the corresponding archive side and node ID for recovery tests. For a
standalone test with transport, provision fresh development certificates and
restore the archived synthetic cluster ID with the corresponding replica
directory. The qualification bundle includes that ID and omits the generated
TLS keys.

## Publish the qualified candidate

Run **Publish a supported Rafter release** from the default branch. Supply
the baseline and candidate manifest paths, the intended candidate kernel
commit, and the release tag matching that commit's Cargo package version.
The default run verifies the publication inputs and retains qualification
evidence. Select **publish** (or pass `publish=true` via the CLI) to publish
the public GitHub release after qualification.

The publishing job runs after qualification and takes the checked
bundle and startup proof from the same workflow run. It verifies both hashes,
uploads the bundle, proof, and checksums to a release draft, then publishes.
Future upgrade qualification
can use the retained baseline manifest and binary from the release assets.
