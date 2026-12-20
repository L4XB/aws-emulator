// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of the `SessionId` a start puts on the wire — its prefix, its WIDTH and the
//! characters it is drawn from — driven end to end over the same router the emulator boots.
//!
//! THE RULE UNDER TEST: the identifier `StartSession` answers with is drawn in the form of the
//! engine line the session's workgroup selected, at a FIXED width — Athena's Apache Spark line
//! writes `s-` followed by exactly [`state::SESSION_ID_BODY_WIDTH`] characters of digits and
//! lower-case letters, and every other line a hyphenated version-4 UUID — and that identifier
//! is the one every later read of the session reports.
//!
//! The neighbouring suite `session_id_form_by_engine_line` measures what that form makes
//! REACHABLE (whether an ARN assembled from the id resolves to the session's dashboard); this
//! one measures the identifier itself, which is what a client that parses or validates a
//! session id reads.
//!
//! The rows differ along what the rule generalises over: the engine version the workgroup
//! selected (both Spark offers the service's own catalog publishes) and how many sessions of
//! one workgroup are started — several of each, so the width is asserted of more than one
//! minted id and no two sessions are handed one id.

use std::collections::BTreeSet;

use serde_json::json;
use service_com_amazonaws_athena_amazonathena::state::{
    self, APACHE_SPARK_ENGINE_VERSION, PYSPARK_ENGINE_VERSION, SESSION_ID_BODY_WIDTH,
    SESSION_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, engine_and_router};

/// How many sessions of one workgroup each row starts.
const STARTS_PER_LINE: usize = 3;

/// Create the Spark enabled workgroup `name` on the engine version `engine_version`.
async fn given_spark_work_group(router: &MultiServiceRouter, name: &str, engine_version: &str) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": name,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": engine_version },
                "ExecutionRole": "arn:aws:iam::000000000000:role/AthenaSparkExecution",
                "ResultConfiguration": { "OutputLocation": "s3://athena-spark/minted-ids/" }
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the workgroup {name} on {engine_version:?} must be created, got {status} with {created:?}"
    );
}

/// One row of the engine-line table: how a failure names it, the workgroup, the engine version
/// it selects, and whether an id of that line carries the session prefix and the fixed body.
struct ShapeCase {
    label: &'static str,
    work_group: &'static str,
    engine_version: &'static str,
    /// Whether the line writes `s-` plus a fixed-width body rather than a hyphenated UUID.
    prefixed_body: bool,
}

/// RULE: `StartSession` answers with an identifier of its engine line's form — `s-` plus
/// exactly `SESSION_ID_BODY_WIDTH` digits-and-lower-case-letters on the Apache Spark line, a
/// hyphenated UUID on the other — every start gets its own, and the session reads back by the
/// identifier the start handed out.
#[tokio::test]
async fn start_session_mints_the_identifier_shape_of_its_engine_line() {
    let (_engine, router) = engine_and_router();

    let rows = [
        ShapeCase {
            label: "the Apache Spark line",
            work_group: "minted-shape-apache",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            prefixed_body: true,
        },
        ShapeCase {
            label: "the PySpark line",
            work_group: "minted-shape-pyspark",
            engine_version: PYSPARK_ENGINE_VERSION,
            prefixed_body: false,
        },
    ];

    for case in rows {
        let label = case.label;
        given_spark_work_group(&router, case.work_group, case.engine_version).await;

        let mut minted: Vec<String> = Vec::new();
        for start in 0..STARTS_PER_LINE {
            let (status, started) = call(
                &router,
                "StartSession",
                &json!({
                    "WorkGroup": case.work_group,
                    "EngineConfiguration": { "MaxConcurrentDpus": 2 }
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: start {start} must be accepted, got {status} with {started:?}"
            );
            let session_id = started["SessionId"].as_str().unwrap_or_else(|| {
                panic!("case {label:?}: start {start} must answer with a SessionId, got {started:?}")
            });

            if case.prefixed_body {
                let body = session_id.strip_prefix(SESSION_ID_PREFIX).unwrap_or_else(|| {
                    panic!(
                        "case {label:?}: expected an id under the session prefix \
                         {SESSION_ID_PREFIX:?}, got {session_id:?}"
                    )
                });
                assert_eq!(
                    body.chars().count(),
                    SESSION_ID_BODY_WIDTH,
                    "case {label:?}: expected a {SESSION_ID_BODY_WIDTH}-character body, got \
                     {session_id:?}"
                );
                assert!(
                    body.chars()
                        .all(|ch| ch.is_ascii_digit() || ch.is_ascii_lowercase()),
                    "case {label:?}: the body must be digits and lower-case letters, got \
                     {session_id:?}"
                );
            } else {
                assert!(
                    !session_id.starts_with(SESSION_ID_PREFIX) && session_id.len() == 36,
                    "case {label:?}: expected a hyphenated UUID, got {session_id:?}"
                );
            }

            // Whatever the line, the minted id is one every session-addressed call admits, and
            // the ARN the start reports ends in exactly that id.
            assert!(
                state::session_id_pattern_refusal::<()>(session_id).is_none(),
                "case {label:?}: the minted id {session_id:?} must be inside the charset the \
                 service measures a SessionId against"
            );
            let session_arn = started["SessionARN"].as_str().unwrap_or_default();
            assert!(
                session_arn.ends_with(&format!("/session/{session_id}")),
                "case {label:?}: expected the ARN to end in the minted id {session_id:?}, got \
                 {session_arn:?}"
            );

            minted.push(session_id.to_string());
        }

        let distinct: BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "case {label:?}: every start must be handed its own id, got {minted:?}"
        );

        // The identifier the start handed out is the one the session reads back by, so a
        // client that kept it addresses the session with it.
        for session_id in &minted {
            let (status, read) = call(&router, "GetSession", &json!({ "SessionId": session_id })).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the session {session_id:?} must read back, got {status} with \
                 {read:?}"
            );
            assert_eq!(
                read["SessionId"].as_str(),
                Some(session_id.as_str()),
                "case {label:?}: the read must report the id it was asked for, got {read:?}"
            );
        }
    }
}
