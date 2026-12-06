//! Append confirmation boundaries and the two constituent membership quorums.

use super::support::*;

pub(super) fn append_conflict() -> Scenario {
    let log = (1..=120)
        .map(|index| {
            BootstrapLogEntry::application(
                LogIndex(index),
                Term(1),
                format!("record {index}").into_bytes(),
            )
        })
        .collect();
    let append = |prev, prev_term, entries: Vec<LogEntry>, leader_commit| {
        message(
            2,
            Message::AppendEntries(AppendEntries {
                term: Term(3),
                leader_id: NodeId(2),
                sequence: 1,
                prev_log_index: LogIndex(prev),
                prev_log_term: Term(prev_term),
                entries: entries.into(),
                leader_commit: LogIndex(leader_commit),
            }),
        )
    };
    Scenario {
        name: "The frame confirms a prefix, not the whole local suffix",

        node: bootstrap(1, 100, log),
        steps: vec![
            Step::inputs(
                "A matching frame confirms only through 105",
                vec![append(
                    100,
                    1,
                    (101..=105)
                        .map(|index| {
                            LogEntry::application(Term(1), format!("record {index}").into_bytes())
                        })
                        .collect(),
                    110,
                )],
            ),
            Step::inputs(
                "A committed conflict is rejected",
                vec![append(
                    104,
                    1,
                    vec![LogEntry::application(Term(3), b"forbidden".to_vec())],
                    110,
                )],
            ),
            Step::inputs(
                "An uncommitted conflict replaces the tail",
                vec![append(
                    105,
                    1,
                    vec![LogEntry::application(Term(3), b"replacement".to_vec())],
                    106,
                )],
            ),
        ],
        expected: (Term(3), Role::Follower, LogIndex(106), LogIndex(106), 0),
    }
}

pub(super) fn joint_quorum() -> Scenario {
    let old = MembershipSet::new(vec![NodeId(1), NodeId(2), NodeId(3)], vec![]).unwrap();
    let new = MembershipSet::new(vec![NodeId(3), NodeId(4), NodeId(5)], vec![]).unwrap();
    let node = bootstrap(
        2,
        0,
        vec![BootstrapLogEntry::configuration(
            LogIndex(1),
            Term(2),
            ConfigurationEntry::joint(ConfigurationId(1), JointMembership::new(old, new)),
        )],
    );
    Scenario {
        name: "Joint membership requires both majorities",

        node,
        steps: vec![
            Step::inputs("Election timeout starts pre-vote", vec![Input::Tick; 10]),
            Step::inputs(
                "Old majority alone cannot finish pre-vote",
                vec![pre_vote_granted(2, 3), pre_vote_granted(3, 3)],
            ),
            Step::inputs(
                "New majority completes pre-vote",
                vec![pre_vote_granted(4, 3)],
            ),
            Step::inputs(
                "Old majority alone cannot elect",
                vec![vote_granted(2, 3), vote_granted(3, 3)],
            ),
            Step::inputs("New majority completes election", vec![vote_granted(4, 3)]),
            Step::replies(
                "Old majority alone cannot commit",
                vec![
                    AppendReply::accepted(NodeId(2), LogIndex(2)),
                    AppendReply::accepted(NodeId(3), LogIndex(2)),
                ],
            ),
            Step::replies(
                "New majority commits the configuration and no-op",
                vec![AppendReply::accepted(NodeId(4), LogIndex(2))],
            ),
        ],
        expected: (Term(3), Role::Leader, LogIndex(2), LogIndex(2), 0),
    }
}
