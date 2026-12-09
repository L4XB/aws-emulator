// SPDX-License-Identifier: CC0-1.0

//! How the data-lineage graph NAMES and TYPES the nodes a processed OpenLineage run event
//! contributes.
//!
//! The rules under test:
//!
//! 1. A node's `sourceIdentifier` — "the alternate ID of the data lineage node" (smithy_query
//!    query="doc" shape="LineageNodeSummary" member="sourceIdentifier") — is built per node
//!    KIND: a DATASET node joins its OpenLineage namespace and name with `/`, a JOB node
//!    joins them with `.`, and a JOB RUN node is the job's dotted identifier followed by `/`
//!    and the `runId`; a thing the event states no namespace for is named by its name alone.
//!    So the slash-joined form of a job's name addresses no node, and the identifier a job
//!    node reports splits back into namespace and job name even when the namespace itself
//!    carries `/`.
//! 2. The service-defined lineage node TYPES are `amazon.datazone.DatasetLineageNodeType`,
//!    `amazon.datazone.JobLineageNodeType` and `amazon.datazone.JobRunLineageNodeType`, and
//!    every node the event-processing pass materialises carries the one for its kind.
//!
//! The rows differ along what the rules generalise over: whether the OpenLineage namespace
//! carries a `/` of its own (as `s3://bucket/prefix` and `postgres://host:5432` do), whether
//! it carries a `.`, whether the name itself is dotted, and whether the event states a
//! namespace at all — crossed with all three node kinds, each addressed through
//! `ListLineageNodeHistory` and reached through a `QueryGraph` traversal.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the graph the clock owes a posted event: far longer than the spans
/// the service gives the steps of processing one, so a loaded host still reaches it. The wait
/// is for the CONDITION; this only bounds how long it is looked for.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The node type names the service gives the nodes a run event contributes (RULE 2).
const DATASET_NODE_TYPE: &str = "amazon.datazone.DatasetLineageNodeType";
const JOB_NODE_TYPE: &str = "amazon.datazone.JobLineageNodeType";
const JOB_RUN_NODE_TYPE: &str = "amazon.datazone.JobRunLineageNodeType";

/// The instant every event in this suite states, and the same instant as epoch seconds —
/// which is how the wire reports a timestamp here.
const EVENT_TIME: &str = "2026-05-06T07:08:09Z";

/// One OpenLineage name: the namespace it is unique in, when the event states one, and the
/// name.
#[derive(Clone, Copy)]
struct Named {
    namespace: Option<&'static str>,
    name: &'static str,
}

impl Named {
    /// This name as the event states it.
    fn stated(self) -> Value {
        match self.namespace {
            Some(namespace) => json!({ "namespace": namespace, "name": self.name }),
            None => json!({ "name": self.name }),
        }
    }

    /// The identifier of the node this name contributes when it names a DATASET: namespace
    /// and name joined with `/` (RULE 1).
    fn dataset_identifier(self) -> String {
        self.joined('/')
    }

    /// The identifier of the node this name contributes when it names a JOB: namespace and
    /// name joined with `.` (RULE 1).
    fn job_identifier(self) -> String {
        self.joined('.')
    }

    /// The identifier of the node ONE RUN of this job contributes: the job's own identifier,
    /// then `/`, then the `runId` (RULE 1).
    fn run_identifier(self, run_id: &str) -> String {
        format!("{}/{run_id}", self.job_identifier())
    }

    fn joined(self, separator: char) -> String {
        match self.namespace {
            Some(namespace) => format!("{namespace}{separator}{}", self.name),
            None => self.name.to_string(),
        }
    }
}

/// One row: an event naming a job, a run of it and the datasets that run read and wrote.
struct Row {
    case: &'static str,
    job: Named,
    run_id: &'static str,
    input: Named,
    output: Named,
}

/// The rows: every one posts a complete run event of its own, and they differ in the shape of
/// the OpenLineage namespaces and names they state.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "plain namespaces",
            job: Named {
                namespace: Some("etl"),
                name: "transform",
            },
            run_id: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
            input: Named {
                namespace: Some("warehouse"),
                name: "src",
            },
            output: Named {
                namespace: Some("warehouse"),
                name: "dst",
            },
        },
        Row {
            case: "a namespace carrying slashes of its own",
            job: Named {
                namespace: Some("s3://pipeline-bucket/prefix"),
                name: "nightly",
            },
            run_id: "2b3c4d5e-6f70-4b8c-9d0e-1f2a3b4c5d6e",
            input: Named {
                namespace: Some("s3://pipeline-bucket/prefix"),
                name: "landing",
            },
            output: Named {
                namespace: Some("s3://pipeline-bucket/prefix"),
                name: "staged",
            },
        },
        Row {
            case: "a namespace carrying a colon and a port, and dotted names",
            job: Named {
                namespace: Some("postgres://warehouse.internal:5432"),
                name: "jobs.daily.rollup",
            },
            run_id: "3c4d5e6f-7081-4c9d-8e1f-2a3b4c5d6e7f",
            input: Named {
                namespace: Some("postgres://warehouse.internal:5432"),
                name: "public.orders",
            },
            output: Named {
                namespace: Some("postgres://warehouse.internal:5432"),
                name: "public.daily_totals",
            },
        },
        Row {
            case: "a namespace carrying a dot",
            job: Named {
                namespace: Some("spark.cluster"),
                name: "aggregate",
            },
            run_id: "4d5e6f70-8192-4d8e-9f2a-3b4c5d6e7f80",
            input: Named {
                namespace: Some("spark.cluster"),
                name: "events",
            },
            output: Named {
                namespace: Some("spark.cluster"),
                name: "sessions",
            },
        },
        Row {
            case: "an event stating no namespace at all",
            job: Named {
                namespace: None,
                name: "standalone-job",
            },
            run_id: "5e6f7081-92a3-4e9f-8a3b-4c5d6e7f8091",
            input: Named {
                namespace: None,
                name: "standalone-feed",
            },
            output: Named {
                namespace: None,
                name: "standalone-report",
            },
        },
    ]
}

/// The path `PostLineageEvent` is bound to (smithy_query operation="PostLineageEvent").
fn events_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/lineage/events")
}

/// The path one node's history is addressed at (smithy_query
/// operation="ListLineageNodeHistory"), with `identifier` percent-encoded as a client puts a
/// `@httpLabel` on the wire — a node identifier carries separators of its own.
fn history_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}/history",
        urlencode(identifier)
    )
}

/// The path a graph query is addressed at (smithy_query operation="QueryGraph").
fn query_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/graph/query")
}

/// One COMPLETE OpenLineage run event, as a producer sends it.
fn run_event(row: &Row) -> Vec<u8> {
    let event = json!({
        "eventTime": EVENT_TIME,
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": "COMPLETE",
        "run": { "runId": row.run_id },
        "job": row.job.stated(),
        "inputs": [row.input.stated()],
        "outputs": [row.output.stated()],
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

/// The `nodes` of an answered history.
fn nodes_of(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// A member of one reported node, as a string.
fn member(node: &Value, member: &str) -> String {
    node.get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "<absent>".to_string())
}

/// Look again until `identifier` names a node, or a generous deadline passes: the graph is
/// built by the CLOCK, so the wait is for that condition and never for a fixed time.
async fn await_node(dz: &Emulator, domain: &str, case: &str, identifier: &str) -> Value {
    let started = Instant::now();
    loop {
        let answer = dz
            .call("GET", &history_path(domain, identifier), None)
            .await;
        if answer.status == 200 {
            if let Some(node) = nodes_of(&answer).first() {
                return node.clone();
            }
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "case {case:?}: node {identifier:?} never came into being: last answer {} {:?}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn each_node_kind_is_named_and_typed_by_its_own_rule() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node identifiers").await;

    for row in rows() {
        let posted = dz
            .call_payload("POST", &events_path(&domain), &run_event(&row), &[])
            .await;
        assert_eq!(
            posted.status, 200,
            "case {:?}: posting the run event: expected 200, got {} {:?}",
            row.case, posted.status, posted.body
        );
    }

    for row in rows() {
        // One expectation per thing the event named: the identifier that addresses the node
        // (RULE 1), the type it must carry (RULE 2) and the name the event gave the thing.
        let expected: [(&str, String, &str, &str); 4] = [
            (
                "the dataset the run read",
                row.input.dataset_identifier(),
                DATASET_NODE_TYPE,
                row.input.name,
            ),
            (
                "the dataset the run wrote",
                row.output.dataset_identifier(),
                DATASET_NODE_TYPE,
                row.output.name,
            ),
            (
                "the job the run belongs to",
                row.job.job_identifier(),
                JOB_NODE_TYPE,
                row.job.name,
            ),
            (
                "the run itself",
                row.job.run_identifier(row.run_id),
                JOB_RUN_NODE_TYPE,
                row.run_id,
            ),
        ];
        for (kind, identifier, type_name, name) in expected {
            let case = format!("{}: {kind}", row.case);
            let node = await_node(&dz, &domain, &case, &identifier).await;
            assert_eq!(
                (
                    member(&node, "sourceIdentifier"),
                    member(&node, "typeName"),
                    member(&node, "name"),
                    member(&node, "typeRevision"),
                ),
                (
                    identifier.clone(),
                    type_name.to_string(),
                    name.to_string(),
                    "1".to_string(),
                ),
                "case {case:?}: expected the node the event named, got {node:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_slash_joined_form_of_a_job_name_addresses_no_node() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node wrong separator").await;

    // Only the rows whose job states a namespace have a slash-joined form to miss on: a job
    // the event states no namespace for is named by its name alone, so there is no separator
    // to get wrong.
    let namespaced: Vec<Row> = rows()
        .into_iter()
        .filter(|row| row.job.namespace.is_some())
        .collect();
    for row in &namespaced {
        let posted = dz
            .call_payload("POST", &events_path(&domain), &run_event(row), &[])
            .await;
        assert_eq!(
            posted.status, 200,
            "case {:?}: posting the run event: expected 200, got {} {:?}",
            row.case, posted.status, posted.body
        );
    }

    for row in &namespaced {
        // The graph is built by the clock: wait for the node the rule DOES name before
        // asserting that the other form names nothing, so the miss is not just "not yet".
        let case = format!("{}: the job node", row.case);
        await_node(&dz, &domain, &case, &row.job.job_identifier()).await;

        let slashed = row.job.joined('/');
        let answer = dz
            .call("GET", &history_path(&domain, &slashed), None)
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {:?}: the slash-joined form {slashed:?} must address no node, got {} {:?}",
            row.case,
            answer.status,
            answer.body
        );

        // And the run node's identifier extends the DOTTED job identifier, so the fully
        // slash-joined form of it is a miss as well.
        let slashed_run = format!("{slashed}/{}", row.run_id);
        let answer = dz
            .call("GET", &history_path(&domain, &slashed_run), None)
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {:?}: the slash-joined run form {slashed_run:?} must address no node, got {} {:?}",
            row.case,
            answer.status,
            answer.body
        );
        // And the node READ, which resolves an identifier by the same rule, misses too.
        let answer = dz.call("GET", &node_path(&domain, &slashed), None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {:?}: a read of the slash-joined form {slashed:?} must miss, got {} {:?}",
            row.case,
            answer.status,
            answer.body
        );
    }
}

/// Read one node of the graph (smithy_query operation="GetLineageNode").
fn node_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}",
        urlencode(identifier)
    )
}

#[tokio::test]
async fn a_node_read_names_the_node_and_its_neighbours_by_the_same_identifiers() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node read identifiers").await;

    for row in rows() {
        let posted = dz
            .call_payload("POST", &events_path(&domain), &run_event(&row), &[])
            .await;
        assert_eq!(
            posted.status, 200,
            "case {:?}: posting the run event: expected 200, got {} {:?}",
            row.case, posted.status, posted.body
        );
    }

    for row in rows() {
        let case = format!("{}: the job node read", row.case);
        // The graph the clock owes has to be there before a read can report it; the history
        // is what names the minted id of each node the event contributed.
        let input_node = await_node(&dz, &domain, &case, &row.input.dataset_identifier()).await;
        let output_node = await_node(&dz, &domain, &case, &row.output.dataset_identifier()).await;
        let job_node = await_node(&dz, &domain, &case, &row.job.job_identifier()).await;

        // The read reaches the node by either identifier it publishes: the dotted alternate
        // id of the job, and the id the service minted for it.
        for (addressed_by, identifier) in [
            ("its alternate id", row.job.job_identifier()),
            ("the minted id", member(&job_node, "id")),
        ] {
            let read = dz.call("GET", &node_path(&domain, &identifier), None).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: addressed by {addressed_by}: expected 200, got {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                (
                    read.s("sourceIdentifier"),
                    read.s("typeName"),
                    read.s("name"),
                    read.s("id"),
                    read.s("typeRevision"),
                ),
                (
                    row.job.job_identifier(),
                    JOB_NODE_TYPE.to_string(),
                    row.job.name.to_string(),
                    member(&job_node, "id"),
                    "1".to_string(),
                ),
                "case {case:?}: addressed by {addressed_by}: expected the stored node, got {:?}",
                read.body
            );
            // The neighbours the node states: the dataset the run read on the upstream side,
            // the one it wrote on the downstream side, each named by its own minted id and
            // the instant of the event that stated the edge.
            let references = |member_name: &str| -> Vec<(String, String)> {
                read.body
                    .get(member_name)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|reference| {
                        (
                            member(reference, "id"),
                            reference
                                .get("eventTimestamp")
                                .map(ToString::to_string)
                                .unwrap_or_else(|| "<absent>".to_string()),
                        )
                    })
                    .collect()
            };
            let instant = job_node
                .get("eventTimestamp")
                .map(ToString::to_string)
                .unwrap_or_else(|| "<absent>".to_string());
            assert_eq!(
                (references("upstreamNodes"), references("downstreamNodes")),
                (
                    vec![(member(&input_node, "id"), instant.clone())],
                    vec![(member(&output_node, "id"), instant)],
                ),
                "case {case:?}: addressed by {addressed_by}: expected the datasets the run \
                 read and wrote as the node's neighbours, got {:?}",
                read.body
            );
        }

        // And the run node, whose identifier extends the job's dotted one, reads back the
        // same way.
        let run_read = dz
            .call(
                "GET",
                &node_path(&domain, &row.job.run_identifier(row.run_id)),
                None,
            )
            .await;
        assert_eq!(
            (
                run_read.status,
                run_read.s("sourceIdentifier"),
                run_read.s("typeName"),
                run_read.s("name"),
            ),
            (
                200,
                row.job.run_identifier(row.run_id),
                JOB_RUN_NODE_TYPE.to_string(),
                row.run_id.to_string(),
            ),
            "case {:?}: the run node read: got {} {:?}",
            row.case,
            run_read.status,
            run_read.body
        );
    }
}

#[tokio::test]
async fn an_upstream_traversal_reports_the_job_by_its_dotted_identifier() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node traversal identifiers").await;

    for row in rows() {
        let posted = dz
            .call_payload("POST", &events_path(&domain), &run_event(&row), &[])
            .await;
        assert_eq!(
            posted.status, 200,
            "case {:?}: posting the run event: expected 200, got {} {:?}",
            row.case, posted.status, posted.body
        );
    }

    for row in rows() {
        let case = format!("{}: the upstream walk of the written dataset", row.case);
        // The graph the clock owes has to be there before the walk reports it.
        await_node(&dz, &domain, &case, &row.output.dataset_identifier()).await;
        await_node(&dz, &domain, &case, &row.job.job_identifier()).await;

        let answered = dz
            .call(
                "POST",
                &query_path(&domain),
                Some(json!({
                    "match": [
                        {
                            "entityPattern": {
                                "entityType": "LINEAGE_NODE",
                                "identifier": row.output.dataset_identifier(),
                            }
                        },
                        {
                            "relationPattern": {
                                "relationType": "LINEAGE",
                                "relationDirection": "IN",
                            }
                        },
                    ],
                })),
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the query: expected 200, got {} {:?}",
            answered.status, answered.body
        );
        let reported: Vec<(String, String)> = answered
            .body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|item| item.get("lineageNode").cloned())
            .map(|node| {
                (
                    member(&node, "sourceIdentifier"),
                    member(&node, "typeName"),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![(row.job.job_identifier(), JOB_NODE_TYPE.to_string())],
            "case {case:?}: the one hop upstream of the written dataset is the job, named by \
             its dotted identifier, got {:?}",
            answered.body
        );
    }
}
