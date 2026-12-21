// SPDX-License-Identifier: CC0-1.0

//! The GRAPH QUERY over a domain's data lineage.
//!
//! RULE: `QueryGraph` starts at the lineage node the match's `entityPattern.identifier`
//! addresses and reports the entities reachable from it by following the LINEAGE relation in
//! the direction the `relationPattern` names — `IN` reaches the nodes upstream of an entity
//! and `OUT` the ones downstream of it — within `maxPathLength` hops (one hop when the
//! pattern names none), each reached entity reported once, as the `lineageNode` member of a
//! `ResultItem`, nearer entities first, and paged by `maxResults` with an opaque `nextToken`
//! that this service refuses when it never issued it. The root entity is where the walk
//! starts, so it is not one of the entities the walk reached, and an `entityPattern.filters`
//! clause keeps only the reached entities whose own attributes satisfy it.
//!
//! The graph walked is the one a processed lineage event builds, at JOB granularity: the
//! edges the events record run between the datasets and the RUN that read and wrote them, and
//! a run the walk reaches is reported — and walked on — as the JOB it is one execution of, so
//! a traversal from a dataset reaches jobs and datasets and a run is not a step on the path
//! between two datasets. A walk STARTING at a run reports the datasets of that one execution,
//! because the root is where the walk starts rather than something it reached. The relation
//! is a property of that GRAPH rather than of one version of a node, so a dataset several jobs
//! have written reports every one of them upstream, each exactly once, however long ago it
//! wrote.
//!
//! The rows of the tables below differ along what the rule generalises over: the hop count
//! asked for (each value the published range admits and one past it), the direction followed,
//! which thing of an event the root entity stands for, how many entities a page holds, and
//! which attribute a filter addresses.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the graph the clock owes the posted events: far longer than the
/// spans the service gives the steps of processing one, so a loaded host still reaches it.
/// The wait is for the CONDITION; this only bounds how long it is looked for.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The node type names the service gives the nodes a run event contributes.
const DATASET_NODE_TYPE: &str = "amazon.datazone.DatasetLineageNodeType";
const JOB_NODE_TYPE: &str = "amazon.datazone.JobLineageNodeType";
const JOB_RUN_NODE_TYPE: &str = "amazon.datazone.JobRunLineageNodeType";

/// The one sentence this service refuses a pagination token it never issued with.
const MALFORMED_PAGINATION_TOKEN: &str = "The token is malformed";

/// The two jobs of the chained fixture, in the namespace their names are unique in: the first
/// reads the raw dataset and writes the curated one, the second reads the curated one and
/// writes the mart.
const JOB_NAMESPACE: &str = "etl";
const FIRST_JOB: &str = "stage-one";
const SECOND_JOB: &str = "stage-two";
const FIRST_RUN: &str = "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";
const SECOND_RUN: &str = "2b3c4d5e-6f70-4b8c-9d0e-1f2a3b4c5d6e";

/// The instants the two events of that fixture state, oldest first: the first event's nodes
/// are the ones recorded first.
const FIRST_EVENT_TIME: &str = "2026-07-08T09:10:11Z";
const SECOND_EVENT_TIME: &str = "2026-07-08T09:20:11Z";
/// The second instant in epoch seconds, which is how the wire reports a timestamp here.
const SECOND_EVENT_SECONDS: &str = "1783502411";
/// And in epoch milliseconds, the scale an `intValue` filter on an instant compares against.
const SECOND_EVENT_MILLIS: i64 = 1_783_502_411_000;

/// The datasets of the fixtures, as the `sourceIdentifier` the service names their nodes by.
const RAW_DATASET: &str = "raw/orders";
const OTHER_RAW_DATASET: &str = "raw/events";
const CURATED_DATASET: &str = "curated/orders";
const MART_DATASET: &str = "marts/daily_totals";

/// The path `PostLineageEvent` is bound to (smithy_query operation="PostLineageEvent").
fn events_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/lineage/events")
}

/// The path a graph query is addressed at (smithy_query operation="QueryGraph"), with
/// `maxResults` and `nextToken` carried in the query string the model binds them to.
fn query_path(domain: &str, params: &str) -> String {
    format!("/v2/domains/{domain}/graph/query{params}")
}

/// The `sourceIdentifier` the service names a job's node by: a job's namespace and name are
/// joined with a DOT, where a dataset's are joined with a slash.
fn job_identifier(job: &str) -> String {
    format!("{JOB_NAMESPACE}.{job}")
}

/// And one run of that job: a run is one execution OF a job, so its identifier extends the
/// job's dotted identifier.
fn run_identifier(job: &str, run: &str) -> String {
    format!("{}/{run}", job_identifier(job))
}

/// One OpenLineage run event, as a producer sends it.
fn run_event(
    job: &str,
    run_id: &str,
    event_time: &str,
    inputs: &[&str],
    outputs: &[&str],
) -> Vec<u8> {
    let datasets = |names: &[&str]| -> Vec<Value> {
        names
            .iter()
            .map(|identifier| {
                let (namespace, name) = identifier
                    .split_once('/')
                    .expect("a fixture dataset names its namespace");
                json!({ "namespace": namespace, "name": name })
            })
            .collect()
    };
    let event = json!({
        "eventTime": event_time,
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": "COMPLETE",
        "run": { "runId": run_id },
        "job": { "namespace": JOB_NAMESPACE, "name": job },
        "inputs": datasets(inputs),
        "outputs": datasets(outputs),
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

/// Post one run event to `domain`.
async fn post_event(dz: &Emulator, domain: &str, payload: &[u8]) {
    let posted = dz
        .call_payload("POST", &events_path(domain), payload, &[])
        .await;
    assert_eq!(
        posted.status, 200,
        "posting a run event must be served, got {} {:?}",
        posted.status, posted.body
    );
}

/// A fresh domain with the two events of the chained fixture posted to it:
/// `raw/orders` -> `stage-one` -> `curated/orders` -> `stage-two` -> `marts/daily_totals`.
async fn chained_lineage(dz: &Emulator, domain_name: &str) -> String {
    let domain = dz.available_domain(domain_name).await;
    post_event(
        dz,
        &domain,
        &run_event(
            FIRST_JOB,
            FIRST_RUN,
            FIRST_EVENT_TIME,
            &[RAW_DATASET],
            &[CURATED_DATASET],
        ),
    )
    .await;
    post_event(
        dz,
        &domain,
        &run_event(
            SECOND_JOB,
            SECOND_RUN,
            SECOND_EVENT_TIME,
            &[CURATED_DATASET],
            &[MART_DATASET],
        ),
    )
    .await;
    domain
}

/// The `match` of a query: where to start, and the relation to follow from there.
fn match_clauses(root: &str, direction: &str, hops: Option<i64>, filters: Option<Value>) -> Value {
    let mut entity = json!({ "entityType": "LINEAGE_NODE", "identifier": root });
    if let Some(filters) = filters {
        entity["filters"] = filters;
    }
    let mut relation = json!({ "relationType": "LINEAGE", "relationDirection": direction });
    if let Some(hops) = hops {
        relation["maxPathLength"] = json!(hops);
    }
    json!([{ "entityPattern": entity }, { "relationPattern": relation }])
}

/// Ask one graph query.
async fn query(dz: &Emulator, domain: &str, body: Value, params: &str) -> Answer {
    dz.call("POST", &query_path(domain, params), Some(body)).await
}

/// Ask the query one `match` states, with no `maxResults` and no token.
async fn traverse(
    dz: &Emulator,
    domain: &str,
    root: &str,
    direction: &str,
    hops: Option<i64>,
) -> Answer {
    query(
        dz,
        domain,
        json!({ "match": match_clauses(root, direction, hops, None) }),
        "",
    )
    .await
}

/// The `items` of an answered query.
fn items_of(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `lineageNode` each result item carries: the one member `ResultItem` models, so an item
/// carrying anything else is a result this service cannot report.
fn nodes_of(answer: &Answer) -> Vec<Value> {
    items_of(answer)
        .iter()
        .map(|item| {
            item.get("lineageNode")
                .cloned()
                .unwrap_or_else(|| panic!("every result item is a lineageNode, got {item:?}"))
        })
        .collect()
}

/// A member of one reported entity, as a string.
fn member(node: &Value, member: &str) -> String {
    node.get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            node.get(member)
                .map(ToString::to_string)
                .unwrap_or_else(|| "<absent>".to_string())
        })
}

/// The `sourceIdentifier` of every entity an answer reported, in the order it reported them.
fn reported(answer: &Answer) -> Vec<String> {
    nodes_of(answer)
        .iter()
        .map(|node| member(node, "sourceIdentifier"))
        .collect()
}

/// Those same identifiers, sorted, so a case can state the SET of entities a traversal must
/// reach without depending on which of two entities reached in the same hop comes first.
fn reported_set(answer: &Answer) -> Vec<String> {
    let mut identifiers = reported(answer);
    identifiers.sort();
    identifiers
}

/// `identifiers` sorted the same way, so the two can be compared.
fn sorted(identifiers: &[&str]) -> Vec<String> {
    let mut sorted: Vec<String> = identifiers.iter().map(|id| (*id).to_string()).collect();
    sorted.sort();
    sorted
}

/// Look again until a traversal from `root` within `hops` hops reaches `entities` of them, or a
/// generous deadline passes: the graph is built by the CLOCK, so the wait is for that condition
/// and never for a fixed time.
///
/// The wait asks for the SAME walk the case then asserts over, `hops` included: a deeper walk
/// reaches entities a shallower one does not, so counting at one depth says nothing about how
/// many a walk at another depth reaches, and a wait at the wrong depth returns before the graph
/// the case is about is built.
async fn await_graph(
    dz: &Emulator,
    domain: &str,
    root: &str,
    direction: &str,
    hops: Option<i64>,
    entities: usize,
) {
    let started = Instant::now();
    loop {
        let answered = traverse(dz, domain, root, direction, hops).await;
        if answered.status == 200 && items_of(&answered).len() >= entities {
            return;
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "the graph of {root:?} within {hops:?} hops never reached {entities} entities: last \
             answer {} {:?}",
            answered.status,
            answered.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// How many entities a walk of the whole chained fixture reaches from either of its ends:
/// two jobs and two further datasets, the runs of those jobs being no step of the path.
const CHAIN_ENTITIES: usize = 4;

/// One traversal the fixture's graph must answer: what it asks for, and the entities it must
/// reach.
struct Traversal {
    case: &'static str,
    root: String,
    direction: &'static str,
    hops: Option<i64>,
    reached: Vec<String>,
}

#[tokio::test]
async fn a_traversal_reaches_the_entities_within_the_hops_it_asks_for() {
    let dz = Emulator::new();
    let domain = chained_lineage(&dz, "graph query hops").await;
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), CHAIN_ENTITIES).await;

    let first_job = job_identifier(FIRST_JOB);
    let first_run = run_identifier(FIRST_JOB, FIRST_RUN);
    let second_job = job_identifier(SECOND_JOB);
    let (job_one, job_two) = (first_job.as_str(), second_job.as_str());

    // One row per hop count — every value the model's `@range` on `maxPathLength` admits
    // (1..5, smithy_query query="closure" operation="QueryGraph"), one past its top, and a
    // pattern naming none — then the same chain walked from its other end in the other
    // direction, from a job and from a run of one, and from the ends of the chain, where a
    // walk reaches nothing.
    let traversals = [
        Traversal {
            case: "one hop upstream of the mart",
            root: MART_DATASET.to_string(),
            direction: "IN",
            hops: Some(1),
            reached: sorted(&[job_two]),
        },
        Traversal {
            case: "no hop count at all, which is one hop",
            root: MART_DATASET.to_string(),
            direction: "IN",
            hops: None,
            reached: sorted(&[job_two]),
        },
        Traversal {
            case: "two hops upstream of the mart",
            root: MART_DATASET.to_string(),
            direction: "IN",
            hops: Some(2),
            reached: sorted(&[job_two, CURATED_DATASET]),
        },
        Traversal {
            case: "three hops upstream of the mart",
            root: MART_DATASET.to_string(),
            direction: "IN",
            hops: Some(3),
            reached: sorted(&[job_two, CURATED_DATASET, job_one]),
        },
        Traversal {
            case: "four hops upstream of the mart, which is the whole chain",
            root: MART_DATASET.to_string(),
            direction: "IN",
            hops: Some(4),
            reached: sorted(&[job_two, CURATED_DATASET, job_one, RAW_DATASET]),
        },
        Traversal {
            case: "five hops upstream, past the end of the chain",
            root: MART_DATASET.to_string(),
            direction: "IN",
            hops: Some(5),
            reached: sorted(&[job_two, CURATED_DATASET, job_one, RAW_DATASET]),
        },
        Traversal {
            case: "one hop downstream of the raw dataset",
            root: RAW_DATASET.to_string(),
            direction: "OUT",
            hops: Some(1),
            reached: sorted(&[job_one]),
        },
        Traversal {
            case: "three hops downstream of the raw dataset",
            root: RAW_DATASET.to_string(),
            direction: "OUT",
            hops: Some(3),
            reached: sorted(&[job_one, CURATED_DATASET, job_two]),
        },
        Traversal {
            case: "the whole chain downstream of the raw dataset",
            root: RAW_DATASET.to_string(),
            direction: "OUT",
            hops: Some(5),
            reached: sorted(&[job_one, CURATED_DATASET, job_two, MART_DATASET]),
        },
        Traversal {
            case: "upstream of the first job, which is the dataset it read",
            root: first_job.clone(),
            direction: "IN",
            hops: Some(1),
            reached: sorted(&[RAW_DATASET]),
        },
        Traversal {
            case: "downstream of a run, which is what that execution wrote",
            root: first_run.clone(),
            direction: "OUT",
            hops: Some(1),
            reached: sorted(&[CURATED_DATASET]),
        },
        Traversal {
            case: "upstream of a run addressed by the run id alone",
            root: SECOND_RUN.to_string(),
            direction: "IN",
            hops: Some(1),
            reached: sorted(&[CURATED_DATASET]),
        },
        Traversal {
            case: "downstream of the mart, where the chain ends",
            root: MART_DATASET.to_string(),
            direction: "OUT",
            hops: Some(5),
            reached: Vec::new(),
        },
        Traversal {
            case: "upstream of the raw dataset, where the chain begins",
            root: RAW_DATASET.to_string(),
            direction: "IN",
            hops: Some(5),
            reached: Vec::new(),
        },
        Traversal {
            case: "an identifier no entity of this domain is named by",
            root: "glue/nothing.here".to_string(),
            direction: "IN",
            hops: Some(5),
            reached: Vec::new(),
        },
    ];

    for Traversal {
        case,
        root,
        direction,
        hops,
        reached,
    } in traversals
    {
        let answered = traverse(&dz, &domain, &root, direction, hops).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a graph query must be served, got {} {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            reported_set(&answered),
            reached,
            "case {case:?}: expected the entities within {hops:?} hop(s) of {root:?} going \
             {direction}, got {:?}",
            answered.body
        );
    }

    // Nearer entities first: the hop each entity of the chain is reached in, going upstream
    // from the mart, must not decrease down the answer.
    let hop_of: BTreeMap<String, usize> = [
        (second_job.clone(), 1),
        (CURATED_DATASET.to_string(), 2),
        (first_job.clone(), 3),
        (RAW_DATASET.to_string(), 4),
    ]
    .into_iter()
    .collect();
    let whole_chain = traverse(&dz, &domain, MART_DATASET, "IN", Some(5)).await;
    let hops: Vec<usize> = reported(&whole_chain)
        .iter()
        .map(|identifier| {
            *hop_of
                .get(identifier)
                .unwrap_or_else(|| panic!("{identifier:?} is an entity of the fixture"))
        })
        .collect();
    assert!(
        hops.windows(2).all(|pair| pair[0] <= pair[1]),
        "a traversal must report the nearer entities first, got the hops {hops:?} for {:?}",
        reported(&whole_chain)
    );
}

#[tokio::test]
async fn a_dataset_names_every_job_that_wrote_it_and_not_their_runs() {
    let dz = Emulator::new();
    let domain = dz.available_domain("graph query job aggregation").await;

    // One dataset written by TWO jobs over THREE runs: the first job ran twice, the second
    // once, and each run read a dataset of its own job.
    let runs = [
        ("alpha", "7c1d2e3f-4051-4a6b-8c7d-9e0f1a2b3c4d", RAW_DATASET, "2026-08-09T01:02:03Z"),
        ("alpha", "8d2e3f40-5162-4b7c-9d8e-0f1a2b3c4d5e", RAW_DATASET, "2026-08-09T02:02:03Z"),
        ("beta", "9e3f4051-6273-4c8d-8e9f-1a2b3c4d5e6f", OTHER_RAW_DATASET, "2026-08-09T03:02:03Z"),
    ];
    for (job, run, input, event_time) in runs {
        post_event(
            &dz,
            &domain,
            &run_event(job, run, event_time, &[input], &[MART_DATASET]),
        )
        .await;
    }
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), 4).await;

    let alpha = job_identifier("alpha");
    let beta = job_identifier("beta");

    // One hop upstream of the written dataset is EVERY job that wrote it — one entity per
    // job, however many runs of it that job is reported over and however long ago it wrote —
    // and no run is on that path.
    let one_hop = traverse(&dz, &domain, MART_DATASET, "IN", Some(1)).await;
    assert_eq!(
        reported_set(&one_hop),
        sorted(&[alpha.as_str(), beta.as_str()]),
        "a written dataset must name every job that wrote it, got {:?}",
        one_hop.body
    );
    for run in runs {
        assert!(
            !reported(&one_hop).contains(&run_identifier(run.0, run.1)),
            "a run must not be on the path between two datasets, got {:?}",
            one_hop.body
        );
    }

    // Two hops reaches what each of those jobs read.
    let two_hops = traverse(&dz, &domain, MART_DATASET, "IN", Some(2)).await;
    assert_eq!(
        reported_set(&two_hops),
        sorted(&[
            alpha.as_str(),
            beta.as_str(),
            RAW_DATASET,
            OTHER_RAW_DATASET
        ]),
        "a second hop must reach what those jobs read, got {:?}",
        two_hops.body
    );

    // Each job still reports the dataset it wrote as its own downstream neighbour, which is
    // what a client rebuilding the graph from the answer draws the edge from.
    let mart_id = node_id(&dz, &domain, MART_DATASET).await;
    for (case, identifier) in [
        ("the job that ran twice", alpha.as_str()),
        ("the job that ran once", beta.as_str()),
    ] {
        let reported_job = nodes_of(&one_hop)
            .into_iter()
            .find(|node| member(node, "sourceIdentifier") == identifier)
            .unwrap_or_else(|| panic!("case {case:?}: {identifier:?} must be reached"));
        let downstream: Vec<String> = reported_job
            .get("downstreamLineageNodeIds")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            downstream.contains(&mart_id),
            "case {case:?}: the job must name the dataset it wrote downstream of it, got \
             {reported_job:?}"
        );
    }

    // A READ of the node is still version-scoped, which is what makes the two views differ: a
    // read of the dataset as of the second run's instant names the run that wrote it THEN,
    // the per-run edge that event recorded, while the relation a graph query follows holds of
    // the whole graph and so spans every version of the node.
    let earlier_run = run_identifier("alpha", runs[1].1);
    let earlier_run_id = node_id(&dz, &domain, &earlier_run).await;
    let as_of_second_run = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{domain}/lineage/nodes/{}?timestamp={}",
                urlencode(MART_DATASET),
                urlencode(runs[1].3)
            ),
            None,
        )
        .await;
    assert_eq!(
        (
            as_of_second_run.status,
            as_of_second_run
                .body
                .get("upstreamNodes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|reference| member(reference, "id"))
                .collect::<Vec<String>>(),
        ),
        (200, vec![earlier_run_id]),
        "the dataset as of that instant must name the run that wrote it then, got {} {:?}",
        as_of_second_run.status,
        as_of_second_run.body
    );

    // Each run still reports the datasets of that one execution, which is what makes a run's
    // own record: one row per run of the fixture.
    for (case, job, run, input) in [
        ("the first run of the job that ran twice", "alpha", runs[0].1, RAW_DATASET),
        ("the second run of that same job", "alpha", runs[1].1, RAW_DATASET),
        ("the only run of the other job", "beta", runs[2].1, OTHER_RAW_DATASET),
    ] {
        let identifier = run_identifier(job, run);
        let upstream = traverse(&dz, &domain, &identifier, "IN", Some(1)).await;
        assert_eq!(
            reported_set(&upstream),
            sorted(&[input]),
            "case {case:?}: a run must report what that execution read, got {:?}",
            upstream.body
        );
        let downstream = traverse(&dz, &domain, &identifier, "OUT", Some(1)).await;
        assert_eq!(
            reported_set(&downstream),
            sorted(&[MART_DATASET]),
            "case {case:?}: a run must report what that execution wrote, got {:?}",
            downstream.body
        );
    }

    // And the two jobs one hop upstream of the dataset are paged one at a time.
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..=2 {
        let params = match token.as_deref() {
            Some(token) => format!("?maxResults=1&nextToken={token}"),
            None => "?maxResults=1".to_string(),
        };
        let page = query(
            &dz,
            &domain,
            json!({ "match": match_clauses(MART_DATASET, "IN", Some(1), None) }),
            &params,
        )
        .await;
        assert!(
            page.status == 200 && items_of(&page).len() <= 1,
            "paging the entities one at a time must be served one at a time, got {} {:?}",
            page.status,
            page.body
        );
        paged.extend(reported(&page));
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    paged.sort();
    assert_eq!(
        paged,
        sorted(&[alpha.as_str(), beta.as_str()]),
        "the pages together must be the jobs upstream of the dataset, once each, got \
         {paged:?}"
    );
}

/// One group of jobs that wrote ONE dataset at ONE instant: the case it stands for, the
/// dataset they all wrote, the instant their events state, and the jobs.
struct SharedWrite {
    case: &'static str,
    dataset: &'static str,
    event_time: &'static str,
    jobs: Vec<(&'static str, &'static str)>,
}

#[tokio::test]
async fn a_dataset_several_jobs_wrote_at_one_instant_still_names_them_all() {
    let dz = Emulator::new();
    let domain = dz.available_domain("graph query one instant").await;

    // The rows differ along how many jobs wrote the one dataset at the one instant: a node
    // stands at ONE version per instant, so every event about that instant is a report about
    // the same version of it, and the relation still holds of every job that wrote.
    let writes = vec![
        SharedWrite {
            case: "two jobs writing one dataset at one instant",
            dataset: "shared/dst-two",
            event_time: "2026-10-11T12:13:14Z",
            jobs: vec![
                ("two-a", "e576f819-a2b3-44c5-8071-8293a4b5c6d7"),
                ("two-b", "f687091a-b3c4-45d6-9182-93a4b5c6d7e8"),
            ],
        },
        SharedWrite {
            case: "three jobs writing one dataset at one instant",
            dataset: "shared/dst-three",
            event_time: "2026-10-11T13:13:14Z",
            jobs: vec![
                ("three-a", "0798102b-c4d5-46e7-8293-a4b5c6d7e8f9"),
                ("three-b", "18a9213c-d5e6-47f8-93a4-b5c6d7e8f901"),
                ("three-c", "29ba324d-e6f7-4809-84b5-c6d7e8f90112"),
            ],
        },
    ];

    for SharedWrite {
        dataset,
        event_time,
        jobs,
        ..
    } in &writes
    {
        for (job, run) in jobs {
            post_event(
                &dz,
                &domain,
                &run_event(job, run, event_time, &[&format!("src/{job}")], &[dataset]),
            )
            .await;
        }
    }

    for SharedWrite {
        case,
        dataset,
        jobs,
        ..
    } in &writes
    {
        await_graph(&dz, &domain, dataset, "IN", Some(1), jobs.len()).await;
        let upstream = traverse(&dz, &domain, dataset, "IN", Some(1)).await;
        assert_eq!(
            reported_set(&upstream),
            sorted(
                &jobs
                    .iter()
                    .map(|(job, _)| job_identifier(job))
                    .collect::<Vec<String>>()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<&str>>()
            ),
            "case {case:?}: every job that wrote the dataset at that instant must be upstream \
             of it, got {:?}",
            upstream.body
        );

        // And the dataset still stands at ONE version at that instant, which is what a
        // `LineageNodeReference` names one version of a node by.
        let history = dz
            .call(
                "GET",
                &format!(
                    "/v2/domains/{domain}/lineage/nodes/{}/history",
                    urlencode(dataset)
                ),
                None,
            )
            .await;
        assert_eq!(
            history
                .body
                .get("nodes")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default(),
            1,
            "case {case:?}: the events state one instant, so the node stands at one version, \
             got {:?}",
            history.body
        );
    }
}

/// The id the graph store minted for the node `identifier` addresses, read off its history.
async fn node_id(dz: &Emulator, domain: &str, identifier: &str) -> String {
    let history = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{domain}/lineage/nodes/{}/history",
                urlencode(identifier)
            ),
            None,
        )
        .await;
    history
        .body
        .get("nodes")
        .and_then(Value::as_array)
        .and_then(|nodes| nodes.first())
        .map(|node| member(node, "id"))
        .unwrap_or_else(|| {
            panic!(
                "{identifier:?} must name a node of the graph, got {} {:?}",
                history.status, history.body
            )
        })
}

#[tokio::test]
async fn a_reached_entity_is_reported_as_the_graph_store_holds_it() {
    let dz = Emulator::new();
    let domain = chained_lineage(&dz, "graph query entities").await;
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), CHAIN_ENTITIES).await;

    let answered = traverse(&dz, &domain, MART_DATASET, "IN", Some(4)).await;
    let by_identifier: BTreeMap<String, Value> = nodes_of(&answered)
        .into_iter()
        .map(|node| (member(&node, "sourceIdentifier"), node))
        .collect();

    // One row per thing of the posted events an entity of this walk stands for: a dataset and
    // a job.
    for (case, identifier, type_name, name) in [
        (
            "the dataset the first job wrote",
            CURATED_DATASET.to_string(),
            DATASET_NODE_TYPE,
            "orders".to_string(),
        ),
        (
            "the job that wrote the mart",
            job_identifier(SECOND_JOB),
            JOB_NODE_TYPE,
            SECOND_JOB.to_string(),
        ),
    ] {
        let node = by_identifier.get(&identifier).unwrap_or_else(|| {
            panic!(
                "case {case:?}: {identifier:?} must be reached, got {:?}",
                answered.body
            )
        });
        assert_eq!(
            (
                member(node, "domainId"),
                member(node, "typeName"),
                member(node, "name"),
                member(node, "typeRevision"),
            ),
            (
                domain.clone(),
                type_name.to_string(),
                name,
                "1".to_string(),
            ),
            "case {case:?}: expected the entity the events built, got {node:?}"
        );
        assert!(
            node.get("id").and_then(Value::as_str).is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 36
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            }),
            "case {case:?}: the entity must report a LineageNodeId, got {node:?}"
        );
        for instant in ["createdAt", "updatedAt", "eventTimestamp"] {
            assert!(
                node.get(instant).is_some(),
                "case {case:?}: the entity must report its {instant}, got {node:?}"
            );
        }
    }

    // A run of one of those jobs is reported with its own type when the walk starts there,
    // which is the only way a run is reached: it is no step of the path between datasets.
    let from_run = traverse(
        &dz,
        &domain,
        &run_identifier(SECOND_JOB, SECOND_RUN),
        "OUT",
        Some(1),
    )
    .await;
    assert_eq!(
        reported_set(&from_run),
        sorted(&[MART_DATASET]),
        "a run must report what that execution wrote, got {:?}",
        from_run.body
    );
    assert!(
        !reported(&answered).contains(&run_identifier(SECOND_JOB, SECOND_RUN)),
        "a run must not be a step of the path between two datasets, got {:?}",
        answered.body
    );
    assert_ne!(
        JOB_RUN_NODE_TYPE, JOB_NODE_TYPE,
        "the fixture distinguishes a job from a run of it"
    );

    // The entity's `eventTimestamp` is the instant of the event that last named it: the
    // second event named the curated dataset as the one it read.
    assert_eq!(
        member(
            by_identifier
                .get(CURATED_DATASET)
                .expect("the curated dataset is reached"),
            "eventTimestamp"
        ),
        SECOND_EVENT_SECONDS,
        "the entity must stand at the instant of the event that last named it, got {:?}",
        answered.body
    );

    // The edges an entity reports are the graph store's own, which are per RUN: the ids the
    // curated dataset names upstream of itself are the run that wrote it, while the entity
    // the walk reports one hop further upstream is that run's JOB.
    let upstream_of_curated: Vec<String> = by_identifier
        .get(CURATED_DATASET)
        .and_then(|node| node.get("upstreamLineageNodeIds"))
        .and_then(Value::as_array)
        .map(|ids| {
            let mut ids: Vec<String> = ids
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            ids.sort();
            ids
        })
        .unwrap_or_default();
    let first_run_id = node_id(&dz, &domain, &run_identifier(FIRST_JOB, FIRST_RUN)).await;
    assert_eq!(
        upstream_of_curated,
        vec![first_run_id],
        "the entity must name as upstream the run that wrote it, got {:?}",
        answered.body
    );
    assert!(
        by_identifier.contains_key(&job_identifier(FIRST_JOB)),
        "the walk must reach that run's job one hop further upstream, got {:?}",
        answered.body
    );

    // And the id a query reports for an entity is the id that node's own history reports:
    // one node, read two ways.
    let history = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{domain}/lineage/nodes/{}/history",
                urlencode(CURATED_DATASET)
            ),
            None,
        )
        .await;
    let history_ids: Vec<String> = history
        .body
        .get("nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().map(|node| member(node, "id")).collect())
        .unwrap_or_default();
    let queried_id = member(
        by_identifier
            .get(CURATED_DATASET)
            .expect("the curated dataset is reached"),
        "id",
    );
    assert!(
        !history_ids.is_empty() && history_ids.iter().all(|id| *id == queried_id),
        "the entity a query reports must be the node its history reports: the query said \
         {queried_id:?}, the history said {history_ids:?}"
    );
}

#[tokio::test]
async fn a_query_pages_the_entities_it_reached() {
    let dz = Emulator::new();
    let domain = chained_lineage(&dz, "graph query paging").await;
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), CHAIN_ENTITIES).await;

    // One row per page size: the whole chain taken one, two and fifty at a time, and one hop
    // of it, which fits in any page. The pages together must be the entities the traversal
    // reached, once each, in the order it reached them.
    for (case, hops, page_size, reached) in [
        ("one entity per page", 4, 1, CHAIN_ENTITIES),
        ("two of the chain per page", 4, 2, CHAIN_ENTITIES),
        ("three of the chain per page", 4, 3, CHAIN_ENTITIES),
        ("more per page than the walk reached", 4, 50, CHAIN_ENTITIES),
        ("a single entity, and a page that holds more", 1, 50, 1),
    ] {
        let whole = traverse(&dz, &domain, MART_DATASET, "IN", Some(hops)).await;
        let expected = reported(&whole);
        assert_eq!(
            expected.len(),
            reached,
            "case {case:?}: the fixture must reach {reached} entities, got {:?}",
            whole.body
        );

        let mut paged: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..=reached {
            let params = match token.as_deref() {
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
                None => format!("?maxResults={page_size}"),
            };
            let page = query(
                &dz,
                &domain,
                json!({ "match": match_clauses(MART_DATASET, "IN", Some(hops), None) }),
                &params,
            )
            .await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: paging a query must be served, got {} {:?}",
                page.status, page.body
            );
            let on_this_page = reported(&page);
            assert!(
                on_this_page.len() <= page_size,
                "case {case:?}: maxResults={page_size} must answer at most that many \
                 entities, got {on_this_page:?}"
            );
            paged.extend(on_this_page);
            match page.body.get("nextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            paged, expected,
            "case {case:?}: the pages together must be the entities the walk reached, once \
             each and in order, got {paged:?}"
        );
    }
}

#[tokio::test]
async fn filters_keep_the_reached_entities_that_satisfy_them() {
    let dz = Emulator::new();
    let domain = chained_lineage(&dz, "graph query filters").await;
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), CHAIN_ENTITIES).await;

    let first_job = job_identifier(FIRST_JOB);
    let second_job = job_identifier(SECOND_JOB);
    let (job_one, job_two) = (first_job.as_str(), second_job.as_str());

    // One row per kind of clause and per attribute it addresses: the attributes an entity is
    // reported with (`LineageNodeItem`, smithy_query shape="LineageNodeItem") are what a
    // filter may name, and one no entity carries a value for keeps nothing.
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "the type of entity, with no operator at all",
            json!({ "filter": { "attribute": "typeName", "value": JOB_NODE_TYPE } }),
            sorted(&[job_one, job_two]),
        ),
        (
            "the type of entity, by equality",
            json!({ "filter": {
                "attribute": "typeName",
                "value": DATASET_NODE_TYPE,
                "operator": "EQ",
            } }),
            sorted(&[RAW_DATASET, CURATED_DATASET]),
        ),
        (
            "either of two names",
            json!({ "or": [
                { "filter": { "attribute": "name", "value": FIRST_JOB } },
                { "filter": { "attribute": "name", "value": SECOND_JOB } },
            ] }),
            sorted(&[job_one, job_two]),
        ),
        (
            "one named job of all the entities",
            json!({ "and": [
                { "filter": { "attribute": "typeName", "value": JOB_NODE_TYPE } },
                { "filter": { "attribute": "name", "value": FIRST_JOB } },
            ] }),
            sorted(&[job_one]),
        ),
        (
            "a word of the identifier, by text search",
            json!({ "filter": {
                "attribute": "sourceIdentifier",
                "value": "orders",
                "operator": "TEXT_SEARCH",
            } }),
            sorted(&[RAW_DATASET, CURATED_DATASET]),
        ),
        (
            "every entity the second event named",
            json!({ "filter": {
                "attribute": "eventTimestamp",
                "intValue": SECOND_EVENT_MILLIS,
                "operator": "GE",
            } }),
            sorted(&[CURATED_DATASET, job_two]),
        ),
        (
            "an attribute no entity of the graph carries",
            json!({ "filter": { "attribute": "owningProjectId", "value": "anything" } }),
            Vec::new(),
        ),
    ];

    for (case, filters, kept) in cases {
        let answered = query(
            &dz,
            &domain,
            json!({ "match": match_clauses(MART_DATASET, "IN", Some(5), Some(filters)) }),
            "",
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a filtered query must be served, got {} {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            reported_set(&answered),
            kept,
            "case {case:?}: expected only the reached entities the clause keeps, got {:?}",
            answered.body
        );
    }
}

#[tokio::test]
async fn a_query_this_service_cannot_answer_is_refused() {
    let dz = Emulator::new();
    let domain = chained_lineage(&dz, "graph query refusals").await;
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), CHAIN_ENTITIES).await;

    // A token this service DID issue is resumed from, so the rows below are about the tokens
    // it did not issue.
    let first_page = query(
        &dz,
        &domain,
        json!({ "match": match_clauses(MART_DATASET, "IN", Some(5), None) }),
        "?maxResults=1",
    )
    .await;
    let issued = first_page
        .body
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "a page that left entities over must issue a token, got {:?}",
                first_page.body
            )
        });
    let resumed = query(
        &dz,
        &domain,
        json!({ "match": match_clauses(MART_DATASET, "IN", Some(5), None) }),
        &format!("?maxResults=1&nextToken={issued}"),
    )
    .await;
    assert_eq!(
        resumed.status, 200,
        "a token this service issued must be resumed from, got {} {:?}",
        resumed.status, resumed.body
    );

    // One row per way a request can ask something this service cannot answer: a member
    // outside the model's enum member set, a hop count outside the range the model declares,
    // a match that states no traversal, a filter operator no member names, and a pagination
    // token this service never issued — whose refusal is the one sentence every paginated
    // operation of this service answers.
    let cases: Vec<(&str, Value, String, Option<&str>)> = vec![
        (
            "a nextToken this service never issued",
            json!({ "match": match_clauses(MART_DATASET, "IN", Some(1), None) }),
            "?nextToken=notatoken".to_string(),
            Some(MALFORMED_PAGINATION_TOKEN),
        ),
        (
            "a nextToken that reads back as no position in an answer",
            json!({ "match": match_clauses(MART_DATASET, "IN", Some(1), None) }),
            // This codec reads the token back, and what it says is no entity of any page.
            "?nextToken=6e6f7065".to_string(),
            Some(MALFORMED_PAGINATION_TOKEN),
        ),
        (
            "an entityType no GraphEntityType member names",
            json!({ "match": [
                { "entityPattern": { "entityType": "ASSET", "identifier": MART_DATASET } },
                { "relationPattern": { "relationType": "LINEAGE", "relationDirection": "IN" } },
            ] }),
            String::new(),
            None,
        ),
        (
            "a relationType no RelationType member names",
            json!({ "match": [
                { "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": MART_DATASET } },
                { "relationPattern": { "relationType": "OWNERSHIP", "relationDirection": "IN" } },
            ] }),
            String::new(),
            None,
        ),
        (
            "a relationDirection no RelationDirection member names",
            json!({ "match": match_clauses(MART_DATASET, "UPSTREAM", Some(1), None) }),
            String::new(),
            None,
        ),
        (
            "a hop count below the range the model declares",
            json!({ "match": match_clauses(MART_DATASET, "IN", Some(0), None) }),
            String::new(),
            None,
        ),
        (
            "a hop count above the range the model declares",
            json!({ "match": match_clauses(MART_DATASET, "IN", Some(6), None) }),
            String::new(),
            None,
        ),
        (
            "a match that states two entities and no relation",
            json!({ "match": [
                { "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": MART_DATASET } },
                { "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": RAW_DATASET } },
            ] }),
            String::new(),
            None,
        ),
        (
            "a match that states two relations and no entity",
            json!({ "match": [
                { "relationPattern": { "relationType": "LINEAGE", "relationDirection": "IN" } },
                { "relationPattern": { "relationType": "LINEAGE", "relationDirection": "OUT" } },
            ] }),
            String::new(),
            None,
        ),
        (
            "a match that states one clause alone",
            json!({ "match": [
                { "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": MART_DATASET } },
            ] }),
            String::new(),
            None,
        ),
        (
            "a filter operator no FilterOperator member names",
            json!({ "match": match_clauses(
                MART_DATASET,
                "IN",
                Some(1),
                Some(json!({ "filter": {
                    "attribute": "name",
                    "value": FIRST_JOB,
                    "operator": "LIKE",
                } })),
            ) }),
            String::new(),
            None,
        ),
    ];

    for (case, body, params, message) in cases {
        let refused = query(&dz, &domain, body, &params).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        if let Some(message) = message {
            assert_eq!(
                refused.s("message"),
                message,
                "case {case:?}: expected the service's own wording, got {:?}",
                refused.body
            );
        }
    }

    // A domain this account does not hold is denied before any entity is looked up.
    let denied = query(
        &dz,
        "dzd_notadomainatall",
        json!({ "match": match_clauses(MART_DATASET, "IN", Some(1), None) }),
        "",
    )
    .await;
    assert_eq!(
        (denied.status, denied.error_code.as_str()),
        (403, "AccessDeniedException"),
        "a query asked outside a served domain must be denied, got {} {:?}",
        denied.status,
        denied.body
    );
}

#[tokio::test]
async fn a_query_reaches_only_the_graph_of_the_domain_it_is_asked_in() {
    let dz = Emulator::new();
    let domain = chained_lineage(&dz, "graph query scope").await;
    let other = dz.available_domain("graph query scope elsewhere").await;
    // The graph of the first domain is built before the misses are asserted, so a miss in the
    // other domain is a miss of THAT domain rather than a graph nothing has built yet.
    await_graph(&dz, &domain, MART_DATASET, "IN", Some(5), CHAIN_ENTITIES).await;

    // The same identifiers, asked for in a domain whose events never named them: a graph
    // query reads the graph of ONE domain, so it reaches nothing there.
    for (case, root, direction) in [
        ("a dataset named in another domain", MART_DATASET, "IN"),
        ("the first dataset of that chain", RAW_DATASET, "OUT"),
    ] {
        let answered = traverse(&dz, &other, root, direction, Some(5)).await;
        assert_eq!(
            (answered.status, items_of(&answered).len()),
            (200, 0),
            "case {case:?}: a query must reach nothing of another domain's graph, got {} {:?}",
            answered.status,
            answered.body
        );
    }
}
