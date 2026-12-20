// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetSystemLogsForSession`, and for the download it hands out an
//! address for.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and every
//! download goes through the same `MultiServiceRouter::dispatch` a client's own `GET` of the
//! URL would, so what is asserted is HTTP behaviour and not a direct call into a handler.
//!
//! THE RULE UNDER TEST: the operation answers a session's `SystemLogsUrl` — "The URL to
//! download the system logs for the session" — as an address PRESIGNED against this emulator,
//! valid for the bounded span this service signs such an address for, which a client then
//! downloads THAT session's own log from; and an `Id` this endpoint holds no session under is
//! refused with `EntityNotFoundException` in the sentence THIS operation words a session miss
//! with, rather than handed an address for a log that is not there.
//!
//! The rows differ along what the rule generalises over: the runtime the session was created
//! with (the default one, a named Glue version with a worker configuration, a DPU capacity, the
//! other session type, a session carrying default arguments), the form of the `Id` (including
//! one whose characters have to be encoded into a URL), how many statements the session has
//! taken, and — for the miss — whether the id was never created, has been deleted, or belongs
//! to another Region.
//!
//! Nothing here waits for a fixed span: a test that needs a status the clock owes makes that
//! transition DUE in the store and reads the session back, so no outcome depends on how fast
//! the host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, SESSION_LOGS_URL_VALIDITY, SYSTEM_LOGS_MEDIA_TYPE,
};
use smithy_server_runtime::{MultiServiceRouter, MAX_SIGNED_URL_EXPIRY, UNSERVED_URL_BASE};

use crate::job_runs::already_past;
use crate::statements::{create_session, set_session_due};
use crate::wire::{
    call, call_in_region, emulator_on, error_code, error_message, ok, REGION,
};

/// The operation under test.
const OPERATION: &str = "GetSystemLogsForSession";

/// The fields a SigV4 query-signed URL carries: what makes it verifiable, and what bounds how
/// long it verifies for.
///
/// One copy, shared with every suite that reads an address this service presigned
/// ([`crate::dashboard_url`], [`crate::job_run_system_logs`]).
pub(crate) const SIGNATURE_FIELDS: [&str; 6] = [
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// Every modelled `SessionStatus` value, one of which each status line must name. Source:
/// `smithy_query shape=SessionStatus`.
const SESSION_STATUSES: [&str; 6] = [
    "PROVISIONING",
    "READY",
    "FAILED",
    "TIMEOUT",
    "STOPPING",
    "STOPPED",
];

/// Every modelled `StatementState` value, one of which a statement's state line must name.
/// Source: `smithy_query shape=StatementState`.
const STATEMENT_STATES: [&str; 6] = [
    "WAITING",
    "RUNNING",
    "AVAILABLE",
    "CANCELLING",
    "CANCELLED",
    "ERROR",
];

/// An emulator with this service mounted on an engine the caller holds, so a test can make a
/// transition the clock owes DUE instead of waiting for it.
fn emulator_and_engine() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    (engine, router)
}

/// What one download of an address this service handed out answered: its status, the media
/// type it was served under, and its bytes as text.
///
/// One copy, shared with every suite that follows an address this service handed out
/// ([`crate::dashboard_url`], [`crate::job_run_system_logs`]).
pub(crate) struct Downloaded {
    pub(crate) status: u16,
    pub(crate) content_type: Option<String>,
    pub(crate) text: String,
}

/// Follow an ABSOLUTE URL this service handed out, the way a client follows one: a bare `GET`
/// of the address itself, with no `Authorization` header and no body.
pub(crate) async fn download(router: &MultiServiceRouter, url: &str) -> Downloaded {
    let request = smithy_server_runtime::http::Request::builder()
        .method("GET")
        .uri(url)
        .body(bytes::Bytes::new())
        .expect("a download request builds");
    let response = router.dispatch(request).await;
    Downloaded {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string),
        text: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// The `SystemLogsUrl` the operation answers for `id`, which must be served.
async fn system_logs_url(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let (status, body) = call(router, OPERATION, &json!({ "Id": id })).await;
    assert_eq!(
        status, 200,
        "case {case}: {OPERATION}({id}) must answer 200, got {status} with {body}"
    );
    body["SystemLogsUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: the answer must carry a SystemLogsUrl, got {body}"))
        .to_string()
}

/// Everything before the query a URL carries: the location it addresses.
pub(crate) fn addressed_location(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// The query fields a URL carries, `name` to `value`, each as the URL spells it.
pub(crate) fn query_fields(case: &str, url: &str) -> BTreeMap<String, String> {
    let query = url
        .split_once('?')
        .unwrap_or_else(|| panic!("case {case}: expected a presigned URL carrying a query, got {url}"))
        .1;
    query
        .split('&')
        .map(|field| {
            let (name, value) = field
                .split_once('=')
                .unwrap_or_else(|| panic!("case {case}: expected name=value fields, got {url}"));
            (name.to_string(), value.to_string())
        })
        .collect()
}

/// THE RULE's presigning half, asserted on one URL: an address this emulator hands a caller to
/// follow later leads BACK to this emulator rather than to the vendor's own domain, is signed
/// for this service, addresses the system log of the session it was asked for, and carries the
/// bounded validity this service gives such an address.
fn assert_presigned_for_this_session(case: &str, url: &str, id: &str) {
    assert!(
        url.starts_with(UNSERVED_URL_BASE),
        "case {case}: a presigned URL leads back to this emulator ({UNSERVED_URL_BASE}), got \
         {url}"
    );
    let location = addressed_location(url);
    assert!(
        location.contains(&format!("/{REGION}/logs/system/"))
            && location.contains("/system/sessions/"),
        "case {case}: the address must name this Region's session's system log under its system \
         segment, got {url}"
    );
    let fields = query_fields(case, url);
    for field in SIGNATURE_FIELDS {
        assert!(
            fields.get(field).is_some_and(|value| !value.is_empty()),
            "case {case}: a presigned URL carries {field}, got {url}"
        );
    }
    assert!(
        fields
            .get("X-Amz-Credential")
            .is_some_and(|scope| scope.contains("glue")),
        "case {case}: the URL must be signed for this service, got {url}"
    );
    let expires = fields["X-Amz-Expires"]
        .parse::<u64>()
        .unwrap_or_else(|error| panic!("case {case}: X-Amz-Expires counts seconds, got {error} in {url}"));
    assert_eq!(
        expires,
        SESSION_LOGS_URL_VALIDITY.as_secs(),
        "case {case}: the URL must declare the validity this service gives a log address, got \
         {url}"
    );
    assert!(
        expires > 0 && Duration::from_secs(expires) <= MAX_SIGNED_URL_EXPIRY,
        "case {case}: the validity must be bounded (0 < {expires}s <= {}s), got {url}",
        MAX_SIGNED_URL_EXPIRY.as_secs()
    );
    // The location names the session the log is of, so no two sessions share an address. The
    // id travels percent-encoded where its characters need it, which is why the comparison is
    // made on the DECODED location.
    let decoded = location.replace("%20", " ");
    assert!(
        decoded.contains(id),
        "case {case}: the address must name the session {id} it is the log of, got {url}"
    );
}

/// Assert that every line of a served log is one log line: an instant this API's own timestamp
/// form can read, a severity, the component it came from, and what it says.
///
/// Every system log this service serves is written the same way, so the job-run log suite
/// asserts its lines through this too ([`crate::job_run_system_logs`]).
pub(crate) fn assert_log_lines(case: &str, log: &str) {
    assert!(
        log.ends_with('\n'),
        "case {case}: every log line is terminated, got {log:?}"
    );
    for line in log.lines() {
        let (instant, rest) = line
            .split_once(' ')
            .unwrap_or_else(|| panic!("case {case}: a log line states an instant, got {line:?}"));
        aws_smithy_types::DateTime::from_str(instant, aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_else(|error| {
                panic!("case {case}: a log line's instant must be readable, got {error} in {line:?}")
            });
        let (level, said) = rest
            .split_once(' ')
            .unwrap_or_else(|| panic!("case {case}: a log line states a severity, got {line:?}"));
        assert!(
            level == "INFO" || level == "ERROR",
            "case {case}: a log line's severity is INFO or ERROR, got {line:?}"
        );
        assert!(
            said.contains(": "),
            "case {case}: a log line names the component it came from, got {line:?}"
        );
    }
}

/// The one status line a session's log carries, which must name a modelled `SessionStatus`.
fn status_line(case: &str, log: &str, id: &str) -> String {
    let marker = format!("session {id} status ");
    let line = log
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("case {case}: the log must report the session's status, got {log}"))
        .to_string();
    assert!(
        SESSION_STATUSES
            .iter()
            .any(|status| line.ends_with(&format!("status {status}"))),
        "case {case}: the status line must name a modelled SessionStatus, got {line:?}"
    );
    line
}

/// RULE: the operation answers the presigned address of the session's own system log, and a
/// download of that address serves this emulator's record of THAT session.
///
/// The rows differ along the runtime the session was created with and the form of its `Id`.
#[tokio::test]
async fn the_logs_url_downloads_the_sessions_own_record() {
    let (_engine, router) = emulator_and_engine();

    // (case, the session id, the create members over the required ones, a fragment of the
    // runtime line the log must state for it)
    let rows: [(&str, &str, Value, &str); 5] = [
        (
            "a session created with no capacity or version named",
            "logs-default",
            json!({}),
            "sessionType=LIVY",
        ),
        (
            "a session on a named Glue version with a worker configuration",
            "logs-versioned",
            json!({ "GlueVersion": "5.0", "WorkerType": "G.2X", "NumberOfWorkers": 5 }),
            "glueVersion=5.0",
        ),
        (
            "a session asking for DPU capacity",
            "logs.capacity.9",
            json!({ "MaxCapacity": 2.0 }),
            "maxCapacity=2",
        ),
        (
            "a Spark Connect session",
            "logs-spark-connect",
            json!({ "SessionType": "SPARK_CONNECT" }),
            "sessionType=SPARK_CONNECT",
        ),
        (
            "a session whose id has to be encoded into a URL, with fine-grained access arguments",
            "team session 7",
            json!({
                "DefaultArguments": { "--enable-lakeformation-fine-grained-access": "true" }
            }),
            "sessionType=LIVY",
        ),
    ];

    for (case, id, extra, runtime) in rows {
        create_session(&router, id, extra).await;
        let url = system_logs_url(&router, case, id).await;
        assert_presigned_for_this_session(case, &url, id);

        let served = download(&router, &url).await;
        assert_eq!(
            served.status, 200,
            "case {case}: the address must serve the log, got {} with {:?}",
            served.status, served.text
        );
        assert_eq!(
            served.content_type.as_deref(),
            Some(SYSTEM_LOGS_MEDIA_TYPE),
            "case {case}: the log is served as text, got {:?}",
            served.content_type
        );
        assert_log_lines(case, &served.text);
        assert!(
            served
                .text
                .contains(&format!("session {id} created, provisioning a Spark runtime (")),
            "case {case}: the log must report the session's own provisioning, got {}",
            served.text
        );
        assert!(
            served.text.contains(runtime),
            "case {case}: the log must state the runtime the create asked for ({runtime}), got {}",
            served.text
        );
        let status = status_line(case, &served.text, id);
        assert!(
            status.ends_with("status PROVISIONING"),
            "case {case}: a session whose provisioning is not due yet is reported as such, got \
             {status:?}"
        );
    }
}

/// RULE: the log follows the session's own record, so a status the clock has since made due and
/// a statement the session has taken are reported by the download — and a statement's CODE is
/// not written into the system log, only its size.
#[tokio::test]
async fn the_log_follows_the_sessions_statuses_and_statements() {
    let (engine, router) = emulator_and_engine();
    let id = "logs-statements";
    let case = "a session that has taken a statement";
    create_session(&router, id, json!({})).await;

    // The provisioning the clock owed is made DUE and read back, so the session is READY
    // without anything waiting for a span to pass.
    set_session_due(&engine, id, already_past());
    let read = ok(&router, "GetSession", &json!({ "Id": id })).await;
    assert_eq!(
        read["Session"]["Status"].as_str(),
        Some("READY"),
        "case {case}: the session must be ready once its provisioning is due, got {read}"
    );

    let code = "print(1 + 1)";
    let submitted = ok(
        &router,
        "RunStatement",
        &json!({ "SessionId": id, "Code": code }),
    )
    .await;
    let statement_id = submitted["Id"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case}: RunStatement must answer an Id, got {submitted}"));

    let url = system_logs_url(&router, case, id).await;
    let served = download(&router, &url).await;
    assert_eq!(
        served.status, 200,
        "case {case}: the address must serve the log, got {} with {:?}",
        served.status, served.text
    );
    assert_log_lines(case, &served.text);
    assert!(
        status_line(case, &served.text, id).ends_with("status READY"),
        "case {case}: the log must report the status the clock had reached, got {}",
        served.text
    );
    assert!(
        served.text.contains(&format!(
            "statement {statement_id} submitted to session {id} ({} characters of code)",
            code.chars().count()
        )),
        "case {case}: the log must report the statement the session took and its size, got {}",
        served.text
    );
    assert!(
        !served.text.contains(code),
        "case {case}: the system log must not write the submitted code out, got {}",
        served.text
    );
    let state_line = served
        .text
        .lines()
        .find(|line| line.contains(&format!("statement {statement_id} state ")))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the log must report the statement's state, got {}",
                served.text
            )
        });
    assert!(
        STATEMENT_STATES
            .iter()
            .any(|state| state_line.ends_with(&format!("state {state}"))),
        "case {case}: the statement line must name a modelled StatementState, got {state_line:?}"
    );
}

/// RULE: an `Id` this endpoint resolves no session from is refused as the modelled entity miss,
/// in the sentence THIS operation words a session miss with — fixed text naming the member that
/// resolved to nothing, carrying no part of the request — and handed no address at all.
///
/// The rows differ along why the id resolves nothing: nothing ever created it, a delete removed
/// it, and it names a session of another Region.
#[tokio::test]
async fn an_id_no_session_resolves_from_is_refused_as_the_entity_miss() {
    let (engine, router) = emulator_and_engine();

    // A session this endpoint DOES hold throughout, so each refusal below is about the id the
    // request carried and not about an endpoint holding no sessions at all.
    create_session(&router, "logs-held", json!({})).await;

    // The session a delete removes: a delete is admitted only once the provisioning it owes has
    // settled, so the transition is made due first.
    let deleted = "logs-deleted";
    create_session(&router, deleted, json!({})).await;
    set_session_due(&engine, deleted, already_past());
    ok(&router, "DeleteSession", &json!({ "Id": deleted })).await;

    // A session of ANOTHER Region: created through that Region's endpoint, so this one holds
    // no session under its id.
    let elsewhere = "logs-other-region";
    let (status, created) = call_in_region(
        &router,
        "eu-west-1",
        "CreateSession",
        &json!({
            "Id": elsewhere,
            "Role": "arn:aws:iam::000000000000:role/GlueSessionRole",
            "Command": { "Name": "glueetl" },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the session of another Region must be created there, got {status} with {created}"
    );

    let rows: [(&str, &str); 4] = [
        ("an id nothing created", "no-such-session"),
        ("an id in another form", "11111111-2222-3333-4444-555555555555"),
        ("a session a delete removed", deleted),
        ("a session of another Region", elsewhere),
    ];

    for (case, id) in rows {
        let (status, body) = call(&router, OPERATION, &json!({ "Id": id })).await;
        assert_eq!(
            status, 400,
            "case {case}: an unresolvable id must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::SYSTEM_LOGS_SESSION_NOT_FOUND,
            "case {case}: the miss must carry this operation's own fixed sentence, got {body}"
        );
        assert!(
            !error_message(&body).contains(id),
            "case {case}: the sentence carries no part of the request, got {body}"
        );
        assert!(
            body["SystemLogsUrl"].is_null(),
            "case {case}: a refused call hands out no address, got {body}"
        );
    }

    // And the session READ words the same miss its own way, so the wording is per operation
    // rather than one sentence shared across the session surfaces.
    let (status, read) = call(&router, "GetSession", &json!({ "Id": "no-such-session" })).await;
    assert_eq!(
        status, 400,
        "case \"the session read's own miss\": an unresolvable id must be refused, got {status} \
         with {read}"
    );
    assert_eq!(
        error_message(&read),
        messages::session_not_found("no-such-session"),
        "case \"the session read's own miss\": the read keeps the sentence recorded for it, got \
         {read}"
    );

    // And the id that DOES resolve is still served, so the refusals are about the id.
    let url = system_logs_url(&router, "the session this endpoint holds", "logs-held").await;
    assert_presigned_for_this_session("the session this endpoint holds", &url, "logs-held");
}

/// RULE: only a PRESIGNED download inside the window its address states is served from that
/// location, and the download changes nothing a later caller sees.
#[tokio::test]
async fn only_a_presigned_download_inside_its_window_is_served() {
    let (_engine, router) = emulator_and_engine();
    let id = "logs-window";
    create_session(&router, id, json!({})).await;
    let url = system_logs_url(&router, "the session's own address", id).await;

    let signed_at = query_fields("the session's own address", &url)["X-Amz-Date"].clone();
    // (case, the address as a client might present it)
    let presented: [(&str, String); 3] = [
        (
            "the location with no presigned credential at all",
            addressed_location(&url).to_string(),
        ),
        (
            "an address whose window ended long ago",
            url.replace(&signed_at, "20200101T000000Z"),
        ),
        (
            "an address carrying no signature",
            url.replace("X-Amz-Signature=", "X-Amz-NotASignature="),
        ),
    ];

    for (case, address) in presented {
        let served = download(&router, &address).await;
        assert_ne!(
            served.status, 200,
            "case {case}: nothing is served from that address, got {} with {:?}",
            served.status, served.text
        );
        assert!(
            !served.text.contains("provisioning a Spark runtime"),
            "case {case}: no log is served from that address, got {:?}",
            served.text
        );
    }

    // The address as it was handed out still serves the log, so the refusals above are about
    // what was presented.
    let served = download(&router, &url).await;
    assert_eq!(
        served.status, 200,
        "case \"the address as it was handed out\": expected the log, got {} with {:?}",
        served.status, served.text
    );

    // And the session reads back exactly as it did before any of this: reporting a log address
    // and downloading a log write nothing a later caller can see.
    let read = ok(&router, "GetSession", &json!({ "Id": id })).await;
    assert_eq!(
        read["Session"]["Status"].as_str(),
        Some("PROVISIONING"),
        "case \"the session after the downloads\": a read must not move its status, got {read}"
    );
    let second = system_logs_url(&router, "a second read of the address", id).await;
    assert_eq!(
        addressed_location(&second),
        addressed_location(&url),
        "case \"a second read of the address\": two reads address one log, got {second}"
    );
}
