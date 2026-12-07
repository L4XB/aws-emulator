// SPDX-License-Identifier: CC0-1.0

//! How CloudWatchOmni refuses a telemetry query whose `FROM` clause names a view the
//! planner cannot BIND, as opposed to a query that names nowhere to read telemetry from.
//!
//! `CreateView` admits a `definition` for being one SQL query without resolving what it
//! reads ("A view is a named, reusable SQL query that can be referenced from telemetry
//! queries"), so whether a stored view is a relation a query can read is decided when a
//! query NAMES it. The rule asserted here:
//!
//! * a query whose `FROM` clause names a view whose own definition reads no datastore is
//!   refused `ValidationException` (400) with the planner's view-BIND frame — that planning
//!   failed, which view failed to bind, in backticks, and then the view BODY's own
//!   validation fault — whatever else the query reads and however the clause spelled the
//!   view's name;
//! * a query that names nowhere to read from at all keeps the other refusal, the wholly
//!   fixed one about the submitted query's own `FROM` clause, so the two faults are told
//!   apart: one names the relation to fix, the other says the submission named none;
//! * the binding is read at SUBMISSION, so repointing the view at a datastore makes the very
//!   same query string run.
//!
//! The rows span what the rule generalises over — the shape of the unbindable definition,
//! the form of the view's name, how the query reaches the view (directly, through a join,
//! through a sub-query, through another view), and the depth it is reached at — rather than
//! one recorded request.

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::types::{StartTelemetryQueryInput, START_TELEMETRY_QUERY_INPUT_SCHEMA};
use omni::state::{
    view_bind_failure_message, DEFAULT_DATASTORE, QUERY_MUST_NAME_A_DATASTORE,
    QUERY_STATUS_COMPLETE,
};

use super::telemetry_query_execution::{expect_refusal, Omni};
use super::validation_message_wording::error_envelope;

/// The code and the status every refusal below carries, as the model declares them.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status that error carries (`@httpError 400`).
const VALIDATION_STATUS: u16 = 400;

/// The window a query bounds its scan with, so a row only ever fails on what it binds.
const WINDOW: &str = "WHERE timestamp BETWEEN '2026-01-01T00:00:00Z' AND '2026-01-02T00:00:00Z'";

/// A definition that reads the account's own datastore inside a bounded window: the
/// definition a view that DOES bind carries.
fn binding_definition() -> String {
    format!("SELECT service FROM {DEFAULT_DATASTORE} {WINDOW}")
}

#[tokio::test]
async fn a_query_over_a_view_whose_definition_reads_no_datastore_names_the_view_that_did_not_bind()
{
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // Rows span the SHAPE of a definition that reads no datastore — `ViewDefinition` is any
    // one SQL query ("View definition (SQL query)"), so a body can name no relation at all,
    // project several computed columns, or read only a name it defined for itself — and the
    // FORM of the view's name, over the character class `ViewName`'s
    // `^view\.[a-z0-9][a-z0-9._-]{0,250}$` admits: the shortest name its `@length(6, 256)`
    // leaves, an underscored one, a hyphenated one, a dotted one, a digits-only tail, and the
    // longest name the member admits. Each is named as a quoted identifier, the one form that
    // spells every name the model admits, and the refusal carries the name it spelled.
    let longest = format!("view.{}", "z".repeat(251));
    for (case, name, definition) in [
        ("a constant projection", "view.a", "SELECT 1"),
        (
            "several computed columns",
            "view.no_datastore",
            "SELECT 1 AS one, 'label' AS kind",
        ),
        (
            "a body reading only a name it defined for itself",
            "view.cte-only",
            "WITH held AS (SELECT 1 AS one) SELECT one FROM held",
        ),
        ("a dotted name", "view.dotted.name", "SELECT now() AS moment"),
        ("a digits-only tail", "view.7", "SELECT 2 + 2 AS four"),
        ("the longest name the model admits", &longest, "SELECT 1"),
    ] {
        omni.create_view(name, definition)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the definition is one query: {error:?}"));

        let refused = omni
            .start_query(&session, &format!("SELECT * FROM `{name}` {WINDOW}"))
            .await;
        let expected = view_bind_failure_message(name);
        expect_refusal(
            case,
            refused,
            VALIDATION_STATUS,
            VALIDATION_EXCEPTION,
            &expected,
        );
    }
}

#[tokio::test]
async fn the_bind_failure_names_the_view_the_query_named_however_it_reached_it() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");
    omni.create_view("view.unbindable", "SELECT 1 AS one")
        .await
        .expect("a definition that is one query");
    omni.create_view("view.over_unbindable", "SELECT * FROM view.unbindable")
        .await
        .expect("a view over the unbindable one");
    omni.create_view("view.binds", &binding_definition())
        .await
        .expect("a view over the account's datastore");

    // Rows span HOW the query reaches the view that does not bind and WHAT else it reads: the
    // `FROM` clause itself, a quoted identifier spelling the same name, a clause that also
    // reads the account's datastore, an aliased relation, a sub-query, a common table
    // expression, a join with a view that does bind, and a view that reads the unbindable one
    // — which is a bind failure of the relation the query itself named, one level up.
    for (case, query_string, named) in [
        (
            "the FROM clause itself",
            format!("SELECT * FROM view.unbindable {WINDOW}"),
            "view.unbindable",
        ),
        (
            "a quoted identifier",
            format!("SELECT * FROM \"view.unbindable\" {WINDOW}"),
            "view.unbindable",
        ),
        (
            "an aliased relation",
            format!("SELECT u.one FROM view.unbindable AS u {WINDOW}"),
            "view.unbindable",
        ),
        (
            "beside the account's own datastore",
            format!(
                "SELECT * FROM {DEFAULT_DATASTORE} JOIN view.unbindable ON true {WINDOW}"
            ),
            "view.unbindable",
        ),
        (
            "inside a sub-query",
            format!(
                "SELECT * FROM {DEFAULT_DATASTORE} {WINDOW} AND service IN (SELECT one FROM \
                 view.unbindable)"
            ),
            "view.unbindable",
        ),
        (
            "inside a common table expression",
            format!(
                "WITH held AS (SELECT * FROM view.unbindable) SELECT count(*) FROM held {WINDOW}"
            ),
            "view.unbindable",
        ),
        (
            "beside a view that does bind",
            format!("SELECT * FROM view.binds JOIN view.unbindable ON true {WINDOW}"),
            "view.unbindable",
        ),
        (
            "a view whose own body reads the unbindable one",
            format!("SELECT * FROM view.over_unbindable {WINDOW}"),
            "view.over_unbindable",
        ),
    ] {
        let refused = omni.start_query(&session, &query_string).await;
        let expected = view_bind_failure_message(named);
        expect_refusal(
            case,
            refused,
            VALIDATION_STATUS,
            VALIDATION_EXCEPTION,
            &expected,
        );
    }

    // And the view that DOES bind is read, so the refusal answers a view whose definition
    // reads no telemetry rather than every view.
    let submitted = omni
        .start_query(&session, "SELECT * FROM view.binds")
        .await
        .expect("a query over a view that reads the account's datastore");
    assert_eq!(
        omni.results_of(&submitted.query_id)
            .await
            .expect("the results of the caller's own query")
            .status,
        QUERY_STATUS_COMPLETE,
        "the run over a view that binds is over when the submission answered"
    );
}

#[tokio::test]
async fn a_query_that_names_nowhere_to_read_from_keeps_the_other_refusal() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");
    omni.create_view("view.unbindable", "SELECT 1 AS one")
        .await
        .expect("a definition that is one query");

    // The two faults are distinct, so they are worded differently: a SUBMITTED query that
    // names no relation at all — no FROM clause, a projection of constants, a computed value,
    // or only names it defined for itself — is told about its own FROM clause and names
    // nothing of the request, while the rows above name the view that failed to bind.
    for (case, query_string) in [
        ("no FROM clause at all", "SELECT 1".to_string()),
        ("a projection of constants", "SELECT 1 AS one, 2 AS two".to_string()),
        ("a computed value", "SELECT 2 + 2 AS four".to_string()),
        (
            "only a name the statement defined for itself",
            format!("WITH held AS (SELECT 1 AS one) SELECT * FROM held {WINDOW}"),
        ),
    ] {
        let refused = omni.start_query(&session, &query_string).await;
        expect_refusal(
            case,
            refused,
            VALIDATION_STATUS,
            VALIDATION_EXCEPTION,
            QUERY_MUST_NAME_A_DATASTORE,
        );
    }

    // Over the wire, the two refusals a client branches on carry the same code and status and
    // different messages — which is what lets tooling point a user at the view to fix.
    let (status, body) = omni
        .over_the_wire(
            "StartTelemetryQuery",
            START_TELEMETRY_QUERY_INPUT_SCHEMA,
            &StartTelemetryQueryInput {
                query_string: "SELECT * FROM view.unbindable".to_string(),
                session_id: session.clone(),
            },
        )
        .await;
    assert_eq!(
        status, VALIDATION_STATUS,
        "a query over a view that does not bind is refused {VALIDATION_STATUS}, got {status}"
    );
    assert_eq!(
        error_envelope("an unbindable view over the wire", &body),
        (
            VALIDATION_EXCEPTION.to_string(),
            view_bind_failure_message("view.unbindable")
        ),
        "the wire carries the code and the whole message the handler decided"
    );

    let (status, body) = omni
        .over_the_wire(
            "StartTelemetryQuery",
            START_TELEMETRY_QUERY_INPUT_SCHEMA,
            &StartTelemetryQueryInput {
                query_string: "SELECT 1".to_string(),
                session_id: session,
            },
        )
        .await;
    assert_eq!(
        status, VALIDATION_STATUS,
        "a query that names nowhere to read from is refused {VALIDATION_STATUS}, got {status}"
    );
    assert_eq!(
        error_envelope("no FROM clause over the wire", &body),
        (
            VALIDATION_EXCEPTION.to_string(),
            QUERY_MUST_NAME_A_DATASTORE.to_string()
        ),
        "the submission's own fault keeps the wholly fixed message"
    );
}

#[tokio::test]
async fn repointing_a_view_at_a_datastore_makes_the_same_query_string_run() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");
    let name = "view.repointed";
    omni.create_view(name, "SELECT 1")
        .await
        .expect("a definition that names no datastore is stored");
    let query_string = format!("SELECT * FROM `{name}`");

    // A view is read through its definition as that definition stands when the query is
    // SUBMITTED, so the same query string is refused and then served as the account
    // redefines the view: unbindable, bound, and unbindable again.
    let refused = omni.start_query(&session, &query_string).await;
    expect_refusal(
        "before the view is repointed",
        refused,
        VALIDATION_STATUS,
        VALIDATION_EXCEPTION,
        &view_bind_failure_message(name),
    );

    omni.update_view_definition(name, &binding_definition())
        .await
        .expect("the view is the account's to redefine");
    let submitted = omni
        .start_query(&session, &query_string)
        .await
        .expect("the repointed view reads the account's datastore");
    assert_eq!(
        omni.results_of(&submitted.query_id)
            .await
            .expect("the results of the caller's own query")
            .status,
        QUERY_STATUS_COMPLETE,
        "the run over the repointed view is over when the submission answered"
    );

    omni.update_view_definition(name, "SELECT 'back' AS again")
        .await
        .expect("the view is the account's to redefine again");
    let refused = omni.start_query(&session, &query_string).await;
    expect_refusal(
        "after the view is repointed at no datastore again",
        refused,
        VALIDATION_STATUS,
        VALIDATION_EXCEPTION,
        &view_bind_failure_message(name),
    );
}
