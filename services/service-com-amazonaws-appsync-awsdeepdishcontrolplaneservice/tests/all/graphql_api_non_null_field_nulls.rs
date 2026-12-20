// SPDX-License-Identifier: CC0-1.0

//! What a `null` in a position the schema declares NON-NULL does to the answer, driven over the
//! address the API publishes.
//!
//! The rule these cases assert, one level above the recorded case (a `String!` field whose
//! handler calls `runtime.earlyReturn()` with no value):
//!
//! > A position the schema declares non-null that is left holding a `null` is reported as ONE
//! > GraphQL error of that position — no `errorType`, the message "Cannot return null for
//! > non-nullable type: '<type>' within parent '<parent>' (<path>)" over the type that position
//! > declares, the type that declares it and the path it sits at — and the null travels up to
//! > the nearest position that admits one, which is the request's own `data` where no ancestor
//! > does. A NULLABLE position holding a null is the value it resolved to and nothing is
//! > reported about it, and a position whose resolution already said why it holds a null (it was
//! > refused, its definition raised) carries that report alone.
//!
//! The rows span what the rule generalises over: whether the position is nullable, WHERE it sits
//! (a field of the operation's root type, a member of an object reached through a field, an
//! element of a list), the FORM of the type it declares (a scalar, an object, a list of
//! non-nulls), and whether something was already reported about it.
//!
//! The harness is the one the runtime suite carries
//! ([`crate::graphql_api_js_runtime_library`]: the emulator the router mounts, `create_api`,
//! `create_unit_resolver` and `post_graphql`), reused rather than copied.

use serde_json::{json, Value};

use crate::graphql_api_js_runtime_library::{create_api, create_unit_resolver, post_graphql};
use crate::graphql_api_mapping_template_resolvers::emulator;

/// The schema this suite's API serves: one field per position a null is answered in, and the
/// sibling that resolves beside them.
const SCHEMA: &str = "schema { query: Query }\n\
     \n\
     type Secret {\n  token: String\n}\n\
     \n\
     type Holder {\n  inner: String!\n  shown: String\n}\n\
     \n\
     type Query {\n  \
     strict: String!\n  \
     lenient: String\n  \
     strictObject: Secret!\n  \
     strictList: [String!]!\n  \
     looseList: [String!]\n  \
     holder: Holder\n  \
     refused: String!\n  \
     open: String\n}\n";

/// The value the field that DOES resolve carries, which is what proves a reported null costs its
/// own position and nothing besides.
const OPEN_VALUE: &str = "open-value";

/// The class AppSync reports a field the caller may not access under. The service's own copy is
/// `service::graphql_api::field_auth::UNAUTHORIZED_FIELD_ERROR_TYPE`.
const UNAUTHORIZED_ERROR_TYPE: &str = "Unauthorized";

#[tokio::test]
async fn a_null_in_a_non_null_position_is_reported_as_the_error_of_that_position() {
    let router = emulator();
    let api = create_api(&router, "non-null-nulls", SCHEMA).await;
    // An early return with NO value ends the step with nothing, so the field is left holding a
    // null that no resolution said anything about — the recorded way such a null arises.
    let returning_nothing = "import { runtime } from '@aws-appsync/utils';\n\
         export function request(ctx) { runtime.earlyReturn(); }\n\
         export function response(ctx) { return 'this half never runs'; }\n";
    let returning = |value: &Value| {
        format!(
            "export function request(ctx) {{ return {{payload: {value}}}; }}\n\
             export function response(ctx) {{ return ctx.result; }}\n"
        )
    };
    let refusing = "import { util } from '@aws-appsync/utils';\n\
         export function request(ctx) { util.unauthorized(); }\n\
         export function response(ctx) { return 'this half never runs'; }\n";
    for (type_name, field, code) in [
        ("Query", "strict", returning_nothing.to_string()),
        ("Query", "lenient", returning_nothing.to_string()),
        ("Query", "strictObject", returning_nothing.to_string()),
        ("Query", "strictList", returning_nothing.to_string()),
        // A list the schema admits a null in, holding a null where its ELEMENTS admit none.
        (
            "Query",
            "looseList",
            returning(&json!(["one", Value::Null])),
        ),
        ("Query", "holder", returning(&json!({"shown": "shown"}))),
        ("Holder", "inner", returning_nothing.to_string()),
        ("Query", "refused", refusing.to_string()),
        ("Query", "open", returning(&json!(OPEN_VALUE))),
    ] {
        create_unit_resolver(&router, &api.api_id, type_name, field, &code).await;
    }

    /// One row: the document a client POSTs, what the answer must hold under `data`, and the
    /// one error entry it must report — its path, its class and its message.
    struct Row {
        case: &'static str,
        query: &'static str,
        data: Value,
        path: Vec<Value>,
        error_type: Option<&'static str>,
        message: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "a non-null field of the root type, whose null has nowhere to go but data",
            query: "query { strict open }",
            data: Value::Null,
            path: vec![json!("strict")],
            error_type: None,
            message: "Cannot return null for non-nullable type: 'String' within parent 'Query' \
                      (/strict)",
        },
        Row {
            case: "the same field addressed by an alias, which the path and the sentence name",
            query: "query { required: strict open }",
            data: Value::Null,
            path: vec![json!("required")],
            error_type: None,
            message: "Cannot return null for non-nullable type: 'String' within parent 'Query' \
                      (/required)",
        },
        Row {
            case: "a non-null field declaring an OBJECT type, selected with a sub-selection",
            query: "query { strictObject { token } open }",
            data: Value::Null,
            path: vec![json!("strictObject")],
            error_type: None,
            message: "Cannot return null for non-nullable type: 'Secret' within parent 'Query' \
                      (/strictObject)",
        },
        Row {
            case: "a non-null field declaring a list of non-null elements",
            query: "query { strictList open }",
            data: Value::Null,
            path: vec![json!("strictList")],
            error_type: None,
            message: "Cannot return null for non-nullable type: '[String!]' within parent \
                      'Query' (/strictList)",
        },
        Row {
            case: "a null ELEMENT of a nullable list whose elements admit none, which is the \
                   element's own position",
            query: "query { looseList open }",
            data: json!({"looseList": Value::Null, "open": OPEN_VALUE}),
            path: vec![json!("looseList"), json!(1)],
            error_type: None,
            message: "Cannot return null for non-nullable type: 'String' within parent 'Query' \
                      (/looseList[1])",
        },
        Row {
            case: "a non-null MEMBER of an object reached through a field, whose null the \
                   nullable field above it takes",
            query: "query { holder { inner shown } open }",
            data: json!({"holder": Value::Null, "open": OPEN_VALUE}),
            path: vec![json!("holder"), json!("inner")],
            error_type: None,
            message: "Cannot return null for non-nullable type: 'String' within parent \
                      'Holder' (/holder/inner)",
        },
        Row {
            case: "a non-null field whose resolution already said why it holds a null",
            query: "query { refused open }",
            data: Value::Null,
            path: vec![json!("refused")],
            error_type: Some(UNAUTHORIZED_ERROR_TYPE),
            // The refusal the field's own request half raised, worded over the type the schema
            // declares for the field ([`crate::graphql_api_resolver_refusal_type`] states which
            // type a refusal names).
            message: "Not Authorized to access refused on type String",
        },
    ];
    for row in rows {
        let case = row.case;
        let (status, answered) = post_graphql(case, &api, &json!({"query": row.query})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a null in a declared position is a GraphQL error, not a refused \
             request, got {status} and {answered}"
        );
        assert_eq!(
            answered["data"], row.data,
            "case {case:?}: expected {} under data, got {answered}",
            row.data
        );
        let errors = answered["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: expected exactly one error of the position, got {answered}"
        );
        let entry = errors.first().cloned().unwrap_or(Value::Null);
        assert_eq!(
            (
                entry["errorType"].as_str(),
                entry["message"].as_str(),
                entry["path"].as_array().cloned().unwrap_or_default(),
            ),
            (
                row.error_type,
                Some(row.message),
                row.path.clone(),
            ),
            "case {case:?}: expected the error of path {:?} worded {:?}, got {entry}",
            row.path,
            row.message
        );
    }
}

#[tokio::test]
async fn a_null_in_a_nullable_position_is_the_value_it_resolved_to_and_reports_nothing() {
    let router = emulator();
    let api = create_api(&router, "nullable-nulls", SCHEMA).await;
    create_unit_resolver(
        &router,
        &api.api_id,
        "Query",
        "lenient",
        "import { runtime } from '@aws-appsync/utils';\n\
         export function request(ctx) { runtime.earlyReturn(); }\n\
         export function response(ctx) { return 'this half never runs'; }\n",
    )
    .await;
    create_unit_resolver(
        &router,
        &api.api_id,
        "Query",
        "open",
        &format!(
            "export function request(ctx) {{ return {{payload: {}}}; }}\n\
             export function response(ctx) {{ return ctx.result; }}\n",
            json!(OPEN_VALUE)
        ),
    )
    .await;

    let case = "a nullable field answering no value";
    let (status, answered) =
        post_graphql(case, &api, &json!({"query": "query { lenient open }"})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: an executed document is answered 200, got {status} and {answered}"
    );
    assert_eq!(
        (answered["data"].clone(), answered.get("errors")),
        (
            json!({"lenient": Value::Null, "open": OPEN_VALUE}),
            None
        ),
        "case {case:?}: the null stands and nothing is reported about it, got {answered}"
    );
}
