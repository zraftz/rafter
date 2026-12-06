//! Quorum-confirmed reads when a lease has been requested.

use super::support::*;

#[test]
fn a_lease_request_still_requires_a_fresh_quorum_round() {
    let config = NodeConfig::new(NodeId(1), vec![NodeId(2), NodeId(3)], 3)
        .expect("test Raft node config is valid")
        .with_lease_reads(true);
    let mut leader = commit_first_entry(Node::new(config));

    let earlier_round = heartbeat_round(&leader.step(Input::Tick));
    assert!(granted(&ack(&mut leader, 2, earlier_round)).is_empty());
    assert!(!leader.read_lease_active());

    let registration = leader.step(read_index(42));
    assert!(granted(&registration).is_empty());
    assert_eq!(leader.pending_read_count(), 1);
    let read_round = heartbeat_round(&registration);
    assert!(read_round > earlier_round);

    assert!(granted(&ack(&mut leader, 3, earlier_round)).is_empty());
    let confirmation = ack(&mut leader, 2, read_round);
    assert_eq!(granted(&confirmation), vec![(ReadId(42), LogIndex(1))]);
    assert_eq!(leader.pending_read_count(), 0);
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
    assert_eq!(solo.role(), Role::Leader);
    assert!(!solo.read_lease_active());

    let outputs = solo.step(read_index(55));
    assert_eq!(
        outputs,
        vec![Output::ReadIndexGranted {
            read_id: ReadId(55),
            read_index: LogIndex(1),
        }]
    );
}
