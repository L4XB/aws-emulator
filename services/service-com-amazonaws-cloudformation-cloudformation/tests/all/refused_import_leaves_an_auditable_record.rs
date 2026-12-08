// SPDX-License-Identifier: CC0-1.0

//! What a client is LEFT WITH when CloudFormation refuses an import, end to end over the
//! awsQuery wire.
//!
//! RULE: CloudFormation plans an IMPORT change set by reading every resource its mapping names
//! from the service that OWNS the type, and a resource that service does not hold is no
//! resource to adopt — so the change set is PERSISTED in `FAILED`, with `ExecutionStatus`
//! `UNAVAILABLE` and the owning resource provider's own not-found diagnostic as its
//! `StatusReason`. The refusal is therefore AUDITABLE and it provisioned nothing: the change
//! set stays listed by `ListChangeSets` and describable by `DescribeChangeSet`,
//! `ExecuteChangeSet` refuses it for the status it is in and leaves it exactly as it was, the
//! stack keeps the status and the resources it already had, and the identifier the mapping
//! named is still absent from the service that owns it.
//!
//! The rows differ along what the rule generalises over: which type's provider is read and
//! whether it words the absence itself, whether the identifier comes from the name the
//! TEMPLATE states or only from the mapping's own `ResourceIdentifier`, and how many entries
//! the mapping carries — a mapping of two whose FIRST entry nothing holds fails on that entry
//! even though its second one resolves.
//!
//! `listed_import_change_set_failures.rs` holds the verdict side of the same rule, and the
//! renderers both suites ask for their imports through; this suite is what a client can still
//! DO with the record that verdict left behind, which is what makes a refused import auditable
//! rather than merely refused.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status,
};

use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
};
use crate::dynamodb_table_resources::{describe_table, dynamodb};
use crate::harness::{create_stack, member, refusal, router_with_engine, xml_text};
use crate::listed_import_change_set_failures::{
    import_template, listed, mapping_members, Declared, Mapped, Summarised,
};
use crate::stack_lifecycle::describe_stack;
use crate::stack_resources::{resources_of, wire_resources};

/// The stack every import below is planned against, and the one resource its own revision
/// declares — the shape an app that renders nothing but a wait-condition handle deploys.
const STACK: &str = "refused-import-audit";
const HANDLE_LOGICAL_ID: &str = "Handle";
const OWN_DECLARATION: &str = r#""Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}"#;

/// The table a client created out of band, which an entry of one mapping resolves to.
const PRESENT_TABLE: &str = "refused-import-present";

/// ...and the identifiers a mapping could name that nothing ever created.
const ABSENT_TABLE: &str = "refused-import-absent-table";
const NAMED_ABSENT_TABLE: &str = "refused-import-absent-named-table";
const ABSENT_BUCKET: &str = "refused-import-absent-bucket";
const ABSENT_PARAMETER: &str = "/refused-import/absent";

/// The properties of a table declared the way the CDK synthesizes one it is importing: the
/// mapping file, not the template, is what names it.
const UNNAMED_TABLE: &str = r#""KeySchema":[{"AttributeName":"pk","KeyType":"HASH"}],
    "AttributeDefinitions":[{"AttributeName":"pk","AttributeType":"S"}],
    "BillingMode":"PAY_PER_REQUEST""#;

/// ...and of the same table with the name the TEMPLATE itself states (`NAMED_ABSENT_TABLE`).
const NAMED_TABLE: &str = r#""TableName":"refused-import-absent-named-table",
    "KeySchema":[{"AttributeName":"pk","KeyType":"HASH"}],
    "AttributeDefinitions":[{"AttributeName":"pk","AttributeType":"S"}],
    "BillingMode":"PAY_PER_REQUEST""#;

const MAPPED_TABLE_DECLARATION: &[Declared] = &[Declared {
    logical_id: "AdoptedTable",
    resource_type: "AWS::DynamoDB::Table",
    properties: UNNAMED_TABLE,
}];

const NAMED_TABLE_DECLARATION: &[Declared] = &[Declared {
    logical_id: "AdoptedTable",
    resource_type: "AWS::DynamoDB::Table",
    properties: NAMED_TABLE,
}];

const BUCKET_DECLARATION: &[Declared] = &[Declared {
    logical_id: "AdoptedBucket",
    resource_type: "AWS::S3::Bucket",
    properties: r#""BucketName":"refused-import-absent-bucket""#,
}];

const PARAMETER_DECLARATION: &[Declared] = &[Declared {
    logical_id: "AdoptedParameter",
    resource_type: "AWS::SSM::Parameter",
    properties: r#""Name":"/refused-import/absent","Type":"String","Value":"held""#,
}];

const TWO_TABLE_DECLARATIONS: &[Declared] = &[
    Declared {
        logical_id: "AdoptedTable",
        resource_type: "AWS::DynamoDB::Table",
        properties: UNNAMED_TABLE,
    },
    Declared {
        logical_id: "AdoptedPresentTable",
        resource_type: "AWS::DynamoDB::Table",
        properties: UNNAMED_TABLE,
    },
];

/// One row: an IMPORT change set of the stack whose mapping names a resource nothing holds,
/// and the diagnostic the refusal must carry.
struct Row {
    case: &'static str,
    change_set: &'static str,
    declarations: &'static [Declared],
    mapping: &'static [Mapped],
    /// The `StatusReason` the failed change set must carry — the sentence the type's own
    /// resource provider states for a resource it cannot read.
    reason: String,
    /// The DynamoDB table the mapping named that must still be absent from that service once
    /// the import has been refused, where the row names one.
    absent_table: Option<&'static str>,
}

/// The rows: the imports the stack is asked for, each naming something nothing holds.
///
/// Each not-found sentence is the one the type's OWN resource provider states for a resource it
/// cannot read — Amazon DynamoDB and Amazon S3 word the absence themselves, while a type whose
/// handler reports through the generic resource-provider base class is reported in the uniform
/// "Resource of type '<type>' with identifier '<id>' was not found."
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a table only the mapping file names",
            change_set: "refused-import-mapped-table",
            declarations: MAPPED_TABLE_DECLARATION,
            mapping: &[Mapped {
                logical_id: "AdoptedTable",
                resource_type: "AWS::DynamoDB::Table",
                identifier_key: "TableName",
                identifier: ABSENT_TABLE,
            }],
            reason: format!("Table: {ABSENT_TABLE} does not exist."),
            absent_table: Some(ABSENT_TABLE),
        },
        Row {
            case: "a table the TEMPLATE names",
            change_set: "refused-import-named-table",
            declarations: NAMED_TABLE_DECLARATION,
            mapping: &[Mapped {
                logical_id: "AdoptedTable",
                resource_type: "AWS::DynamoDB::Table",
                identifier_key: "TableName",
                identifier: NAMED_ABSENT_TABLE,
            }],
            reason: format!("Table: {NAMED_ABSENT_TABLE} does not exist."),
            absent_table: Some(NAMED_ABSENT_TABLE),
        },
        Row {
            case: "a bucket whose provider words the absence itself",
            change_set: "refused-import-bucket",
            declarations: BUCKET_DECLARATION,
            mapping: &[Mapped {
                logical_id: "AdoptedBucket",
                resource_type: "AWS::S3::Bucket",
                identifier_key: "BucketName",
                identifier: ABSENT_BUCKET,
            }],
            reason: "Bucket not found".to_string(),
            absent_table: None,
        },
        Row {
            case: "a parameter reported through the generic base class",
            change_set: "refused-import-parameter",
            declarations: PARAMETER_DECLARATION,
            mapping: &[Mapped {
                logical_id: "AdoptedParameter",
                resource_type: "AWS::SSM::Parameter",
                identifier_key: "Name",
                identifier: ABSENT_PARAMETER,
            }],
            reason: format!(
                "Resource of type 'AWS::SSM::Parameter' with identifier '{ABSENT_PARAMETER}' \
                 was not found."
            ),
            absent_table: None,
        },
        Row {
            case: "a mapping of two whose FIRST entry nothing holds",
            change_set: "refused-import-first-of-two",
            declarations: TWO_TABLE_DECLARATIONS,
            mapping: &[
                Mapped {
                    logical_id: "AdoptedTable",
                    resource_type: "AWS::DynamoDB::Table",
                    identifier_key: "TableName",
                    identifier: ABSENT_TABLE,
                },
                Mapped {
                    logical_id: "AdoptedPresentTable",
                    resource_type: "AWS::DynamoDB::Table",
                    identifier_key: "TableName",
                    identifier: PRESENT_TABLE,
                },
            ],
            reason: format!("Table: {ABSENT_TABLE} does not exist."),
            absent_table: Some(ABSENT_TABLE),
        },
    ]
}

/// The `(Status, ExecutionStatus, StatusReason)` `DescribeChangeSet` reports for `change_set`,
/// beside the change set's own ARN.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    change_set: &str,
) -> (String, String, String, String) {
    let (code, plan) = describe_change_set(router, change_set, Some(STACK)).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the refused import must stay describable, got {code} {plan}"
    );
    (
        xml_text(&plan, "Status").unwrap_or_default(),
        xml_text(&plan, "ExecutionStatus").unwrap_or_default(),
        xml_text(&plan, "StatusReason").unwrap_or_default(),
        xml_text(&plan, "ChangeSetId").unwrap_or_default(),
    )
}

/// RULE: a refused import leaves a durable, auditable record — a `FAILED` change set a client
/// can list, describe and not execute — and provisions nothing, so the stack and the services
/// that own the named types are exactly as they were.
#[tokio::test]
async fn a_refused_import_leaves_a_failed_change_set_and_provisions_nothing() {
    let (router, engine) = router_with_engine();

    // The table a client created out of band, which nothing of CloudFormation's manages.
    let (code, answered) = dynamodb(
        &router,
        "CreateTable",
        &json!({
            "TableName": PRESENT_TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "the client's own CreateTable must be accepted, got {code} {answered}"
    );

    // The stack the imports are planned against, deployed from its own revision.
    let (code, answered) = create_stack(
        &router,
        STACK,
        &import_template(OWN_DECLARATION, &[]),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "the stack the imports are planned for must be created, got {code} {answered}"
    );
    settle_the_store(&router, &engine).await;
    let (_, before) = describe_stack(&router, STACK).await;
    assert_eq!(
        xml_text(&before, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "the stack must reach CREATE_COMPLETE before the imports, got {before}"
    );

    let rows = rows();
    for row in &rows {
        let case = row.case;
        let mut members = vec![
            member("ChangeSetType", "IMPORT"),
            member(
                "TemplateBody",
                &import_template(OWN_DECLARATION, row.declarations),
            ),
        ];
        members.extend(mapping_members(row.mapping));
        let (code, answered) = create_change_set(&router, STACK, row.change_set, &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the change set must be created, got {code} {answered}"
        );
    }
    settle_the_store(&router, &engine).await;

    // Every refusal is a record a client can find by LISTING the stack's change sets, with the
    // owning provider's own diagnostic on it.
    let reported = listed(&router, STACK).await;
    let expected: Vec<Summarised> = rows
        .iter()
        .map(|row| {
            (
                row.change_set.to_string(),
                change_set_status::FAILED.to_string(),
                execution_status::UNAVAILABLE.to_string(),
                row.reason.clone(),
            )
        })
        .collect();
    assert_eq!(
        reported, expected,
        "every refused import must be listed as a FAILED change set: expected {expected:?}, \
         got {reported:?}"
    );

    for row in &rows {
        let case = row.case;
        let wanted = (
            change_set_status::FAILED.to_string(),
            execution_status::UNAVAILABLE.to_string(),
            row.reason.clone(),
        );
        let (status, execution, reason, change_set_id) =
            described(&router, case, row.change_set).await;
        assert_eq!(
            (status, execution, reason),
            wanted,
            "case {case:?}: the described change set must carry the refusal, expected {wanted:?}"
        );

        // ...and it is a plan nothing can be executed from: the refusal names the change set's
        // own ARN and the status it is in.
        let (code, body) = execute_change_set(&router, row.change_set, Some(STACK)).await;
        assert_eq!(
            code, 400,
            "case {case:?}: executing a failed import must be refused, got {code} {body}"
        );
        let answered = refusal(&body);
        let wanted_refusal = (
            "InvalidChangeSetStatus".to_string(),
            format!(
                "ChangeSet [{change_set_id}] cannot be executed in its current status of [{}]",
                change_set_status::FAILED
            ),
        );
        assert_eq!(
            answered, wanted_refusal,
            "case {case:?}: expected {wanted_refusal:?}, got {answered:?}"
        );

        // The refused execution changes nothing about the record: it still reports the same
        // verdict a client polling for it reads.
        let (status, execution, reason, _) = described(&router, case, row.change_set).await;
        assert_eq!(
            (status, execution, reason),
            wanted,
            "case {case:?}: the record must survive the refused execution, expected {wanted:?}"
        );
    }

    // Nothing was provisioned for any of them: the stack keeps the status and the one resource
    // it already had.
    let (_, after) = describe_stack(&router, STACK).await;
    assert_eq!(
        xml_text(&after, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "the stack must keep the status it had, got {after}"
    );
    let (code, body) = resources_of(&router, STACK).await;
    assert_eq!(
        code, 200,
        "the stack's resources must be readable, got {code} {body}"
    );
    let managed: Vec<String> = wire_resources(&body)
        .iter()
        .map(|resource| resource.logical_id.clone().unwrap_or_default())
        .collect();
    assert_eq!(
        managed,
        vec![HANDLE_LOGICAL_ID.to_string()],
        "the stack must manage only what it already had, got {managed:?}"
    );

    // ...and the identifier each mapping named is still absent from the service that owns it,
    // answered in that service's OWN wording for a table it does not hold — while the table a
    // client really created is untouched.
    for row in &rows {
        let case = row.case;
        let Some(absent) = row.absent_table else {
            continue;
        };
        let (code, answered) =
            dynamodb(&router, "DescribeTable", &json!({"TableName": absent})).await;
        assert_eq!(
            code, 400,
            "case {case:?}: the table the import named must still be absent, got {code} \
             {answered}"
        );
        let reported = (
            answered
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .rsplit('#')
                .next()
                .unwrap_or_default()
                .to_string(),
            answered
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        );
        let wanted = (
            "ResourceNotFoundException".to_string(),
            format!("Requested resource not found: Table: {absent} not found"),
        );
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected {wanted:?}, got {reported:?}"
        );
    }
    let held = describe_table(&router, PRESENT_TABLE).await;
    assert!(
        held.is_some(),
        "the table the client really created must be untouched, got {held:?}"
    );
}
