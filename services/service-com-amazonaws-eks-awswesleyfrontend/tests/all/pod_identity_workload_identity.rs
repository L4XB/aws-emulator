// SPDX-License-Identifier: CC0-1.0

//! The WORKLOAD IDENTITY an EKS Pod Identity association carries, end to end over the
//! wire: what `CreatePodIdentityAssociation` and `UpdatePodIdentityAssociation` accept for
//! it, what every read of the association reports, and what the plane that exchanges a
//! pod's token for credentials is programmed with.
//!
//! The RULE under test: `workloadIdentityConfig` is a member of the association, so what a
//! create states and each update changes is PERSISTED on the association and reported back
//! by every read of it, held to the rules the model states for those members — `enabled` is
//! required on a create and keeps its current value when an update omits it, `templateArn`
//! and `providerArn` travel together and are cleared only while workload identity is
//! disabled, an enabled configuration needs both ARNs, and an enabled configuration and a
//! `targetRoleArn` cannot be on one association — and the provider ARN reaches the EKS Auth
//! plane only while that configuration is ENABLED, which is the only association an
//! exchange reports a `workloadIdentityProviderArn` for.
//!
//! Every suite asserts that rule over a TABLE whose rows differ along what it generalises
//! over: which members the request carries, whether the association already held a
//! configuration, whether the result is enabled, and whether the association names a target
//! role.
//!
//! The EKS Auth plane is mounted beside the control plane over ONE shared engine (the
//! Kubernetes API suite's own builder), because the provider ARN an exchange reports is the
//! one THAT plane holds — a value this control plane merely stored would be no evidence
//! that the exchange could report it.

use std::sync::Arc;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    WORKLOAD_IDENTITY_ARNS_TOGETHER, WORKLOAD_IDENTITY_CLEAR_NEEDS_DISABLED,
    WORKLOAD_IDENTITY_ENABLED_REQUIRED, WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS,
    WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE,
};
use service_com_amazonaws_eksauth_eksauthfrontend::state as auth_state;
use smithy_server_runtime::MultiServiceRouter;

// Every harness this suite needs already exists in the crate's test tree, so it is reused
// rather than copied: the cluster driver (`certificate_authority.rs`), the two-plane
// emulator (`kubernetes_api.rs`) and the association drivers
// (`pod_identity_associations.rs`).
use crate::certificate_authority::create_cluster;
use crate::kubernetes_api::emulator_with_pod_identity;
use crate::pod_identity_associations::{
    association_id_of, create_association, describe_association, update_association, ROLE_ARN,
    TARGET_ROLE_ARN,
};

const REGION: &str = "us-west-2";
const CLUSTER: &str = "workload-identity-cluster";

/// The IAM workload identity template and provider a row points an association at. The
/// members are plain strings in the model
/// (`smithy_query(query="shape",shape="WorkloadIdentityConfigRequest")`), so what a row
/// varies is WHICH ARNs it names, never their form.
const TEMPLATE_ARN: &str = "arn:aws:iam::000000000000:workload-identity-template/pods";
const PROVIDER_ARN: &str = "arn:aws:iam::000000000000:workload-identity-provider/pods";
const OTHER_TEMPLATE_ARN: &str = "arn:aws:iam::000000000000:workload-identity-template/other";
const OTHER_PROVIDER_ARN: &str = "arn:aws:iam::000000000000:workload-identity-provider/other";

/// A cluster on an emulator that carries the EKS Auth plane too, with the engine handle so
/// a suite can read what that plane was programmed with.
async fn fixture() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_pod_identity();
    let created = create_cluster(&router, REGION, CLUSTER).await;
    assert_eq!(
        created.status, 200,
        "the fixture cluster must be created, got {:?} {:?}",
        created.status, created.body
    );
    (router, engine)
}

/// A `CreatePodIdentityAssociation` body for the identity `namespace`/`service_account`,
/// with `extra`'s members merged in — the smallest request plus whatever the row states.
fn create_body(
    namespace: &str,
    service_account: &str,
    extra: &serde_json::Value,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "namespace": namespace,
        "serviceAccount": service_account,
        "roleArn": ROLE_ARN,
    });
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        body[member] = value.clone();
    }
    body
}

/// The `workloadIdentityConfig` an answer's association reports, as JSON — `Null` where
/// the association reports none at all.
fn reported(answer: &crate::wire::Answer) -> serde_json::Value {
    answer.association()["workloadIdentityConfig"].clone()
}

/// The provider ARN the EKS Auth plane of the same engine holds for the identity
/// `namespace`/`service_account` of the fixture cluster: the value an exchange of a pod's
/// token reports as `workloadIdentityProviderArn`.
fn programmed_provider_arn(
    engine: &Arc<engine::InMemoryEngine>,
    namespace: &str,
    service_account: &str,
) -> Option<String> {
    let plane = auth_state::service_state(&**engine).expect("the EKS Auth plane is mounted");
    let held = plane.lock();
    held.cluster(CLUSTER)
        .and_then(|cluster| cluster.association_for(namespace, service_account))
        .and_then(|association| association.workload_identity_provider_arn.clone())
}

// ---------------------------------------------------------------------------
// RULE: a create stores the configuration it states, and every read of the
// association reports exactly that.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_created_association_reports_the_workload_identity_it_was_given() {
    let (router, _engine) = fixture().await;

    let cases: Vec<(&str, &str, serde_json::Value, serde_json::Value)> = vec![
        (
            "no workload identity at all",
            "no-config",
            serde_json::json!({}),
            serde_json::Value::Null,
        ),
        (
            "enabled, with both ARNs",
            "enabled",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "enabled": true,
                "templateArn": TEMPLATE_ARN,
                "providerArn": PROVIDER_ARN,
            }),
        ),
        (
            "disabled, with both ARNs stored for later",
            "disabled-with-arns",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": false,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "enabled": false,
                "templateArn": TEMPLATE_ARN,
                "providerArn": PROVIDER_ARN,
            }),
        ),
        (
            "disabled, with no ARNs",
            "disabled",
            serde_json::json!({ "workloadIdentityConfig": { "enabled": false } }),
            serde_json::json!({ "enabled": false }),
        ),
        (
            "disabled, beside a target role",
            "disabled-with-target-role",
            serde_json::json!({
                "targetRoleArn": TARGET_ROLE_ARN,
                "workloadIdentityConfig": { "enabled": false },
            }),
            serde_json::json!({ "enabled": false }),
        ),
    ];

    for (case, service_account, extra, expected) in cases {
        let body = create_body("default", service_account, &extra);
        let created = create_association(&router, REGION, CLUSTER, &body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {:?} {:?}",
            created.status, created.body
        );
        assert_eq!(
            reported(&created),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported(&created)
        );

        // The round trip: a read of the association answers the stored record, not the
        // answer the create happened to build.
        let association_id = association_id_of(&created);
        let described = describe_association(&router, REGION, CLUSTER, &association_id).await;
        assert_eq!(
            reported(&described),
            expected,
            "case {case:?}: a describe must report {expected:?}, got {:?}",
            reported(&described)
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: a create the model's rules do not admit is refused, in that rule's own
// words, and writes nothing.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_create_that_breaks_a_documented_workload_identity_rule_is_refused() {
    let (router, _engine) = fixture().await;

    let cases: Vec<(&str, serde_json::Value, &str)> = vec![
        (
            "a configuration that does not say whether it is enabled",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            WORKLOAD_IDENTITY_ENABLED_REQUIRED,
        ),
        (
            "the template ARN without the provider ARN",
            serde_json::json!({
                "workloadIdentityConfig": { "enabled": true, "templateArn": TEMPLATE_ARN }
            }),
            WORKLOAD_IDENTITY_ARNS_TOGETHER,
        ),
        (
            "the provider ARN without the template ARN",
            serde_json::json!({
                "workloadIdentityConfig": { "enabled": true, "providerArn": PROVIDER_ARN }
            }),
            WORKLOAD_IDENTITY_ARNS_TOGETHER,
        ),
        (
            "enabled with neither ARN",
            serde_json::json!({ "workloadIdentityConfig": { "enabled": true } }),
            WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS,
        ),
        (
            "enabled beside a target role",
            serde_json::json!({
                "targetRoleArn": TARGET_ROLE_ARN,
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                },
            }),
            WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE,
        ),
    ];

    for (case, extra, refusal) in cases {
        let body = create_body("default", "refused-sa", &extra);
        let answer = create_association(&router, REGION, CLUSTER, &body).await;
        assert_eq!(
            answer.error_type.as_deref(),
            Some("InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {:?} {:?}",
            answer.error_type,
            answer.body
        );
        assert_eq!(
            answer.message(),
            refusal,
            "case {case:?}: expected {refusal:?}, got {:?}",
            answer.message()
        );
    }

    // Nothing was written for the identity every refused row named: the pair is still
    // free, which is what a create for it proves.
    let accepted = create_association(
        &router,
        REGION,
        CLUSTER,
        &create_body("default", "refused-sa", &serde_json::json!({})),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "a refused create must leave the identity free, got {:?} {:?}",
        accepted.status, accepted.body
    );
}

// ---------------------------------------------------------------------------
// RULE: an update applies what it states and keeps what it omits, and the
// association reads back that way.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_update_changes_the_workload_identity_it_states_and_keeps_the_rest() {
    let (router, _engine) = fixture().await;

    let cases: Vec<(&str, &str, serde_json::Value, serde_json::Value, serde_json::Value)> = vec![
        (
            "enable an association that had no configuration",
            "enable-fresh",
            serde_json::json!({}),
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "enabled": true,
                "templateArn": TEMPLATE_ARN,
                "providerArn": PROVIDER_ARN,
            }),
        ),
        (
            "enable an association that already holds the ARNs",
            "enable-held",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": false,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({ "workloadIdentityConfig": { "enabled": true } }),
            serde_json::json!({
                "enabled": true,
                "templateArn": TEMPLATE_ARN,
                "providerArn": PROVIDER_ARN,
            }),
        ),
        (
            "disable, which keeps the ARNs",
            "disable",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({ "workloadIdentityConfig": { "enabled": false } }),
            serde_json::json!({
                "enabled": false,
                "templateArn": TEMPLATE_ARN,
                "providerArn": PROVIDER_ARN,
            }),
        ),
        (
            "change both ARNs without changing enabled",
            "repoint",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "workloadIdentityConfig": {
                    "templateArn": OTHER_TEMPLATE_ARN,
                    "providerArn": OTHER_PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "enabled": true,
                "templateArn": OTHER_TEMPLATE_ARN,
                "providerArn": OTHER_PROVIDER_ARN,
            }),
        ),
        (
            "clear the ARNs in the request that disables",
            "clear-with-disable",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": false,
                    "templateArn": "",
                    "providerArn": "",
                }
            }),
            serde_json::json!({ "enabled": false }),
        ),
        (
            "clear the ARNs while already disabled",
            "clear-when-disabled",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": false,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "workloadIdentityConfig": { "templateArn": "", "providerArn": "" }
            }),
            serde_json::json!({ "enabled": false }),
        ),
        (
            "an update that says nothing about workload identity",
            "untouched",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({ "roleArn": ROLE_ARN }),
            serde_json::json!({
                "enabled": true,
                "templateArn": TEMPLATE_ARN,
                "providerArn": PROVIDER_ARN,
            }),
        ),
    ];

    for (case, service_account, created_with, update, expected) in cases {
        let body = create_body("default", service_account, &created_with);
        let created = create_association(&router, REGION, CLUSTER, &body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {:?} {:?}",
            created.status, created.body
        );
        let association_id = association_id_of(&created);

        let updated = update_association(&router, REGION, CLUSTER, &association_id, &update).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be accepted, got {:?} {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            reported(&updated),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported(&updated)
        );

        let described = describe_association(&router, REGION, CLUSTER, &association_id).await;
        assert_eq!(
            reported(&described),
            expected,
            "case {case:?}: a describe must report {expected:?}, got {:?}",
            reported(&described)
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: an update the model's rules do not admit is refused in that rule's own
// words and changes nothing — including one that would leave an enabled
// configuration beside a target role.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_update_that_breaks_a_documented_workload_identity_rule_is_refused() {
    let (router, _engine) = fixture().await;

    let cases: Vec<(&str, serde_json::Value, serde_json::Value, &str)> = vec![
        (
            "clearing the ARNs while workload identity stays enabled",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "workloadIdentityConfig": { "templateArn": "", "providerArn": "" }
            }),
            WORKLOAD_IDENTITY_CLEAR_NEEDS_DISABLED,
        ),
        (
            "changing one ARN only",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({
                "workloadIdentityConfig": { "providerArn": OTHER_PROVIDER_ARN }
            }),
            WORKLOAD_IDENTITY_ARNS_TOGETHER,
        ),
        (
            "enabling an association that has no ARNs",
            serde_json::json!({}),
            serde_json::json!({ "workloadIdentityConfig": { "enabled": true } }),
            WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS,
        ),
        (
            "giving a target role to an association with workload identity enabled",
            serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
            serde_json::json!({ "targetRoleArn": TARGET_ROLE_ARN }),
            WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE,
        ),
        (
            "enabling workload identity on an association that keeps its target role",
            serde_json::json!({
                "targetRoleArn": TARGET_ROLE_ARN,
                "workloadIdentityConfig": {
                    "enabled": false,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                },
            }),
            serde_json::json!({ "workloadIdentityConfig": { "enabled": true } }),
            WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE,
        ),
    ];

    for (index, (case, created_with, update, refusal)) in cases.into_iter().enumerate() {
        let service_account = format!("refused-update-{index}");
        let body = create_body("default", &service_account, &created_with);
        let created = create_association(&router, REGION, CLUSTER, &body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be accepted, got {:?} {:?}",
            created.status, created.body
        );
        let association_id = association_id_of(&created);

        let answer = update_association(&router, REGION, CLUSTER, &association_id, &update).await;
        assert_eq!(
            answer.error_type.as_deref(),
            Some("InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {:?} {:?}",
            answer.error_type,
            answer.body
        );
        assert_eq!(
            answer.message(),
            refusal,
            "case {case:?}: expected {refusal:?}, got {:?}",
            answer.message()
        );

        // A refused update leaves the whole association as it was.
        let described = describe_association(&router, REGION, CLUSTER, &association_id).await;
        assert_eq!(
            described.association(),
            created.association(),
            "case {case:?}: a refused update must change nothing, got {:?}",
            described.association()
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the plane that exchanges a pod's token holds the association's provider
// ARN only while workload identity is ENABLED on it — the control plane's answer
// alone is no evidence that an exchange could report it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_exchange_plane_holds_the_provider_arn_only_while_it_is_enabled() {
    let (router, engine) = fixture().await;
    let service_account = "exchanged-sa";

    let created = create_association(
        &router,
        REGION,
        CLUSTER,
        &create_body(
            "default",
            service_account,
            &serde_json::json!({
                "workloadIdentityConfig": {
                    "enabled": true,
                    "templateArn": TEMPLATE_ARN,
                    "providerArn": PROVIDER_ARN,
                }
            }),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the create must be accepted, got {:?} {:?}",
        created.status, created.body
    );
    let association_id = association_id_of(&created);

    // Each row is an update of the association, and what the plane must hold afterwards.
    let cases: Vec<(&str, Option<serde_json::Value>, Option<&str>)> = vec![
        ("created with workload identity enabled", None, Some(PROVIDER_ARN)),
        (
            "disabled, so its ARNs are not in effect",
            Some(serde_json::json!({
                "workloadIdentityConfig": { "enabled": false }
            })),
            None,
        ),
        (
            "enabled again from the ARNs it kept",
            Some(serde_json::json!({
                "workloadIdentityConfig": { "enabled": true }
            })),
            Some(PROVIDER_ARN),
        ),
        (
            "re-pointed at another provider while enabled",
            Some(serde_json::json!({
                "workloadIdentityConfig": {
                    "templateArn": OTHER_TEMPLATE_ARN,
                    "providerArn": OTHER_PROVIDER_ARN,
                }
            })),
            Some(OTHER_PROVIDER_ARN),
        ),
    ];

    for (case, update, expected) in cases {
        if let Some(update) = update {
            let updated =
                update_association(&router, REGION, CLUSTER, &association_id, &update).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: the update must be accepted, got {:?} {:?}",
                updated.status, updated.body
            );
        }
        let held = programmed_provider_arn(&engine, "default", service_account);
        assert_eq!(
            held.as_deref(),
            expected,
            "case {case:?}: expected the plane to hold {expected:?}, got {held:?}"
        );
    }
}
