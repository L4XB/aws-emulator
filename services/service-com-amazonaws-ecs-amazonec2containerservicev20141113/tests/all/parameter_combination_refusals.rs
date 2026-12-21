// SPDX-License-Identifier: CC0-1.0

//! The parameter combinations Amazon ECS will not serve at all, driven end to end over the
//! shared wire harness in [`crate::ecs_wire`].
//!
//! Two rules, each asserted over a table of inputs rather than over one recorded request:
//!
//! 1. `DescribeCapacityProviders$maxResults` bounds the page a REQUEST may ask for at
//!    1..=100 (the range names neither end of the page this read SERVES, which its own doc
//!    states as "up to 10 results"): a value outside it is refused with `ClientException`
//!    and the one sentence that states the whole range, whatever else the request names,
//!    while every value inside it — the two bounds included — is served a page. The rows
//!    span the END crossed, the DISTANCE past it, and the other members the request carries
//!    beside the page size, because the bound is a property of the member rather than of
//!    the scope the read was given.
//! 2. A batch read describes the resources the request NAMES, or — when it names none and
//!    the member is optional — the ones the resource it is scoped to holds; a read with
//!    nothing to describe either way is refused rather than answered with an empty report.
//!    `DescribeTaskSets$taskSets` is "the ID or full Amazon Resource Name (ARN) of task sets
//!    to describe" and is optional, so a list that is there and names nothing (no entry, or
//!    only blank entries, which name no task set in any account) and a request that names no
//!    list beside a service holding no task set are both refused with
//!    `InvalidParameterException`; a list that NAMES task sets is not empty whether or not
//!    they resolve, so those entries are reported beside the results as `MISSING` failures.
//!    The same rule refuses an `UntagResource$tagKeys` with nothing in it, with the sentence
//!    that operation publishes. The rows span how the request spells the service and the
//!    cluster, what else it asks for beside the list, the kind of resource the delete names,
//!    and the lists the same calls serve.
//!
//! The page-size sentences of every OTHER paging operation are driven in
//! [`crate::page_size_range_refusals`], and the empty-list refusals of the other batch reads
//! in [`crate::operation_worded_refusals`].
//! 3. Task sets are managed only on a service configured to use an external deployment
//!    controller: every call of the task-set surface against a service whose own scheduler
//!    places its tasks is refused with `InvalidParameterException` and the one sentence that
//!    surface publishes, since such a service holds no task set at all. The rows span the
//!    operations of that surface and both ways a service ends up on the `ECS` controller.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the
//! state struct and a refusal or a page that is not computed from persisted state cannot
//! pass.

use serde_json::{json, Value};

use crate::ecs_wire::{answered, create_cluster, list, ok, refusal, register_capacity,
    register_definition, service, string, ACCOUNT, SIGNED_REGION};
use crate::resource_tags::{create, listed, pairs, Kind};
use crate::task_sets::create_external_service;

/// The sentence `DescribeCapacityProviders` words for a page size outside the range a
/// request may ask for: fixed text around the two bounds, carrying neither the value the
/// request named nor the member's spelling on the wire.
fn page_size_range_sentence(min: i32, max: i32) -> String {
    format!("MaxResults must be a positive number between {min}-{max}.")
}

/// The sentence a `DescribeTaskSets` whose `taskSets` is present and names nothing earns.
const TASK_SETS_EMPTY: &str = "TaskSets cannot be empty.";

/// The sentence an `UntagResource` whose `tagKeys` names no key earns.
const TAG_KEYS_EMPTY: &str = "Tag keys cannot be empty.";

/// The sentence every call of the task-set surface publishes for a service whose own
/// scheduler places its tasks.
const TASK_SET_MANAGEMENT_UNSUPPORTED: &str =
    "Amazon ECS only supports task set management on services configured to use external \
     deployment controllers.";

/// The cluster the task-set rows act in.
const CLUSTER: &str = "combinations";

/// The task-definition family its task sets run.
const FAMILY: &str = "combinationfamily";

/// The service whose task sets the describe rows report.
const SERVICE: &str = "combination-service";

/// A second service of the same cluster that holds no task set at all.
const EMPTY_SERVICE: &str = "combination-empty";

#[tokio::test]
async fn a_capacity_provider_page_size_outside_its_range_states_that_range_whatever_else_is_named() {
    let router = service();

    // The rows differ along the end of the range crossed, how far past it the value is
    // (one step, far, the floor and the ceiling of the member's own type) and what the
    // request carries BESIDE the page size — the two members that scope this read. The
    // sentence is the same in every row, so nothing in it comes from the request.
    let expected = page_size_range_sentence(1, 100);
    let rows: Vec<(&str, Value)> = vec![
        ("one below the range", json!({ "maxResults": 0 })),
        ("far below the range", json!({ "maxResults": -37 })),
        (
            "at the floor of the member's type",
            json!({ "maxResults": i32::MIN }),
        ),
        ("one above the range", json!({ "maxResults": 101 })),
        ("far above the range", json!({ "maxResults": 5_000 })),
        (
            "at the ceiling of the member's type",
            json!({ "maxResults": i32::MAX }),
        ),
        (
            "out of range beside the providers to describe",
            json!({ "maxResults": 101, "capacityProviders": ["FARGATE"] }),
        ),
        (
            "out of range beside a cluster scope",
            json!({ "maxResults": 0, "cluster": "default" }),
        ),
        (
            "out of range beside every other member",
            json!({
                "maxResults": -1,
                "include": ["TAGS"],
                "nextToken": "whatever",
            }),
        ),
    ];
    for (case, request) in rows {
        let (code, message) = refusal(&router, "DescribeCapacityProviders", request, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("ClientException", expected.as_str()),
            "case {case:?}: expected the page-size range stated, got {code:?} with {message:?}"
        );
    }

    // Every page size INSIDE the range is served, both of its bounds included — and so is
    // every value between the page this read serves and the top of the range, which is
    // what tells the range a request may ask for from the page it is answered with.
    for (case, max_results) in [
        ("the smallest page", 1),
        ("the page this read serves", 10),
        ("one above the page this read serves", 11),
        ("the largest page a request may ask for", 100),
    ] {
        let body = ok(
            &router,
            "DescribeCapacityProviders",
            json!({ "maxResults": max_results }),
            case,
        )
        .await;
        let reported = list(&body, "capacityProviders", case);
        assert!(
            !reported.is_empty() && reported.len() <= 10,
            "case {case:?}: a page size inside the range is served the page this read \
             serves, got {body}"
        );
    }
}

#[tokio::test]
async fn a_task_set_describe_refuses_a_read_with_no_task_set_to_describe() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;
    register_capacity(&router, CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;
    create_external_service(&router, CLUSTER, SERVICE, 1, "setup").await;
    // A second external service that holds NO task set, so "the request names none and the
    // service holds none" is a case of its own rather than a property of this cluster.
    create_external_service(&router, CLUSTER, EMPTY_SERVICE, 1, "setup").await;
    let created = ok(
        &router,
        "CreateTaskSet",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": FAMILY,
            "launchType": "EC2",
            "scale": { "value": 100.0, "unit": "PERCENT" },
        }),
        "setup",
    )
    .await;
    let task_set_id = string(&created["taskSet"], "id", "setup");
    let service_arn = format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{CLUSTER}/{SERVICE}");
    let cluster_arn = format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{CLUSTER}");

    // An EMPTY list names no task set to describe, however the request spells the service
    // and the cluster it names and whatever else it asks for beside the list.
    let refused: Vec<(&str, Value)> = vec![
        (
            "an empty list by short names",
            json!({ "cluster": CLUSTER, "service": SERVICE, "taskSets": [] }),
        ),
        (
            "an empty list by the service's ARN",
            json!({ "cluster": CLUSTER, "service": service_arn.clone(), "taskSets": [] }),
        ),
        (
            "an empty list by the cluster's ARN",
            json!({ "cluster": cluster_arn.clone(), "service": SERVICE, "taskSets": [] }),
        ),
        (
            "an empty list asking for tags too",
            json!({
                "cluster": CLUSTER,
                "service": SERVICE,
                "taskSets": [],
                "include": ["TAGS"],
            }),
        ),
        (
            "one blank entry",
            json!({ "cluster": CLUSTER, "service": SERVICE, "taskSets": [""] }),
        ),
        (
            "blank entries only",
            json!({ "cluster": CLUSTER, "service": SERVICE, "taskSets": ["", ""] }),
        ),
        (
            "an entry of space alone",
            json!({ "cluster": CLUSTER, "service": SERVICE, "taskSets": ["   "] }),
        ),
        (
            "no list at all beside a service holding no task set",
            json!({ "cluster": CLUSTER, "service": EMPTY_SERVICE }),
        ),
        (
            "no list at all beside that service, asking for tags too",
            json!({
                "cluster": CLUSTER,
                "service": EMPTY_SERVICE,
                "include": ["TAGS"],
            }),
        ),
    ];
    for (case, request) in refused {
        let (code, message) = refusal(&router, "DescribeTaskSets", request, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("InvalidParameterException", TASK_SETS_EMPTY),
            "case {case:?}: expected the empty list refused, got {code:?} with {message:?}"
        );
    }

    // A request that carries NO list asks for the task sets the service holds, and is
    // answered with them where it holds any — the request the refusals above are told apart
    // from; and an entry that names a task set the service does NOT hold leaves the list
    // naming something, so it is reported beside the results rather than refused.
    for (case, request) in [
        (
            "no list at all",
            json!({ "cluster": CLUSTER, "service": SERVICE }),
        ),
        (
            "no list at all, by ARN",
            json!({ "cluster": cluster_arn.clone(), "service": service_arn.clone() }),
        ),
        (
            "the task set named",
            json!({
                "cluster": CLUSTER,
                "service": SERVICE,
                "taskSets": [task_set_id.clone()],
            }),
        ),
    ] {
        let body = ok(&router, "DescribeTaskSets", request, case).await;
        let reported: Vec<String> = list(&body, "taskSets", case)
            .iter()
            .map(|task_set| string(task_set, "id", case))
            .collect();
        assert_eq!(
            reported,
            vec![task_set_id.clone()],
            "case {case:?}: expected the stored task set reported, got {body}"
        );
    }
    let case = "an id the service does not hold";
    let body = ok(
        &router,
        "DescribeTaskSets",
        json!({
            "cluster": CLUSTER,
            "service": EMPTY_SERVICE,
            "taskSets": ["ecs-svc/0000000000000000099"],
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&body, "failures", case).len(),
        1,
        "case {case:?}: expected the unresolved id reported beside the results, got {body}"
    );
}

#[tokio::test]
async fn an_untag_naming_no_tag_key_at_all_is_refused_and_removes_nothing() {
    let router = crate::reserved_tag_prefix::service_with_setup().await;
    let written = json!([
        { "key": "env", "value": "prod" },
        { "key": "owner", "value": "team-a" },
    ]);
    let want = pairs(written.as_array().expect("the literal is a list"), "setup");

    // One row per kind of resource the delete may name, so the rule is the operation's and
    // not one resource kind's — each carrying the same two tags a refused delete must leave.
    for (resource, kind, name) in [
        ("a cluster", Kind::Cluster, "emptykeys"),
        ("a task definition", Kind::TaskDefinition, "emptykeys"),
        ("a capacity provider", Kind::CapacityProvider, "emptykeys"),
    ] {
        let arn = create(&router, kind, name, &written, "setup").await;
        let case = format!("{resource}: no key at all");
        let (code, message) = refusal(
            &router,
            "UntagResource",
            json!({ "resourceArn": arn.clone(), "tagKeys": [] }),
            &case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("InvalidParameterException", TAG_KEYS_EMPTY),
            "case {case:?}: expected the empty key list refused, got {code:?} with \
             {message:?}"
        );
        let actual = listed(&router, &arn, &case).await;
        assert_eq!(
            actual, want,
            "case {case:?}: a refused UntagResource must remove nothing, expected {want:?}, \
             got {actual:?}"
        );

        // And a list that NAMES a key removes exactly that key: the refusal above is earned
        // by naming none, not by the operation refusing every delete.
        let case = format!("{resource}: one key named");
        ok(
            &router,
            "UntagResource",
            json!({ "resourceArn": arn.clone(), "tagKeys": ["env"] }),
            &case,
        )
        .await;
        let actual = listed(&router, &arn, &case).await;
        assert_eq!(
            actual,
            pairs(
                json!([{ "key": "owner", "value": "team-a" }])
                    .as_array()
                    .expect("the literal is a list"),
                &case,
            ),
            "case {case:?}: expected only the named key removed, got {actual:?}"
        );
    }
}

/// One request per operation of the task-set surface, against the service `service_name` of
/// [`CLUSTER`] — each carrying that operation's required members and nothing else, since the
/// rule is a property of the SERVICE the call acts on rather than of what it would have done.
fn task_set_surface_requests(service_name: &str, task_set: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "CreateTaskSet",
            json!({
                "cluster": CLUSTER,
                "service": service_name,
                "taskDefinition": FAMILY,
                "launchType": "EC2",
            }),
        ),
        (
            "DescribeTaskSets",
            json!({ "cluster": CLUSTER, "service": service_name }),
        ),
        (
            "UpdateTaskSet",
            json!({
                "cluster": CLUSTER,
                "service": service_name,
                "taskSet": task_set,
                "scale": { "value": 50.0, "unit": "PERCENT" },
            }),
        ),
        (
            "UpdateServicePrimaryTaskSet",
            json!({
                "cluster": CLUSTER,
                "service": service_name,
                "primaryTaskSet": task_set,
            }),
        ),
        (
            "DeleteTaskSet",
            json!({ "cluster": CLUSTER, "service": service_name, "taskSet": task_set }),
        ),
    ]
}

#[tokio::test]
async fn the_task_set_surface_refuses_a_service_whose_own_scheduler_places_its_tasks() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;
    register_capacity(&router, CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;

    // Both ways a service ends up on the `ECS` deployment controller: the member left out,
    // which is the documented default, and the member naming it.
    for (row, controller) in [("defaulted", None), ("named", Some("ECS"))] {
        let service_name = format!("rolling-{row}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name.clone(),
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        });
        if let Some(controller) = controller {
            request["deploymentController"] = json!({ "type": controller });
        }
        ok(&router, "CreateService", request, "setup").await;

        for (operation, request) in
            task_set_surface_requests(&service_name, "ecs-svc/0000000000000000001")
        {
            let case = format!("{row}: {operation}");
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("InvalidParameterException", TASK_SET_MANAGEMENT_UNSUPPORTED),
                "case {case:?}: expected the task-set surface's published sentence, got \
                 {code:?} with {message:?}"
            );
        }
    }

    // The CONTROL: the same calls against a service that IS on an external deployment
    // controller are not refused on the controller — each is answered, or refused on the task
    // set it names, which is what tells the rule from a surface that refuses everything.
    create_external_service(&router, CLUSTER, SERVICE, 1, "setup").await;
    let created = ok(
        &router,
        "CreateTaskSet",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": FAMILY,
            "launchType": "EC2",
        }),
        "setup",
    )
    .await;
    let task_set_id = string(&created["taskSet"], "id", "setup");
    for (operation, request) in task_set_surface_requests(SERVICE, &task_set_id) {
        let case = format!("external: {operation}");
        let (_, body) = answered(&router, operation, request).await;
        assert_ne!(
            body["message"].as_str(),
            Some(TASK_SET_MANAGEMENT_UNSUPPORTED),
            "case {case:?}: a service on an external deployment controller manages task \
             sets, got {body}"
        );
    }
}

#[tokio::test]
async fn a_task_set_describe_names_the_service_it_could_not_find() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;
    register_capacity(&router, CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;
    create_external_service(&router, CLUSTER, SERVICE, 1, "setup").await;

    // The rows differ along how the request spells the service nothing holds — the two forms
    // the member takes ("the short name or full Amazon Resource Name (ARN)") — and along the
    // name itself, which is the only part of the sentence that comes from the request.
    for (case, reference, named) in [
        ("a short name nothing holds", "nosuchservice".to_string(), "nosuchservice"),
        ("another short name", "ghost-service-2".to_string(), "ghost-service-2"),
        (
            "a service ARN nothing holds",
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{CLUSTER}/absent-by-arn"),
            "absent-by-arn",
        ),
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeTaskSets",
            json!({ "cluster": CLUSTER, "service": reference }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (
                "ServiceNotFoundException",
                format!("Requested Service: {named}").as_str()
            ),
            "case {case:?}: expected the requested service named, got {code:?} with \
             {message:?}"
        );
    }
}
