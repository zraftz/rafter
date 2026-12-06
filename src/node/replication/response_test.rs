//! Append acknowledgements, rejection hints, and recovery probe ordering.

use super::response::successful_ack_can_advance_commit;
use crate::{
    AppendEntries, AppendEntriesResponse, ApplicationSnapshotKind, ApplicationSnapshotMetadata,
    ApplicationSnapshotVersion, BootstrapLogEntry, BootstrapState, Input, LogIndex, Message, Node,
    NodeConfig, NodeId, Output, RaftSnapshot, RaftSnapshotMetadata, ReplicationProgress,
    ReplicationState, SharedEntries, SnapshotGroupId, Term,
};

#[test]
fn commit_advance_requires_new_evidence() {
    assert!(successful_ack_can_advance_commit(
        LogIndex(2),
        LogIndex(5),
        LogIndex(4),
    ));
    assert!(!successful_ack_can_advance_commit(
        LogIndex(5),
        LogIndex(5),
        LogIndex(4),
    ));
    assert!(!successful_ack_can_advance_commit(
        LogIndex(2),
        LogIndex(4),
        LogIndex(4),
    ));
}

#[test]
fn a_short_follower_catches_up_after_one_missing_prefix_rejection() {
    let mut leader = replica(1, 4096, None);
    let _ = leader.become_leader();
    let mut follower = replica(2, 32, None);

    let initial = append_for_follower(&leader.step(Input::Tick));
    assert_eq!(initial.prev_log_index, LogIndex(4096));
    let rejection = deliver_append(&mut follower, initial);
    assert!(!rejection.success);
    assert_eq!(rejection.match_index, LogIndex(33));

    let retry = append_for_follower(&deliver_reply(&mut leader, rejection));
    assert_eq!(retry.prev_log_index, LogIndex(32));
    assert!(retry.sequence > rejection.sequence);
    let probing = follower_progress(&leader);
    assert_eq!(
        probing.match_index,
        LogIndex::ZERO,
        "hints prove no log match"
    );
    assert_eq!(probing.state, ReplicationState::Probing);

    assert!(deliver_reply(&mut leader, rejection).is_empty());
    assert_eq!(follower_progress(&leader), probing);

    let confirmation = deliver_append(&mut follower, retry);
    assert!(confirmation.success);
    let _ = deliver_reply(&mut leader, confirmation);
    let matched = follower_progress(&leader);
    assert!(matched.match_index > LogIndex(32));
    assert_eq!(matched.state, ReplicationState::Replicating);

    assert!(deliver_reply(&mut leader, rejection).is_empty());
    assert_eq!(follower_progress(&leader), matched);
}

#[test]
fn a_follower_can_steer_a_probe_forward_to_its_compacted_boundary() {
    let mut leader = replica(1, 20, None);
    let _ = leader.become_leader();
    leader
        .reconcile_follower_progress_mut(NodeId(2))
        .expect("follower belongs to the group")
        .next_index = LogIndex(3);
    let boundary = LogIndex(10);
    let mut follower = replica(2, boundary.0, Some(snapshot_at(boundary)));

    let low_probe = append_for_follower(&leader.step(Input::Tick));
    assert_eq!(low_probe.prev_log_index, LogIndex(2));
    let rejection = deliver_append(&mut follower, low_probe);
    assert!(!rejection.success);
    assert_eq!(rejection.match_index, boundary.next());

    let retry = append_for_follower(&deliver_reply(&mut leader, rejection));
    assert_eq!(retry.prev_log_index, boundary);
    assert_eq!(follower_progress(&leader).match_index, LogIndex::ZERO);

    let _ = deliver_reply(
        &mut leader,
        AppendEntriesResponse {
            success: true,
            match_index: LogIndex(2),
            ..rejection
        },
    );
    let probing = follower_progress(&leader);
    assert_eq!(probing.match_index, LogIndex(2));
    assert_eq!(probing.next_index, boundary.next());
    assert_eq!(probing.state, ReplicationState::Probing);

    let confirmation = deliver_append(&mut follower, retry);
    assert!(confirmation.success);
    let _ = deliver_reply(&mut leader, confirmation);
    assert!(follower_progress(&leader).match_index >= boundary);
    assert_eq!(
        follower_progress(&leader).state,
        ReplicationState::Replicating
    );
}

#[test]
fn a_prefix_term_mismatch_hints_before_the_contiguous_conflicting_run() {
    let mut follower = replica(2, 64, None);
    let response = deliver_append(
        &mut follower,
        AppendEntries {
            term: Term(2),
            leader_id: NodeId(1),
            prev_log_index: LogIndex(64),
            prev_log_term: Term(2),
            sequence: 1,
            entries: SharedEntries::default(),
            leader_commit: LogIndex::ZERO,
        },
    );

    assert!(!response.success);
    assert_eq!(response.match_index, LogIndex(1));
    assert_eq!(follower.last_log_index(), LogIndex(64));
}

fn replica(id: u64, last: u64, snapshot: Option<RaftSnapshot>) -> Node {
    let boundary = snapshot.as_ref().map_or(LogIndex::ZERO, |snapshot| {
        snapshot.metadata.last_included_index
    });
    let log = (boundary.next().0..=last)
        .map(|index| BootstrapLogEntry::application(LogIndex(index), Term(1), b"entry".to_vec()))
        .collect();
    let peers = (1..=3).filter(|peer| *peer != id).map(NodeId).collect();
    Node::from_bootstrap(
        NodeConfig::new(NodeId(id), peers, 8).expect("valid config"),
        BootstrapState {
            current_term: Term(2),
            voted_for: None,
            commit_index: boundary,
            committed_configuration: None,
            snapshot,
            log,
        },
    )
    .expect("valid bootstrapped replica")
}

fn snapshot_at(index: LogIndex) -> RaftSnapshot {
    let metadata = RaftSnapshotMetadata::new(
        SnapshotGroupId::new("catchup").expect("valid group"),
        NodeId(1),
        index,
        Term(1),
        Term(2),
        ApplicationSnapshotMetadata::new(
            ApplicationSnapshotKind::new("state").expect("valid kind"),
            ApplicationSnapshotVersion::new(1).expect("valid version"),
        ),
    )
    .expect("valid snapshot metadata");
    RaftSnapshot::from_payload(metadata, b"")
}

fn append_for_follower(outputs: &[Output]) -> AppendEntries {
    outputs
        .iter()
        .find_map(|output| match output {
            Output::Send {
                to: NodeId(2),
                message: Message::AppendEntries(request),
            } => Some(request.clone()),
            _ => None,
        })
        .expect("leader sends a probe to follower 2")
}

fn deliver_append(follower: &mut Node, request: AppendEntries) -> AppendEntriesResponse {
    follower
        .step(Input::Message {
            from: NodeId(1),
            message: Message::AppendEntries(request),
        })
        .into_iter()
        .find_map(|output| match output {
            Output::Send {
                to: NodeId(1),
                message: Message::AppendEntriesResponse(response),
            } => Some(response),
            _ => None,
        })
        .expect("follower replies to leader 1")
}

fn deliver_reply(leader: &mut Node, response: AppendEntriesResponse) -> Vec<Output> {
    leader.step(Input::Message {
        from: NodeId(2),
        message: Message::AppendEntriesResponse(response),
    })
}

fn follower_progress(leader: &Node) -> ReplicationProgress {
    leader
        .leader_replication_progress()
        .into_iter()
        .find(|progress| progress.follower_id == NodeId(2))
        .expect("leader tracks follower 2")
}
