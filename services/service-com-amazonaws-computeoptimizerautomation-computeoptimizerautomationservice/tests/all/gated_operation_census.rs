// SPDX-License-Identifier: CC0-1.0

//! The CENSUS the enrollment gate's cases are driven from, and the one refusal
//! that comes before every other answer.
//!
//! The rule under test: every operation this service's model binds, except the
//! two enrollment-configuration operations the refusal would make unreadable and
//! unrecoverable, refuses a caller whose account is not opted in with
//! `OptInRequiredException` (HTTP 403) — and it does so before it resolves,
//! against any store, the resource or target the request names. So the table
//! [`crate::enrollment_gate::gated_calls`] every case of that suite iterates is
//! the WHOLE operation surface of the service minus those two, which is asserted
//! here against the model's own list of bound operations rather than against a
//! sentence in a doc comment: a gated operation that is missing from the table
//! would be covered by no case, and a model refresh that binds another operation
//! is exactly when the two can drift apart.
//!
//! The precedence half spans the rule over both operations that carry an
//! `OrganizationTarget` and over every kind of target the union admits,
//! including the one an opted-in caller is refused for (the management account):
//! while the account is not opted in, the gate answers first for all of them.
//!
//! Every case drives the service the way a client does — an awsJson1_0 `POST /`
//! through the same [`MultiServiceRouter`](smithy_server_runtime::MultiServiceRouter)
//! the emulator binary mounts — using the harness `automation_rule_lifecycle`
//! owns.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use super::automation_rule_lifecycle::{
    assert_refused, call, emulator_with_engine, unenrolled_emulator_with_engine,
};
use super::enrollment_gate::{
    gated_calls, GATE_CONFIGURATION_TYPE, GATE_RULE_MODE, UNGATED_OPERATIONS,
};

/// This service's model, as the crate ships it: the one statement of which
/// operations exist.
const MODEL: &str = include_str!(
    "../../smithy-model/com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice.json"
);

/// The two operations that carry an `OrganizationTarget`
/// (`smithy_query(query="operation",operation="PutOrganizationEnrollmentConfiguration")`).
const PUT: &str = "PutOrganizationEnrollmentConfiguration";
const DELETE: &str = "DeleteOrganizationEnrollmentConfiguration";

/// Member account ids and node ids in the forms the `OrganizationTarget` union's
/// two members declare (`^[0-9]{12}$`, and
/// `^(r-[0-9a-z]{4,32}|ou-[0-9a-z]{4,32}-[a-z0-9]{8,32})$`).
const MEMBER_ACCOUNT: &str = "444444444444";
const ROOT: &str = "r-abcd";
const OU: &str = "ou-abcd-33333333";

/// Every operation the model's service shape binds, by the name the wire
/// addresses it under, in ascending order.
fn modelled_operations() -> Vec<String> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's model parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes");
    let mut bound: Vec<String> = shapes
        .values()
        .filter(|shape| shape["type"] == json!("service"))
        .flat_map(|service| service["operations"].as_array().cloned().unwrap_or_default())
        .filter_map(|operation| {
            operation["target"]
                .as_str()
                .and_then(|target| target.split('#').nth(1))
                .map(str::to_string)
        })
        .collect();
    bound.sort();
    bound.dedup();
    bound
}

/// A `PutOrganizationEnrollmentConfiguration` request for `target`.
fn put_request(target: &Value) -> Value {
    json!({"target": target.clone(), "organizationRuleMode": GATE_RULE_MODE})
}

/// A `DeleteOrganizationEnrollmentConfiguration` request for `target`.
fn delete_request(target: &Value) -> Value {
    json!({"target": target.clone(), "configurationTypes": [GATE_CONFIGURATION_TYPE]})
}

/// (case, the `OrganizationTarget` union value, whether the target is the
/// management account): every kind of target the union admits — the management
/// account, another member account, the organization root and an OU — so the
/// gate is asserted over all of them, and the one an opted-in caller is refused
/// is marked, because that refusal is the one the gate stands in front of.
fn target_rows() -> Vec<(String, Value, bool)> {
    vec![
        (
            "the-management-account".to_string(),
            json!({"accountId": state::caller_account_id()}),
            true,
        ),
        (
            "a-member-account".to_string(),
            json!({"accountId": MEMBER_ACCOUNT}),
            false,
        ),
        (
            "the-organization-root".to_string(),
            json!({"organizationalUnitId": ROOT}),
            false,
        ),
        (
            "an-organizational-unit".to_string(),
            json!({"organizationalUnitId": OU}),
            false,
        ),
    ]
}

/// The gate's census is exactly the operations the model binds, minus the two
/// the gate does not cover — in both directions, so neither a gated operation
/// missing from it nor a row naming an operation the model does not bind can
/// pass unnoticed.
#[test]
fn the_census_is_every_modelled_operation_but_the_two_exceptions() {
    let modelled = modelled_operations();
    assert!(
        modelled.len() > UNGATED_OPERATIONS.len() + 1,
        "case \"modelled\": the model must bind the operations this census is about, got \
         {modelled:?}"
    );
    for exception in UNGATED_OPERATIONS {
        assert!(
            modelled.iter().any(|operation| operation == exception),
            "case {exception:?}: the operation the gate does not cover must be one the model \
             binds, got {modelled:?}"
        );
    }

    let census: Vec<String> = gated_calls()
        .iter()
        .map(|(operation, _, _)| (*operation).to_string())
        .collect();
    let mut deduplicated = census.clone();
    deduplicated.sort();
    deduplicated.dedup();
    assert_eq!(
        deduplicated.len(),
        census.len(),
        "case \"duplicate-rows\": each gated operation belongs in the census once, got {census:?}"
    );

    let mut covered = census;
    covered.extend(UNGATED_OPERATIONS.iter().map(|name| (*name).to_string()));
    covered.sort();
    assert_eq!(
        covered, modelled,
        "case \"census\": the census plus the two operations the gate does not cover must be \
         every operation the model binds; add a row to `gated_calls` for each one it is missing. \
         Got {covered:?} against {modelled:?}"
    );
}

/// While the account is not opted in, both organization-configuration writes
/// answer the gate's 403 for EVERY target — including the management account,
/// whose refusal an opted-in caller gets instead: the enrollment gate is
/// answered before the target is resolved against the organization.
#[tokio::test]
async fn the_gate_precedes_the_organization_target_resolution() {
    for (case, target, is_management_account) in target_rows() {
        for (operation, request) in [
            (PUT, put_request(&target)),
            (DELETE, delete_request(&target)),
        ] {
            // One fresh store per row, so each row is judged on its own calls.
            let (unenrolled, _engine) = unenrolled_emulator_with_engine();
            assert_refused(
                call(&unenrolled, operation, &request).await,
                403,
                "OptInRequiredException",
                &format!("{operation}/{case}/not-opted-in"),
            );

            if !is_management_account {
                // What an opted-in caller is answered for a target the rule
                // serves is `management_account_enrollment_target`'s table, not
                // this suite's.
                continue;
            }
            // The one target an opted-in caller IS refused, so the row above
            // shows the gate answering ahead of a refusal that really happens:
            // the modelled 400 the target resolution raises arrives only once
            // the gate is open.
            let (enrolled, _engine) = emulator_with_engine();
            assert_refused(
                call(&enrolled, operation, &request).await,
                400,
                "InvalidParameterValueException",
                &format!("{operation}/{case}/opted-in"),
            );
        }
    }
}
