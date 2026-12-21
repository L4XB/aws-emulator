// SPDX-License-Identifier: CC0-1.0

//! Which error CLASS `ApplyPendingMaintenanceAction` answers an unresolvable
//! `ResourceIdentifier` with, driven end to end over the awsQuery wire.
//!
//! RULE: the class FOLLOWS what the value addresses. An ARN of this service whose resource type
//! is a DB instance's (`db`) or a DB cluster's (`cluster`) ADDRESSES a resource this call acts on,
//! so one naming a resource this endpoint does not hold is answered with the operation's modelled
//! `ResourceNotFoundFault`
//! (`smithy_query(query="operation", operation="ApplyPendingMaintenanceAction")` lists it at
//! httpError 404 with awsQueryError code `ResourceNotFoundFault`) and the fixed text
//! `Resource not found: ` followed by the resource identifier the ARN carries. Every other
//! unresolvable value — an ARN of a type that carries no maintenance action, another
//! vendor's ARN, a value that is no ARN at all — is judged as a PARAMETER VALUE: HTTP 400 with
//! the Query API's `InvalidParameterValue` and the fixed text `Unknown resource: ` followed by the
//! value the member carried, WHOLE.
//!
//! The rows differ along what the rule generalises over: the ARN resource type (`db`, `cluster`
//! and the types that carry no maintenance action), the partition, region and account the ARN
//! names, the form of the value (an ARN, a bare identifier, a value that is no identifier at
//! all), and whether the account holds a resource of that kind at all. The contrast is the
//! stored resources' own ARNs, which are SERVED — so the rows above are about the value and not
//! about the call.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::{cluster_arn, create_available_cluster};
use crate::db_instances::{call, emulator, expect_error, expect_ok, text, wait_for_settle, REGION};

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The code and the fixed half of each sentence, written out here rather than read off the
/// crate under test.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const UNKNOWN_RESOURCE: &str = "Unknown resource: ";
const RESOURCE_NOT_FOUND_FAULT: &str = "ResourceNotFoundFault";
const RESOURCE_NOT_FOUND: &str = "Resource not found: ";

/// The DB instance and the DB cluster this suite stands up, so every row below is answered for
/// the value it carries rather than because the account holds nothing of that kind.
const STORED_INSTANCE: &str = "emu-maint-class-instance";
const STORED_CLUSTER: &str = "emu-maint-class-cluster";

/// The ARN a stored DB instance of [`REGION`] reports for itself.
fn instance_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{identifier}")
}

/// `ApplyPendingMaintenanceAction` over `resource`, with one documented action and opt-in
/// pairing, so nothing but the identifier can decide the answer.
async fn apply(router: &MultiServiceRouter, resource: &str) -> (u16, String) {
    call(
        router,
        "ApplyPendingMaintenanceAction",
        &[
            ("ResourceIdentifier", resource),
            ("ApplyAction", "system-update"),
            ("OptInType", "immediate"),
        ],
    )
    .await
}

/// RULE: an unresolvable value that ADDRESSES a DB instance or a DB cluster is the modelled
/// not-found fault naming that resource; every other unresolvable value — whatever resource type
/// its ARN names, and whether it is an ARN at all — is refused as the value it carried at HTTP 400.
#[tokio::test]
async fn an_unresolvable_identifier_is_reported_by_the_resource_it_addresses() {
    let router = emulator();
    create_available_cluster(&router, STORED_CLUSTER, "aurora-postgresql", &[]).await;
    expect_ok(
        "the instance the control resolves against",
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", STORED_INSTANCE),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    wait_for_settle();

    // (case, the value the request carries, the resource identifier it ADDRESSES when its ARN
    // names a maintained resource, else the resource identifier inside it — the part a parameter
    // refusal's sentence must NOT shrink to — and whether it addresses a maintained resource)
    let rows: Vec<(&str, String, Option<&str>, bool)> = vec![
        (
            "a DB instance ARN for an instance that was never created",
            instance_arn("emu-maint-class-absent"),
            Some("emu-maint-class-absent"),
            true,
        ),
        (
            "a DB cluster ARN for a cluster that was never created",
            cluster_arn("emu-maint-class-absent-cluster"),
            Some("emu-maint-class-absent-cluster"),
            true,
        ),
        (
            "the stored instance's identifier under the cluster resource type",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{STORED_INSTANCE}"),
            Some(STORED_INSTANCE),
            true,
        ),
        (
            "the stored instance's ARN in another region",
            format!("arn:aws:rds:eu-west-1:{ACCOUNT}:db:{STORED_INSTANCE}"),
            Some(STORED_INSTANCE),
            true,
        ),
        (
            "the stored cluster's ARN in another account",
            format!("arn:aws:rds:{REGION}:210987654321:cluster:{STORED_CLUSTER}"),
            Some(STORED_CLUSTER),
            true,
        ),
        (
            "a DB instance ARN in the China partition",
            format!("arn:aws-cn:rds:cn-north-1:{ACCOUNT}:db:emu-maint-class-cn"),
            Some("emu-maint-class-cn"),
            true,
        ),
        (
            "a DB snapshot ARN, a resource type that carries no maintenance action",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:snapshot:emu-maint-class-snap"),
            Some("emu-maint-class-snap"),
            false,
        ),
        (
            "another vendor's ARN",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance:i-0a1b2c3d4e5f60718"),
            None,
            false,
        ),
        (
            "the stored instance's bare identifier, which is no ARN",
            STORED_INSTANCE.to_string(),
            None,
            false,
        ),
        (
            "a value of no identifier shape at all",
            "?".to_string(),
            None,
            false,
        ),
    ];

    for (case, resource, inner, addresses_a_maintained_resource) in &rows {
        let answered = apply(&router, resource).await;
        let body = if *addresses_a_maintained_resource {
            let body = expect_error(case, answered, 404, RESOURCE_NOT_FOUND_FAULT);
            let message = text(&body, "Message");
            let addressed = inner.expect("such an ARN carries the identifier it addresses");
            let expected = format!("{RESOURCE_NOT_FOUND}{addressed}");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            body
        } else {
            let body = expect_error(case, answered, 400, INVALID_PARAMETER_VALUE);
            let message = text(&body, "Message");
            let expected = format!("{UNKNOWN_RESOURCE}{resource}");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            if let Some(inner) = inner {
                assert_ne!(
                    message,
                    format!("{UNKNOWN_RESOURCE}{inner}"),
                    "case {case:?}: expected the whole value and not the identifier {inner:?}, \
                     got {message:?}"
                );
            }
            assert!(
                !body.contains(RESOURCE_NOT_FOUND_FAULT),
                "case {case:?}: expected the parameter refusal and not the modelled not-found \
                 fault, got {body}"
            );
            body
        };
        assert_eq!(
            text(&body, "Type"),
            "Sender",
            "case {case:?}: expected a Sender fault, got {body}"
        );
    }

    // The contrast: each stored resource's own ARN is served with its own pending-action
    // report, so the answers above follow from the value and not from the call.
    for (case, resource) in [
        ("the stored instance's ARN", instance_arn(STORED_INSTANCE)),
        ("the stored cluster's ARN", cluster_arn(STORED_CLUSTER)),
    ] {
        let served = expect_ok(case, apply(&router, &resource).await);
        assert_eq!(
            text(&served, "ResourceIdentifier"),
            resource,
            "case {case:?}: expected the report to name the resolved resource, got {served}"
        );
    }
}
