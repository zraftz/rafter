//! Prepared local-snapshot ownership and deferred-retirement scenarios.

use super::*;

#[test]
fn prepared_local_snapshot_is_inert_until_committed() {
    let mut node = applied_node(10, 1);
    let snapshot = test_snapshot(8, 1, 1, b"prepared");
    let before = NodeSnapshotState::of(&node);

    let prepared = node
        .prepare_local_snapshot_install(snapshot.clone())
        .expect("the valid transition prepares");
    drop(prepared);

    assert_eq!(NodeSnapshotState::of(&node), before);
    let outputs = node
        .prepare_local_snapshot_install(snapshot.clone())
        .expect("the unchanged node prepares again")
        .commit();
    assert!(outputs.is_empty());
    assert_eq!(node.snapshot(), Some(&snapshot));
    assert_eq!(node.snapshot_index(), LogIndex(8));
    assert_eq!(node.last_log_index(), LogIndex(10));
    node.validate_derived_state()
        .expect("the prepared transition commits valid derived state");
}

#[test]
fn prepared_local_snapshot_can_return_retired_entries_for_deferred_drop() {
    let mut node = applied_node(10, 1);
    let snapshot = test_snapshot(8, 1, 1, b"prepared");

    let (outputs, retired) = node
        .prepare_local_snapshot_install(snapshot.clone())
        .expect("the valid transition prepares")
        .commit_with_retired_entries();

    assert!(outputs.is_empty());
    assert_eq!(retired.len(), 8);
    assert_eq!(retired.payload_bytes(), 56);
    assert_eq!(node.snapshot(), Some(&snapshot));
    assert_eq!(node.last_log_index(), LogIndex(10));
    node.validate_derived_state()
        .expect("deferred retirement leaves derived state valid");

    let (_, rerecorded) = node
        .prepare_local_snapshot_install(snapshot)
        .expect("the installed boundary prepares again")
        .commit_with_retired_entries();
    assert!(rerecorded.is_empty());
}

#[test]
fn committed_local_snapshot_abandons_pending_inbound_transfer() {
    let mut node = applied_node(10, 1);
    let incoming = test_snapshot(11, 1, 1, b"future snapshot");
    node.resume_pending_snapshot_transfer(PendingSnapshotTransfer {
        leader_id: NodeId(1),
        transfer_id: incoming.transfer_id(),
        metadata: incoming.metadata.clone(),
        total_payload_len: incoming.application_payload_len,
        application_payload_crc32: incoming.application_payload_crc32,
        received_len: 4,
    })
    .expect("partial inbound transfer resumes");
    assert!(node.pending_snapshot_transfer().is_some());

    let _ = node
        .prepare_local_snapshot_install(test_snapshot(8, 1, 1, b"local snapshot"))
        .expect("local snapshot prepares")
        .commit();

    assert_eq!(node.pending_snapshot_transfer(), None);
    node.validate_derived_state()
        .expect("abandoning the inbound transfer leaves valid state");
}

fn config() -> NodeConfig {
    NodeConfig::new(NodeId(2), vec![NodeId(1), NodeId(3)], 3).expect("test config is valid")
}

fn applied_reconfiguration() -> Node {
    let old = MembershipSet::new(vec![NodeId(1), NodeId(2), NodeId(3)], Vec::new())
        .expect("old membership is valid");
    let new = MembershipSet::new(vec![NodeId(1), NodeId(2)], Vec::new())
        .expect("new membership is valid");
    let mut node = Node::from_bootstrap(
        config(),
        BootstrapState {
            current_term: Term(1),
            voted_for: None,
            commit_index: LogIndex(3),
            committed_configuration: None,
            snapshot: None,
            log: vec![
                BootstrapLogEntry::application(LogIndex(1), Term(1), b"first".to_vec()),
                BootstrapLogEntry::configuration(
                    LogIndex(2),
                    Term(1),
                    ConfigurationEntry::joint(
                        ConfigurationId(1),
                        JointMembership::new(old, new.clone()),
                    ),
                ),
                BootstrapLogEntry::configuration(
                    LogIndex(3),
                    Term(1),
                    ConfigurationEntry::stable(ConfigurationId(2), new),
                ),
            ],
        },
    )
    .expect("committed reconfiguration is valid");
    let _ = node.drain_committed_outputs();
    node
}

#[test]
fn local_snapshot_requires_dynamic_membership_and_recovers_it_after_restart() {
    let mut node = applied_reconfiguration();
    let boundary = LogIndex(3);
    let membership = node.committed_membership();
    let configuration = node.committed_configuration_state();
    assert!(!membership.contains_voter(NodeId(3)));
    assert_eq!(configuration.map(|state| state.index), Some(boundary));
    let mut snapshot = test_snapshot(3, 1, 1, b"state through the reconfiguration");

    assert_refused_and_unchanged(
        &mut node,
        snapshot.clone(),
        &crate::LocalSnapshotInstallError::MissingCommittedConfiguration {
            snapshot_index: boundary,
        },
    );

    snapshot.metadata =
        snapshot
            .metadata
            .with_committed_configuration(SnapshotCommittedConfiguration::new(
                configuration,
                membership.clone(),
            ));
    let _ = node
        .prepare_local_snapshot_install(snapshot.clone())
        .expect("the descriptor carries the compacted membership and identity")
        .commit();
    assert_eq!(node.snapshot(), Some(&snapshot));
    assert_eq!(node.effective_membership(), membership);

    let recovered = Node::from_bootstrap(
        config(),
        BootstrapState {
            current_term: node.current_term(),
            voted_for: node.voted_for(),
            commit_index: node.commit_index(),
            committed_configuration: node.committed_configuration_state(),
            snapshot: node.snapshot().cloned(),
            log: Vec::new(),
        },
    )
    .expect("a snapshot accepted by local install preserves its durable membership");
    assert_eq!(recovered.snapshot(), Some(&snapshot));
    assert_eq!(recovered.effective_membership(), membership);
    assert_eq!(recovered.committed_configuration_state(), configuration);
}

#[test]
fn local_snapshot_cannot_erase_a_membership_only_boundary() {
    let snapshot = test_snapshot_with_committed_voters(3, 1, 1, b"state", &[1, 2]);
    let mut node = Node::from_bootstrap(
        config(),
        BootstrapState {
            current_term: Term(1),
            voted_for: None,
            commit_index: LogIndex(3),
            committed_configuration: None,
            snapshot: Some(snapshot),
            log: Vec::new(),
        },
    )
    .expect("the prior snapshot contains the roster without an identity");

    assert_eq!(node.committed_configuration_state(), None);
    assert_refused_and_unchanged(
        &mut node,
        test_snapshot(3, 1, 1, b"state"),
        &crate::LocalSnapshotInstallError::MissingCommittedConfiguration {
            snapshot_index: LogIndex(3),
        },
    );
}

#[test]
fn local_snapshot_preserves_configuration_identity_when_the_roster_matches_startup() {
    let config = config();
    let boundary = LogIndex(3);
    let configuration = CommittedConfiguration {
        index: boundary,
        config_id: ConfigurationId(2),
    };
    let mut snapshot = test_snapshot(3, 1, 1, b"state");
    snapshot.metadata =
        snapshot
            .metadata
            .with_committed_configuration(SnapshotCommittedConfiguration::new(
                Some(configuration),
                config.static_membership(),
            ));
    let mut node = Node::from_bootstrap(
        config,
        BootstrapState {
            current_term: Term(1),
            voted_for: None,
            commit_index: boundary,
            committed_configuration: Some(configuration),
            snapshot: Some(snapshot),
            log: Vec::new(),
        },
    )
    .expect("the snapshot names a committed configuration");

    assert_refused_and_unchanged(
        &mut node,
        test_snapshot(3, 1, 1, b"state"),
        &crate::LocalSnapshotInstallError::MissingCommittedConfiguration {
            snapshot_index: boundary,
        },
    );
}

#[test]
fn local_snapshot_before_the_reconfiguration_can_use_startup_membership() {
    let mut node = applied_reconfiguration();
    let membership = node.effective_membership();

    let _ = node
        .install_local_snapshot(test_snapshot(1, 1, 1, b"state before the reconfiguration"))
        .expect("a later retained configuration does not belong to this boundary");

    assert_eq!(node.snapshot_committed_membership(), None);
    assert_eq!(node.effective_membership(), membership);
}
