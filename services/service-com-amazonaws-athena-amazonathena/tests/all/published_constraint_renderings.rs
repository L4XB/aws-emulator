// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a constraint refusal of this service says about the value and the
//! requirement it names, driven over the same router the emulator boots.
//!
//! THE RULE UNDER TEST: a refused request is told every requirement it broke, each stated as
//! the service PUBLISHES that requirement for the member's shape — the expression written the
//! way the service publishes it, the value set listed the way the service lists it, the
//! rejected value quoted where the service quotes it — and the clauses of one member run the
//! expression first and its bounds after. Which operation carried the member does not change
//! any of that: the rendering belongs to the member's shape, so every operation that reaches
//! one is stated alike.
//!
//! The rows differ along what the rule generalises over: the shape the member targets, which
//! operation and which member path carried it, which part of the requirement the value breaks,
//! where the offending character sits, and how long the value is.
//!
//! Nothing here waits on the wall clock: every assertion is about what one call answers.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    ERROR_CODE_INVALID_INPUT, NOTEBOOK_TYPE_IPYNB, PYSPARK_ENGINE_VERSION,
    RESOURCE_ARN_PATTERN, WORK_GROUP_STATE_DISABLED, WORK_GROUP_STATE_ENABLED,
    WORK_GROUP_STATE_PENDING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, create_work_group, message, router};

/// The Region every ARN below names, which is the Region the harness signs for.
const REGION: &str = "us-east-1";

/// The one canonical account id this emulator presents.
fn account() -> &'static str {
    ::engine::emulator_account_id()
}

/// The expression a clause about a `CatalogNameString` quotes: the modelled one
/// (`smithy_query(query="shape",shape="CatalogNameString")`,
/// `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$`) as this service publishes it,
/// which is the expression inside its whole-value anchors.
///
/// Written out here rather than read off the implementation, so a clause that lost either half
/// of the expression fails the row.
const PUBLISHED_CATALOG_NAME_PATTERN: &str =
    r"[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*";

/// The expression a clause about an `S3Uri` quotes: the modelled one
/// (`smithy_query(query="shape",shape="S3Uri")`) as this service publishes it, which is the
/// expression AS DECLARED — both anchors included, because an unanchored expression describes
/// a weaker rule than the one the service applies.
const PUBLISHED_S3_URI_PATTERN: &str = "^(https|s3|S3)://([^/]+)/?(.*)$";

/// The modelled maximum on `AmazonResourceName`
/// (`smithy_query(query="shape",shape="AmazonResourceName")`, `@length 1..1011`).
const MAX_RESOURCE_ARN_CHARS: usize = 1011;

/// The sentence a value outside the catalog-name expression at `member` is refused with: AWS's
/// validation envelope over one clause naming the member, quoting the expression, and quoting
/// the value that broke it where the sentence can carry that value — `quoted` says whether it
/// can, which is a fact of the value and not of the operation that carried it.
fn expected_catalog_name_message(member: &str, value: &str, quoted: bool) -> String {
    let stated = if quoted {
        format!("Value '{value}' at '{member}'")
    } else {
        format!("Value at '{member}'")
    };
    format!(
        "1 validation error detected: {stated} failed to satisfy \
         constraint: Member must satisfy regular expression pattern: \
         {PUBLISHED_CATALOG_NAME_PATTERN}"
    )
}

/// One operation that takes a `CatalogNameString`, as this suite drives it: the member path a
/// clause about its catalog name names, which member of the request the name goes in, and the
/// members the operation requires beside it.
struct CatalogNameCarrier {
    /// The operation's name, which opens the case name of every row it is driven in.
    operation: &'static str,
    /// The member path a clause about the name names.
    member: &'static str,
    /// The input member the name travels in.
    carried_in: &'static str,
    /// The members the operation requires beside the name.
    beside: Value,
}

/// Every operation of this service whose input carries a `CatalogNameString` member — the whole
/// surface the rule holds over, not only the reads the recorded refusals came from
/// (`grep -l catalog_name_pattern_error src/ops/*.rs` names them; the shape is
/// `smithy_query(query="shape",shape="CatalogNameString")`).
fn catalog_name_carriers() -> Vec<CatalogNameCarrier> {
    vec![
        CatalogNameCarrier {
            operation: "GetDatabase",
            member: "catalogName",
            carried_in: "CatalogName",
            beside: json!({ "DatabaseName": "sales" }),
        },
        CatalogNameCarrier {
            operation: "ListDatabases",
            member: "catalogName",
            carried_in: "CatalogName",
            beside: json!({}),
        },
        CatalogNameCarrier {
            operation: "GetTableMetadata",
            member: "catalogName",
            carried_in: "CatalogName",
            beside: json!({ "DatabaseName": "sales", "TableName": "orders" }),
        },
        CatalogNameCarrier {
            operation: "ListTableMetadata",
            member: "catalogName",
            carried_in: "CatalogName",
            beside: json!({ "DatabaseName": "sales" }),
        },
        CatalogNameCarrier {
            operation: "UpdateDataCatalog",
            member: "name",
            carried_in: "Name",
            beside: json!({ "Type": "GLUE" }),
        },
        CatalogNameCarrier {
            operation: "GetDataCatalog",
            member: "name",
            carried_in: "Name",
            beside: json!({}),
        },
        CatalogNameCarrier {
            operation: "DeleteDataCatalog",
            member: "name",
            carried_in: "Name",
            beside: json!({}),
        },
        CatalogNameCarrier {
            operation: "CreateDataCatalog",
            member: "name",
            carried_in: "Name",
            beside: json!({ "Type": "GLUE", "Parameters": { "catalog-id": "000000000000" } }),
        },
    ]
}

/// The catalog names the modelled expression EXCLUDES, each with whether the clause refusing it
/// QUOTES the value: the class it writes admits the tab and `U+0020`..`U+D7FF`,
/// `U+E000`..`U+FFFD` and the astral planes, so what it excludes is a control character other
/// than the tab and the two non-characters at the end of the basic plane. A clause is a line of
/// text, so it quotes the value unless the value holds a character text cannot hold — one of
/// the controls below the space that is not the tab, the newline or the carriage return. The
/// rows differ along WHICH excluded character the value carries, WHERE it sits, and whether a
/// sentence can carry it.
fn refused_catalog_names() -> Vec<(&'static str, String, bool)> {
    vec![
        ("a newline inside the value", "absent\ncatalog".to_string(), true),
        ("a carriage return", "orders\rcatalog".to_string(), true),
        (
            "a control character at the end",
            "orders\u{1}".to_string(),
            false,
        ),
        ("a control character alone", "\u{7}".to_string(), false),
        (
            "a non-character at the end of the basic plane",
            "orders\u{FFFE}catalog".to_string(),
            true,
        ),
        (
            "a newline in the longest name the model admits",
            format!("{}\n", "c".repeat(255)),
            true,
        ),
    ]
}

/// RULE: the clause a value outside the catalog-name expression is refused with quotes THAT
/// value, verbatim and whole, whichever operation and whichever member path carried it — and
/// states no value where the value is one a sentence cannot carry.
#[tokio::test]
async fn a_refused_catalog_name_is_quoted_back_in_its_clause() {
    let router = router();

    for carrier in catalog_name_carriers() {
        for (broken, name, quoted) in refused_catalog_names() {
            let case = format!("{}: {broken}", carrier.operation);
            let mut request = carrier.beside.clone();
            request[carrier.carried_in] = Value::String(name.clone());
            let (status, refused) = call(&router, carrier.operation, &request).await;
            assert_refusal(
                &case,
                status,
                &refused,
                ERROR_CODE_INVALID_INPUT,
                &expected_catalog_name_message(carrier.member, &name, quoted),
            );
        }
    }
}

/// RULE: a catalog name the expression ADMITS is not refused as that constraint at all — the
/// quoting rule is about the value a constraint rejected, not about every value.
#[tokio::test]
async fn an_admitted_catalog_name_is_not_refused_as_that_constraint() {
    let router = router();

    // Rows differ along the forms the class admits: plain text, the tab it names, a non-ASCII
    // letter, an astral-plane character and the longest name the model admits.
    let rows: Vec<(&str, String)> = vec![
        ("a plain name", "AwsDataCatalog".to_string()),
        ("the tab the class names", "orders\tcatalog".to_string()),
        ("a non-ASCII letter", "catálogo".to_string()),
        ("an astral-plane character", "catalog \u{1F680}".to_string()),
        (
            "the longest name the model admits",
            "c".repeat(256),
        ),
    ];

    for (case, name) in rows {
        let (_, answered) = call(
            &router,
            "GetDataCatalog",
            &json!({ "Name": name.clone() }),
        )
        .await;
        let stated = message(&answered);
        assert!(
            !stated.contains("regular expression pattern"),
            "case {case:?}: a name the expression admits must not be refused as that \
             constraint, got {stated:?}"
        );
    }
}

/// RULE: the expression on an `S3Uri` is published AS THE MODEL DECLARES IT, anchors included,
/// and its clause states no value.
#[tokio::test]
async fn the_expression_on_an_s3_uri_is_published_as_declared() {
    let router = router();
    given_spark_work_group(&router, "spark-published-renderings").await;

    // Rows differ along which part of the expression the value breaks: the scheme, the `://`
    // separator, the authority the expression requires, and an empty value.
    let rows: Vec<(&str, String)> = vec![
        ("no scheme at all", "not-a-uri".to_string()),
        ("a scheme the expression excludes", "ftp://bucket/key".to_string()),
        ("one slash after the scheme", "s3:/bucket/key".to_string()),
        ("no authority", "s3://".to_string()),
        ("the empty value", String::new()),
        (
            "an upper-case scheme the expression excludes",
            "S3:/bucket/key".to_string(),
        ),
    ];

    let expected = format!(
        "1 validation error detected: Value at 'notebookS3LocationUri' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {PUBLISHED_S3_URI_PATTERN}"
    );
    for (case, uri) in rows {
        let (status, refused) = call(
            &router,
            "ImportNotebook",
            &json!({
                "WorkGroup": "spark-published-renderings",
                "Name": "imported",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "NotebookS3LocationUri": uri,
            }),
        )
        .await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, &expected);
    }

    // A URI the expression admits is not refused as that constraint, whichever of the three
    // addressings it takes.
    for (case, uri) in [
        ("the s3 scheme", "s3://bucket/notebook.ipynb"),
        ("the upper-case s3 scheme", "S3://bucket/notebook.ipynb"),
        (
            "the https addressing",
            "https://bucket.s3.us-east-1.amazonaws.com/notebook.ipynb",
        ),
    ] {
        let (_, answered) = call(
            &router,
            "ImportNotebook",
            &json!({
                "WorkGroup": "spark-published-renderings",
                "Name": "imported",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "NotebookS3LocationUri": uri,
            }),
        )
        .await;
        assert!(
            !message(&answered).contains("notebookS3LocationUri"),
            "case {case:?}: a URI the expression admits must not be refused as that \
             constraint, got {:?}",
            message(&answered)
        );
    }
}

/// RULE: a clause about an enumerated member lists the value set the SERVICE publishes for it,
/// which for a workgroup's state is every state it reports.
#[tokio::test]
async fn a_work_group_state_clause_lists_the_published_value_set() {
    let router = router();
    create_work_group(&router, "published-state-set").await;

    let expected = format!(
        "1 validation error detected: Value at 'state' failed to satisfy constraint: \
         Member must satisfy enum value set: [{WORK_GROUP_STATE_ENABLED}, \
         {WORK_GROUP_STATE_PENDING}, {WORK_GROUP_STATE_DISABLED}]"
    );
    // Rows differ along HOW the value sits outside the set: another word, the casing of a
    // member, a member with trailing space, and the empty value.
    for (case, state) in [
        ("a state no set holds", "SUSPENDED"),
        ("a published state in the wrong case", "pending"),
        ("a published state with trailing space", "ENABLED "),
        ("the empty value", ""),
    ] {
        let (status, refused) = call(
            &router,
            "UpdateWorkGroup",
            &json!({ "WorkGroup": "published-state-set", "State": state }),
        )
        .await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, &expected);
    }

    // The set the clause lists is what the member admits of, so each state the MODEL declares
    // is still accepted.
    for state in [WORK_GROUP_STATE_ENABLED, WORK_GROUP_STATE_DISABLED] {
        let (status, answered) = call(
            &router,
            "UpdateWorkGroup",
            &json!({ "WorkGroup": "published-state-set", "State": state }),
        )
        .await;
        assert_eq!(
            status, 200,
            "the state {state} must be accepted, got {status} with {answered:?}"
        );
    }
}

/// RULE: a `ResourceARN` that breaks the modelled bound AND the expression the service applies
/// to the member is told BOTH, the expression first; one that breaks the bound alone is told
/// only the bound.
#[tokio::test]
async fn an_over_long_resource_arn_is_told_every_requirement_it_broke() {
    let router = router();

    // One character past the modelled maximum.
    let over_long = MAX_RESOURCE_ARN_CHARS + 1;
    let account = account();
    // An ARN of `resource` padded with admitted resource-name characters past that maximum.
    let long_arn = |resource: &str| {
        let head = format!("arn:aws:athena:{REGION}:{account}:{resource}");
        format!("{head}{}", "a".repeat(over_long.saturating_sub(head.len())))
    };

    let length_clause = format!(
        "Value at 'resourceARN' failed to satisfy constraint: Member must have length less \
         than or equal to {MAX_RESOURCE_ARN_CHARS}"
    );
    let pattern_clause = format!(
        "Value at 'resourceARN' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {RESOURCE_ARN_PATTERN}"
    );

    // (case, the value the request carried, whether the published expression admits it)
    let rows: Vec<(&str, String, bool)> = vec![
        ("no ARN at all", "x".repeat(over_long), false),
        (
            "a value of multi-byte characters",
            "ü".repeat(over_long),
            false,
        ),
        ("a workgroup ARN", long_arn("workgroup/"), true),
        ("a data catalog ARN", long_arn("datacatalog/"), true),
        (
            "a capacity reservation ARN",
            long_arn("capacity-reservation/"),
            true,
        ),
        ("a system table ARN", long_arn("system-table/"), true),
        (
            "an ARN scoped to a session",
            format!(
                "arn:aws:athena:{REGION}:{account}:workgroup/{}/session/s-0f1e2d3c4b5a",
                "w".repeat(over_long)
            ),
            true,
        ),
        (
            "a resource type the expression does not admit",
            long_arn("session/"),
            false,
        ),
        (
            "another vendor",
            format!(
                "arn:aws:glue:{REGION}:{account}:workgroup/{}",
                "a".repeat(over_long)
            ),
            false,
        ),
        (
            "an account that is not twelve digits",
            format!(
                "arn:aws:athena:{REGION}:12345:workgroup/{}",
                "a".repeat(over_long)
            ),
            false,
        ),
    ];

    for (case, resource_arn, admitted) in rows {
        assert!(
            resource_arn.len() > MAX_RESOURCE_ARN_CHARS,
            "case {case:?}: the row must break the modelled bound, got {} characters",
            resource_arn.len()
        );
        let expected = if admitted {
            format!("1 validation error detected: {length_clause}")
        } else {
            format!("2 validation errors detected: {pattern_clause}; {length_clause}")
        };
        let (status, refused) = call(
            &router,
            "GetResourceDashboard",
            &json!({ "ResourceARN": resource_arn }),
        )
        .await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, &expected);
    }

    // A value the modelled bound ADMITS is measured against the expression by the handler that
    // takes the member, which states that one requirement and no bound.
    let (status, refused) = call(
        &router,
        "GetResourceDashboard",
        &json!({ "ResourceARN": "x".repeat(MAX_RESOURCE_ARN_CHARS) }),
    )
    .await;
    assert_refusal(
        "the longest value the model admits, which is no ARN",
        status,
        &refused,
        ERROR_CODE_INVALID_INPUT,
        &format!("1 validation error detected: {pattern_clause}"),
    );
}

/// Create the Spark enabled workgroup `name`, which is what makes it a workgroup a notebook can
/// be imported into.
async fn given_spark_work_group(router: &MultiServiceRouter, name: &str) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": name,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": "arn:aws:iam::000000000000:role/AthenaSparkExecution"
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {name} must be created, got {status} with {created:?}"
    );
}
