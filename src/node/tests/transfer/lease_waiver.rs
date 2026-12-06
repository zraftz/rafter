//! Term-scoped deposition authorization and the read path after transfer timeout.

use super::support::*;

fn abandon_transfer(leader: &mut Node) {
    for _ in 0..leader.config.election_timeout_ticks() {
        let _ = leader.step(Input::Tick);
    }
    assert!(leader.leader.pending_transfer.is_none());
}

#[test]
fn an_emitted_timeout_now_keeps_its_authorization_after_transfer_timeout() {
    let mut leader = leader_with_acknowledged_follower();
    let outputs = leader.step(Input::TransferLeadership { target: NodeId(2) });
    assert!(timeout_now_to(&outputs, NodeId(2)).is_some());
    assert!(leader.leader.deposition_authorized);

    abandon_transfer(&mut leader);
    assert!(leader.leader.deposition_authorized);

    let outputs = leader.step(Input::ReadIndex { read_id: ReadId(1) });
    assert!(outputs.iter().all(|output| !matches!(
        output,
        Output::ReadIndexRejected { .. } | Output::ReadIndexGranted { .. }
    )));
    assert_eq!(leader.pending_read_count(), 1);
    let sequence = outputs
        .iter()
        .find_map(|output| match output {
            Output::Send {
                to: NodeId(2),
                message: Message::AppendEntries(request),
            } => Some(request.sequence),
            _ => None,
        })
        .expect("the read starts a fresh confirmation round");

    let confirmed = leader.step(Input::Message {
        from: NodeId(2),
        message: Message::AppendEntriesResponse(AppendEntriesResponse {
            term: leader.current_term(),
            follower_id: NodeId(2),
            success: true,
            match_index: leader.last_log_index(),
            sequence,
        }),
    });
    assert!(confirmed.contains(&Output::ReadIndexGranted {
        read_id: ReadId(1),
        read_index: leader.commit_index(),
    }));
    assert_eq!(leader.pending_read_count(), 0);
}

#[test]
fn a_transfer_that_times_out_before_timeout_now_never_authorizes_deposition() {
    let mut leader = leader_with_acknowledged_follower();
    let _ = leader.step(Input::ClientProposal {
        payload: b"lagging".to_vec(),
    });
    assert_eq!(leader.last_log_index(), LogIndex(2));

    let outputs = leader.step(Input::TransferLeadership { target: NodeId(2) });
    assert!(timeout_now_to(&outputs, NodeId(2)).is_none());
    assert!(!leader.leader.deposition_authorized);

    abandon_transfer(&mut leader);
    assert!(!leader.leader.deposition_authorized);
}

#[test]
fn a_new_term_clears_deposition_authorization() {
    let mut leader = leader_with_acknowledged_follower();
    let _ = leader.step(Input::TransferLeadership { target: NodeId(2) });
    assert!(leader.leader.deposition_authorized);

    // The target's campaign deposes this node, which then wins the next term.
    let deposing_term = leader.current_term().next();
    let _ = leader.step(Input::Message {
        from: NodeId(2),
        message: Message::RequestVote(RequestVote {
            term: deposing_term,
            candidate_id: NodeId(2),
            last_log_index: leader.last_log_index(),
            last_log_term: leader.last_log_term(),
        }),
    });
    assert_eq!(leader.role(), Role::Follower);

    let _ = elect_leader(&mut leader);
    assert!(leader.current_term() > deposing_term);
    assert!(!leader.leader.deposition_authorized);
}
