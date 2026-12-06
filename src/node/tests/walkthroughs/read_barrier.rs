//! Delayed echoes, rejection contact, and term changes in a read barrier.

use super::support::*;

pub(super) fn scenario() -> Scenario {
    let mut steps = campaign(1);
    steps.extend([
        Step::replies(
            "Commit the leader's no-op",
            vec![AppendReply::accepted(NodeId(2), LogIndex(1))],
        ),
        Step::inputs(
            "Two reads register together",
            vec![
                Input::ReadIndex { read_id: ReadId(1) },
                Input::ReadIndex { read_id: ReadId(2) },
            ],
        ),
        Step::replies(
            "A delayed echo cannot confirm the new reads",
            vec![AppendReply {
                follower: NodeId(2),
                through: LogIndex(1),
                sequence: Some(1),
                outcome: ReplyOutcome::Accepted,
            }],
        ),
        Step::replies(
            "A fresh rejection confirms contact",
            vec![AppendReply {
                follower: NodeId(2),
                through: LogIndex(1),
                sequence: Some(2),
                outcome: ReplyOutcome::Rejected { term: Term(1) },
            }],
        ),
        Step::inputs(
            "A later read needs another confirmation",
            vec![Input::ReadIndex { read_id: ReadId(3) }],
        ),
        Step::replies(
            "A higher term cancels pending reads",
            vec![AppendReply {
                follower: NodeId(2),
                through: LogIndex(1),
                sequence: None,
                outcome: ReplyOutcome::Rejected { term: Term(2) },
            }],
        ),
    ]);
    Scenario {
        name: "Read barriers and acknowledgement meanings",

        node: Node::new(config(1, &[2, 3])),
        steps,
        expected: (Term(2), Role::Follower, LogIndex(1), LogIndex(1), 0),
    }
}
