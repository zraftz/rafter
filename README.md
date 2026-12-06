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
state. Persist required state before releasing the outputs that depend on it.

Run `zcheck` for formatting, architecture checks, lints, and tests.

[Apache-2.0 license](LICENSE)
