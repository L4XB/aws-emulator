// SPDX-License-Identifier: CC0-1.0

//! The ONE Amazon Athena CALLER the suites of this binary share, and nothing else.
//!
//! The suite that stood here — that READING a submitted query never advances it, so a query
//! nobody looks at reaches exactly the state, the completion instant, the rows and the saved
//! result object a polled one reaches — now lives in the crate that owns the service it drives,
//! as `services/service-com-amazonaws-athena-amazonathena/tests/all/\
//! query_progress_without_an_observer.rs`: that crate's own suites mount Amazon S3 beside
//! Athena on one engine (`tests/all/result_write_authorization.rs`,
//! `tests/all/results_bucket.rs`), so the object store the results land in is reached there
//! over its own front door and the rule is read end to end where the service is.
//!
//! What stays is the caller two sibling suites of this binary ask the same service with
//! ([`athena`], [`query_rows`]): this crate's one integration-test target links every service
//! crate, and its compiled code has to stay inside the link budget, so a suite that one service
//! crate can state belongs in that crate — but a helper two suites here share is spelled once
//! rather than copied into each of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call made through this module is signed for and addressed in.
const REGION: &str = "us-west-2";

/// One `restJson1` call to Athena, requiring a 200, addressed at the routes its own model
/// binds (`crate::athena_rest_wire`).
///
/// `pub(crate)` because `super::sfn_run_a_job_reports_no_sooner_than_its_job_moves` and
/// `super::sfn_stop_cancels_every_parked_run_a_job` ask the same service for the queries a
/// workflow submitted and `tests/all/main.rs` is one crate root: one caller for Athena rather
/// than a copy of it in each.
pub(crate) async fn athena(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> Value {
    let request = crate::athena_rest_wire::athena_request(REGION, "AKIDEXAMPLE", operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "{operation}: expected 200 from Athena, got {status} with {parsed:?}"
    );
    parsed
}

/// Every row of a query's results, each row as the values of its `Datum`s
/// (`GetQueryResults` renders one `Datum` per value, carrying `VarCharValue`), followed
/// through the listing's own `NextToken`.
///
/// `pub(crate)` for the reason [`athena`] is: the suite that reads the same rows of a
/// query a workflow submitted reads them through this.
pub(crate) async fn query_rows(
    router: &MultiServiceRouter,
    query_id: &str,
) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        pages += 1;
        let mut request = json!({ "QueryExecutionId": query_id });
        if let Some(token) = &token {
            request["NextToken"] = Value::String(token.clone());
        }
        let answered = athena(router, "GetQueryResults", &request).await;
        for row in answered["ResultSet"]["Rows"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            rows.push(
                row["Data"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|datum| {
                        datum["VarCharValue"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect(),
            );
        }
        token = answered["NextToken"].as_str().map(str::to_string);
        if token.is_none() || pages > 16 {
            return rows;
        }
    }
}
