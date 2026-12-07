// SPDX-License-Identifier: CC0-1.0

//! What a client reads when a call of an `AMAZON_DYNAMODB` data source CANNOT BE MADE — the
//! table the data source names is not there, or the permissions in force on the role it would
//! be made under do not allow the action — driven over the API's own published `GRAPHQL`
//! endpoint, with a response half that never names `$ctx.error`.
//!
//! The rule these rows assert, one level above the recorded cases (a `PutItem` against a table
//! no `CreateTable` ever created, and a `PutItem` under a service role whose only grant is a
//! read):
//!
//! > A call of such a data source that did not produce a result is reported inside a `200`
//! > answer as ONE error of the field's own path, with the field resolving to NOTHING and no
//! > row of any table read or written as a result: a refusal the CALLED SERVICE answered
//! > carries that service and the class of the exception its client raised
//! > (`DynamoDB:<class>` — the class that service's model declares, or its base exception for
//! > an answer the model declares none for) with the sentence that service worded; a call the
//! > permissions in force on the data source's own service role do not allow is NOT MADE at
//! > all and is reported with the authorization sentence IAM words such a refusal in, naming
//! > the SESSION of that role, the IAM action the mapped call performs and the table it would
//! > have performed it on.
//!
//! The rows span what the rule generalises over: the DynamoDB call the request template names
//! (`PutItem`, `UpdateItem`, `DeleteItem` and `GetItem`, so a read and three kinds of write),
//! and what makes that call one the data source cannot make (a table that is not there, and a
//! role allowed only the OTHER kind of access — a read-only role weighed for a write, and a
//! write-only role weighed for a read). Beside them stands the call that IS served, through a
//! data source whose role is allowed every action on the table that is there, so a refusal of
//! the whole field cannot pass for a refusal of the call.
//!
//! Nothing is asserted off this service's own store: the table and the rows are Amazon
//! DynamoDB's, the roles and their policy documents are IAM's, and every claim that a refused
//! call left the table alone is read back through that service's own reader.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_dynamodb_conditional_and_delta_log::create_table;
use crate::graphql_api_iam_realtime_dynamodb_flow::{create_role, dynamodb, emulator};
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, post_graphql, GraphqlApi, REGION,
};

/// The table every data source of this suite but one resolves against, and the attribute it is
/// keyed on.
const TABLE: &str = "appsync-unmakeable-notes";
const KEY_ATTRIBUTE: &str = "id";

/// A table name no `CreateTable` of this suite ever used: the data source that names it can
/// make no call against anything, whatever its role allows.
const GHOST_TABLE: &str = "appsync-unmakeable-notes-absent";

/// The four `AMAZON_DYNAMODB` data sources of this suite: the one whose role is allowed every
/// action on the table that is there, the one allowed only to READ it, the one allowed only to
/// WRITE it, and the one naming [`GHOST_TABLE`] under a role allowed every table.
const SOURCE: &str = "Notes";
const READ_ONLY_SOURCE: &str = "NotesReadOnly";
const WRITE_ONLY_SOURCE: &str = "NotesWriteOnly";
const GHOST_SOURCE: &str = "NotesGhost";

/// The service principal a data source's service role is taken on by, which the trust document
/// of every role here names.
const APPSYNC_PRINCIPAL: &str = "appsync.amazonaws.com";

/// How the `errorType` of an error about the CALLED service is prefixed: AppSync reports such a
/// failure as the service the call was made to and the class of the exception its client
/// raised. The service's own copy is
/// `service::graphql_api::dynamodb::ANSWERED_ERROR_TYPE_PREFIX`.
const ANSWERED_PREFIX: &str = "DynamoDB:";

/// The class a refusal the PERMISSIONS withheld is reported under: DynamoDB's model declares no
/// error for an authorization refusal, so a client raises it as that service's base exception.
/// The service's own copy is `service::graphql_api::dynamodb::BASE_EXCEPTION`.
const BASE_CLASS: &str = "DynamoDbException";

/// The class that service's model DOES declare for a call against a table it does not hold, and
/// the fixed sentence it words it with.
const NOT_FOUND_CLASS: &str = "ResourceNotFoundException";
const NOT_FOUND_SENTENCE: &str = "Requested resource not found";

/// The fixed text of the sentence IAM words an authorization refusal in, and the two clauses
/// that carry its variable parts.
const NOT_AUTHORIZED: &str = "is not authorized to perform:";
const ON_RESOURCE: &str = "on resource:";

/// The session name AppSync opens a data source's role under, which the principal a withheld
/// call is refused for is a session of. The service's own copy is
/// `service::graphql_api::data_source_role::ROLE_SESSION_NAME`.
const ROLE_SESSION_NAME: &str = "APPSYNC_ASSUME_ROLE";

/// The rows this suite seeds and addresses: the one every refused write and read addresses,
/// which must come out of the suite exactly as it went in, and the key a refused `PutItem`
/// would claim, which nothing may ever hold.
const SEEDED_ID: &str = "N-1";
const SEEDED_TEXT: &str = "as written";
const UNCLAIMED_IDS: [&str; 2] = ["N-denied", "N-ghost"];

/// The schema every API of this suite is created with: the row type, the field that is served,
/// and one field per (call, reason it cannot be made) pair the rows drive.
const SCHEMA: &str = "schema { query: Query mutation: Mutation }\n\
                      \n\
                      type Note {\n  id: ID!\n  text: String\n}\n\
                      \n\
                      type Query {\n  \
                      note(id: ID!): Note\n  \
                      unreadableNote(id: ID!): Note\n  \
                      ghostNote(id: ID!): Note\n}\n\
                      \n\
                      type Mutation {\n  \
                      putNote(id: ID!, text: String): Note\n  \
                      deniedPut(id: ID!, text: String): Note\n  \
                      deniedUpdate(id: ID!, text: String): Note\n  \
                      deniedDelete(id: ID!): Note\n  \
                      ghostPut(id: ID!, text: String): Note\n  \
                      ghostUpdate(id: ID!, text: String): Note\n  \
                      ghostDelete(id: ID!): Note\n}\n";

/// The request objects the resolvers render, each stating the `version` an `AMAZON_DYNAMODB`
/// request object of a mapping template carries and addressing the row by the key attribute the
/// table is keyed on.
const PUT_REQUEST: &str = r#"{
  "version": "2018-05-29",
  "operation": "PutItem",
  "key": {"id": $util.dynamodb.toDynamoDBJson($ctx.args.id)},
  "attributeValues": $util.dynamodb.toMapValuesJson({"text": $ctx.args.text})
}"#;

const GET_REQUEST: &str = r#"{
  "version": "2018-05-29",
  "operation": "GetItem",
  "key": {"id": $util.dynamodb.toDynamoDBJson($ctx.args.id)}
}"#;

const UPDATE_REQUEST: &str = r##"{
  "version": "2018-05-29",
  "operation": "UpdateItem",
  "key": {"id": $util.dynamodb.toDynamoDBJson($ctx.args.id)},
  "update": {
    "expression": "SET #t = :t",
    "expressionNames": {"#t": "text"},
    "expressionValues": {":t": $util.dynamodb.toDynamoDBJson($ctx.args.text)}
  }
}"##;

const DELETE_REQUEST: &str = r#"{
  "version": "2018-05-29",
  "operation": "DeleteItem",
  "key": {"id": $util.dynamodb.toDynamoDBJson($ctx.args.id)}
}"#;

/// The ONE response half every resolver of this suite carries: it renders the whole result and
/// never names `$ctx.error`, so nothing it renders decides what becomes of a call that did not
/// produce one.
const WHOLE_RESULT: &str = "$util.toJson($ctx.result)";

/// One resolver of the API: which field it resolves, over which data source, with which request
/// object.
struct Resolver {
    type_name: &'static str,
    field: &'static str,
    data_source: &'static str,
    request: &'static str,
}

/// Every resolver the suite's API carries: the served pair, the three writes a read-only role
/// withholds, the read a write-only role withholds, and the four calls against the table that
/// is not there.
fn resolvers() -> Vec<Resolver> {
    vec![
        Resolver {
            type_name: "Mutation",
            field: "putNote",
            data_source: SOURCE,
            request: PUT_REQUEST,
        },
        Resolver {
            type_name: "Query",
            field: "note",
            data_source: SOURCE,
            request: GET_REQUEST,
        },
        Resolver {
            type_name: "Mutation",
            field: "deniedPut",
            data_source: READ_ONLY_SOURCE,
            request: PUT_REQUEST,
        },
        Resolver {
            type_name: "Mutation",
            field: "deniedUpdate",
            data_source: READ_ONLY_SOURCE,
            request: UPDATE_REQUEST,
        },
        Resolver {
            type_name: "Mutation",
            field: "deniedDelete",
            data_source: READ_ONLY_SOURCE,
            request: DELETE_REQUEST,
        },
        Resolver {
            type_name: "Query",
            field: "unreadableNote",
            data_source: WRITE_ONLY_SOURCE,
            request: GET_REQUEST,
        },
        Resolver {
            type_name: "Mutation",
            field: "ghostPut",
            data_source: GHOST_SOURCE,
            request: PUT_REQUEST,
        },
        Resolver {
            type_name: "Mutation",
            field: "ghostUpdate",
            data_source: GHOST_SOURCE,
            request: UPDATE_REQUEST,
        },
        Resolver {
            type_name: "Mutation",
            field: "ghostDelete",
            data_source: GHOST_SOURCE,
            request: DELETE_REQUEST,
        },
        Resolver {
            type_name: "Query",
            field: "ghostNote",
            data_source: GHOST_SOURCE,
            request: GET_REQUEST,
        },
    ]
}

/// Everything one case drives: the services over one engine, the API whose socket the cases
/// POST to, the ARN the table is held under, and the names of the two roles a withheld call is
/// refused for.
struct Suite {
    router: MultiServiceRouter,
    api: GraphqlApi,
    table_arn: String,
    read_only_role: String,
    write_only_role: String,
}

#[tokio::test]
async fn a_call_the_data_sources_role_withholds_is_an_error_of_the_field() {
    let suite = setup("withheld").await;

    /// One row: the document a client POSTs, the field it selects, the IAM action the mapped
    /// call performs and the role whose session the refusal must name.
    struct Row {
        case: &'static str,
        document: &'static str,
        variables: Value,
        field: &'static str,
        action: &'static str,
        role: String,
    }
    // The rows differ along the call the request object names — three kinds of write a
    // read-only role withholds, and the read a write-only role withholds — so the action
    // weighed is the mapped call's own in each.
    let rows = vec![
        Row {
            case: "a PutItem under a role allowed only to read the table",
            document: "mutation M($id: ID!, $text: String) { \
                       deniedPut(id: $id, text: $text) { id text } }",
            variables: json!({"id": UNCLAIMED_IDS[0], "text": "never written"}),
            field: "deniedPut",
            action: "dynamodb:PutItem",
            role: suite.read_only_role.clone(),
        },
        Row {
            case: "an UpdateItem under that same role",
            document: "mutation M($id: ID!, $text: String) { \
                       deniedUpdate(id: $id, text: $text) { id text } }",
            variables: json!({"id": SEEDED_ID, "text": "never applied"}),
            field: "deniedUpdate",
            action: "dynamodb:UpdateItem",
            role: suite.read_only_role.clone(),
        },
        Row {
            case: "a DeleteItem under that same role",
            document: "mutation M($id: ID!) { deniedDelete(id: $id) { id text } }",
            variables: json!({"id": SEEDED_ID}),
            field: "deniedDelete",
            action: "dynamodb:DeleteItem",
            role: suite.read_only_role.clone(),
        },
        Row {
            case: "a GetItem under a role allowed only to write the table",
            document: "query Q($id: ID!) { unreadableNote(id: $id) { id text } }",
            variables: json!({"id": SEEDED_ID}),
            field: "unreadableNote",
            action: "dynamodb:GetItem",
            role: suite.write_only_role.clone(),
        },
    ];

    for row in &rows {
        let answered = posted(&suite, row.case, row.document, row.variables.clone()).await;
        let error = one_error_of_the_field(row.case, row.field, &answered);
        let error_type = error.get("errorType").and_then(Value::as_str);
        assert_eq!(
            error_type,
            Some(format!("{ANSWERED_PREFIX}{BASE_CLASS}").as_str()),
            "case {:?}: a refusal the permissions withheld is reported under the called \
             service's base exception, got {answered}",
            row.case
        );
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        for stated in [
            format!("{NOT_AUTHORIZED} {}", row.action),
            format!("{ON_RESOURCE} {}", suite.table_arn),
            format!("assumed-role/{}/{ROLE_SESSION_NAME}", row.role),
        ] {
            assert!(
                message.contains(&stated),
                "case {:?}: expected a message stating {stated:?}, got {message:?}",
                row.case
            );
        }
    }

    // No refused call reached the table: the row every write and read addressed is exactly as
    // it was seeded, and the key the refused put would have claimed is held by nothing.
    assert_eq!(
        held(&suite.router, SEEDED_ID).await,
        Some(json!({KEY_ATTRIBUTE: {"S": SEEDED_ID}, "text": {"S": SEEDED_TEXT}})),
        "case \"the row the refused calls addressed\": it must be as it was seeded"
    );
    assert_eq!(
        held(&suite.router, UNCLAIMED_IDS[0]).await,
        None,
        "case \"the key the refused put addressed\": a call that was never made writes nothing"
    );
    // And the field whose data source IS allowed the read still answers the row, so none of
    // this is the whole endpoint refusing.
    let served = posted(
        &suite,
        "the read through the data source allowed every action",
        "query Q($id: ID!) { note(id: $id) { id text } }",
        json!({"id": SEEDED_ID}),
    )
    .await;
    assert_eq!(
        (served.get("errors"), served.pointer("/data/note/text")),
        (None, Some(&json!(SEEDED_TEXT))),
        "case \"the read a role allows\": it must still be served cleanly, got {served}"
    );
}

#[tokio::test]
async fn a_call_against_a_table_that_is_not_there_is_an_error_of_the_field() {
    let suite = setup("absent").await;

    /// One row: the document a client POSTs and the field it selects.
    struct Row {
        case: &'static str,
        document: &'static str,
        variables: Value,
        field: &'static str,
    }
    // The rows differ along the call the request object names: every one of them is admitted
    // by the data source's role and addresses a table nothing created.
    let rows = vec![
        Row {
            case: "a PutItem against a table that is not there",
            document: "mutation M($id: ID!, $text: String) { \
                       ghostPut(id: $id, text: $text) { id text } }",
            variables: json!({"id": UNCLAIMED_IDS[1], "text": "never written"}),
            field: "ghostPut",
        },
        Row {
            case: "an UpdateItem against that table",
            document: "mutation M($id: ID!, $text: String) { \
                       ghostUpdate(id: $id, text: $text) { id text } }",
            variables: json!({"id": SEEDED_ID, "text": "never applied"}),
            field: "ghostUpdate",
        },
        Row {
            case: "a DeleteItem against that table",
            document: "mutation M($id: ID!) { ghostDelete(id: $id) { id text } }",
            variables: json!({"id": SEEDED_ID}),
            field: "ghostDelete",
        },
        Row {
            case: "a GetItem against that table",
            document: "query Q($id: ID!) { ghostNote(id: $id) { id text } }",
            variables: json!({"id": SEEDED_ID}),
            field: "ghostNote",
        },
    ];

    for row in &rows {
        let answered = posted(&suite, row.case, row.document, row.variables.clone()).await;
        let error = one_error_of_the_field(row.case, row.field, &answered);
        assert_eq!(
            error.get("errorType").and_then(Value::as_str),
            Some(format!("{ANSWERED_PREFIX}{NOT_FOUND_CLASS}").as_str()),
            "case {:?}: expected the class that service's model declares for a table it does \
             not hold, got {answered}",
            row.case
        );
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            message.contains(NOT_FOUND_SENTENCE),
            "case {:?}: expected a message stating {NOT_FOUND_SENTENCE:?}, got {message:?}",
            row.case
        );
    }

    // Nothing of the table that IS there moved: a call addressed at the table that is not
    // there touches no other table.
    assert_eq!(
        held(&suite.router, SEEDED_ID).await,
        Some(json!({KEY_ATTRIBUTE: {"S": SEEDED_ID}, "text": {"S": SEEDED_TEXT}})),
        "case \"the row of the table that is there\": it must be as it was seeded"
    );
    assert_eq!(
        held(&suite.router, UNCLAIMED_IDS[1]).await,
        None,
        "case \"the key the absent table's put addressed\": nothing may hold it"
    );
}

/// Exactly one error, of `field`'s own path, inside a `200` answer whose field resolved to
/// nothing — which is the shape of every row of this suite.
fn one_error_of_the_field(case: &str, field: &str, answered: &Value) -> Value {
    assert_eq!(
        answered.pointer(&format!("/data/{field}")),
        Some(&Value::Null),
        "case {case:?}: the field must resolve to nothing, got {answered}"
    );
    let errors = answered
        .get("errors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        errors.len(),
        1,
        "case {case:?}: expected exactly one error of the field, got {answered}"
    );
    let error = errors[0].clone();
    assert_eq!(
        error.get("path"),
        Some(&json!([field])),
        "case {case:?}: the error must name the path of the field, got {answered}"
    );
    error
}

/// Create the table, seed the row every refused call addresses through the field that IS
/// served, create the four roles and the API that carries the resolvers.
async fn setup(name: &str) -> Suite {
    let router = emulator();
    create_table(&router, TABLE, &[(KEY_ATTRIBUTE, "HASH")]).await;
    let table_arn = table_arn(&router).await;
    // Every table of the topology, so the data source naming the table that is not there is
    // held back by nothing but that table's absence.
    let any_table = create_role(&router, &format!("appsync-unmakeable-{name}-any"), "*").await;
    let read_only_role = format!("appsync-unmakeable-{name}-read");
    let write_only_role = format!("appsync-unmakeable-{name}-write");
    let reader = role_allowing(&router, &read_only_role, "dynamodb:GetItem", &table_arn).await;
    let writer = role_allowing(&router, &write_only_role, "dynamodb:PutItem", &table_arn).await;
    let served = create_role(&router, &format!("appsync-unmakeable-{name}-all"), &table_arn).await;
    let api = create_api(&router, name, &served, &reader, &writer, &any_table).await;
    let suite = Suite {
        router,
        api,
        table_arn,
        read_only_role,
        write_only_role,
    };
    let seeded = posted(
        &suite,
        "the row every refused call addresses",
        "mutation M($id: ID!, $text: String) { putNote(id: $id, text: $text) { id text } }",
        json!({"id": SEEDED_ID, "text": SEEDED_TEXT}),
    )
    .await;
    assert_eq!(
        (seeded.get("errors"), seeded.pointer("/data/putNote/text")),
        (None, Some(&json!(SEEDED_TEXT))),
        "setup: the seeding write must be served cleanly, got {seeded}"
    );
    assert_eq!(
        held(&suite.router, SEEDED_ID).await,
        Some(json!({KEY_ATTRIBUTE: {"S": SEEDED_ID}, "text": {"S": SEEDED_TEXT}})),
        "setup: the seeding write must reach the table"
    );
    suite
}

/// Create the API with [`SCHEMA`], an API key, the four data sources and one resolver per
/// field, and answer what a client needs to reach it.
async fn create_api(
    router: &MultiServiceRouter,
    name: &str,
    served: &str,
    reader: &str,
    writer: &str,
    any_table: &str,
) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": format!("unmakeable-{name}"),
            "authenticationType": "API_KEY",
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api_id = created["graphqlApi"]["apiId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(
        &created["graphqlApi"],
        "GRAPHQL",
    );
    assert!(
        graphql.starts_with(&format!("{LOOPBACK_HOST}:")),
        "uris.GRAPHQL must be published on an address this emulator serves, got {graphql:?}"
    );
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    for (source, role, table) in [
        (SOURCE, served, TABLE),
        (READ_ONLY_SOURCE, reader, TABLE),
        (WRITE_ONLY_SOURCE, writer, TABLE),
        (GHOST_SOURCE, any_table, GHOST_TABLE),
    ] {
        let (status, answered) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(json!({
                "name": source,
                "type": "AMAZON_DYNAMODB",
                "serviceRoleArn": role,
                "dynamodbConfig": {"tableName": table, "awsRegion": REGION},
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateDataSource({source}) must answer 200, got {answered}"
        );
    }
    for resolver in resolvers() {
        let (status, answered) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/{}/resolvers", resolver.type_name),
            Some(json!({
                "fieldName": resolver.field,
                "kind": "UNIT",
                "dataSourceName": resolver.data_source,
                "requestMappingTemplate": resolver.request,
                "responseMappingTemplate": WHOLE_RESULT,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for {}.{} must answer 200, got {answered}",
            resolver.type_name, resolver.field
        );
    }
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// POST one GraphQL request to the address the API published, as a client does, asserting it
/// was answered `200` and answering the document.
async fn posted(suite: &Suite, case: &str, document: &str, variables: Value) -> Value {
    let (status, answered) = post_graphql(
        case,
        &suite.api,
        &json!({"query": document, "variables": variables}),
        &[("x-api-key", suite.api.api_key.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a GraphQL request is answered 200, got {status} and {answered}"
    );
    answered
}

/// The row the table holds under `id`, as Amazon DynamoDB's own reader reports it, or `None`
/// when it holds none.
async fn held(router: &MultiServiceRouter, id: &str) -> Option<Value> {
    let read = dynamodb(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {KEY_ATTRIBUTE: {"S": id}}}),
    )
    .await;
    read.get("Item").cloned()
}

/// The ARN Amazon DynamoDB holds [`TABLE`] under, read off its own description of the table.
async fn table_arn(router: &MultiServiceRouter) -> String {
    let described = dynamodb(router, "DescribeTable", json!({"TableName": TABLE})).await;
    let arn = described["Table"]["TableArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "setup: DescribeTable must report the ARN the table is held under, got {described}"
    );
    arn
}

/// Create a role trusted by AppSync whose ONE inline policy allows `action` on `resource` and
/// nothing else, and answer its ARN.
///
/// This suite's rows turn on a role being allowed one KIND of access and weighed for the other,
/// so the grant is narrower than the shared helper's
/// ([`crate::graphql_api_iam_realtime_dynamodb_flow::create_role`], which allows every DynamoDB
/// action on the resource it is given).
///
/// Both documents are written compactly and free of the characters an
/// `application/x-www-form-urlencoded` body treats specially (`&`, `=`, `+`, `%`, space), so
/// they need no encoding.
async fn role_allowing(
    router: &MultiServiceRouter,
    name: &str,
    action: &str,
    resource: &str,
) -> String {
    let trust = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{APPSYNC_PRINCIPAL}\"}},\
         \"Action\":\"sts:AssumeRole\"}}]}}"
    );
    let created = iam(
        router,
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={name}\
             &AssumeRolePolicyDocument={trust}"
        ),
    )
    .await;
    let arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("setup: CreateRole({name}) reports no <Arn>: {created}"));
    let document = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":[\"{action}\"],\"Resource\":\"{resource}\"}}]}}"
    );
    iam(
        router,
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={name}\
             &PolicyName=notes&PolicyDocument={document}"
        ),
    )
    .await;
    arn
}

/// One IAM call over its own wire (`awsQuery`, a form-encoded body), answering the XML it was
/// served.
async fn iam(router: &MultiServiceRouter, body: String) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("iam.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/{REGION}/iam/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(body.clone()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: iam {body} must answer 200, got {status} and {text}"
    );
    text
}

/// The text of the first `<name>…</name>` element of an XML body.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}
