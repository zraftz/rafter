//! Quorum-confirmed reads when a lease has been requested.

use super::support::*;
use rafter_invariant_test::{oracle_assert, oracle_assert_eq};

#[test]
fn a_lease_request_still_requires_a_fresh_quorum_round() {
    let config = NodeConfig::new(NodeId(1), vec![NodeId(2), NodeId(3)], 3)
        .expect("test Raft node config is valid")
        .with_lease_reads(true);
    let mut leader = commit_first_entry(Node::new(config));

    let earlier_round = heartbeat_round(&leader.step(Input::Tick));
    oracle_assert!(granted(&ack(&mut leader, 2, earlier_round)).is_empty());
    oracle_assert!(!leader.read_lease_active());

    let registration = leader.step(read_index(42));
    oracle_assert!(granted(&registration).is_empty());
    oracle_assert_eq!(leader.pending_read_count(), 1);
    let read_round = heartbeat_round(&registration);
    oracle_assert!(read_round > earlier_round);

    oracle_assert!(granted(&ack(&mut leader, 3, earlier_round)).is_empty());
    let confirmation = ack(&mut leader, 2, read_round);
    oracle_assert_eq!(granted(&confirmation), vec![(ReadId(42), LogIndex(1))]);
    oracle_assert_eq!(leader.pending_read_count(), 0);
}

#[test]
fn a_single_voter_grants_with_its_own_quorum_when_a_lease_is_requested() {
    let mut solo = Node::new(
        NodeConfig::new(NodeId(1), Vec::new(), 3)
            .expect("test Raft node config is valid")
            .with_lease_reads(true),
    );
    for _ in 0..3 {
        let _ = solo.step(Input::Tick);
    }
    oracle_assert_eq!(solo.role(), Role::Leader);
    oracle_assert!(!solo.read_lease_active());

    let outputs = solo.step(read_index(55));
    oracle_assert_eq!(
        outputs,
        vec![Output::ReadIndexGranted {
            read_id: ReadId(55),
            read_index: LogIndex(1),
        }]
    );
}

#[test]
fn requested_leases_remain_disabled_with_or_without_foundation() {
    let supported_features = NodeConfig::new(NodeId(1), vec![NodeId(2), NodeId(3)], 3)
        .expect("test Raft node config is valid")
        .with_lease_reads(true);
    oracle_assert!(supported_features.pre_vote());
    oracle_assert!(supported_features.check_quorum());
    oracle_assert!(!supported_features.lease_reads());

    for config in [
        supported_features.clone().with_pre_vote(false),
        supported_features.clone().with_check_quorum(false),
        supported_features
            .with_pre_vote(false)
            .with_check_quorum(false),
    ] {
        oracle_assert!(!config.pre_vote() || !config.check_quorum());
        oracle_assert!(!config.lease_reads());
    }
}

#[test]
fn isolated_leader_cannot_grant_a_requested_lease_read() {
    let config = NodeConfig::new(NodeId(1), vec![NodeId(2), NodeId(3)], 3)
        .expect("test Raft node config is valid")
        .with_election_jitter_ticks(0)
        .with_lease_reads(true);
    let timeout = config.election_timeout_ticks();
    let mut leader = commit_first_entry(Node::new(config));

    let earlier_round = heartbeat_round(&leader.step(Input::Tick));
    let _ = ack(&mut leader, 2, earlier_round);
    oracle_assert_eq!(leader.role(), Role::Leader);
    oracle_assert!(!leader.read_lease_active());

    // The leader loses contact with both voters before registering the read.
    // Previously received contact does not count as a ReadIndex confirmation.
    let registration = leader.step(read_index(77));
    oracle_assert!(granted(&registration).is_empty());
    oracle_assert_eq!(leader.pending_read_count(), 1);

    let mut cancellations = Vec::new();
    for _ in 0..timeout * 2 {
        let outputs = leader.step(Input::Tick);
        oracle_assert!(granted(&outputs).is_empty());
        cancellations.extend(canceled(&outputs));
        if leader.role() == Role::Follower {
            break;
        }
    }

    oracle_assert_eq!(leader.role(), Role::Follower);
    oracle_assert_eq!(leader.pending_read_count(), 0);
    oracle_assert_eq!(
        cancellations,
        vec![(ReadId(77), ReadIndexCancelReason::LeadershipLost)]
    );
}
