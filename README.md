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

[Apache-2.0 license](LICENSE)
