//! Test adapter for recording production-core observations.
//! Mounted as a unit-test module for private state access.

#[path = "../../src/node/tests/walkthroughs/append_membership.rs"]
mod append_membership;
#[path = "../../src/node/tests/walkthroughs/election_write.rs"]
mod election_write;
#[path = "../../src/node/tests/walkthroughs/observation.rs"]
mod observation;
#[path = "../../src/node/tests/walkthroughs/read_barrier.rs"]
mod read_barrier;
#[path = "../../src/node/tests/walkthroughs/replies_test.rs"]
mod replies_test;
#[path = "../../src/node/tests/walkthroughs/steps.rs"]
mod steps;
#[path = "../../src/node/tests/walkthroughs/support.rs"]
mod support;

use support::Scenario;

fn scenarios() -> Vec<Scenario> {
    vec![
        election_write::election_and_write(),
        election_write::higher_term_rejection(),
        read_barrier::scenario(),
        append_membership::append_conflict(),
        append_membership::joint_quorum(),
    ]
}

#[test]
fn production_transitions_match_reviewed_observations() {
    let observations = observation::replay(scenarios());
    let expected = include_str!("../../src/node/tests/walkthroughs/observations.txt");
    // Report the first changed field without dumping a whole transcript.
    assert_eq!(observations.lines().count(), expected.lines().count());
    for (line, (actual, expected)) in observations.lines().zip(expected.lines()).enumerate() {
        assert_eq!(actual, expected, "transition observation line {}", line + 1);
    }
}
