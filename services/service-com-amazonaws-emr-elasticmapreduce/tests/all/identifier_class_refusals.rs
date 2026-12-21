// SPDX-License-Identifier: CC0-1.0

//! What an Amazon EMR IDENTIFIER member may carry, and which refusal a value it may not
//! carry gets, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE. An input member that names a resource by its id carries an id Amazon EMR
//! minted, and the service checks the value against that class ITSELF — before the generic
//! request validator reports any member's constraint and before anything is looked up — for
//! every member the operation RESOLVES:
//!
//! 1. a value WIDER than the widest id the surface that mints such ids serves — the `@length
//!    0..256` its target declares for every member but one, and the narrower width the
//!    persistent-application-UI surface admits — names no resource at all: HTTP 400 in the
//!    request-validation envelope (`__type` `ValidationException`, a lowercase `message`, no
//!    `ErrorCode`), stating the member as a validator member path spells it and the value as
//!    that member's refusals quote one — `<member> '<value>' is not valid.` — whatever ELSE
//!    the request gets wrong beside it;
//! 2. a value INSIDE that width is an identifier, so it reaches the handler, which answers
//!    about the resource it names or does not hold;
//! 3. the resource an id names is resolved before the request's other members are judged: a
//!    listing's filter values, a nested policy structure's enums, and a required member the
//!    request omitted all come after it;
//! 4. a required identifier the request omitted ALTOGETHER is refused by the sentence an
//!    unusable value of that member gets, with `null` in the value's place and the
//!    discriminator its class publishes;
//! 5. a member the operation carries only to SCOPE the member that names the resource the
//!    call is about is outside the rule WHILE it scopes one: the `ClusterId` that only "scopes
//!    the tag operation" is judged by nothing, at the bound or past it, and the call is
//!    answered for the resource `ResourceId` names — while a tag call that names NO resource
//!    scopes nothing, so that member is the only resource id it carries and is judged by the
//!    rule like any other cluster id.
//!
//! The rows span what the rule generalises over: WHICH member carries the id (a cluster, a
//! legacy job flow, an instance group, a session, a Studio, a notebook execution, an editor
//! and a persistent application UI), which operation it arrives on, whether that operation
//! declares Amazon EMR's own client error, the length of the value (one below the bound, at
//! it, one past it and far past it), and what else the request gets wrong at the same time.

use serde_json::{json, Value};

use crate::input_refusals::error_message;
use crate::job_flow_lifecycle::{assert_refused, kept_alive_request, Emr};
use crate::resource_tags::{assert_tags, error_code, pair, tag_list, CLUSTER};

/// The request-validation envelope's `__type`: the layer that answers for a value no id of
/// the member it came in on could be.
const REQUEST_VALIDATION: &str = "ValidationException";

/// The client error Amazon EMR funnels its OWN resource refusals through.
const SERVICE_ERROR: &str = "InvalidRequestException";

/// The bound every identifier shape of this model declares: `ClusterId`, `SessionId`,
/// `InstanceGroupId`, `InstanceFleetId` and `XmlStringMaxLen256` are each `@length 0..256`
/// (`smithy_query(query="shape", shape="ClusterId,SessionId,InstanceGroupId,
/// InstanceFleetId,XmlStringMaxLen256")`). A value that reaches it is no identifier.
const IDENTIFIER_BOUND: usize = 256;

/// The widest value the persistent-application-UI surface serves for the id it resolves:
/// RECORDED, and narrower than that member's modelled bound — a read carrying an id of 130
/// characters reaches the lookup, and one character more is refused as an id that is not
/// valid.
const LONGEST_PERSISTENT_APP_UI_ID: usize = 130;

/// `prefix` padded with the characters an EMR-minted id is drawn from until the whole value
/// is `characters` long.
fn id_of_length(prefix: &str, characters: usize) -> String {
    format!(
        "{prefix}{}",
        "Z".repeat(characters.saturating_sub(prefix.chars().count()))
    )
}

/// One request that carries an identifier member, with everything else the row wants the
/// service to see beside it.
struct Carrier {
    /// The operation, as `X-Amz-Target` names it.
    operation: &'static str,
    /// The member the identifier arrives on, as the wire spells it.
    member: &'static str,
    /// That member as a validator member path spells it, which is how the refusal names it.
    path: &'static str,
    /// The prefix an id of this member's class is minted with.
    prefix: &'static str,
    /// The prefix the refusal QUOTES such an id under: the minted one for every member but
    /// the persistent-application-UI id, which that surface quotes as the cluster-prefixed id
    /// it derives from.
    quoted_prefix: &'static str,
    /// The widest value this member's surface serves.
    longest: usize,
    /// The rest of the request: the members the operation needs, and the ones this row
    /// deliberately gets wrong as well.
    beside: Value,
}

/// Every identifier member this service carries, on an operation that carries it — with,
/// for several rows, another thing the request gets wrong at the same time, so the order
/// the two are judged in is asserted rather than assumed.
fn carriers() -> Vec<Carrier> {
    vec![
        // The cluster id a tag call scopes by has NO row: that member is not an identifier
        // either tag operation resolves while the call names a resource, so no value of it is
        // judged then (see `a_tag_calls_scoping_cluster_id_is_judged_only_unscoped`).
        // The cluster id a listing of instances names, beside an instance state outside the
        // filter's value set.
        Carrier {
            operation: "ListInstances",
            member: "ClusterId",
            path: "clusterId",
            prefix: "j-",
            quoted_prefix: "j-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({ "InstanceStates": ["STOPPED"] }),
        },
        // The editor id a notebook-execution listing filters by, and the id a persistent
        // application UI read names: the two the Studio and profiler backends front. The
        // editor surface reads the whole SHAPE of an editor id, so a value at this length is
        // refused there rather than by the length half of the class, and the sentence is the
        // one sentence either way.
        Carrier {
            operation: "ListNotebookExecutions",
            member: "EditorId",
            path: "editorId",
            prefix: "e-",
            quoted_prefix: "e-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({}),
        },
        Carrier {
            operation: "DescribePersistentAppUI",
            member: "PersistentAppUIId",
            path: "persistentAppUIId",
            prefix: "p-",
            // That surface judges the id as the cluster-prefixed id it derives from, and
            // quotes it back under that prefix.
            quoted_prefix: "j-",
            longest: LONGEST_PERSISTENT_APP_UI_ID,
            beside: json!({}),
        },
        // An operation whose model declares NO client error of its own: the instance group
        // a policy call acts on, beside an adjustment type outside the value set the nested
        // policy declares.
        Carrier {
            operation: "PutAutoScalingPolicy",
            member: "InstanceGroupId",
            path: "instanceGroupId",
            prefix: "ig-",
            quoted_prefix: "ig-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({
                "ClusterId": "j-ABCDEFGHIJKLM",
                "AutoScalingPolicy": {
                    "Constraints": { "MinCapacity": 1, "MaxCapacity": 2 },
                    "Rules": [{
                        "Name": "scale-out",
                        "Action": {
                            "SimpleScalingPolicyConfiguration": {
                                "AdjustmentType": "PERCENT_CHANGE",
                                "ScalingAdjustment": 1,
                            },
                        },
                        "Trigger": {
                            "CloudWatchAlarmDefinition": {
                                "ComparisonOperator": "LESS_THAN",
                                "MetricName": "YARNMemoryAvailablePercentage",
                                "Period": 300,
                                "Threshold": 15.0,
                            },
                        },
                    }],
                },
            }),
        },
        // The legacy job-flow surface's name for a cluster.
        Carrier {
            operation: "AddInstanceGroups",
            member: "JobFlowId",
            path: "jobFlowId",
            prefix: "j-",
            quoted_prefix: "j-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({
                "InstanceGroups": [{
                    "InstanceRole": "TASK",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                }],
            }),
        },
        // A session of a cluster, a Studio and a notebook execution.
        Carrier {
            operation: "GetSession",
            member: "SessionId",
            path: "sessionId",
            prefix: "is-",
            quoted_prefix: "is-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({ "ClusterId": "j-ABCDEFGHIJKLM" }),
        },
        Carrier {
            operation: "DescribeStudio",
            member: "StudioId",
            path: "studioId",
            prefix: "es-",
            quoted_prefix: "es-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({}),
        },
        Carrier {
            operation: "DescribeNotebookExecution",
            member: "NotebookExecutionId",
            path: "notebookExecutionId",
            prefix: "ex-",
            quoted_prefix: "ex-",
            longest: IDENTIFIER_BOUND - 1,
            beside: json!({}),
        },
    ]
}

/// The request a carrier makes for the identifier `value`.
fn request(carrier: &Carrier, value: &str) -> Value {
    let mut body = carrier.beside.clone();
    body[carrier.member] = json!(value);
    body
}

/// RULE 1: a value wider than the widest id its member's surface serves is refused by the
/// request-validation layer, naming the member and quoting the value as that member's
/// refusals quote one, whatever else the request carries — and the width rows span one past
/// that width, the modelled bound, one past it and far past it.
#[tokio::test]
async fn an_identifier_that_reaches_its_members_bound_is_refused_naming_that_member() {
    let emr = Emr::new();
    // A cluster the account holds, so no row below is refused for an empty service.
    let live = emr.run_job_flow(kept_alive_request("identifier-class")).await;
    assert!(!live.is_empty(), "the launch must answer a cluster id");

    for carrier in carriers() {
        for (length, what) in [
            (carrier.longest + 1, "one character past the width its surface serves"),
            (IDENTIFIER_BOUND, "at the bound its member declares"),
            (IDENTIFIER_BOUND + 1, "one character past that bound"),
            (4_096, "far past that bound"),
        ] {
            let value = id_of_length(carrier.prefix, length);
            let case = format!(
                "{} with a {} {} characters long, {what}",
                carrier.operation, carrier.member, length
            );
            let (status, payload) = emr
                .call(carrier.operation, request(&carrier, &value))
                .await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            let quoted = format!(
                "{}{}",
                carrier.quoted_prefix,
                value.strip_prefix(carrier.prefix).unwrap_or(&value)
            );
            let expected = format!("{} '{quoted}' is not valid.", carrier.path);
            assert_eq!(
                error_message(&payload),
                expected,
                "case {case:?}: expected the member-named refusal, got {payload}"
            );
            assert_eq!(
                error_code(&payload),
                None,
                "case {case:?}: the request-validation envelope carries no ErrorCode, got \
                 {:?}",
                error_code(&payload)
            );
        }
    }
}

/// RULE 2: a value INSIDE the width its member's surface serves is an identifier, so it
/// reaches the handler, which answers about the resource — never the member-named sentence
/// above.
#[tokio::test]
async fn an_identifier_below_the_bound_reaches_the_handler() {
    let emr = Emr::new();

    // The listing that filters by an editor id answers the executions that editor ran, and
    // holds none: an identifier nothing answers to is no refusal at all. The editor surface
    // reads the whole shape of an editor id, so the row below is one it could have minted
    // (`crate::state::is_editor_id_shaped`) rather than one that is merely short enough.
    let editor = id_of_length("e-", "e-".len() + 26);
    let listed = emr
        .ok(
            "ListNotebookExecutions",
            json!({ "EditorId": &editor }),
        )
        .await;
    assert_eq!(
        listed["NotebookExecutions"].as_array().map(Vec::len),
        Some(0),
        "case \"an editor id below the bound\": expected an empty listing, got {listed}"
    );

    // The reads answer for the RESOURCE instead: each surface's own sentence for an id it
    // holds nothing under, which is not the member-named one.
    let ui_id = id_of_length("p-", LONGEST_PERSISTENT_APP_UI_ID);
    let (status, payload) = emr
        .call(
            "DescribePersistentAppUI",
            json!({ "PersistentAppUIId": &ui_id }),
        )
        .await;
    assert_refused(
        "a persistent application UI id at the widest width that surface serves",
        status,
        &payload,
        SERVICE_ERROR,
    );
    let said = error_message(&payload);
    assert!(
        said.starts_with(&format!("PersistentAppUI with ID '{ui_id}' does not exist")),
        "case \"a persistent application UI id at the widest width that surface serves\": \
         expected the profiler backend's own refusal, got {said:?}"
    );

    let cluster_id = id_of_length("j-", IDENTIFIER_BOUND - 1);
    let (status, payload) = emr
        .call("ListInstances", json!({ "ClusterId": &cluster_id }))
        .await;
    assert_refused(
        "a cluster id below the bound",
        status,
        &payload,
        SERVICE_ERROR,
    );
    assert_eq!(
        error_message(&payload),
        format!("Cluster id '{cluster_id}' is not valid."),
        "case \"a cluster id below the bound\": expected the cluster sentence, got {payload}"
    );
}

/// RULE 4, and RULE 5 beside it: a tag call that names NO resource is refused by the
/// sentence an unusable resource id gets, under the discriminator the tag plane publishes
/// for the class — and the scoping `ClusterId` the same call carries is then the only
/// resource id it names, so a value of it outside the class cluster ids are drawn from is
/// refused for THAT member instead, ahead of the absent resource.
#[tokio::test]
async fn a_tag_call_that_names_no_resource_is_refused_for_that_member() {
    let emr = Emr::new();
    let tags = json!([{ "Key": "env", "Value": "test" }]);

    for (operation, beside) in [
        ("AddTags", json!({ "Tags": tags })),
        ("RemoveTags", json!({ "TagKeys": ["env"] })),
    ] {
        let case = format!("{operation} naming no resource at all");
        let (status, payload) = emr.call(operation, beside.clone()).await;
        assert_refused(&case, status, &payload, SERVICE_ERROR);
        assert_eq!(
            error_code(&payload).as_deref(),
            Some("MalformedResourceId"),
            "case {case:?}: expected the resource-id discriminator, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            "Resource id 'null' is not valid.",
            "case {case:?}: expected the absent resource id's own sentence, got {payload}"
        );

        // The same call scoped by a cluster id of the class those ids are drawn from: the
        // scoping member names a cluster this call could have been about, so the caller is
        // still told about the resource the call does not name.
        for scoping in [
            "j-ABCDEFGHIJKLM".to_string(),
            id_of_length("j-", IDENTIFIER_BOUND - 1),
        ] {
            let mut body = beside.clone();
            body["ClusterId"] = json!(&scoping);
            let case = format!(
                "{operation} naming no resource, scoped by a {}-character id of the class",
                scoping.chars().count()
            );
            let (status, payload) = emr.call(operation, body).await;
            assert_refused(&case, status, &payload, SERVICE_ERROR);
            assert_eq!(
                error_message(&payload),
                "Resource id 'null' is not valid.",
                "case {case:?}: expected the absent resource id's own sentence, got {payload}"
            );
        }

        // And scoped by a value OUTSIDE that class — at the bound its member declares, past
        // it and far past it: with no resource for it to scope, that member is the one the
        // call is answered for, in the request-validation envelope.
        for length in [IDENTIFIER_BOUND, IDENTIFIER_BOUND + 1, 4_096] {
            let scoping = id_of_length("j-", length);
            let mut body = beside.clone();
            body["ClusterId"] = json!(&scoping);
            let case =
                format!("{operation} naming no resource, scoped by a {length}-character id");
            let (status, payload) = emr.call(operation, body).await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            assert_eq!(
                error_message(&payload),
                format!("clusterId '{scoping}' is not valid."),
                "case {case:?}: expected the scoping member's own refusal, got {payload}"
            );
            assert_eq!(
                error_code(&payload),
                None,
                "case {case:?}: the request-validation envelope carries no ErrorCode, got {:?}",
                error_code(&payload)
            );
        }
    }
}

/// RULE 5 on the other side of that boundary: once the call NAMES the resource it is about,
/// the scoping `ClusterId` is judged by nothing — a value at the member's bound, past it and
/// far past it is accepted and the tag lands on the resource `ResourceId` named, which the
/// read of that resource reports.
#[tokio::test]
async fn a_tag_calls_scoping_cluster_id_is_judged_only_unscoped() {
    let emr = Emr::new();
    let cluster = emr.run_job_flow(kept_alive_request("scoping-class")).await;

    let mut carried = Vec::new();
    for (index, length) in [IDENTIFIER_BOUND - 1, IDENTIFIER_BOUND, IDENTIFIER_BOUND + 1, 4_096]
        .into_iter()
        .enumerate()
    {
        let scoping = id_of_length("j-", length);
        let key = format!("scoped-{index}");
        let case = format!("a tag add scoped by a {length}-character id, naming the cluster");
        emr.ok(
            "AddTags",
            json!({
                "ClusterId": &scoping,
                "ResourceId": &cluster,
                "Tags": tag_list(&[pair(&key, Some("yes"))]),
            }),
        )
        .await;
        carried.push(pair(&key, Some("yes")));
        carried.sort();
        assert_tags(&emr, &case, CLUSTER, &cluster, &carried).await;
    }
}

/// RULE 3 on the two orders the recordings pin: the cluster a listing names is resolved
/// before the listing's own filter values, and the instance group a policy call acts on
/// before the policy that call carries.
#[tokio::test]
async fn a_resource_the_request_names_is_resolved_before_its_other_members() {
    let emr = Emr::new();
    let live = emr.run_job_flow(kept_alive_request("resolved-first")).await;
    // The core group of that cluster is the one an automatic scaling policy may be attached
    // to — "creates or updates an automatic scaling policy for a core instance group or task
    // instance group" (`PutAutoScalingPolicy` doc) — so the policy rows below are answered
    // for the target they name rather than for the group's role.
    let group =
        crate::auto_scaling_policy_target_precedence::core_group_of(&emr, "resolved-first", &live)
            .await;
    let unknown_cluster = "j-2Q7XKV0M4ZRTB";
    let unknown_group = "ig-2ABSENTGROUPX";

    // A listing whose cluster resolves nothing, beside an instance state outside the
    // filter's value set: the CLUSTER is what the caller is told about, under the cluster
    // surface's own discriminator.
    let (status, payload) = emr
        .call(
            "ListInstances",
            json!({
                "ClusterId": unknown_cluster,
                "InstanceStates": ["STOPPED"],
            }),
        )
        .await;
    assert_refused(
        "a listing of instances with both wrong",
        status,
        &payload,
        SERVICE_ERROR,
    );
    assert_eq!(
        error_code(&payload).as_deref(),
        Some("MalformedClusterId"),
        "case \"a listing of instances with both wrong\": expected the cluster \
         discriminator, got {payload}"
    );
    assert_eq!(
        error_message(&payload),
        format!("Cluster id '{unknown_cluster}' is not valid."),
        "case \"a listing of instances with both wrong\": expected the cluster sentence, \
         got {payload}"
    );

    // A policy call naming an instance group this account holds none of, beside an
    // adjustment type outside the value set the nested policy declares: the GROUP wins.
    let policy = |adjustment: &str| {
        json!({
            "Constraints": { "MinCapacity": 1, "MaxCapacity": 2 },
            "Rules": [{
                "Name": "scale-out",
                "Action": {
                    "SimpleScalingPolicyConfiguration": {
                        "AdjustmentType": adjustment,
                        "ScalingAdjustment": 1,
                    },
                },
                "Trigger": {
                    "CloudWatchAlarmDefinition": {
                        "ComparisonOperator": "LESS_THAN",
                        "MetricName": "YARNMemoryAvailablePercentage",
                        "Period": 300,
                        "Threshold": 15.0,
                    },
                },
            }],
        })
    };
    let (status, payload) = emr
        .call(
            "PutAutoScalingPolicy",
            json!({
                "ClusterId": &live,
                "InstanceGroupId": unknown_group,
                "AutoScalingPolicy": policy("PERCENT_CHANGE"),
            }),
        )
        .await;
    assert_refused(
        "a policy call with both wrong",
        status,
        &payload,
        REQUEST_VALIDATION,
    );
    assert_eq!(
        error_message(&payload),
        format!("Instance group id '{unknown_group}' is not valid."),
        "case \"a policy call with both wrong\": expected the instance-group sentence, got \
         {payload}"
    );

    // The same policy, on the pair this account DOES hold: the policy itself is what is
    // judged then, so the order above is a precedence and not a blanket refusal.
    let (status, payload) = emr
        .call(
            "PutAutoScalingPolicy",
            json!({
                "ClusterId": &live,
                "InstanceGroupId": &group,
                "AutoScalingPolicy": policy("PERCENT_CHANGE"),
            }),
        )
        .await;
    assert_refused(
        "a policy call whose pair resolves",
        status,
        &payload,
        REQUEST_VALIDATION,
    );
    let said = error_message(&payload);
    assert!(
        said.contains("adjustmentType"),
        "case \"a policy call whose pair resolves\": the policy's own member must be named, \
         got {said:?}"
    );

    // And the pair with a policy the service accepts is served, so nothing above refused
    // the operation itself.
    let attached = emr
        .ok(
            "PutAutoScalingPolicy",
            json!({
                "ClusterId": &live,
                "InstanceGroupId": &group,
                "AutoScalingPolicy": policy("CHANGE_IN_CAPACITY"),
            }),
        )
        .await;
    assert_eq!(
        attached["InstanceGroupId"].as_str(),
        Some(group.as_str()),
        "case \"a policy call that resolves\": the attach must answer the group it was \
         given, got {attached}"
    );
}
