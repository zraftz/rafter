//! Election, current-term commitment, and explicitly labeled guard probes.

use super::support::*;

pub(super) fn election_and_write() -> Scenario {
    let node = bootstrap(
        1,
        0,
        vec![BootstrapLogEntry::application(
            LogIndex(1),
            Term(1),
            b"older write".to_vec(),
        )],
    );
    let mut steps = campaign(2);
    steps.extend([
        Step::inputs(
            "Synthetic guard probe: an older-term quorum threshold",
            vec![message(
                2,
                Message::AppendEntriesResponse(AppendEntriesResponse {
                    follower_id: NodeId(2),
                    term: Term(2),
                    match_index: LogIndex(1),
                    sequence: 1,
                    success: true,
                }),
            )],
        ),
        Step::replies(
            "Current-term no-op commits the preceding write",
            vec![AppendReply::accepted(NodeId(2), LogIndex(2))],
        ),
        Step::inputs(
            "Two tracked writes enter the log",
            vec![
                Input::TrackedClientProposal {
                    proposal_id: LocalProposalId(41),
                    payload: b"first".to_vec(),
                },
                Input::TrackedClientProposal {
                    proposal_id: LocalProposalId(42),
                    payload: b"second".to_vec(),
                },
            ],
        ),
        Step::replies(
            "New matching prefix advances commitment",
            vec![AppendReply::accepted(NodeId(2), LogIndex(4))],
        ),
        Step::inputs(
            "Injected stale response cannot regress progress",
            vec![message(
                2,
                Message::AppendEntriesResponse(AppendEntriesResponse {
                    follower_id: NodeId(2),
                    term: Term(1),
                    match_index: LogIndex(1),
                    sequence: 1,
                    success: true,
                }),
            )],
        ),
    ]);
    Scenario {
        name: "Election and committed write",

        node,
        steps,
        expected: (Term(2), Role::Leader, LogIndex(4), LogIndex(4), 0),
    }
}

pub(super) fn higher_term_rejection() -> Scenario {
    Scenario {
        name: "A rejected vote still changes authority",

        node: Node::from_bootstrap(
            config(1, &[2, 3]),
            BootstrapState {
                current_term: Term(7),
                voted_for: Some(NodeId(3)),
                commit_index: LogIndex::ZERO,
                committed_configuration: None,
                snapshot: None,
                log: vec![BootstrapLogEntry::application(
                    LogIndex(1),
                    Term(7),
                    b"local".to_vec(),
                )],
            },
        )
        .unwrap(),
        steps: vec![
            Step::inputs(
                "A newer term, but an older log",
                vec![message(
                    2,
                    Message::RequestVote(RequestVote {
                        term: Term(8),
                        candidate_id: NodeId(2),
                        last_log_index: LogIndex::ZERO,
                        last_log_term: Term::default(),
                    }),
                )],
            ),
            Step::inputs(
                "An older term cannot regain authority",
                vec![message(
                    3,
                    Message::RequestVote(RequestVote {
                        term: Term(7),
                        candidate_id: NodeId(3),
                        last_log_index: LogIndex(1),
                        last_log_term: Term(7),
                    }),
                )],
            ),
        ],
        expected: (Term(8), Role::Follower, LogIndex::ZERO, LogIndex(1), 0),
    }
}
