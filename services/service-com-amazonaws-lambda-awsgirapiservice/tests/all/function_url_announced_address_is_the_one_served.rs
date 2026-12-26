// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the two moments in a function URL's life at which the address it is
//! published at could come apart from the address this emulator answers it at: an UPDATE of the
//! configuration, and the URL created in place of a deleted one.
//!
//! The rule, one level above the recorded case (a client that read
//! `FunctionUrlConfig$FunctionUrl` and had no target to dial, because the announced authority
//! was an AWS-shaped name composed under the loopback zone that no socket of this process is
//! bound to):
//!
//! > `FunctionUrl` is "the HTTP URL endpoint for your function", so the value a reader is handed
//! > is an address THIS PROCESS answers that one URL at — and it stays that address for as long
//! > as the configuration lives. An update of the configuration reports the address the create
//! > announced and does not move it, so a consumer holding the value keeps reaching the
//! > function; and a URL created in place of a deleted one is announced at an address of its
//! > OWN that serves, while the address the deleted configuration was published at admits
//! > nobody.
//!
//! What only this suite reaches is that pair. The halves the siblings already pin are not
//! repeated here: `function_url_published_address_from_every_read` reads the address back
//! through every reporter and dials it with its own path appended (and owns the reporting
//! handler this suite runs), `function_url_published_endpoint_is_dialable` owns both the
//! reading of "an address of this emulator's own" and the DIAL this suite uses,
//! `function_url_announced_authority_is_dialled_as_given` pins that the announced host is a name
//! this machine resolves, `function_url_announced_endpoint` pins the composition of the value,
//! and `function_url_data_plane`'s own delete case pins that a deleted configuration stops
//! serving.
//!
//! The rows differ along what the rule generalises over: the endpoint the client that CREATED
//! the URL was configured with (the emulator's own loopback endpoint, the same endpoint by its
//! loopback NAME, and one of AWS's own service hosts) — the axis the recorded defect lived on,
//! since the announced value is resolved from the address the create arrived at. Every request
//! to a published address is a real connection to the port that value names, so an address that
//! was announced and is served by nothing fails here.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    control_at, given_configured_url_at, given_function, grant_public_access, router_on, Answer,
};
use crate::function_url_published_address_from_every_read::reporting_handler;
use crate::function_url_published_endpoint_is_dialable::{assert_an_own_address, dialled};

/// Where a function URL's configuration is created, read, updated and deleted
/// (`smithy_query(query="operation", operation="CreateFunctionUrlConfig")`:
/// `POST /2021-10-31/functions/{FunctionName}/url`, with `GET`, `PUT` and `DELETE` on the same
/// URI).
const URL_CONFIG_URI: &str = "/2021-10-31/functions";

/// One row: the endpoint the client that created the URL was configured with.
struct Row {
    case: &'static str,
    function: &'static str,
    marker: &'static str,
    /// The `Host` every control-plane call of the row carries.
    created_at: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a client configured with the emulator's own loopback \
                   endpoint",
            function: "url-lifecycle-own-endpoint",
            marker: "OWN-ENDPOINT",
            created_at: "127.0.0.1:9297",
        },
        Row {
            case: "the same endpoint named by its loopback NAME",
            function: "url-lifecycle-loopback-name",
            marker: "LOOPBACK-NAME",
            created_at: "localhost:39355",
        },
        Row {
            case: "a client that resolves AWS's own hosts",
            function: "url-lifecycle-aws-host",
            marker: "AWS-HOST",
            created_at: "lambda.us-east-1.amazonaws.com",
        },
    ]
}

/// The announced value one answer reports.
fn announced_of(case: &str, reporter: &str, answer: &Answer) -> String {
    answer
        .json()
        .get("FunctionUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: {reporter} must report a FunctionUrl, got {}",
                answer.summary()
            )
        })
}

/// One control-plane call of the row's own client, asserted to have answered `expected`.
async fn called(
    router: &MultiServiceRouter,
    row: &Row,
    reporter: &str,
    method: &str,
    body: &Value,
    expected: u16,
) -> Answer {
    let answer = control_at(
        router,
        row.created_at,
        method,
        &format!("{URL_CONFIG_URI}/{}/url", row.function),
        body,
    )
    .await;
    assert_eq!(
        answer.status,
        expected,
        "case {:?}: {reporter} must answer {expected}, got {}",
        row.case,
        answer.summary()
    );
    answer
}

/// The function the row's URL is attached to, as the handler reports itself, or `None` for an
/// answer carrying no document of a run at all.
fn served_marker(body: &str) -> Option<String> {
    serde_json::from_str::<Value>(body).ok().and_then(|document| {
        document
            .get("marker")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

/// RULE: an update of a function URL's configuration does not move the address it is published
/// at, and a URL created in place of a deleted one is published at an address of its own that
/// serves while the retired one admits nobody.
#[tokio::test]
async fn an_update_keeps_the_published_address_and_a_re_create_mints_its_own() {
    for row in rows() {
        // One emulator per row, so the address a row's URL is published at is its own.
        let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        given_function(&router, row.function, &reporting_handler(row.marker)).await;
        let endpoint = given_configured_url_at(
            &router,
            row.created_at,
            row.function,
            None,
            "NONE",
            &Value::Null,
        )
        .await;
        grant_public_access(&router, row.function, None).await;
        let announced = format!("https://{}{}", endpoint.host, endpoint.base_path);
        let case = row.case;
        let (authority, base) = assert_an_own_address(case, &announced);

        // An UPDATE of the configuration answers the address the create announced, the read
        // after it answers the same address, and that address still serves the function —
        // dialled as published, over a real connection to the port it names.
        let updated = called(
            &router,
            &row,
            "UpdateFunctionUrlConfig",
            "PUT",
            &json!({ "AuthType": "NONE", "InvokeMode": "BUFFERED" }),
            200,
        )
        .await;
        assert_eq!(
            announced_of(case, "UpdateFunctionUrlConfig", &updated),
            announced,
            "case {case:?}: an update must not move the address the create announced"
        );
        let read_back = called(
            &router,
            &row,
            "GetFunctionUrlConfig",
            "GET",
            &Value::Null,
            200,
        )
        .await;
        assert_eq!(
            announced_of(case, "GetFunctionUrlConfig", &read_back),
            announced,
            "case {case:?}: the read after an update must report the same address"
        );
        let served = dialled(case, &authority, &base).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the announced address must still serve after an update, got {}",
            served.raw
        );
        assert_eq!(
            served_marker(&served.body).as_deref(),
            Some(row.marker),
            "case {case:?}: the URL's own function must answer at its announced address, got {:?}",
            served.body
        );

        // A URL created in place of the deleted one is announced at an address of its OWN,
        // which serves, while the retired address admits nobody and runs nothing.
        called(
            &router,
            &row,
            "DeleteFunctionUrlConfig",
            "DELETE",
            &Value::Null,
            204,
        )
        .await;
        let again = given_configured_url_at(
            &router,
            row.created_at,
            row.function,
            None,
            "NONE",
            &Value::Null,
        )
        .await;
        let announced_again = format!("https://{}{}", again.host, again.base_path);
        let (authority_again, base_again) = assert_an_own_address(case, &announced_again);
        assert_ne!(
            announced_again, announced,
            "case {case:?}: a function URL created again must be announced at an address of its \
             own, got {announced_again:?} twice"
        );
        let served_again = dialled(case, &authority_again, &base_again).await;
        assert_eq!(
            served_again.status, 200,
            "case {case:?}: the address announced for the URL created again must serve, got {}",
            served_again.raw
        );
        assert_eq!(
            served_marker(&served_again.body).as_deref(),
            Some(row.marker),
            "case {case:?}: the re-created URL's own function must answer at its address, got {:?}",
            served_again.body
        );
        let retired = dialled(case, &authority, &base).await;
        assert_eq!(
            retired.status, 403,
            "case {case:?}: the retired address must admit nobody, got {}",
            retired.raw
        );
        assert!(
            !retired.raw.contains(row.marker),
            "case {case:?}: the retired address must run nothing, got {}",
            retired.raw
        );
    }
}
