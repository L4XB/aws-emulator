// SPDX-License-Identifier: CC0-1.0

//! Refusals whose CLASS or whose WORDS are a property of the OPERATION rather than of the
//! member at fault, driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rules under test, each over the whole class rather than over the one request that was
//! recorded:
//!
//! > 1. **A task set asked for in a service that is not on an external deployment
//! >    controller.** A task set is the unit a service's own tasks come from only when the
//! >    service is configured to use an external deployment controller
//! >    (`CreateTaskSet`: "This is used when a service uses the EXTERNAL deployment controller
//! >    type"), so a service whose own scheduler places its tasks owns no task set to create.
//! >    Amazon ECS publishes ONE fixed sentence for that condition: it states the rule and
//! >    enumerates neither the controllers that do support task sets nor the one the service
//! >    holds. The rows differ along HOW the service came to be on the ECS controller — the
//! >    member left out altogether, and named explicitly — and the control is the same request
//! >    against a service that IS on an external controller, which is served and reads back.
//! > 2. **A cluster delete while the cluster still holds running tasks.** The refusal is the
//! >    modelled `ClusterContainsTasksException`, and its sentence is fixed text naming
//! >    neither the cluster nor how many tasks it holds — built as its `Services` sibling is.
//! >    The rows differ along how many tasks are still running, and each asserts the cluster
//! >    is still ACTIVE afterwards, so a refused delete tombstones nothing.
//! > 3. **A task-definition listing's `status` filter outside its set.** The sentence names
//! >    the filter as the listing publishes it and lists the statuses THAT listing accepts, in
//! >    the order its own model declares them — so the two listings, whose filters take
//! >    different sets, print different lists. The rows cross each listing with the forms an
//! >    out-of-set value takes, including a status that is a member of the OTHER listing's set,
//! >    and the control drives every published value of each listing, which is served.
//!
//! Nothing here reaches into the state struct: every value asserted is read back through the
//! API, and each rule's control request is driven beside its refusals.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, ok, refusal, register_definition, service, string,
};
use crate::task_sets::{create_external_service, describe_task_sets};

/// The one error code this service models for a request whose parameters it will not serve.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// `InvalidParameterException$message` when the service a task set is asked for is not on an
/// external deployment controller (the handler's `TASK_SET_MANAGEMENT_UNSUPPORTED_MESSAGE`).
const TASK_SET_MANAGEMENT_UNSUPPORTED: &str =
    "Amazon ECS only supports task set management on services configured to use external \
     deployment controllers.";

/// `ClusterContainsTasksException$message` for a delete of a cluster that still holds running
/// tasks (the handler's `state::CLUSTER_CONTAINS_TASKS_MESSAGE`).
const CONTAINS_TASKS: &str = "The Cluster cannot be deleted while Tasks are active.";

/// The statuses `ListTaskDefinitions` publishes for its `status` filter, in its own model's
/// order (`smithy_query(query="shape",shape="TaskDefinitionStatus")`).
const TASK_DEFINITION_STATUSES: [&str; 3] = ["ACTIVE", "INACTIVE", "DELETE_IN_PROGRESS"];

/// The statuses `ListTaskDefinitionFamilies` publishes for its own filter
/// (`smithy_query(query="shape",shape="TaskDefinitionFamilyStatus")`).
const FAMILY_STATUSES: [&str; 3] = ["ACTIVE", "INACTIVE", "ALL"];

#[tokio::test]
async fn a_task_set_in_a_service_on_the_ecs_controller_states_the_published_sentence() {
    let router = service();
    let case = "setup";
    let cluster = "tasksetcontroller";
    cluster_with_capacity(&router, cluster, case).await;
    let family = "tasksetcontrollerfamily";
    register_definition(&router, family, case).await;

    // The rows differ along HOW the service ended up on the ECS deployment controller: the
    // member left out ("ECS" is the default) and the member naming it.
    let rows: [(&str, Value); 2] = [
        (
            "a service that named no deployment controller",
            json!({
                "cluster": cluster,
                "serviceName": "defaulted",
                "taskDefinition": family,
                "desiredCount": 0,
                "launchType": "EC2",
            }),
        ),
        (
            "a service that named the ECS deployment controller",
            json!({
                "cluster": cluster,
                "serviceName": "named-ecs",
                "taskDefinition": family,
                "desiredCount": 0,
                "launchType": "EC2",
                "deploymentController": { "type": "ECS" },
            }),
        ),
    ];

    for (case, create) in rows {
        let service_name = string(&create, "serviceName", case);
        ok(&router, "CreateService", create, case).await;
        let (code, message) = refusal(
            &router,
            "CreateTaskSet",
            json!({
                "cluster": cluster,
                "service": service_name,
                "taskDefinition": family,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected an {INVALID_PARAMETER}, got {code:?} with {message:?}"
        );
        assert_eq!(
            message, TASK_SET_MANAGEMENT_UNSUPPORTED,
            "case {case:?}: expected the published sentence, got {message:?}"
        );
        // The sentence is fixed text: it names neither the service nor the controller the
        // call would have needed.
        assert!(
            !message.contains(&service_name) && !message.contains("CODE_DEPLOY"),
            "case {case:?}: the sentence must enumerate no controller and name no service, \
             got {message:?}"
        );
        // And the refused create left the service without a task set — a service on the ECS
        // controller holds none at all, so the read that would report them is refused on the
        // same rule this create was.
        let (read_code, read_message) = refusal(
            &router,
            "DescribeTaskSets",
            json!({ "cluster": cluster, "service": service_name.clone() }),
            case,
        )
        .await;
        assert_eq!(
            (read_code.as_str(), read_message.as_str()),
            (INVALID_PARAMETER, TASK_SET_MANAGEMENT_UNSUPPORTED),
            "case {case:?}: expected the read to state the same sentence, got {read_code:?} \
             with {read_message:?}"
        );
    }

    // The CONTROL: the same request against a service that IS on an external deployment
    // controller is served, and the task set it created reads back.
    let case = "a service on the external deployment controller";
    create_external_service(&router, cluster, "external", 1, case).await;
    let created = ok(
        &router,
        "CreateTaskSet",
        json!({
            "cluster": cluster,
            "service": "external",
            "taskDefinition": family,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    let id = string(&created["taskSet"], "id", case);
    let read = describe_task_sets(&router, cluster, "external", None, false, case).await;
    let task_sets = list(&read, "taskSets", case);
    assert_eq!(
        task_sets.len(),
        1,
        "case {case:?}: expected the created task set back, got {read}"
    );
    assert_eq!(
        string(&task_sets[0], "id", case),
        id,
        "case {case:?}: expected the stored task set to be the created one, got {read}"
    );
}

/// The `status` `DescribeClusters` reports for `cluster`.
async fn cluster_status(router: &MultiServiceRouter, cluster: &str, case: &str) -> String {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    let clusters = list(&body, "clusters", case);
    assert_eq!(
        clusters.len(),
        1,
        "case {case:?}: expected {cluster} to be described, got {body}"
    );
    string(&clusters[0], "status", case)
}

#[tokio::test]
async fn deleting_a_cluster_that_still_runs_tasks_states_one_fixed_sentence() {
    let router = service();
    let case = "setup";
    let family = "deleteblockedfamily";
    register_definition(&router, family, case).await;

    // The rows differ along how many tasks the cluster still runs: the sentence is a
    // constant of the condition, so it carries no count.
    for running in [1, 2, 3] {
        let cluster = format!("deleteblocked{running}");
        cluster_with_capacity(&router, &cluster, case).await;
        ok(
            &router,
            "RunTask",
            json!({ "cluster": cluster, "taskDefinition": family, "count": running }),
            case,
        )
        .await;

        let case = format!("a cluster running {running} task(s)");
        let (code, message) = refusal(
            &router,
            "DeleteCluster",
            json!({ "cluster": cluster.clone() }),
            &case,
        )
        .await;
        assert_eq!(
            code, "ClusterContainsTasksException",
            "case {case:?}: expected a ClusterContainsTasksException, got {code:?} with \
             {message:?}"
        );
        assert_eq!(
            message, CONTAINS_TASKS,
            "case {case:?}: expected the fixed sentence, got {message:?}"
        );
        assert!(
            !message.contains(&cluster) && !message.contains(&running.to_string()),
            "case {case:?}: the sentence must name neither the cluster nor the count, got \
             {message:?}"
        );
        // The refused delete tombstoned nothing: the cluster is still one an operation can
        // act in.
        assert_eq!(
            cluster_status(&router, &cluster, &case).await,
            "ACTIVE",
            "case {case:?}: a refused delete must leave the cluster ACTIVE"
        );
    }
}

#[tokio::test]
async fn a_task_definition_listings_status_filter_names_the_set_that_listing_publishes() {
    let router = service();
    register_definition(&router, "statusfilterfamily", "setup").await;

    let task_definition_sentence = format!(
        "Status should be one of [{}]",
        TASK_DEFINITION_STATUSES.join(",")
    );
    let family_sentence = format!("Status should be one of [{}]", FAMILY_STATUSES.join(","));

    // The rows cross each listing with the forms an out-of-set value takes: a truncation, a
    // value that is no status at all, an empty string, and — the row that shows the two sets are
    // not one set — a status that IS a member of the other listing's set. A member of the set in
    // the wrong CASE is a row of the revision listing only: the FAMILY listing reads its filter
    // without regard to case and serves it (see the control below).
    let rows: [(&str, &str, &str, &str); 9] = [
        (
            "a lower-case member on the revision listing",
            "ListTaskDefinitions",
            "active",
            &task_definition_sentence,
        ),
        (
            "a truncation on the revision listing",
            "ListTaskDefinitions",
            "INACTIV",
            &task_definition_sentence,
        ),
        (
            "no status at all on the revision listing",
            "ListTaskDefinitions",
            "DELETED",
            &task_definition_sentence,
        ),
        (
            "an empty status on the revision listing",
            "ListTaskDefinitions",
            "",
            &task_definition_sentence,
        ),
        (
            "the family listing's own ALL on the revision listing",
            "ListTaskDefinitions",
            "ALL",
            &task_definition_sentence,
        ),
        (
            "a truncation on the family listing",
            "ListTaskDefinitionFamilies",
            "AL",
            &family_sentence,
        ),
        (
            "no status at all on the family listing",
            "ListTaskDefinitionFamilies",
            "DELETED",
            &family_sentence,
        ),
        (
            "an empty status on the family listing",
            "ListTaskDefinitionFamilies",
            "",
            &family_sentence,
        ),
        (
            "the revision listing's own DELETE_IN_PROGRESS on the family listing",
            "ListTaskDefinitionFamilies",
            "DELETE_IN_PROGRESS",
            &family_sentence,
        ),
    ];

    for (case, operation, status, expected) in rows {
        let (code, message) = refusal(&router, operation, json!({ "status": status }), case).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected an {INVALID_PARAMETER}, got {code:?} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The sentence lists the set and nothing of the request: the whole of it is the
        // published sentence above, and it carries no member path.
        assert!(
            !message.contains('.'),
            "case {case:?}: the sentence must carry no member path, got {message:?}"
        );
    }

    // The CONTROL: every status each listing publishes is SERVED, so the rows above were
    // refused for being outside that listing's own set. The FAMILY listing serves each of its
    // own in ANY case, which is how it reads the filter.
    for (operation, published) in [
        ("ListTaskDefinitions", TASK_DEFINITION_STATUSES),
        ("ListTaskDefinitionFamilies", FAMILY_STATUSES),
    ] {
        for status in published {
            let case = format!("{operation} filtered by {status}");
            let body = ok(&router, operation, json!({ "status": status }), &case).await;
            assert!(
                body.is_object(),
                "case {case:?}: expected the listing to be served, got {body}"
            );
        }
    }
    for status in FAMILY_STATUSES {
        let spelled = status.to_lowercase();
        let case = format!("ListTaskDefinitionFamilies filtered by {spelled}");
        let body = ok(
            &router,
            "ListTaskDefinitionFamilies",
            json!({ "status": spelled }),
            &case,
        )
        .await;
        assert!(
            body.is_object(),
            "case {case:?}: expected the family listing to serve a published status in another \
             case, got {body}"
        );
    }
}
