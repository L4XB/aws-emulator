// SPDX-License-Identifier: CC0-1.0

//! What `ApplyPendingMaintenanceAction` answers a `ResourceIdentifier` that names no resource of
//! the account.
//!
//! RULE: which resource the value ADDRESSES decides how a miss on it is reported. An ARN of this
//! service whose resource type is a DB instance's (`db`) or a DB cluster's (`cluster`) — the two
//! resources that carry pending maintenance actions — addresses a resource this call acts on, so
//! one naming none this endpoint holds is reported as the resource it is: the operation's modelled
//! `ResourceNotFoundFault` (`smithy_query(query="operation",
//! operation="ApplyPendingMaintenanceAction")` lists it at httpError 404 with awsQueryError code
//! `ResourceNotFoundFault`, "The specified resource ID was not found"), with the fixed text
//! `Resource not found: ` followed by the resource identifier the ARN carries — never the whole
//! ARN. EVERY OTHER value that resolves to nothing addresses no such resource at all and is judged
//! as a PARAMETER VALUE: HTTP 400 with the Query API's `InvalidParameterValue` and the fixed text
//! `Unknown resource: ` followed by the value the member carried, WHOLE and in the caller's own
//! spelling.
//!
//! The first test spans the rule over the ARN RESOURCE TYPES Amazon RDS publishes for its own
//! resources, over the fields AROUND that type (partition, Region, account, the length and case of
//! the identifier) and over the forms that are no ARN of this service at all. Every row of the
//! parameter-value class asserts both halves of its sentence — that it echoes the value whole, and
//! that it is not the bare identifier an ARN carries — and every row of the not-found class the
//! mirror of it. The second test holds the value fixed and varies everything AROUND the call: what
//! the store holds, how often the call is repeated, and whether a resolving value is still served
//! afterwards.
//!
//! The refusal is also a REFUSAL: nothing it names comes into existence. A resolving identifier is
//! the control in both tests: it is answered with that resource's own pending-action report, so
//! the rows are about the identifier and not about the call.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and the resources the
//! controls resolve against are stood up through the same implemented operations a client would
//! use. The sibling suite `all/maintenance_action_resource_guard.rs` drives the same rule beside
//! the DB snapshot front doors' own preconditions, rotating the `ApplyAction`/`OptInType` pairings
//! as it goes; nothing here restates those.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::{cluster_arn, create_available_cluster};
use crate::db_instances::{
    call, emulator, expect_error, expect_ok, text, texts, wait_for_settle, REGION,
};

/// The account every ARN this service mints belongs to.
///
/// `pub(crate)` here and below: this suite owns the rule, so a sibling suite that varies what
/// surrounds the value reads the refusal's wording and the call from here rather than re-stating
/// either.
pub(crate) const ACCOUNT: &str = "000000000000";

/// The code and the fixed half of the sentence a value that addresses no maintained resource is
/// refused with, written out here rather than read off the crate under test.
pub(crate) const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
pub(crate) const UNKNOWN_RESOURCE: &str = "Unknown resource: ";

/// The code and the fixed half of the sentence a value ADDRESSING a maintained resource this
/// service holds nothing under is reported with, written out here for the same reason: the model
/// lists the fault at HTTP 404 with the awsQuery code `ResourceNotFoundFault`.
pub(crate) const RESOURCE_NOT_FOUND_FAULT: &str = "ResourceNotFoundFault";
pub(crate) const RESOURCE_NOT_FOUND: &str = "Resource not found: ";

/// The ARN resource types that ADDRESS a resource carrying pending maintenance actions: the DB
/// instance's and the DB cluster's, the two resources this operation applies an action to.
const MAINTAINED_RESOURCE_TYPES: [&str; 2] = ["db", "cluster"];

/// The resource types Amazon RDS puts in the ARNs of its own resources, as "Constructing an ARN
/// for Amazon RDS" publishes them — the DB instance (`db`) and DB cluster (`cluster`) this
/// operation applies actions to among them, each asked for here under an identifier nothing
/// creates.
const RDS_ARN_RESOURCE_TYPES: [&str; 12] = [
    "cluster",
    "cluster-endpoint",
    "cluster-pg",
    "cluster-snapshot",
    "db",
    "db-proxy",
    "es",
    "og",
    "pg",
    "ri",
    "secgrp",
    "snapshot",
];

/// Which class a row expects: how the value it carries is reported when it resolves to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// The Query API's `InvalidParameterValue` (HTTP 400), echoing the value whole.
    ParameterValue,
    /// The modelled `ResourceNotFoundFault` (HTTP 404), naming the resource the ARN addresses.
    ResourceNotFound,
}

/// Assert that `resource` is reported in `class`, and answer the body it was reported with.
///
/// `identifier` is the resource identifier the value carries inside it, when it is an ARN: the
/// parameter-value class must NOT shrink its sentence to it, and the not-found class names exactly
/// it and never the whole ARN.
pub(crate) async fn assert_reported(
    router: &MultiServiceRouter,
    case: &str,
    resource: &str,
    identifier: Option<&str>,
    class: Class,
) -> String {
    let answered = apply(router, resource).await;
    let body = match class {
        Class::ParameterValue => {
            let body = expect_error(case, answered, 400, INVALID_PARAMETER_VALUE);
            let message = text(&body, "Message");
            assert_eq!(
                message,
                format!("{UNKNOWN_RESOURCE}{resource}"),
                "case {case:?}: expected the refusal to echo {resource:?} whole, got {message:?}"
            );
            if let Some(identifier) = identifier {
                assert_ne!(
                    message,
                    format!("{UNKNOWN_RESOURCE}{identifier}"),
                    "case {case:?}: expected the whole value and not the identifier \
                     {identifier:?}, got {message:?}"
                );
            }
            assert!(
                !body.contains(RESOURCE_NOT_FOUND_FAULT),
                "case {case:?}: expected the parameter refusal and not the modelled not-found \
                 fault, got {body}"
            );
            body
        }
        Class::ResourceNotFound => {
            let body = expect_error(case, answered, 404, RESOURCE_NOT_FOUND_FAULT);
            let message = text(&body, "Message");
            let addressed =
                identifier.expect("a maintained resource ARN carries the identifier it addresses");
            assert_eq!(
                message,
                format!("{RESOURCE_NOT_FOUND}{addressed}"),
                "case {case:?}: expected the not-found fault to name {addressed:?}, got \
                 {message:?}"
            );
            assert_ne!(
                message,
                format!("{RESOURCE_NOT_FOUND}{resource}"),
                "case {case:?}: expected the resource identifier and not the whole value \
                 {resource:?}, got {message:?}"
            );
            body
        }
    };
    let fault_type = text(&body, "Type");
    assert_eq!(
        fault_type, "Sender",
        "case {case:?}: expected a Sender fault, got {fault_type:?} in {body}"
    );
    body
}

/// The class the ARN resource type `resource_type` earns when the resource it names is not there.
fn class_of(resource_type: &str) -> Class {
    match MAINTAINED_RESOURCE_TYPES.contains(&resource_type) {
        true => Class::ResourceNotFound,
        false => Class::ParameterValue,
    }
}

/// The DB instance and the DB cluster this suite stands up, so every row below fails for the
/// identifier it names rather than because the account holds nothing of that kind.
const STORED: &str = "emu-maint-absent-stored";
const STORED_CLUSTER: &str = "emu-maint-absent-live-cluster";

/// The longest identifier `CreateDBInstance` documents for a DB instance: 1–63 letters,
/// digits or hyphens (`smithy_query(query="doc",shape="CreateDBInstanceMessage",
/// member="DBInstanceIdentifier")`). Used as the identifier of an ARN that names nothing, so
/// the message is asserted at the far end of the length the member admits.
pub(crate) fn longest_identifier() -> String {
    identifier_of_length(63)
}

/// An identifier of `length` characters that no row ever creates a resource for.
fn identifier_of_length(length: usize) -> String {
    let mut identifier = String::from("emu-maint-absent-");
    while identifier.len() < length {
        identifier.push('a');
    }
    identifier.truncate(length);
    identifier
}

/// An ARN of this service in `partition`, `region` and `account`, over `resource_type` and
/// `identifier` — the one place this suite composes a value, so a row differs only in the field it
/// names.
fn rds_arn(
    partition: &str,
    region: &str,
    account: &str,
    resource_type: &str,
    identifier: &str,
) -> String {
    format!("arn:{partition}:rds:{region}:{account}:{resource_type}:{identifier}")
}

/// An ARN of this account and Region over `resource_type` and `identifier`.
fn own_arn(resource_type: &str, identifier: &str) -> String {
    rds_arn("aws", REGION, ACCOUNT, resource_type, identifier)
}

/// `ApplyPendingMaintenanceAction` over `resource`, with one documented action and opt-in
/// pairing, so nothing but the identifier can decide the answer.
pub(crate) async fn apply(router: &MultiServiceRouter, resource: &str) -> (u16, String) {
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

/// Stand up one available DB cluster and one available DB instance.
async fn seed(router: &MultiServiceRouter) {
    create_available_cluster(router, STORED_CLUSTER, "aurora-postgresql", &[]).await;
    expect_ok(
        "the instance the controls resolve against",
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", STORED),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    wait_for_settle();
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_identifier_that_names_no_resource_is_reported_by_what_it_addresses() {
    let router = emulator();
    seed(&router).await;

    let longest = longest_identifier();
    let past_the_bound = identifier_of_length(64);
    // (case, the value the request carries, the resource identifier inside it, its class)
    let mut rows: Vec<(String, String, Option<String>, Class)> = Vec::new();

    // One identifier, asked for under every resource type an RDS ARN can carry: the two types that
    // address a maintained resource are the modelled not-found fault; the ten others are the
    // parameter refusal.
    for resource_type in RDS_ARN_RESOURCE_TYPES {
        let identifier = "emu-maint-absent-by-type";
        rows.push((
            format!("an ARN of resource type {resource_type} naming nothing"),
            own_arn(resource_type, identifier),
            Some(identifier.to_string()),
            class_of(resource_type),
        ));
    }

    // The fields AROUND the resource type, over the two types this operation does act on: another
    // Region, another account, each other partition, an identifier at each end of the length a DB
    // identifier admits and one character past it, a near-miss of a stored resource, a stored
    // resource's identifier under the OTHER type — which moves the class with the type, because the
    // class follows the resource the value ADDRESSES and not the record the account happens to
    // hold — and an upper-case spelling of a stored identifier, which names no resource either.
    for resource_type in MAINTAINED_RESOURCE_TYPES {
        let class = class_of(resource_type);
        for (field, value, identifier) in [
            (
                "another Region",
                rds_arn("aws", "eu-west-1", ACCOUNT, resource_type, STORED),
                STORED.to_string(),
            ),
            (
                "another account",
                rds_arn("aws", REGION, "210987654321", resource_type, STORED),
                STORED.to_string(),
            ),
            (
                "the China partition",
                rds_arn(
                    "aws-cn",
                    "cn-north-1",
                    ACCOUNT,
                    resource_type,
                    "emu-maint-absent-cn",
                ),
                "emu-maint-absent-cn".to_string(),
            ),
            (
                "a GovCloud partition",
                rds_arn(
                    "aws-us-gov",
                    "us-gov-west-1",
                    ACCOUNT,
                    resource_type,
                    "emu-maint-absent-gov",
                ),
                "emu-maint-absent-gov".to_string(),
            ),
            (
                "a one-character identifier",
                own_arn(resource_type, "e"),
                "e".to_string(),
            ),
            (
                "an identifier as long as the member admits",
                own_arn(resource_type, &longest),
                longest.clone(),
            ),
            (
                "an identifier one character past that bound",
                own_arn(resource_type, &past_the_bound),
                past_the_bound.clone(),
            ),
            (
                "a near-miss of the stored instance",
                own_arn(resource_type, &format!("{STORED}-2")),
                format!("{STORED}-2"),
            ),
            (
                "the stored instance's identifier differing only in case",
                own_arn(resource_type, &STORED.to_ascii_uppercase()),
                STORED.to_ascii_uppercase(),
            ),
            (
                "the stored cluster's identifier differing only in case",
                own_arn(resource_type, &STORED_CLUSTER.to_ascii_uppercase()),
                STORED_CLUSTER.to_ascii_uppercase(),
            ),
            (
                "a value carrying the error envelope's own metacharacters",
                own_arn(resource_type, "<probe&echo>"),
                "<probe&echo>".to_string(),
            ),
        ] {
            rows.push((
                format!("a {resource_type} ARN with {field}"),
                value,
                Some(identifier),
                class,
            ));
        }
    }
    // Each stored resource's identifier under the OTHER maintained type, which names no resource of
    // that type and is still reported as the resource it addresses.
    rows.push((
        "the stored instance's identifier under the cluster resource type".to_string(),
        own_arn("cluster", STORED),
        Some(STORED.to_string()),
        Class::ResourceNotFound,
    ));
    rows.push((
        "the stored cluster's identifier under the DB instance resource type".to_string(),
        own_arn("db", STORED_CLUSTER),
        Some(STORED_CLUSTER.to_string()),
        Class::ResourceNotFound,
    ));
    // And the forms that address no maintained resource at all, each judged as the value it is.
    rows.extend([
        (
            "another vendor's ARN, which is no ARN of this service".to_string(),
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance:i-0a1b2c3d4e5f60718"),
            None,
            Class::ParameterValue,
        ),
        (
            "a DB instance ARN with no identifier after its resource type".to_string(),
            own_arn("db", ""),
            None,
            Class::ParameterValue,
        ),
        (
            "a cluster ARN with no identifier after its resource type".to_string(),
            own_arn("cluster", ""),
            None,
            Class::ParameterValue,
        ),
        (
            "an ARN whose account field is no account".to_string(),
            rds_arn("aws", REGION, "not-an-account", "db", STORED),
            None,
            Class::ParameterValue,
        ),
        (
            "the stored instance's bare identifier, which is no ARN".to_string(),
            STORED.to_string(),
            None,
            Class::ParameterValue,
        ),
        (
            "the stored cluster's bare identifier, which is no ARN either".to_string(),
            STORED_CLUSTER.to_string(),
            None,
            Class::ParameterValue,
        ),
        (
            "a near-miss of the stored instance's name, which is no ARN".to_string(),
            format!("{STORED}-2"),
            None,
            Class::ParameterValue,
        ),
        (
            "a word of no identifier shape at all".to_string(),
            "not an rds resource?".to_string(),
            None,
            Class::ParameterValue,
        ),
    ]);

    for (case, resource, identifier, class) in &rows {
        let body = assert_reported(&router, case, resource, identifier.as_deref(), *class).await;
        // A value the caller influences is ENCODED for the envelope it is carried in rather than
        // pasted into it, so the document a client parses still has one `Message` element whose
        // text is the value.
        if resource.contains('<') || resource.contains('&') {
            assert!(
                body.contains("&lt;") && body.contains("&amp;"),
                "case {case:?}: expected the envelope to escape the value's metacharacters, got \
                 {body}"
            );
        }
    }

    // The controls: each stored resource's own ARN resolves, and is answered with its own
    // pending-action report rather than with either refusal above.
    for (case, resource) in [
        ("the stored instance's ARN", own_arn("db", STORED)),
        ("the stored cluster's ARN", cluster_arn(STORED_CLUSTER)),
    ] {
        let resolved = expect_ok(case, apply(&router, &resource).await);
        assert_eq!(
            text(&resolved, "ResourceIdentifier"),
            resource,
            "case {case:?}: expected the report to name the resolved resource, got {resolved}"
        );
    }
}

/// The identifier the second test's values name, which nothing ever creates.
const PROBE: &str = "emu-maint-absent-probe";

/// RULE, held against everything around the call: the answer depends on the value alone — not on
/// what the store holds, and not on how often it is asked — and it is a refusal, so nothing it
/// names comes into existence.
#[tokio::test]
async fn the_answer_depends_on_the_value_alone_and_creates_nothing() {
    let router = emulator();
    // (case, the value, the identifier it addresses, the class it earns)
    let asked: [(&str, String, Option<String>, Class); 2] = [
        (
            "a DB instance ARN naming nothing",
            own_arn("db", PROBE),
            Some(PROBE.to_string()),
            Class::ResourceNotFound,
        ),
        (
            "a DB snapshot ARN, a resource type that carries no maintenance action",
            own_arn("snapshot", PROBE),
            None,
            Class::ParameterValue,
        ),
    ];

    // An EMPTY store: the answer is already the one the value's kind earns rather than a complaint
    // about an account that holds nothing. Asked again, the same answers: a refused call leaves
    // nothing behind that a later call could resolve.
    for round in ["an empty store", "the same call a second time"] {
        for (case, resource, identifier, class) in &asked {
            let case = format!("{case} against {round}");
            assert_reported(&router, &case, resource, identifier.as_deref(), *class).await;
        }
    }

    // Now the account holds resources of both kinds, none of them the one the values name, and the
    // answers do not move.
    seed(&router).await;
    for round in ["a store holding other resources", "that store, asked again"] {
        for (case, resource, identifier, class) in &asked {
            let case = format!("{case} against {round}");
            assert_reported(&router, &case, resource, identifier.as_deref(), *class).await;
        }
    }

    // Every answer above was a refusal: the store still holds exactly the instance the seed
    // created, and the identifier the values carried resolves to no DB instance.
    let page = expect_ok(
        "the instances the account holds after the refusals",
        call(&router, "DescribeDBInstances", &[("", ""); 0]).await,
    );
    assert_eq!(
        texts(&page, "DBInstanceIdentifier"),
        vec![STORED.to_string()],
        "a refused maintenance action must store nothing, got {page}"
    );
    expect_error(
        "describe the instance the answers named",
        call(&router, "DescribeDBInstances", &[("DBInstanceIdentifier", PROBE)]).await,
        404,
        "DBInstanceNotFound",
    );

    // And a value that DOES resolve is served in the same emulator, so the answers above are about
    // the value and not about the call.
    let resource = own_arn("db", STORED);
    let resolved = expect_ok("the stored instance's own ARN", apply(&router, &resource).await);
    assert_eq!(
        text(&resolved, "ResourceIdentifier"),
        resource,
        "expected the report to name the resolved resource, got {resolved}"
    );
}
