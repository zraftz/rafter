//! Learner and removed-voter exclusion from commit and read quorums.

use super::super::support::*;

#[test]
fn learner_acknowledgement_cannot_satisfy_read_index_quorum_but_voter_can() {
    let mut leader = committed_leader_with_learner_config();
    assert!(leader.is_effective_learner(NodeId(4)));

    let broadcasts = leader.step(Input::ReadIndex { read_id: ReadId(6) });
    let Some(learner_append) = append_entries_to(&broadcasts, NodeId(4)) else {
        panic!("read-index round must reach learner");
    };
    let learner_round = learner_append.sequence;
    let Some(voter_append) = append_entries_to(&broadcasts, NodeId(2)) else {
        panic!("read-index round must reach voter");
    };
    let voter_round = voter_append.sequence;
    let acknowledged_index = leader.last_log_index();

    let learner_outputs =
        acknowledge_round(&mut leader, NodeId(4), acknowledged_index, learner_round);
    assert!(learner_outputs
        .iter()
        .all(|output| !matches!(output, Output::ReadIndexGranted { .. })));
    assert_eq!(leader.pending_read_count(), 1);

    let voter_outputs = acknowledge_round(&mut leader, NodeId(2), acknowledged_index, voter_round);
    assert_eq!(
        voter_outputs,
        vec![Output::ReadIndexGranted {
            read_id: ReadId(6),
            read_index: leader.commit_index(),
        }]
    );
    assert_eq!(leader.pending_read_count(), 0);
}

#[test]
fn removed_voter_acknowledgement_cannot_satisfy_commit_or_read_index_quorum() {
    let mut leader = committed_leader_after_removing_voter();
    let committed_membership = MembershipConfig::stable(membership(&[1, 2, 3]));
    assert_eq!(leader.committed_membership(), committed_membership);
    assert_eq!(leader.effective_membership(), committed_membership);
    assert!(!leader.is_effective_voter(NodeId(4)));

    let _ = leader.step(Input::ClientProposal {
        payload: b"current-voters-only".to_vec(),
    });
    assert_eq!(leader.commit_index(), LogIndex(2));
    assert_eq!(leader.last_log_index(), LogIndex(3));

    let read_index = leader.commit_index();
    let broadcasts = leader.step(Input::ReadIndex { read_id: ReadId(7) });
    assert!(append_entries_to(&broadcasts, NodeId(4)).is_none());
    let Some(voter_append) = append_entries_to(&broadcasts, NodeId(2)) else {
        panic!("read-index round must reach a current voter");
    };
    let round = voter_append.sequence;

    let removed_outputs = acknowledge_round(&mut leader, NodeId(4), LogIndex(3), round);
    assert!(removed_outputs
        .iter()
        .all(|output| !matches!(output, Output::ReadIndexGranted { .. })));
    assert_eq!(leader.commit_index(), LogIndex(2));
    assert_eq!(leader.pending_read_count(), 1);

    let voter_outputs = acknowledge_round(&mut leader, NodeId(2), LogIndex(3), round);
    assert_eq!(leader.commit_index(), LogIndex(3));
    assert_eq!(leader.pending_read_count(), 0);
    assert!(voter_outputs.iter().any(|output| matches!(
        output,
        Output::ReadIndexGranted {
            read_id: ReadId(7),
            read_index: granted_index,
        } if *granted_index == read_index
    )));
    assert!(voter_outputs.iter().any(|output| matches!(
        output,
        Output::Apply {
            index: LogIndex(3),
            payload,
            ..
        } if payload == b"current-voters-only"
    )));
}
