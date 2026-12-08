// SPDX-License-Identifier: CC0-1.0

//! The permission differential of a Glue crawler over an Amazon DynamoDB target, across the
//! three services that decide it.
//!
//! RULE: `CreateCrawler` resolves the reads a crawl of a `DynamoDBTarget` makes on the table it
//! names — the table's definition and then the scan of its items — against the permissions in
//! force on the crawl's session AT CALL TIME, and SETTLES on that call: the operation's modelled
//! `InvalidInputException` carrying the table service's own authorization answer, with no crawler
//! and no catalog table left behind, while a read is withheld; a created crawler as soon as the
//! documents in force admit both reads, in whatever form and wherever the grant lives. Nothing is
//! re-derived from the role as it stood when an earlier call was refused, so the IDENTICAL request
//! repeated once a grant has landed is admitted, and the crawl it then runs classifies the items
//! of the table it read (`classification` = `dynamodb` on the catalog table it publishes).
//!
//! WHAT THIS SUITE ADDS, beside
//! `service-com-amazonaws-glue-awsglue/tests/all/crawler_dynamodb_target_grant_propagation.rs`,
//! which already mounts the same three services on one engine and reads WHERE a grant may live
//! and WHEN it may land: the FORM the grant is written in — which resource and action patterns
//! the decision matches a crawl's reads against — over the whole differential on the ASSEMBLED
//! emulator, the way `core/router/src/lib.rs` mounts it. A grant is a document a caller writes
//! however IAM's grammar lets it, so a decision that admits only the exact ARN and the exact
//! action names refuses a role AWS admits, and the create is then refused for a permission the
//! account holds.
//!
//! The recorded case — a role holding only the AWS-managed Glue service role, refused, then
//! granted the two table reads on the table's own ARN and admitted — is ONE row below. The rows
//! differ along what the rule generalises over: the FORM the grant takes (the two reads named one
//! by one, a wildcard over the table service's actions, every resource, a Region- and
//! account-wildcarded ARN, a name-prefix wildcard), WHERE the grant lives (an inline role policy,
//! a customer-managed policy attached to the role) and whether it covers the WHOLE crawl (a grant
//! of the definition read alone leaves the identical create refused, now naming the scan).
//!
//! The role, its trust document and every grant are IAM's own records, written through
//! `CreateRole`, `AttachRolePolicy`, `CreatePolicy` and `PutRolePolicy` on IAM's
//! `application/x-www-form-urlencoded` wire; the table, its items and the ARN that addresses it
//! are Amazon DynamoDB's; and the create, the crawl and the catalog table are Glue's — so what
//! each create is judged against is what those services persisted and never anything this suite
//! handed Glue.
//!
//! Nothing here sleeps for a span: every wait is for the CONDITION it is about — the table's
//! status, the crawler's own state — looked at again until it holds or a generous deadline passes,
//! and no assertion reads an elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// The Region every request below is addressed to, and so the Region of every ARN the exchange
/// mints and compares.
const REGION: &str = "us-west-2";

/// The database every crawler here writes its output into.
const DATABASE: &str = "xsvc_crawler_grant_db";

/// The managed policy a Glue crawler's role is routinely created with: it grants the crawler the
/// catalog and logging calls it makes and nothing about another service's data, so a role holding
/// it alone is a role the account's records show nothing in favour of about the target table.
///
/// Source: the AWS-managed policy `AWSGlueServiceRole`, in the `/service-role/` path of AWS's own
/// policy namespace.
const MANAGED_GLUE_SERVICE_ROLE: &str = "arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole";

/// The two reads a crawl of a DynamoDB target makes on the table it names, in the order it makes
/// them — so the first of them the documents withhold is the call the answer names.
///
/// Source: `DynamoDBTarget$Path` is "the name of the DynamoDB table to crawl", and the calls a
/// crawl of one makes on that table are published as `dynamodb:DescribeTable` and `dynamodb:Scan`
/// (IAM Service Authorization Reference, Amazon DynamoDB).
const TABLE_READS: [&str; 2] = ["dynamodb:DescribeTable", "dynamodb:Scan"];

/// The `classification` a crawl of such a target records on the catalog table it writes: the store
/// the data sits in.
const CLASSIFICATION_DYNAMODB: &str = "dynamodb";

/// The state a DynamoDB table serves its data plane in, and the state a crawl can read it in.
const TABLE_ACTIVE: &str = "ACTIVE";

/// The crawler state a crawl that has finished leaves the crawler in, and the status such a crawl
/// reports.
const CRAWLER_READY: &str = "READY";
const LAST_CRAWL_SUCCEEDED: &str = "SUCCEEDED";

/// The IAM API version an `awsQuery` call to that service carries.
const IAM_API_VERSION: &str = "2010-05-08";

/// How long a wait for a CONDITION here may take before the test gives up, and how long one look
/// waits before the next. Generous: what is waited for is a change the emulator's own clock owes,
/// never a fixed span, so a loaded host only looks again a few more times.
const CONDITION_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// Glue, IAM and Amazon DynamoDB on ONE engine, the way `core/router/src/lib.rs` mounts them: the
/// create resolves its role and its target against the records this suite's IAM and DynamoDB calls
/// wrote, and the crawl reads the items a client really put in the table.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the target service and the Region, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `service` in [`REGION`], which is what
/// routes the request and what the Region of a minted ARN is read from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDGLUEDDBGRANT/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// What one call answered.
struct Answer {
    status: u16,
    body: String,
}

/// One request against a service's own host.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answer {
    let mut builder = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("authorization", authorization(signing_name));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).into_owned(),
    }
}

/// One IAM `awsQuery` action, which must be served: every grant here is written through IAM's own
/// API, so what the create is judged against is what IAM persisted.
async fn iam(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
    for (name, value) in members {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let answered = call(
        router,
        "iam",
        "iam.amazonaws.com",
        &[("content-type", "application/x-www-form-urlencoded")],
        &body,
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "setup: IAM {action} must answer 200, got {} with {}",
        answered.status, answered.body
    );
    answered.body
}

/// One Amazon DynamoDB operation on that service's own `awsJson1_0` wire.
async fn dynamodb(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    call(
        router,
        "dynamodb",
        &format!("dynamodb.{REGION}.amazonaws.com"),
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", &format!("DynamoDB_20120810.{operation}")),
        ],
        &body.to_string(),
    )
    .await
}

/// One AWS Glue `awsJson1_1` operation.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    call(
        router,
        "glue",
        &format!("glue.{REGION}.amazonaws.com"),
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("AWSGlue.{operation}")),
        ],
        &body.to_string(),
    )
    .await
}

/// The same call, which must be served, with its answer parsed.
async fn served(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let answered = glue(router, operation, body).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: Glue {operation} must answer 200, got {} with {}",
        answered.status, answered.body
    );
    serde_json::from_str(&answered.body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: Glue {operation} answered a body that is no JSON document ({error}): \
             {}",
            answered.body
        )
    })
}

/// The error code an `awsJson` refusal names, as a client reads it: the shape name behind the
/// `__type` field's optional namespace.
fn error_code(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|parsed| {
            parsed
                .get("__type")
                .and_then(Value::as_str)
                .map(|kind| kind.rsplit('#').next().unwrap_or(kind).to_string())
        })
        .unwrap_or_default()
}

/// The message an `awsJson` refusal carries, under either spelling of that member.
fn error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|parsed| {
            ["message", "Message"]
                .iter()
                .find_map(|name| parsed.get(*name).and_then(Value::as_str).map(str::to_string))
        })
        .unwrap_or_default()
}

/// The ARN that addresses the DynamoDB table `table` of this account in [`REGION`], as the store
/// that owns it reports one. Written out here, rather than taken from a crate, so the form this
/// suite pins is the test's.
fn table_arn(table: &str) -> String {
    format!(
        "arn:aws:dynamodb:{REGION}:{}:table/{table}",
        ::engine::emulator_account_id()
    )
}

/// The identity the crawl would have read the table as: a session of the crawler's role, under the
/// one session name Glue opens a crawler's session with.
fn crawl_session(role_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/AWS-Crawler",
        ::engine::emulator_account_id()
    )
}

/// The whole message a withheld table read is refused with: the table service's own authorization
/// answer — the session the read was made as, the call that was denied, the resource it was denied
/// on, IAM's reason — closed by the clause a relaying SDK states around a caught service
/// exception, which names the ANSWERING service, its status, its error code and its own request
/// id, with the per-run id replaced by the placeholder [`without_request_id`] leaves behind.
fn relayed_denial(role_name: &str, action: &str, table: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {} because no \
         identity-based policy allows the {action} action (Service: AmazonDynamoDBv2; Status Code: \
         400; Error Code: AccessDeniedException; Request ID: <id>; Proxy: null)",
        crawl_session(role_name),
        table_arn(table)
    )
}

/// `message` with the per-call request id of the relayed clause replaced by `<id>`, so a row can
/// compare the whole sentence. Panics when the clause names no request, which is itself a defect:
/// the answer a service relays names the request IT answered.
fn without_request_id(case: &str, message: &str) -> String {
    let id = embedded_request_id(case, message);
    message.replace(&id, "<id>")
}

/// The id the relayed clause names the denied request by, asserted to be in the form the table
/// service spells its own: one unbroken run of uppercase letters and digits, never the hyphenated
/// lowercase UUID most services report, which a client parsing that service's ids would not
/// recognise.
///
/// Source: every sample response in the Amazon DynamoDB API reference names the request by a
/// single uppercase-alphanumeric token, which is the value an SDK hands the caller as
/// `ResponseMetadata.RequestId`.
fn embedded_request_id(case: &str, message: &str) -> String {
    let id = message
        .split_once("Request ID: ")
        .and_then(|(_, tail)| tail.split_once(';'))
        .map(|(id, _)| id.to_string())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the answer must name the request it refused, got {message:?}")
        });
    assert!(
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()),
        "case {case:?}: expected one unbroken run of uppercase letters and digits as the relayed \
         request id, got {id:?}"
    );
    id
}

/// An identity policy document with one statement: `effect` on `actions` over `resources`.
fn statement(effect: &str, actions: &[&str], resources: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Action": actions,
            "Resource": resources,
        }],
    })
}

/// WHERE a row's grant lives once it lands — both forms are documents in force on the role, and
/// `CreateCrawler` reads both ("its inline policies and the documents of the managed policies
/// attached to it").
#[derive(Clone, Copy, Debug)]
enum Placement {
    /// An inline role policy, written with `PutRolePolicy`.
    InlineRolePolicy,
    /// A customer-managed policy created with `CreatePolicy` and attached to the role.
    AttachedManagedPolicy,
}

/// One row: what the case is, the label its resources are named for, the grant that lands after
/// the first refusal, where that grant lives, and — for a grant that does not cover the whole
/// crawl — the read the identical create is still refused for.
struct Row {
    case: &'static str,
    label: &'static str,
    grant: Value,
    placement: Placement,
    /// `None` when the grant admits the whole crawl; `Some(action)` when the identical create must
    /// still be refused, naming that call.
    still_withheld: Option<&'static str>,
}

/// The prefix every row's table name opens with, so the name a row's grant is written over and
/// the name its target carries are ONE spelling ([`table_of`]) — a grant written for another
/// table would make a row fail as "not admitted" and say nothing about the rule.
const TABLE_PREFIX: &str = "xsvc-ddb-crawl-";

/// The table a row labelled `label` crawls.
fn table_of(label: &str) -> String {
    format!("{TABLE_PREFIX}{label}")
}

impl Row {
    fn table(&self) -> String {
        table_of(self.label)
    }

    /// The name the catalog holds the table a crawl of that target writes: the table's own name
    /// with every character the catalog does not hold a name in replaced by an underscore.
    fn catalog_table(&self) -> String {
        self.table().replace('-', "_")
    }

    fn role_name(&self) -> String {
        format!("xsvc-crawl-role-{}", self.label)
    }

    fn crawler(&self) -> String {
        format!("xsvc-crawler-{}", self.label)
    }
}

/// One row, with its grant written over the table its label names ([`table_of`]), so a grant and
/// the target it is about cannot name two different tables.
fn row(
    case: &'static str,
    label: &'static str,
    placement: Placement,
    still_withheld: Option<&'static str>,
    grant: impl FnOnce(&str) -> Value,
) -> Row {
    let grant = grant(&table_of(label));
    Row {
        case,
        label,
        grant,
        placement,
        still_withheld,
    }
}

/// The rows: every form and placement of a grant that admits the crawl's reads, beside one that
/// covers only the first of them.
fn rows() -> Vec<Row> {
    let [describe, scan] = TABLE_READS;
    vec![
        row(
            "the two reads named one by one on the table's own ARN",
            "exact",
            Placement::InlineRolePolicy,
            None,
            |table| statement("Allow", &TABLE_READS, &[&table_arn(table)]),
        ),
        row(
            "a wildcard over the table service's actions on the table's own ARN",
            "actionwild",
            Placement::InlineRolePolicy,
            None,
            |table| statement("Allow", &["dynamodb:*"], &[&table_arn(table)]),
        ),
        row(
            "the two reads on every resource",
            "anyresource",
            Placement::InlineRolePolicy,
            None,
            |_table| statement("Allow", &TABLE_READS, &["*"]),
        ),
        row(
            "the two reads on a Region- and account-wildcarded table ARN",
            "scopewild",
            Placement::InlineRolePolicy,
            None,
            |table| {
                statement(
                    "Allow",
                    &TABLE_READS,
                    &[&format!("arn:aws:dynamodb:*:*:table/{table}")],
                )
            },
        ),
        row(
            "the two reads on a name-prefix wildcard of the table ARN",
            "prefixwild",
            Placement::InlineRolePolicy,
            None,
            |_table| {
                statement(
                    "Allow",
                    &TABLE_READS,
                    &[&format!(
                        "arn:aws:dynamodb:{REGION}:{}:table/{TABLE_PREFIX}*",
                        ::engine::emulator_account_id()
                    )],
                )
            },
        ),
        row(
            "the two reads in a customer-managed policy attached to the role",
            "managed",
            Placement::AttachedManagedPolicy,
            None,
            |table| statement("Allow", &TABLE_READS, &[&table_arn(table)]),
        ),
        row(
            "a grant of the definition read alone",
            "halfgrant",
            Placement::InlineRolePolicy,
            // The crawl gets past the definition read, so the scan is the call the answer names.
            Some(scan),
            |table| statement("Allow", &[describe], &[&table_arn(table)]),
        ),
    ]
}

/// Create a row's table and put one item in it, through that store's own API.
async fn create_table(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let table = row.table();
    let created = dynamodb(
        router,
        "CreateTable",
        &json!({
            "TableName": table,
            "AttributeDefinitions": [{ "AttributeName": "itemId", "AttributeType": "S" }],
            "KeySchema": [{ "AttributeName": "itemId", "KeyType": "HASH" }],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateTable must answer 200, got {} with {}",
        created.status, created.body
    );
}

/// Wait for the CONDITION a client waits for before it writes to a table: the table serves its
/// data plane. Then put the one item the crawl reads.
async fn fill_table(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let table = row.table();
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let described = dynamodb(router, "DescribeTable", &json!({ "TableName": table })).await;
        let parsed: Value = serde_json::from_str(&described.body).unwrap_or(Value::Null);
        if parsed["Table"]["TableStatus"].as_str() == Some(TABLE_ACTIVE) {
            assert_eq!(
                parsed["Table"]["TableArn"].as_str(),
                Some(table_arn(&table).as_str()),
                "case {case:?}: the store must address the table by the ARN every grant here \
                 names, got {}",
                described.body
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the table must come to serve its data plane, and it reports {}",
            described.body
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    let put = dynamodb(
        router,
        "PutItem",
        &json!({
            "TableName": table,
            "Item": {
                "itemId": { "S": "one" },
                "label": { "S": "first" },
            },
        }),
    )
    .await;
    assert_eq!(
        put.status, 200,
        "case {case:?}: PutItem must answer 200, got {} with {}",
        put.status, put.body
    );
}

/// Create a row's role — trusting the Glue service principal, carrying only the AWS-managed Glue
/// service role — and answer the ARN IAM minted for it.
async fn create_role(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let role_name = row.role_name();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "glue.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", &role_name),
            ("AssumeRolePolicyDocument", &trust),
        ],
    )
    .await;
    let role_arn = element(&created, "Arn");
    assert!(
        !role_arn.is_empty(),
        "case {case:?}: CreateRole must answer the role's ARN, got {created}"
    );
    iam(
        router,
        "AttachRolePolicy",
        &[
            ("RoleName", &role_name),
            ("PolicyArn", MANAGED_GLUE_SERVICE_ROLE),
        ],
    )
    .await;
    role_arn
}

/// Land a row's grant, where the row says it lives.
async fn land_the_grant(router: &MultiServiceRouter, row: &Row) {
    let role_name = row.role_name();
    let document = row.grant.to_string();
    match row.placement {
        Placement::InlineRolePolicy => {
            iam(
                router,
                "PutRolePolicy",
                &[
                    ("RoleName", &role_name),
                    ("PolicyName", &format!("crawl-reads-{}", row.label)),
                    ("PolicyDocument", &document),
                ],
            )
            .await;
        }
        Placement::AttachedManagedPolicy => {
            let created = iam(
                router,
                "CreatePolicy",
                &[
                    ("PolicyName", &format!("crawl-reads-{}", row.label)),
                    ("PolicyDocument", &document),
                ],
            )
            .await;
            let policy_arn = element(&created, "Arn");
            assert!(
                !policy_arn.is_empty(),
                "case {:?}: CreatePolicy must answer the policy's ARN, got {created}",
                row.case
            );
            iam(
                router,
                "AttachRolePolicy",
                &[("RoleName", &role_name), ("PolicyArn", &policy_arn)],
            )
            .await;
        }
    }
}

/// The one request a row makes twice, byte for byte: before its grant and after it.
fn create_request(row: &Row, role_arn: &str) -> Value {
    json!({
        "Name": row.crawler(),
        "Role": role_arn,
        "DatabaseName": DATABASE,
        "Targets": { "DynamoDBTargets": [{ "Path": row.table() }] },
    })
}

/// Assert that `answered` is the refusal a withheld table read earns: the operation's modelled
/// `InvalidInputException`, HTTP 400, carrying the table service's own answer to the read.
fn assert_withheld(case: &str, role_name: &str, table: &str, action: &str, answered: &Answer) {
    assert_eq!(
        answered.status, 400,
        "case {case:?}: a role that may not read the table backs no crawler, got {} with {}",
        answered.status, answered.body
    );
    assert_eq!(
        error_code(&answered.body),
        "InvalidInputException",
        "case {case:?}: expected the operation's modelled InvalidInputException, got {}",
        answered.body
    );
    let message = error_message(&answered.body);
    assert_eq!(
        without_request_id(case, &message),
        relayed_denial(role_name, action, table),
        "case {case:?}: expected the table service's own answer to the read the crawl made, got \
         {message:?}"
    );
}

/// Poll `GetCrawler` until the crawl the start owed has finished, exactly as a client waits for
/// one, and answer the crawler the service reports then.
async fn crawler_at_rest(router: &MultiServiceRouter, row: &Row) -> Value {
    let case = row.case;
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let reported = served(router, case, "GetCrawler", &json!({ "Name": row.crawler() })).await;
        let crawler = reported["Crawler"].clone();
        let finished = crawler["State"].as_str() == Some(CRAWLER_READY)
            && crawler["LastCrawl"]["Status"].as_str().is_some();
        if finished {
            return crawler;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the crawl must come to rest, and the crawler reports {crawler}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The whole differential, row by row: refused while a read is withheld with nothing left behind,
/// admitted as soon as the grant in force admits both reads, and the crawl the admitted crawler
/// runs classifies the table's items.
#[tokio::test]
async fn a_dynamodb_target_create_settles_on_the_grant_in_force_at_call_time() {
    let router = build_router();
    let rows = rows();

    // Every table is created FIRST, so the rows' tables come to serve their data planes together
    // rather than one after another.
    for row in &rows {
        create_table(&router, row).await;
    }
    for row in &rows {
        fill_table(&router, row).await;
    }
    let created = glue(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateDatabase must answer 200, got {} with {}",
        created.status, created.body
    );

    let mut roles: Vec<String> = Vec::new();
    for row in &rows {
        roles.push(create_role(&router, row).await);
    }

    // BEFORE the grant: every row is refused with the table service's own answer to the FIRST
    // read the crawl makes, and the refused create leaves nothing behind — no crawler, and no
    // catalog table for the dataset the crawl would have published.
    let [describe, _scan] = TABLE_READS;
    for (row, role_arn) in rows.iter().zip(&roles) {
        let case = row.case;
        let request = create_request(row, role_arn);
        let refused = glue(&router, "CreateCrawler", &request).await;
        assert_withheld(case, &row.role_name(), &row.table(), describe, &refused);

        let read = glue(&router, "GetCrawler", &json!({ "Name": row.crawler() })).await;
        assert_eq!(
            error_code(&read.body),
            "EntityNotFoundException",
            "case {case:?}: a refused create stores no crawler, got {} with {}",
            read.status,
            read.body
        );
        let table = glue(
            &router,
            "GetTable",
            &json!({ "DatabaseName": DATABASE, "Name": row.catalog_table() }),
        )
        .await;
        assert_eq!(
            error_code(&table.body),
            "EntityNotFoundException",
            "case {case:?}: a refused create publishes no catalog table, got {} with {}",
            table.status,
            table.body
        );
        assert_eq!(
            error_message(&table.body),
            "Entity Not Found",
            "case {case:?}: expected the catalog's own not-found sentence, got {}",
            table.body
        );
    }

    // AFTER the grant lands: the IDENTICAL request is decided again, against the documents in
    // force NOW.
    for row in &rows {
        land_the_grant(&router, row).await;
    }
    let mut admitted: Vec<&Row> = Vec::new();
    for (row, role_arn) in rows.iter().zip(&roles) {
        let case = row.case;
        let request = create_request(row, role_arn);
        let answered = glue(&router, "CreateCrawler", &request).await;
        match row.still_withheld {
            Some(action) => {
                assert_withheld(case, &row.role_name(), &row.table(), action, &answered);
                let read = glue(&router, "GetCrawler", &json!({ "Name": row.crawler() })).await;
                assert_eq!(
                    error_code(&read.body),
                    "EntityNotFoundException",
                    "case {case:?}: a create refused for the scan stores no crawler, got {} with \
                     {}",
                    read.status,
                    read.body
                );
            }
            None => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: the identical create must be admitted once the grant is in \
                     force, got {} with {}",
                    answered.status, answered.body
                );
                let read = served(
                    &router,
                    case,
                    "GetCrawler",
                    &json!({ "Name": row.crawler() }),
                )
                .await;
                assert_eq!(
                    read["Crawler"]["Targets"]["DynamoDBTargets"][0]["Path"].as_str(),
                    Some(row.table().as_str()),
                    "case {case:?}: the stored crawler must carry the target the create named, \
                     got {read}"
                );
                admitted.push(row);
            }
        }
    }

    // And the crawler the grant backs can RUN: every admitted row's crawl is started first, so
    // the crawls are in flight together, then each is waited for.
    for row in &admitted {
        let started = glue(&router, "StartCrawler", &json!({ "Name": row.crawler() })).await;
        assert_eq!(
            started.status, 200,
            "case {:?}: StartCrawler must answer 200, got {} with {}",
            row.case, started.status, started.body
        );
    }
    for row in &admitted {
        let case = row.case;
        let crawler = crawler_at_rest(&router, row).await;
        assert_eq!(
            crawler["LastCrawl"]["Status"].as_str(),
            Some(LAST_CRAWL_SUCCEEDED),
            "case {case:?}: the crawl of a target the role may read must succeed, got {crawler}"
        );
        let published = served(
            &router,
            case,
            "GetTable",
            &json!({ "DatabaseName": DATABASE, "Name": row.catalog_table() }),
        )
        .await;
        let table = published["Table"].clone();
        assert_eq!(
            table["Parameters"]["classification"].as_str(),
            Some(CLASSIFICATION_DYNAMODB),
            "case {case:?}: the crawl classifies the dataset by the store it sits in, got {table}"
        );
        assert_eq!(
            table["StorageDescriptor"]["Location"].as_str(),
            Some(table_arn(&row.table()).as_str()),
            "case {case:?}: the dataset is located at the table the crawl read, got {table}"
        );
        let columns: Vec<String> = table["StorageDescriptor"]["Columns"]
            .as_array()
            .map(|columns| {
                columns
                    .iter()
                    .filter_map(|column| column["Name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            columns,
            vec!["itemid".to_string(), "label".to_string()],
            "case {case:?}: the columns are the attributes the items carry, the table's key \
             attribute first, got {table}"
        );
    }
}
