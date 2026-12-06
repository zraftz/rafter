//! Deterministic, sans-IO Raft protocol core.
//!
//! This crate owns Raft protocol state transitions, membership validation,
//! replication/read/snapshot state, and the typed input/output vocabulary used
//! by higher layers.
//! This crate deliberately contains no sockets, files, async runtime, wall
//! clock, or stream-policy logic. Production code and simulations both drive it
//! through explicit inputs and inspect explicit outputs.
//!
//! Production datastore embeddings must also satisfy the repository-level
//! production boundary described in the README, including durable output
//! ordering, applied-index ownership, authenticated transport identity, and
//! removed-peer fencing.
//!
//! # Driving the kernel
//!
//! Logical time, message delivery, and durability are all the caller's. A step
//! takes one [`Input`] and returns the ordered [`Output`] values that step
//! produced; nothing else happens.
//!
//! ```
//! use rafter::{Input, Message, Node, NodeConfig, NodeId, Output, PreVoteResponse, Role, Term};
//!
//! let config = NodeConfig::new(NodeId(1), vec![NodeId(2), NodeId(3)], 3)
//!     .expect("valid raft config")
//!     .with_election_jitter_ticks(0);
//! let mut node = Node::new(config);
//! assert_eq!(node.role(), Role::Follower);
//!
//! // Three ticks reach the election timeout. Pre-vote polls the peers first
//! // (thesis 9.6), so nothing durable has changed yet: the term is untouched.
//! let mut outputs = Vec::new();
//! for _ in 0..3 {
//!     outputs = node.step(Input::Tick);
//! }
//! assert_eq!(node.role(), Role::PreCandidate);
//! assert_eq!(node.current_term(), Term(0));
//! let polls = outputs
//!     .iter()
//!     .filter(|output| {
//!         matches!(output, Output::Send { message: Message::PreVote(_), .. })
//!     })
//!     .count();
//! assert_eq!(polls, 2, "one poll per peer, for the caller's transport to route");
//!
//! // Feed one granted poll back. Two of three voters now agree the election
//! // could be won, so the node raises its term and campaigns for real — and
//! // that term must reach durable storage before the request leaves.
//! let outputs = node.step(Input::Message {
//!     from: NodeId(2),
//!     message: Message::PreVoteResponse(PreVoteResponse {
//!         term: Term(1),
//!         voter_id: NodeId(2),
//!         vote_granted: true,
//!     }),
//! });
//! assert_eq!(node.role(), Role::Candidate);
//! assert_eq!(node.current_term(), Term(1));
//! assert_eq!(node.voted_for(), Some(NodeId(1)));
//! assert!(outputs.iter().any(|output| matches!(
//!     output,
//!     Output::Send {
//!         message: Message::RequestVote(_),
//!         ..
//!     }
//! )));
//! ```
//!
//! # Public Message Buffers
//!
//! [`AppendEntries::entries`] is [`SharedEntries`], an immutable shared slice of
//! [`LogEntry`] values. Consumers should inspect it with [`SharedEntries::iter`],
//! [`SharedEntries::as_slice`], or normal slice coercions. Call
//! [`SharedEntries::to_vec`] only at boundaries that genuinely need owned,
//! mutable entries.
//!
//! This is an in-process allocation-sharing boundary, not a Raft wire-format
//! distinction. A leader may share one bounded log slice across several
//! `AppendEntries` outputs in the same deterministic broadcast round, while each
//! recipient still observes normal ordered Raft log entries.
//!
//! # Integrity Model
//!
//! Snapshot and message checksums in this project are accidental-corruption
//! checks for non-Byzantine deployments. [`SnapshotTransferId`] is a stable
//! routing identity, not a collision-resistant digest, and CRC32 values are
//! not authentication tags. Deployments that need adversarial integrity must
//! use authenticated transport/storage and have the application snapshot
//! format carry and verify its own cryptographic digest before applying
//! recovered state.
//!
//! # Peer Authorization
//!
//! The Raft core validates protocol membership, but it does not authenticate
//! transport peers or maintain tombstones for removed node IDs. As in classic
//! Raft, a higher-term message can advance local term before later request
//! validation rejects the sender. Production embeddings must authenticate the
//! sender identity, ensure it matches the message's embedded node ID, and
//! fence removed or otherwise unauthorized peers at the transport or routing
//! layer.
//!
//! # Snapshot Sender Authorization
//!
//! A receiver accepts a snapshot sender it recognizes as a replica in either
//! its effective membership or the committed membership in the snapshot.
//! A newly added leader can therefore send an older snapshot to a receiver
//! that already knows about the addition. If both rosters predate the leader,
//! the receiver needs a newer snapshot or a log update that establishes the
//! new membership. The embedding still authenticates and fences peers.

mod message;
mod node;
mod types;

pub use message::{
    AppendEntries, AppendEntriesResponse, InstallSnapshot, InstallSnapshotChunk,
    InstallSnapshotResponse, LogEntry, Message, PreVote, PreVoteResponse, RequestVote,
    RequestVoteResponse, SharedEntries, TimeoutNow,
};
pub use node::{
    BootstrapLogEntry, BootstrapState, BootstrapValidationError, ClientProposalInput,
    ConfigurationProposalRejection, Input, LeadershipTransferRejection, LocalProposalDropReason,
    LocalSnapshotInstallError, Node, NodeConfig, NodeConfigError, Output,
    PendingSnapshotTransferResumeError, PreparedLocalSnapshotInstall, ProposalRejection,
    ReadIndexCancelReason, ReadIndexRejection, RetiredLogEntries, Role, StateValidationError,
};
pub use types::{
    ApplicationSnapshotKind, ApplicationSnapshotMetadata, ApplicationSnapshotVersion,
    CommittedConfiguration, ConfigurationEntry, ConfigurationId, ConfigurationPhase,
    FollowerSnapshotTransferStatus, InMemorySnapshotChunkSource, InMemorySnapshotSourceError,
    JointMembership, LeaderSnapshotTransferStatus, LocalProposalId, LogEntryKind, LogIndex,
    MembershipConfig, MembershipSet, MembershipValidationError, NodeId, PendingSnapshotTransfer,
    PromotionBarrier, RaftSnapshot, RaftSnapshotMetadata, ReadId, ReplicationProgress,
    ReplicationState, ReplicationWindowProgress, SharedPayload, SnapshotChunkRejectionCounters,
    SnapshotChunkRequest, SnapshotChunkSend, SnapshotChunkSource, SnapshotCommittedConfiguration,
    SnapshotGroupId, SnapshotIdError, SnapshotMetadataError, SnapshotTransferId,
    SnapshotTransferStatus, StagedSnapshotChunk, Term,
};
