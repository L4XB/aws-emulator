// SPDX-License-Identifier: CC0-1.0

//! The SECRET-backed application estate a stack deploys — a bucket, a table, a secret, and the
//! function that reads them — in the Region the stack was created in.
//!
//! RULE: a stack is a Regional record, and CloudFormation provisions every resource it declares
//! by calling the service that OWNS that resource at the endpoint of the stack's own Region,
//! signed for that same Region — so a stack whose resources span several services reaches
//! `CREATE_COMPLETE` whichever Region it was submitted in, and each resource is really held by
//! its owning service in THAT Region.
//!
//! Why it matters: the Region in a SigV4 credential scope is part of the signing key, so it
//! states which Region's endpoint a request was built for, and a service holds a request's scope
//! against the endpoint it reached. A provider that signs for the stack's Region while addressing
//! one fixed Region's endpoint has made a call that could not have been signed there, so the
//! owning service answers about the request's authorization header instead of creating the
//! resource: the resource fails and the whole stack rolls back, leaving a client that deployed
//! anywhere but that one Region with no application at all.
//!
//! What the rows span is what the rule generalises over — WHICH Region the stack is created in:
//! the Region whose buckets carry no location constraint of their own, another Region of the same
//! geography, and one south of the equator. Each is a Region code of the form AWS publishes
//! (`<geography>-<area>-<number>`), and nothing about the rule is keyed to any one of them.
//!
//! What this suite adds beside its siblings, which read a bucket, a function, a role, a log group
//! and a table back in the stack's Region (`bucket_created_in_the_stacks_own_region.rs`,
//! `notification_estate_in_the_stacks_region.rs`, `stack_region_reaches_every_resource_provider.rs`
//! and `sam_expansion_deploys_in_the_callers_region.rs`), is the AWS Secrets Manager leg of the
//! same rule: the secret such an application keeps its credential in is created in the stack's own
//! Region, under the ARN that names it, and its declared value reads back there — a `CreateSecret`
//! a provider addressed at another Region than the stack's could not have made.
//!
//! Every expected value is computed from what the row declares — the ARN forms AWS publishes —
//! never read back out of the answer under test. The one wait is on the CONDITION the next step
//! needs, looked at again until it holds or a deadline far beyond this emulator's own spans
//! passes, so a loaded host cannot decide any outcome.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::dynamodb_in;
use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_text, AMBIENT_ACCESS_KEY_ID,
};
use crate::notification_estate_in_the_stacks_region::{function_arn, lambda_in};
use crate::stack_lifecycle::{acknowledging_iam, output_value, ACCOUNT_ID};
use crate::stack_owned_secret_teardown::secretsmanager_in;
use crate::stack_resource_provisioning::s3_in;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the estate declares.
const ROLE_ID: &str = "WriterRole";
const FUNCTION_ID: &str = "WriterFunction";
const BUCKET_ID: &str = "IntakeBucket";
const TABLE_ID: &str = "IntakeTable";
const SECRET_ID: &str = "IntakeSecret";

/// The header Amazon S3 reports a bucket's own Region in (the modelled binding of
/// `HeadBucketOutput$BucketRegion`).
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The value the secret is declared with, which is what `GetSecretValue` must answer for it: a
/// document, the form an application keeps a credential in.
const DECLARED_SECRET_STRING: &str = r#"{"username":"intake","password":"an-example-value"}"#;

/// The partition every Region of these rows is in, which the ARNs the owning services mint name.
const PARTITION: &str = "aws";

/// One row: the Region the estate is deployed in.
struct Row {
    case: &'static str,
    region: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region whose buckets carry no location constraint of their own",
        region: "us-east-1",
    },
    Row {
        case: "another Region of the same geography",
        region: "us-west-2",
    },
    Row {
        case: "a Region south of the equator",
        region: "ap-southeast-2",
    },
];

/// The names one row's estate is deployed under, each carrying the row's Region so no two rows
/// can read each other's records.
struct Names {
    stack: String,
    bucket: String,
    table: String,
    secret: String,
    function: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            stack: format!("intake-estate-{region}"),
            bucket: format!("intake-estate-{region}-objects"),
            table: format!("intake-estate-{region}-items"),
            secret: format!("intake-estate-{region}-credential"),
            function: format!("intake-estate-{region}-writer"),
        }
    }
}

/// The estate one row deploys: the bucket objects arrive in, the table the application writes, the
/// secret it holds its credential in, and the function that reads both — four owning services
/// behind one `CreateStack`.
fn estate_template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": names.bucket},
            },
            TABLE_ID: {
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "TableName": names.table,
                    "KeySchema": [{"AttributeName": "itemId", "KeyType": "HASH"}],
                    "AttributeDefinitions": [{"AttributeName": "itemId", "AttributeType": "S"}],
                    "BillingMode": "PAY_PER_REQUEST",
                },
            },
            SECRET_ID: {
                "Type": "AWS::SecretsManager::Secret",
                "Properties": {
                    "Name": names.secret,
                    "SecretString": DECLARED_SECRET_STRING,
                },
            },
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            FUNCTION_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": names.function,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": [ROLE_ID, "Arn"]},
                    "Code": {"ZipFile": "def handler(event, context):\n    return {}\n"},
                    "Environment": {"Variables": {
                        "TABLE_NAME": {"Ref": TABLE_ID},
                        "SECRET_ARN": {"Ref": SECRET_ID},
                        "BUCKET_NAME": {"Ref": BUCKET_ID},
                    }},
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": BUCKET_ID}},
            "TableName": {"Value": {"Ref": TABLE_ID}},
            "SecretArn": {"Value": {"Ref": SECRET_ID}},
            "FunctionArn": {"Value": {"Fn::GetAtt": [FUNCTION_ID, "Arn"]}},
        },
    })
    .to_string()
}

/// The ARN AWS publishes for a table: `arn:<partition>:dynamodb:<region>:<account>:table/<name>`,
/// which is what `AWS::DynamoDB::Table`'s `Arn` attribute returns.
fn table_arn(region: &str, table: &str) -> String {
    format!("arn:{PARTITION}:dynamodb:{region}:{ACCOUNT_ID}:table/{table}")
}

/// The ARN prefix AWS Secrets Manager mints a secret under —
/// `arn:<partition>:secretsmanager:<region>:<account>:secret:<name>-` — the part a declaration
/// decides; the characters after it are the ones the owning service draws per secret, so they are
/// never spelled here.
fn secret_arn_prefix(region: &str, secret: &str) -> String {
    format!("arn:{PARTITION}:secretsmanager:{region}:{ACCOUNT_ID}:secret:{secret}-")
}

/// One AWS Secrets Manager read, addressed to `region`'s own endpoint and signed for that same
/// Region — the way a client that deployed there reads its secret back.
async fn secret_read(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    secret_id: &str,
) -> (u16, Value) {
    secretsmanager_in(router, region, operation, &json!({"SecretId": secret_id})).await
}

#[tokio::test]
async fn a_secret_backed_estate_deploys_in_the_region_its_stack_was_created_in() {
    for row in ROWS {
        let Row { case, region } = row;
        // One router — and so one store — per row: a bucket's NAME is global to the object store,
        // and every row deploys an estate of its own.
        let router = router();
        let names = Names::of(region);

        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", &names.stack),
                member("TemplateBody", &estate_template(&names)),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack in {region} must be accepted, got {code} {body}"
        );

        let settled = settled_stack(case, &router, region, &names.stack).await;
        let settled_status = xml_text(&settled, "StackStatus").unwrap_or_default();
        if settled_status != status::CREATE_COMPLETE {
            let reasons = stack_event_reasons(&router, region, &names.stack).await;
            panic!(
                "case {case:?}: the estate must reach {} in {region}, got {settled_status:?}; the \
                 stack recorded {reasons:?}",
                status::CREATE_COMPLETE
            );
        }

        // The handles a deploying client reads its own application from, each computed from the
        // declaration rather than from the answer.
        for (key, wanted) in [
            ("BucketName", names.bucket.clone()),
            ("TableName", names.table.clone()),
            ("FunctionArn", function_arn(region, &names.function)),
        ] {
            let published = output_value(&settled, key).unwrap_or_default();
            assert_eq!(
                published, wanted,
                "case {case:?}: output {key} must be {wanted:?}, got {published:?}"
            );
        }
        let published_secret = output_value(&settled, "SecretArn").unwrap_or_default();
        let wanted_prefix = secret_arn_prefix(region, &names.secret);
        assert!(
            published_secret.starts_with(&wanted_prefix),
            "case {case:?}: the published secret ARN must start {wanted_prefix:?}, got \
             {published_secret:?}"
        );

        // Amazon S3 really holds the bucket at THAT Region's endpoint, and reports that Region as
        // the bucket's own.
        let held = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "HEAD",
            &format!("/{}", names.bucket),
            b"",
        )
        .await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {:?} at the {region} endpoint, got {} {}",
            names.bucket, held.status, held.body
        );
        assert_eq!(
            held.header(BUCKET_REGION_HEADER).as_deref(),
            Some(*region),
            "case {case:?}: the bucket must be reported in {region}, got {:?}",
            held.header(BUCKET_REGION_HEADER)
        );

        // Amazon DynamoDB holds the table in that same Region, under the ARN that names it.
        let (read, described) = dynamodb_in(
            &router,
            region,
            "DescribeTable",
            &json!({"TableName": names.table}),
        )
        .await;
        assert_eq!(
            read, 200,
            "case {case:?}: Amazon DynamoDB must hold {:?} in {region}, got {read} {described}",
            names.table
        );
        let reported_table = described
            .pointer("/Table/TableArn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let wanted_table = table_arn(region, &names.table);
        assert_eq!(
            reported_table, wanted_table,
            "case {case:?}: the table must be reported as {wanted_table:?}, got \
             {reported_table:?}"
        );

        // AWS Secrets Manager holds the secret in that same Region: the ARN it reports is the one
        // the stack published, and the Region segment of it is the row's own.
        let (read, secret) =
            secret_read(&router, region, "DescribeSecret", &published_secret).await;
        assert_eq!(
            read, 200,
            "case {case:?}: AWS Secrets Manager must hold {published_secret:?} in {region}, got \
             {read} {secret}"
        );
        let reported_arn = secret
            .get("ARN")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported_arn, published_secret,
            "case {case:?}: the secret must be reported as {published_secret:?}, got \
             {reported_arn:?}"
        );
        let reported_name = secret
            .get("Name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported_name, names.secret,
            "case {case:?}: the secret must be held under {:?}, got {reported_name:?}",
            names.secret
        );

        // ...and the value the declaration carried reads back there, which is what the application
        // the stack deployed reads at run time.
        let (read, value) =
            secret_read(&router, region, "GetSecretValue", &published_secret).await;
        assert_eq!(
            read, 200,
            "case {case:?}: GetSecretValue({published_secret:?}) in {region} must answer 200, got \
             {read} {value}"
        );
        let reported_value = value
            .get("SecretString")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported_value, DECLARED_SECRET_STRING,
            "case {case:?}: the declared secret value must read back, got {reported_value:?}"
        );

        // ...and AWS Lambda holds the function that reads all three, in that same Region.
        let (read, function) = lambda_in(
            &router,
            region,
            &format!("/2015-03-31/functions/{}", names.function),
        )
        .await;
        assert_eq!(
            read, 200,
            "case {case:?}: AWS Lambda must hold {:?} in {region}, got {read} {function}",
            names.function
        );
        let reported_function = function
            .pointer("/Configuration/FunctionArn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let wanted_function = function_arn(region, &names.function);
        assert_eq!(
            reported_function, wanted_function,
            "case {case:?}: the function must be reported as {wanted_function:?}, got \
             {reported_function:?}"
        );
    }
}
