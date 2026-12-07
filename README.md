<p align="center">
  <img src="./rafter-logo.svg" alt="rafter" width="720">
</p>

<p align="center">
  <strong>A deterministic Raft stack for systems that own their runtime.</strong>
</p>

Rafter is a deterministic Raft consensus kernel for Rust with zero production
dependencies. The kernel handles elections, log replication, membership changes,
read barriers, and snapshots. It performs no I/O.

Call `Node::step` with a tick, a peer message, or a client request to get explicit
protocol outputs. The embedding owns persistence, networking, and application
state. Persist required Raft state before releasing the outputs that depend on
it. Consume outputs in order and persist application effects with their applied
index. The kernel's dispatch index tracks emitted work. It does not establish
what the application has durably applied. Wait for the application to reach the
required index before answering a read barrier.

Authenticate peer identities and fence removed replicas at the network boundary.
For file-backed recovery, snapshot restore and replay, and an integration
example, see [rafter-runtime](https://github.com/zraftz/rafter-runtime).

Run `zcheck` for formatting, architecture checks, lints, and tests.

## Rolling release qualification

The rolling release workflow builds the baseline and candidate once, then
runs the three-node upgrade and rollback with clean stops and with SIGKILL.
Both runs keep a reader and writer active and exercise cross-version snapshot
and log catch-up. The Actions summary reports each run's result and progress
gaps. Download its artifact for pinned build receipts, the workload history,
node logs, and live diagnostics from any prolonged snapshot catch-up.

Pushing a `vMAJOR.MINOR.PATCH[-PRERELEASE]` tag runs qualification
for that tag's commit. The baseline is the highest earlier version on an
ancestor commit. With no earlier reachable tag, the workflow uses the
initial tested kernel baseline. To start a pre-release check, pass two full
commit SHAs from Actions or the GitHub CLI.

```sh
gh workflow run rolling-release.yml --repo zraftz/rafter \
  -f baseline_sha=BASELINE_FULL_SHA -f candidate_sha=CANDIDATE_FULL_SHA
```

The SHA-based check uses the same pinned starter, runtime, application, and
transport revisions for both kernel builds.

[zraftz/releases](https://github.com/zraftz/releases) qualifies and publishes
full-stack releases. The [first supported pair](releases/README.md) records the
original compatibility contract and links to its archived binaries and replica
fixtures.

[Apache-2.0 license](LICENSE)
