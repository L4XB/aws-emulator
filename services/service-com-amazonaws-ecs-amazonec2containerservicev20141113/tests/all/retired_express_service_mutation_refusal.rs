// SPDX-License-Identifier: CC0-1.0

//! What a MUTATION of an Express service whose delete has run its course is refused with,
//! driven end to end over HTTP.
//!
//! # The rule under test
//!
//! > `DeleteExpressGatewayService` retires the service — "After all tasks stop, the service
//! > and infrastructure are permanently removed" — so from the instant that drain is due the
//! > `serviceArn` it was addressed by names NO service of the account, exactly as one that was
//! > never created does. A mutation addressed to it is therefore refused as the identifier it
//! > could not resolve: HTTP 400 `InvalidParameterException` ("The specified parameter isn't
//! > valid") whose message is the fixed text `Resource not found: ` followed by the reference
//! > the request named — not as a service that exists in a status a call may not change it
//! > from (`ServiceNotActiveException`, "the specified service isn't active"), which is what a
//! > service still DRAINING earns.
//!
//! # What the rows span
//!
//! WHICH cluster held the service — the default cluster a request naming none assumes ("If you
//! do not specify a cluster, the default cluster is assumed"), and a cluster of the caller's
//! own — and WHICH member the mutation names, so the refusal follows from the service being
//! gone rather than from the member the request carried. Every row reads the refusal back off
//! the wire, and each waits for the drain's CONDITION rather than for a span.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{answered, create_cluster, ok, poll_until, refusal, service, string};
use crate::express_gateway_services::{create_express, infrastructure_role, status_code};

/// The cluster of the caller's own one row places its service in.
const NAMED_CLUSTER: &str = "express-retired";

/// The image the Express service's primary container runs.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The refusal an Express operation reports an unresolvable `serviceArn` with: the fixed text
/// of the class, followed by the identifier the request named.
fn resource_not_found(reference: &str) -> String {
    format!("Resource not found: {reference}")
}

/// The error code a mutation of a service that is not there earns, and the one a service that
/// is there but not `ACTIVE` earns — spelled out here rather than imported, so a wrong
/// constant in the implementation cannot make a row pass.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const SERVICE_NOT_ACTIVE: &str = "ServiceNotActiveException";

/// The `ExpressGatewayServiceStatusCode` a delete leaves the service in — the
/// `DeleteExpressGatewayService` doc: "The service enters a DRAINING state".
const DRAINING: &str = "DRAINING";

/// Create one Express service in `cluster` (the default cluster where `cluster` is `None`) and
/// answer its ARN. The create itself goes through the shared
/// [`crate::express_gateway_services::create_express`], so these rows stand up a service the
/// same way every other Express row does.
async fn create_in(
    router: &MultiServiceRouter,
    cluster: Option<&str>,
    name: &str,
    case: &str,
) -> String {
    let mut request = json!({
        "serviceName": name,
        "infrastructureRoleArn": infrastructure_role(),
        "primaryContainer": { "image": IMAGE },
    });
    if let Some(cluster) = cluster {
        request["cluster"] = json!(cluster);
    }
    string(&create_express(router, request, case).await, "serviceArn", case)
}

/// RULE: a service the delete has retired is ABSENT for a mutation, whichever cluster held it
/// and whichever member that mutation names — refused as the identifier it could not resolve,
/// while the same mutation on the same service while it is still DRAINING is refused as a
/// service that is not active.
#[tokio::test]
async fn a_mutation_of_a_retired_express_service_is_refused_as_a_missing_resource() {
    let router = service();
    let case = "a retired Express service";
    create_cluster(&router, NAMED_CLUSTER, case).await;

    // (the case, the cluster the service is created in, its name, the members the mutation
    //  names beside the `serviceArn`)
    let rows: [(&str, Option<&str>, &str, Value); 3] = [
        (
            "the default cluster a request naming none assumes",
            None,
            "storefront",
            json!({ "healthCheckPath": "/after-delete" }),
        ),
        (
            "a cluster of the caller's own",
            Some(NAMED_CLUSTER),
            "checkout",
            json!({ "cpu": "1024", "memory": "2048" }),
        ),
        (
            "a cluster of the caller's own, updated in its scaling configuration",
            Some(NAMED_CLUSTER),
            "payments",
            json!({ "scalingTarget": { "minTaskCount": 1, "maxTaskCount": 2 } }),
        ),
    ];

    for (row, cluster, name, members) in rows {
        let arn = create_in(&router, cluster, name, row).await;
        let mut mutation = json!({ "serviceArn": arn.clone() });
        if let Value::Object(members) = members {
            for (member, value) in members {
                mutation[member] = value;
            }
        }

        let deleted = ok(
            &router,
            "DeleteExpressGatewayService",
            json!({ "serviceArn": arn.clone() }),
            row,
        )
        .await;
        // The premise of the contrast below, established rather than assumed: the delete itself
        // reports the drain it started.
        assert_eq!(
            status_code(&deleted["service"], row),
            DRAINING,
            "case {row:?}: expected the delete to report the drain it started, got {deleted}"
        );

        // While the drain is still under way the service IS there, in a status no mutation may
        // change it from — the refusal the rule is read against.
        let draining = format!("{row}, still draining");
        let (code, message) = refusal(
            &router,
            "UpdateExpressGatewayService",
            mutation.clone(),
            &draining,
        )
        .await;
        assert_eq!(
            code, SERVICE_NOT_ACTIVE,
            "case {draining:?}: expected a draining service to refuse the mutation as one that \
             is not active, got {code:?}: {message:?}"
        );

        // Where the drain ends is the CLOCK's: once it is due the ARN resolves to nothing,
        // which a describe is what reports first.
        poll_until(
            row,
            "the retired service to stop resolving",
            || async {
                let (status, body) = answered(
                    &router,
                    "DescribeExpressGatewayService",
                    json!({ "serviceArn": arn.clone() }),
                )
                .await;
                json!({ "status": status, "body": body })
            },
            |reading| reading["status"] == json!(400),
        )
        .await;

        let (code, message) = refusal(&router, "UpdateExpressGatewayService", mutation, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, resource_not_found(&arn).as_str()),
            "case {row:?}: expected the retired service to be refused as a missing resource, \
             got {code:?}: {message:?}"
        );
    }
}
