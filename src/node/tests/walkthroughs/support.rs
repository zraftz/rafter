//! Scripted inputs and checkpoints, using the public production transition boundary.

pub(super) use super::steps::{AppendReply, ReplyOutcome, Step};
pub(super) use crate::*;

pub(super) struct Scenario {
    pub name: &'static str,

    pub node: Node,
    pub steps: Vec<Step>,
    pub expected: (Term, Role, LogIndex, LogIndex, usize),
}

pub(super) fn config(id: u64, peers: &[u64]) -> NodeConfig {
    // The replay uses fixed timeouts so each checkpoint has a known tick.
    NodeConfig::new(NodeId(id), peers.iter().copied().map(NodeId).collect(), 10)
        .expect("walkthrough config is valid")
        .with_election_jitter_ticks(0)
}

pub(super) fn message(from: u64, message: Message) -> Input {
    Input::Message {
        from: NodeId(from),
        message,
    }
}

pub(super) fn pre_vote_granted(from: u64, term: u64) -> Input {
    message(
        from,
        Message::PreVoteResponse(PreVoteResponse {
            term: Term(term),
            voter_id: NodeId(from),
            vote_granted: true,
        }),
    )
}

pub(super) fn vote_granted(from: u64, term: u64) -> Input {
    message(
        from,
        Message::RequestVoteResponse(RequestVoteResponse {
            term: Term(term),
            voter_id: NodeId(from),
            vote_granted: true,
        }),
    )
}

pub(super) fn campaign(term: u64) -> Vec<Step> {
    vec![
        Step::inputs("Election timeout starts pre-vote", vec![Input::Tick; 10]),
        Step::inputs(
            "Pre-vote quorum starts a binding election",
            vec![pre_vote_granted(2, term)],
        ),
        Step::inputs(
            "Binding quorum elects a leader and appends its no-op",
            vec![vote_granted(2, term)],
        ),
    ]
}

pub(super) fn bootstrap(term: u64, commit: u64, log: Vec<BootstrapLogEntry>) -> Node {
    Node::from_bootstrap_applied_through(
        config(1, &[2, 3]),
        BootstrapState {
            current_term: Term(term),
            voted_for: None,
            commit_index: LogIndex(commit),
            committed_configuration: None,
            snapshot: None,
            log,
        },
        LogIndex(commit),
    )
    .unwrap()
}
