// SPDX-License-Identifier: CC0-1.0

use service_com_amazonaws_ssoadmin_swbexternalservice::{service::member, state};
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn separate_member_is_opt_in_and_cannot_be_replaced() {
    let center = engine::InMemoryEngine::new();
    let account = engine::InMemoryEngine::new();
    assert!(!member::enable(&center, &center));
    assert!(member::enable(&center, &account));
    assert!(!member::enable(&center, &engine::InMemoryEngine::new()));
}

#[test]
fn missing_member_snapshot_cannot_advance_a_copy() {
    for linked in [false, true] {
        let center = engine::InMemoryEngine::new();
        let account = engine::InMemoryEngine::new();
        if linked {
            assert!(member::enable(&center, &account));
        }
        let state = state::service_state(&center).unwrap();
        let mut store = state.lock();
        let before = UNIX_EPOCH + Duration::from_secs(10);
        let due = before + Duration::from_secs(1);
        let id = String::from("fixture");
        let account_id = engine::emulator_account_id().to_string();
        store.permission_sets.insert(
            id.clone(),
            state::PermissionSetRecord {
                permission_set_arn: id.clone(),
                instance_arn: id.clone(),
                name: "Evidence".to_owned(),
                description: None,
                created_date: before.into(),
                session_duration: None,
                relay_state: None,
                tags: Vec::new(),
                managed_policies: Vec::new(),
                customer_managed_policies: Default::default(),
                inline_policy: None,
                permissions_boundary: None,
            },
        );
        store.record_permission_set_provisioning(
            state::PermissionSetProvisioningRecord {
                member_snapshot: None,
                instance_arn: id.clone(),
                permission_set_arn: id.clone(),
                request_id: id.clone(),
                account_id: Some(account_id.clone()),
                accounts: [account_id].into(),
                revision: id.clone(),
                created_date: before.into(),
                succeeded_due: due,
                failure_reason: None,
                applied: false,
            },
            before,
        );
        store.on_request("us-east-1", before);
        assert_eq!(
            store
                .permission_set_provisioning(&id, &id)
                .unwrap()
                .status(before),
            "IN_PROGRESS"
        );
        for _ in 0..2 {
            store.on_request("us-east-1", due);
            let record = store.permission_set_provisioning(&id, &id).unwrap();
            assert!(record.applied);
            assert_eq!(
                record.status(due),
                if linked { "FAILED" } else { "SUCCEEDED" }
            );
            assert_eq!(record.failure_reason.is_some(), linked);
        }
    }
}
