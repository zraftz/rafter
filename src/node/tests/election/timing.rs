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
        let mut queue = VecDeque::new();
        // The clocks advance together, then the reliable FIFO link delivers
        // every message generated by that tick before the next one.
        for node in &mut nodes {
            let outputs = node.step(Input::Tick);
            queue.extend(outputs.into_iter().filter_map(|output| match output {
                Output::Send { to, message } => Some((node.id(), to, message)),
                _ => None,
            }));
        }
        for _ in 0..128 {
            let Some((from, to, message)) = queue.pop_front() else {
                break;
            };
            let node = nodes
                .iter_mut()
                .find(|node| node.id() == to)
                .expect("known peer");
            let outputs = node.step(Input::Message { from, message });
            queue.extend(outputs.into_iter().filter_map(|output| match output {
                Output::Send { to, message } => Some((node.id(), to, message)),
                _ => None,
            }));
        }
        assert!(
            queue.is_empty(),
            "the message queue must quiesce after each tick"
        );
        if nodes
            .iter()
            .any(|node| node.role() == Role::Leader && node.commit_index() == LogIndex(1))
        {
            return;
        }
    }
    panic!("the cluster must elect a leader and commit its no-op");
}
