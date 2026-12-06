//! Election timeout validation, deterministic jitter, and overflow behavior.

use std::collections::VecDeque;

use super::*;

#[test]
fn zero_election_timeout_is_rejected() {
    assert_eq!(
        NodeConfig::new(NodeId(1), vec![NodeId(2)], 0).unwrap_err(),
        NodeConfigError::ZeroElectionTimeout
    );
    assert_eq!(
        NodeConfig::new_non_voter(NodeId(4), vec![NodeId(1)], 0).unwrap_err(),
        NodeConfigError::ZeroElectionTimeout
    );
}
#[test]
fn election_jitter_is_deterministic_and_spreads_symmetric_nodes() {
    let jittered = |id: u64| {
        let peers: Vec<NodeId> = [1, 2, 3]
            .into_iter()
            .filter(|peer| *peer != id)
            .map(NodeId)
            .collect();
        Node::new(
            NodeConfig::new(NodeId(id), peers, 4)
                .expect("valid config")
                .with_election_jitter_ticks(7),
        )
    };
    // Same id, same term: replays are exact.
    let mut first = jittered(1);
    let mut second = jittered(1);
    let ticks_until_candidacy = |node: &mut Node| {
        let mut ticks = 0;
        while node.role() == Role::Follower {
            let _ = node.step(Input::Tick);
            ticks += 1;
            assert!(ticks < 64, "node must eventually campaign");
        }
        ticks
    };
    assert_eq!(
        ticks_until_candidacy(&mut first),
        ticks_until_candidacy(&mut second)
    );

    // Symmetric peers diverge for at least one of several ids, breaking ties.
    let mut node_one = jittered(1);
    let mut node_two = jittered(2);
    let one = ticks_until_candidacy(&mut node_one);
    let two = ticks_until_candidacy(&mut node_two);
    assert!(
        one != two || {
            // Extremely unlikely with a 0..=7 spread, but if equal in term
            // one, the next term must diverge for some id: check id 3 too.
            let mut node_three = jittered(3);
            ticks_until_candidacy(&mut node_three) != one
        },
        "jitter must spread symmetric candidates"
    );

    // Jitter never fires before the base timeout.
    assert!(one >= 4 && two >= 4);
}
#[test]
fn maximum_election_jitter_does_not_overflow() {
    let mut first = Node::new(
        NodeConfig::new(NodeId(1), vec![NodeId(2)], 1)
            .expect("valid config")
            .with_election_jitter_ticks(u64::MAX),
    );
    let mut second = Node::new(
        NodeConfig::new(NodeId(1), vec![NodeId(2)], 1)
            .expect("valid config")
            .with_election_jitter_ticks(u64::MAX),
    );

    assert_eq!(first.step(Input::Tick), second.step(Input::Tick));
    assert_eq!(first.role(), second.role());
}
#[test]
fn election_jitter_saturates_base_plus_offset_overflow() {
    for id in 1..=32 {
        let mut node = Node::new(
            NodeConfig::new(NodeId(id), Vec::new(), u64::MAX - 1)
                .expect("valid config")
                .with_election_jitter_ticks(7),
        );
        node.election.set_elapsed(u64::MAX - 1);
        let _ = node.step(Input::Tick);
    }
}
#[test]
fn election_elapsed_saturates_before_timeout_check() {
    let mut node = Node::new(
        NodeConfig::new(NodeId(1), vec![NodeId(2)], u64::MAX)
            .expect("valid config")
            .with_pre_vote(false),
    );
    node.election.set_elapsed(u64::MAX);

    let outputs = node.step(Input::Tick);

    assert_eq!(node.role(), Role::Candidate);
    assert_eq!(outputs.len(), 1);
}

#[test]
fn default_jitter_elects_and_commits_in_an_equal_rate_cluster() {
    assert_equal_rate_cluster_elects([1, 2, 3], None);
}

#[test]
fn voters_promoted_from_a_singleton_elect_after_the_first_leader_stops() {
    let first = NodeId(1);
    let learners = [NodeId(2), NodeId(3)];
    let new_learner = |id| {
        Node::new(NodeConfig::new_non_voter(id, vec![first], 8).expect("valid joining config"))
    };
    let mut nodes = [
        Node::new(NodeConfig::new(first, Vec::new(), 8).expect("valid singleton config")),
        new_learner(learners[0]),
        new_learner(learners[1]),
    ];
    for _ in 0..8 {
        tick_cluster(&mut nodes);
    }
    assert_eq!(nodes[0].role(), Role::Leader);

    for learner_id in learners {
        step_replica(&mut nodes, 0, Input::AddLearner { learner_id });
        let promotion_barrier = nodes[0]
            .promotion_barrier(learner_id)
            .expect("the leader issued a barrier for the caught-up learner");
        step_replica(
            &mut nodes,
            0,
            Input::PromoteLearner {
                learner_id,
                promotion_barrier,
            },
        );
        step_replica(&mut nodes, 0, Input::LeaveJoint);
    }

    // The same heartbeat announces the committed membership and resets both
    // followers' election timers. The surviving link then delivers every send.
    step_replica(&mut nodes, 0, Input::Tick);
    let grown = MembershipConfig::stable(
        MembershipSet::new(vec![first, learners[0], learners[1]], Vec::new())
            .expect("valid grown membership"),
    );
    let commit_before_failover = nodes[0].commit_index();
    assert_eq!(commit_before_failover, nodes[0].last_log_index());
    for node in &nodes {
        assert_eq!(node.committed_membership(), grown);
        assert_eq!(node.commit_index(), commit_before_failover);
    }

    let survivors = &mut nodes[1..];
    let leader_index = (0..128)
        .find_map(|_| {
            tick_cluster(survivors);
            survivors.iter().position(|node| {
                node.role() == Role::Leader && node.commit_index() > commit_before_failover
            })
        })
        .expect("the remaining voters elect a leader and commit its no-op");
    let replacement_noop = survivors[leader_index].commit_index();
    step_replica(
        survivors,
        leader_index,
        Input::ClientProposal {
            payload: b"after failover".to_vec(),
        },
    );
    assert_eq!(
        survivors[leader_index].commit_index(),
        replacement_noop.next()
    );
}

#[test]
fn power_of_two_jitter_range_separates_ids_with_the_same_low_bits() {
    assert_equal_rate_cluster_elects([1, 9, 17], Some(7));
}

#[test]
fn retrying_pre_votes_draws_new_timeouts_in_the_same_term() {
    let mut node = Node::new(
        NodeConfig::new(NodeId(1), vec![NodeId(2), NodeId(3)], 8)
            .expect("valid config")
            .with_election_jitter_ticks(7),
    );
    let mut intervals = Vec::new();
    let mut elapsed = 0;
    for _ in 0..128 {
        elapsed += 1;
        if node.step(Input::Tick).iter().any(|output| {
            matches!(
                output,
                Output::Send {
                    message: Message::PreVote(_),
                    ..
                }
            )
        }) {
            intervals.push(elapsed);
            elapsed = 0;
        }
    }

    assert_eq!(node.current_term(), Term(0));
    assert!(intervals.len() >= 4);
    assert!(intervals.iter().all(|ticks| (8..=15).contains(ticks)));
    assert!(intervals.windows(2).any(|pair| pair[0] != pair[1]));
}

fn assert_equal_rate_cluster_elects(ids: [u64; 3], jitter: Option<u64>) {
    let mut nodes = ids.map(|id| {
        let peers = ids
            .into_iter()
            .filter(|peer| *peer != id)
            .map(NodeId)
            .collect();
        let mut config = NodeConfig::new(NodeId(id), peers, 8).expect("valid config");
        if let Some(jitter) = jitter {
            config = config.with_election_jitter_ticks(jitter);
        }
        Node::new(config)
    });

    for _ in 0..128 {
        tick_cluster(&mut nodes);
        if nodes
            .iter()
            .any(|node| node.role() == Role::Leader && node.commit_index() == LogIndex(1))
        {
            return;
        }
    }
    panic!("the cluster must elect a leader and commit its no-op");
}

type PendingMessage = (NodeId, NodeId, Message);

fn tick_cluster(nodes: &mut [Node]) {
    let mut queue = VecDeque::new();
    // The clocks advance together, then the reliable FIFO link delivers
    // every message generated by that tick before the next one.
    for node in &mut *nodes {
        queue_sends(node, Input::Tick, &mut queue);
    }
    deliver_messages(nodes, queue);
}

fn step_replica(nodes: &mut [Node], index: usize, input: Input) {
    let mut queue = VecDeque::new();
    queue_sends(&mut nodes[index], input, &mut queue);
    deliver_messages(nodes, queue);
}

fn queue_sends(node: &mut Node, input: Input, queue: &mut VecDeque<PendingMessage>) {
    let from = node.id();
    queue.extend(
        node.step(input)
            .into_iter()
            .filter_map(|output| match output {
                Output::Send { to, message } => Some((from, to, message)),
                _ => None,
            }),
    );
}

fn deliver_messages(nodes: &mut [Node], mut queue: VecDeque<PendingMessage>) {
    for _ in 0..128 {
        let Some((from, to, message)) = queue.pop_front() else {
            return;
        };
        // Stopped nodes are absent from the live set. All other sends arrive.
        if let Some(node) = nodes.iter_mut().find(|node| node.id() == to) {
            queue_sends(node, Input::Message { from, message }, &mut queue);
        }
    }
    assert!(queue.is_empty(), "the message queue must quiesce");
}
