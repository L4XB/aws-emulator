// SPDX-License-Identifier: CC0-1.0

//! How `ListChangeSets` reports an agent context's stored change sets.
//!
//! The rule, from the operation's own doc: "Lists an agent context's change sets that
//! have the specified `status`, newest first. Each item is a summary of the change
//! set, without its operations." So the listing projects the SAME stored records
//! every `GetChangeSet` reads, keeping only the change sets of the agent context the
//! request addresses that every filter it carries admits — the required `status`, the
//! `accessControl` value when one is given ("If you omit it, every change set in the
//! status is listed"), and the activity `generatedBy` names ("If you omit it, change
//! sets from every activity are listed … A change set without a `generatedBy` …
//! matches no value") — newest first, `maxResults` an upper bound on a page and a
//! `nextToken` resuming where the previous page stopped.
//!
//! The rows differ along what the rule generalises over: the status a change set
//! stands in, its access control, the activity that wrote it (an absent one
//! included), the stored count, the page size, the identifier form naming the agent
//! context, and the form of a token the listing never issued.
//!
//! A status other than the two the lifecycle walks is a precondition no sequence of
//! calls reaches, so those rows are seeded into the store through the same accessor
//! the handlers read; the first case drives the whole import end to end instead.

use std::collections::BTreeSet;
use std::time::{Duration, Instant, SystemTime};

use service_common::page_tokens::AUTHENTICATOR_BYTES;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    ChangeSetSummary, CreateAgentContextInput, CreateAgentContextOutput, GetChangeSetInput,
    GetChangeSetOutput, GetTaskInput, GetTaskOutput, ImportDataDictionaryTaskConfiguration,
    InputDocument, ListChangeSetsInput, ListChangeSetsOutput, StartTaskInput, StartTaskOutput,
    TaskInputConfiguration, TaskOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    GET_CHANGE_SET_INPUT_SCHEMA, GET_TASK_INPUT_SCHEMA, LIST_CHANGE_SETS_INPUT_SCHEMA,
    START_TASK_INPUT_SCHEMA,
};

use crate::context_wire::{
    expected_agent_context_arn, mapping, seconds, Wire, AGENT_CONTEXT_DOES_NOT_EXIST,
};

/// How long a poll loop keeps looking before it calls a transition lost. Far above
/// the spans the service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a loop waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The statuses `TaskStatus` calls final.
const TERMINAL_TASK_STATUSES: &[&str] = &["COMPLETED", "FAILED", "CANCELLED"];

/// Every value `ChangeSetStatus` admits, which are also the values the required
/// `status` filter takes.
///
/// Source: `smithy_query(query="shape", shape="ChangeSetStatus")` — `values: [DRAFT,
/// PENDING, AUTHORIZED, SUPPRESSED, PUBLISHED, FAILED]`.
const STATUSES: &[&str] = &[
    "DRAFT",
    "PENDING",
    "AUTHORIZED",
    "SUPPRESSED",
    "PUBLISHED",
    "FAILED",
];

/// Every value `AccessControl` admits.
///
/// Source: `smithy_query(query="shape", shape="AccessControl")` — `values:
/// [ACL_RESTRICTED, NO_ACL]`.
const ACL_RESTRICTED: &str = "ACL_RESTRICTED";
const NO_ACL: &str = "NO_ACL";

/// Every value `Activity` admits, which is what `generatedBy` filters on.
///
/// Source: `smithy_query(query="shape", shape="Activity")` — `values:
/// [DATA_SOURCE_EXTRACTION, DATA_SOURCE_INGESTION, ENTITY_RESOLUTION,
/// ONTOLOGY_GROUNDING, TRACE_ANALYSIS, IMPORT_DATA_DICTIONARY_TASK,
/// IMPORT_VERIFIED_QUERIES_TASK, IMPORT_ONTOLOGY_TASK, DIRECT_MODIFICATION]`.
const ACTIVITIES: &[&str] = &[
    "DATA_SOURCE_EXTRACTION",
    "DATA_SOURCE_INGESTION",
    "ENTITY_RESOLUTION",
    "ONTOLOGY_GROUNDING",
    "TRACE_ANALYSIS",
    "IMPORT_DATA_DICTIONARY_TASK",
    "IMPORT_VERIFIED_QUERIES_TASK",
    "IMPORT_ONTOLOGY_TASK",
    "DIRECT_MODIFICATION",
];

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent
/// context of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// One seeded change set: the three members the filters read.
#[derive(Clone, Copy)]
struct Seeded {
    status: &'static str,
    access_control: &'static str,
    generated_by: Option<&'static str>,
}

/// The seeded collection: every status, both access controls, and an activity from
/// each corner of `Activity` — plus the change set that carries NONE, which the
/// `generatedBy` filter must never report.
fn seeded() -> Vec<Seeded> {
    vec![
        Seeded {
            status: "PUBLISHED",
            access_control: NO_ACL,
            generated_by: Some("IMPORT_DATA_DICTIONARY_TASK"),
        },
        Seeded {
            status: "PUBLISHED",
            access_control: ACL_RESTRICTED,
            generated_by: Some("DATA_SOURCE_INGESTION"),
        },
        Seeded {
            status: "PUBLISHED",
            access_control: NO_ACL,
            generated_by: None,
        },
        Seeded {
            status: "DRAFT",
            access_control: NO_ACL,
            generated_by: Some("DIRECT_MODIFICATION"),
        },
        Seeded {
            status: "PENDING",
            access_control: ACL_RESTRICTED,
            generated_by: Some("ENTITY_RESOLUTION"),
        },
        Seeded {
            status: "AUTHORIZED",
            access_control: NO_ACL,
            generated_by: Some("IMPORT_ONTOLOGY_TASK"),
        },
        Seeded {
            status: "SUPPRESSED",
            access_control: ACL_RESTRICTED,
            generated_by: Some("ONTOLOGY_GROUNDING"),
        },
        Seeded {
            status: "FAILED",
            access_control: NO_ACL,
            generated_by: Some("TRACE_ANALYSIS"),
        },
        Seeded {
            status: "FAILED",
            access_control: ACL_RESTRICTED,
            generated_by: Some("DATA_SOURCE_EXTRACTION"),
        },
        Seeded {
            status: "AUTHORIZED",
            access_control: ACL_RESTRICTED,
            generated_by: Some("IMPORT_VERIFIED_QUERIES_TASK"),
        },
    ]
}

/// An agent context this account holds, created over the wire. The listing addresses
/// the agent context rather than waiting on it, so no case here needs it ACTIVE.
async fn agent_context(wire: &Wire, case: &str, name: &str) -> String {
    let connection = wire.create_connection(case, &format!("{name}-source")).await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some(name.to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    created.id
}

/// The same agent context, polled until its creation has settled: the state a task
/// has to find to run.
async fn active_agent_context(wire: &Wire, case: &str, name: &str) -> String {
    let id = agent_context(wire, case, name).await;
    let started = Instant::now();
    while started.elapsed() < DEADLINE {
        if wire.get_agent_context(case, &id).await.status == "ACTIVE" {
            return id;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    panic!("case {case:?}: the agent context never reached ACTIVE");
}

/// Write one change set straight into the store, through the SAME accessor the
/// handlers read: a change set standing in a status the lifecycle this emulator
/// records never passes through is a precondition no call can reach.
///
/// `age` orders the seeded records in the collection, so a listing's "newest first"
/// is asserted against a known order.
fn seed(wire: &Wire, agent_context_id: &str, spec: Seeded, age: u64) -> String {
    let state = wire.store();
    let mut store = state.lock();
    let id = store.mint_change_set_id();
    let seq = store.next_seq();
    let created_at = SystemTime::now() - Duration::from_secs(age);
    store.change_sets.insert(
        id.clone(),
        context::state::StoredChangeSet {
            id: id.clone(),
            agent_context_id: agent_context_id.to_string(),
            status: spec.status.to_string(),
            access_control: spec.access_control.to_string(),
            generated_by: spec.generated_by.map(str::to_string),
            // A seeded record stands for a change set no connection produced, which is
            // what `GetChangeSet`'s `connectionArn` is absent for.
            connection_arn: None,
            version: 1,
            // A seeded record stands for a change set's METADATA, which is all a
            // listing reports: "Each item is a summary of the change set, without
            // its operations."
            operations: Vec::new(),
            created_at,
            updated_at: created_at,
            // Nothing is owed on these records, so a read reports the status seeded
            // rather than materialising an application.
            applies_at: None,
            seq,
        },
    );
    id
}

/// One `ListChangeSets` page, which must be served.
async fn list(wire: &Wire, case: &str, input: &ListChangeSetsInput) -> ListChangeSetsOutput {
    wire.served(case, "ListChangeSets", LIST_CHANGE_SETS_INPUT_SCHEMA, input, 200)
        .await
}

/// A request for one status of one agent context, filtering on nothing else.
fn in_status(agent_context_id: &str, status: &str) -> ListChangeSetsInput {
    ListChangeSetsInput {
        agent_context_id: agent_context_id.to_string(),
        status: status.to_string(),
        ..Default::default()
    }
}

/// The ids one page reports, in the order it reported them.
fn listed(page: &ListChangeSetsOutput) -> Vec<String> {
    page.items.iter().map(|item| item.id.clone()).collect()
}

/// The ids the whole listing reports under `input`, walked page by page.
async fn walked(wire: &Wire, case: &str, input: &ListChangeSetsInput) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token = None;
    // A bound on the loop so a token that failed to advance cannot spin: every page
    // of a non-empty listing carries at least one entry.
    for _ in 0..=64 {
        let page = list(
            wire,
            case,
            &ListChangeSetsInput {
                next_token: token,
                ..input.clone()
            },
        )
        .await;
        seen.extend(listed(&page));
        token = page.next_token;
        if token.is_none() {
            return seen;
        }
    }
    panic!("case {case:?}: the walk never ran out of pages");
}

/// `GetChangeSet` on one change set, which must be served.
async fn get_change_set(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> GetChangeSetOutput {
    wire.served(
        case,
        "GetChangeSet",
        GET_CHANGE_SET_INPUT_SCHEMA,
        &GetChangeSetInput {
            agent_context_id: agent_context_id.to_string(),
            change_set_id: change_set_id.to_string(),
        },
        200,
    )
    .await
}

/// Read the task until its stored status is one `TaskStatus` calls final, or the
/// deadline passes. Returns the last read.
async fn poll_until_terminal(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    task_id: &str,
) -> GetTaskOutput {
    let started = Instant::now();
    loop {
        let read: GetTaskOutput = wire
            .served(
                case,
                "GetTask",
                GET_TASK_INPUT_SCHEMA,
                &GetTaskInput {
                    agent_context_id: agent_context_id.to_string(),
                    task_id: task_id.to_string(),
                },
                200,
            )
            .await;
        if TERMINAL_TASK_STATUSES.contains(&read.status.as_str()) || started.elapsed() >= DEADLINE {
            return read;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// An agent context that holds no change set lists none, and offers no further page.
#[tokio::test]
async fn an_agent_context_with_no_change_set_lists_none() {
    let wire = Wire::new();
    let case = "an agent context that has imported nothing";
    let id = agent_context(&wire, case, "empty-context").await;

    for status in STATUSES {
        let case = format!("{case}, status {status}");
        let page = list(&wire, &case, &in_status(&id, status)).await;
        assert_eq!(
            (page.items.len(), page.next_token.clone()),
            (0, None),
            "case {case:?}: expected the required items member present and empty with no \
             further page, got {:?}",
            page.items
        );
    }
}

/// The change sets an import really wrote are the ones the listing reports, under the
/// status they stand in — and each item is the summary of the record `GetChangeSet`
/// reads, without the change set's operations.
#[tokio::test]
async fn an_import_is_listed_under_the_status_its_change_sets_stand_in() {
    let wire = Wire::new();
    let case = "a data dictionary of three documents";
    let agent_context_id = active_agent_context(&wire, case, "import-context").await;

    let started: StartTaskOutput = wire
        .served(
            case,
            "StartTask",
            START_TASK_INPUT_SCHEMA,
            &StartTaskInput {
                agent_context_id: agent_context_id.clone(),
                client_token: None,
                description: None,
                input_configuration: TaskInputConfiguration::importDataDictionary(
                    ImportDataDictionaryTaskConfiguration {
                        documents: vec![
                            document("entities.csv", "CSV", "id,name\n1,orders\n"),
                            document("glossary.md", "MARKDOWN", "# Orders\n"),
                            document("queries.sql", "SQL", "select 1;\n"),
                        ],
                    },
                ),
                access_control_config: None,
            },
            200,
        )
        .await;

    let finished = poll_until_terminal(&wire, case, &agent_context_id, &started.id).await;
    assert_eq!(
        finished.status, "COMPLETED",
        "case {case:?}: the import must finish, got {:?} ({:?})",
        finished.status, finished.status_message
    );
    let written: BTreeSet<String> = finished
        .outputs
        .unwrap_or_else(|| panic!("case {case:?}: a finished task reports its outputs"))
        .into_iter()
        .map(|output| match output {
            TaskOutput::changeSet(reference) => reference.change_set_id,
        })
        .collect();
    assert_eq!(
        written.len(),
        3,
        "case {case:?}: one change set per imported document, got {written:?}"
    );

    // The change sets a finished import wrote have been applied, so they are listed
    // under that status and under no other.
    for status in STATUSES {
        let case = format!("{case}, status {status}");
        let actual: BTreeSet<String> = walked(&wire, &case, &in_status(&agent_context_id, status))
            .await
            .into_iter()
            .collect();
        let expected = if *status == "PUBLISHED" {
            written.clone()
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the listing to report {expected:?}, got {actual:?}"
        );
    }

    // Each listed item reports the stored record a read of that change set reports.
    let page = list(
        &wire,
        case,
        &in_status(&agent_context_id, "PUBLISHED"),
    )
    .await;
    for item in &page.items {
        let read = get_change_set(&wire, case, &agent_context_id, &item.id).await;
        assert_eq!(
            summary_members(item),
            (
                read.id.clone(),
                read.agent_context_id.clone(),
                read.status.clone(),
                read.access_control.clone(),
                read.generated_by.clone(),
            ),
            "case {case:?}: expected the summary to report the stored change set {read:?}, \
             got {item:?}"
        );
        assert_eq!(
            (seconds(item.created_at), seconds(item.updated_at)),
            (seconds(read.created_at), seconds(read.updated_at)),
            "case {case:?}: expected the stored timestamps, got ({:?}, {:?})",
            seconds(item.created_at),
            seconds(item.updated_at)
        );
        assert_eq!(
            item.generated_by.as_deref(),
            Some("IMPORT_DATA_DICTIONARY_TASK"),
            "case {case:?}: expected the activity the import wrote under, got {:?}",
            item.generated_by
        );
    }
}

/// Every filter the request carries keeps only the change sets it admits: the
/// required `status`, the `accessControl` value when one is given, and the activity
/// `generatedBy` names — a change set carrying no activity matching no value of it.
#[tokio::test]
async fn the_filters_keep_only_the_change_sets_they_admit() {
    let wire = Wire::new();
    let case = "the seeded collection";
    let agent_context_id = agent_context(&wire, case, "filtered-context").await;

    let specs = seeded();
    let ids: Vec<String> = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            seed(
                &wire,
                &agent_context_id,
                *spec,
                u64::try_from(specs.len() - index).unwrap_or(1),
            )
        })
        .collect();

    // Every combination of the three filters, over every value each admits plus the
    // absent one: what the request asks for is what the listing must report.
    for status in STATUSES {
        for access_control in [None, Some(ACL_RESTRICTED), Some(NO_ACL)] {
            for generated_by in std::iter::once(None).chain(ACTIVITIES.iter().map(|a| Some(*a))) {
                let case =
                    format!("status {status}, accessControl {access_control:?}, generatedBy {generated_by:?}");
                let expected: BTreeSet<String> = specs
                    .iter()
                    .zip(&ids)
                    .filter(|(spec, _)| spec.status == *status)
                    .filter(|(spec, _)| {
                        access_control.is_none_or(|wanted| spec.access_control == wanted)
                    })
                    .filter(|(spec, _)| {
                        generated_by.is_none_or(|wanted| spec.generated_by == Some(wanted))
                    })
                    .map(|(_, id)| id.clone())
                    .collect();
                let actual: BTreeSet<String> = walked(
                    &wire,
                    &case,
                    &ListChangeSetsInput {
                        access_control: access_control.map(str::to_string),
                        generated_by: generated_by.map(str::to_string),
                        // A page size below the largest expected count, so each
                        // filter is proven over a walk rather than over one page.
                        max_results: Some(1),
                        ..in_status(&agent_context_id, status)
                    },
                )
                .await
                .into_iter()
                .collect();
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected the listing to report {expected:?}, got {actual:?}"
                );
            }
        }
    }
}

/// The listing is ordered newest first, `maxResults` bounds a page, and a `nextToken`
/// resumes the walk where the previous page stopped.
#[tokio::test]
async fn every_page_size_walks_the_collection_newest_first_exactly_once() {
    let wire = Wire::new();
    let case = "five stored change sets";
    let agent_context_id = agent_context(&wire, case, "paged-context").await;

    let spec = Seeded {
        status: "PUBLISHED",
        access_control: NO_ACL,
        generated_by: Some("DATA_SOURCE_INGESTION"),
    };
    // Seeded oldest first, so the expected order is the reverse of the ids written.
    let stored: Vec<String> = (0..5)
        .map(|index| seed(&wire, &agent_context_id, spec, 10 - index))
        .collect();
    let newest_first: Vec<String> = stored.iter().rev().cloned().collect();

    // The two published bounds of `maxResults`' `@range(min: 1, max: 100)`, one value
    // inside it, and the documented default.
    //
    // Source: `smithy_query(query="operation", operation="ListChangeSets")` — input
    // member `maxResults`, `range {min: 1, max: 100}`.
    for page_size in [Some(1), Some(2), Some(100), None] {
        let case = format!("{case}, maxResults {page_size:?}");
        let mut token = None;
        let mut seen = Vec::new();
        for _ in 0..=stored.len() {
            let page = list(
                &wire,
                &case,
                &ListChangeSetsInput {
                    max_results: page_size,
                    next_token: token.clone(),
                    ..in_status(&agent_context_id, "PUBLISHED")
                },
            )
            .await;
            if let Some(limit) = page_size {
                assert!(
                    i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= limit,
                    "case {case:?}: a page holds at most maxResults entries, got {}",
                    page.items.len()
                );
            }
            seen.extend(listed(&page));
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            token, None,
            "case {case:?}: expected the walk to end with no further token"
        );
        assert_eq!(
            seen, newest_first,
            "case {case:?}: expected every stored change set once, newest first"
        );
    }
}

/// A change set is listed under the agent context that owns it, so one agent
/// context's listing never reports another's, and an agent context this account does
/// not hold is the modelled 404.
#[tokio::test]
async fn a_listing_reports_only_the_addressed_agent_contexts_change_sets() {
    let wire = Wire::new();
    let spec = Seeded {
        status: "PUBLISHED",
        access_control: NO_ACL,
        generated_by: Some("DIRECT_MODIFICATION"),
    };
    let one = agent_context(&wire, "one agent context", "one-context").await;
    let other = agent_context(&wire, "another agent context", "other-context").await;
    let in_one = seed(&wire, &one, spec, 2);
    let in_other = seed(&wire, &other, spec, 1);

    for (case, identifier, expected) in [
        ("the agent context by its id", one.clone(), in_one.clone()),
        (
            "the agent context by its ARN",
            expected_agent_context_arn(&one),
            in_one.clone(),
        ),
        (
            "the other agent context",
            other.clone(),
            in_other.clone(),
        ),
    ] {
        let actual = walked(&wire, case, &in_status(&identifier, "PUBLISHED")).await;
        assert_eq!(
            actual,
            vec![expected.clone()],
            "case {case:?}: expected only {expected:?}, got {actual:?}"
        );
    }

    let case = "an agent context this account does not hold";
    let (status, code, message) = wire
        .refused(
            case,
            "ListChangeSets",
            LIST_CHANGE_SETS_INPUT_SCHEMA,
            &in_status(ABSENT_AGENT_CONTEXT, "PUBLISHED"),
        )
        .await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            404,
            "ResourceNotFoundException",
            AGENT_CONTEXT_DOES_NOT_EXIST
        ),
        "case {case:?}: expected the modelled 404, got ({status}, {code:?}, {message:?})"
    );
}

/// A `nextToken` this listing did not mint names no position to resume from, and is
/// refused rather than served as a first page — including a token another listing of
/// the same store really issued.
#[tokio::test]
async fn a_token_this_listing_did_not_mint_is_refused() {
    let wire = Wire::new();
    let case = "a stored collection";
    let agent_context_id = agent_context(&wire, case, "token-context").await;
    let spec = Seeded {
        status: "PUBLISHED",
        access_control: NO_ACL,
        generated_by: Some("DIRECT_MODIFICATION"),
    };
    // Something IS stored, so a token that was honoured would be served a page: the
    // refusal cannot be mistaken for an empty collection.
    for age in 1..=2 {
        seed(&wire, &agent_context_id, spec, age);
    }

    // A value with exactly the SHAPE of a minted token, carrying a cursor this
    // listing really issues behind an authenticator the caller made up.
    let shaped = |authenticator: u8, cursor: &str| {
        let mut bytes = vec![authenticator; AUTHENTICATOR_BYTES];
        bytes.extend_from_slice(cursor.as_bytes());
        ::aws_smithy_types::base64::encode(bytes)
    };
    // The token the AGENT CONTEXT listing of this same store minted: authentic, but a
    // position in another collection. That listing needs more than one record to
    // offer a further page, so a second agent context is created for it.
    agent_context(&wire, case, "token-context-two").await;
    let foreign = wire
        .list_agent_contexts("another collection's token", Some(1), None)
        .await
        .next_token
        .unwrap_or_else(|| panic!("the agent context listing must offer a further page"));

    for (case, token) in [
        ("not a token at all", "next-page".to_string()),
        ("the longest token", "a".repeat(4096)),
        (
            "base64 too short to carry an authenticator",
            ::aws_smithy_types::base64::encode([0_u8; 8]),
        ),
        (
            "a minted token's shape over a real cursor",
            shaped(0, "change-sets:0:1"),
        ),
        ("another collection's token", foreign),
    ] {
        let (status, code, message) = wire
            .refused(
                case,
                "ListChangeSets",
                LIST_CHANGE_SETS_INPUT_SCHEMA,
                &ListChangeSetsInput {
                    next_token: Some(token.clone()),
                    ..in_status(&agent_context_id, "PUBLISHED")
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                "The nextToken value is not a pagination cursor this operation issued."
            ),
            "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
        );
    }

    // And the token this listing DID mint resumes the walk, so the rule above refuses
    // the forged values rather than every value.
    let case = "the minted token";
    let first = list(
        &wire,
        case,
        &ListChangeSetsInput {
            max_results: Some(1),
            ..in_status(&agent_context_id, "PUBLISHED")
        },
    )
    .await;
    let minted = first
        .next_token
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a further page must be offered"));
    let second = list(
        &wire,
        case,
        &ListChangeSetsInput {
            max_results: Some(1),
            next_token: Some(minted),
            ..in_status(&agent_context_id, "PUBLISHED")
        },
    )
    .await;
    assert_eq!(
        second.items.len(),
        1,
        "case {case:?}: expected the minted token to resume the walk, got {:?}",
        second.items
    );
    assert_ne!(
        listed(&second),
        listed(&first),
        "case {case:?}: expected the second page to resume rather than restart"
    );
}

/// The members a summary and a read of the same change set must agree on.
fn summary_members(
    item: &ChangeSetSummary,
) -> (String, String, String, Option<String>, Option<String>) {
    (
        item.id.clone(),
        item.agent_context_id.clone(),
        item.status.clone(),
        item.access_control.clone(),
        item.generated_by.clone(),
    )
}

/// One input document carrying `content`.
fn document(name: &str, content_type: &str, content: &str) -> InputDocument {
    InputDocument {
        name: name.to_string(),
        content_type: content_type.to_string(),
        content: content.as_bytes().to_vec(),
    }
}
