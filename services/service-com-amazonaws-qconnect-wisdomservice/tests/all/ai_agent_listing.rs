// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListAIAgents`, driven over HTTP through the same router the
//! production emulator mounts.
//!
//! RULE: the listing reports the WORKING COPY of the AI agents the assistant the route names
//! holds — "Lists AI Agents" (`smithy_query(query="doc",shape="ListAIAgents")`) — each as the
//! modelled `AIAgentSummary` rendered from the stored record, so a summary reports what a read
//! of the agent it summarises reports. The collection holds both origins, the service's own
//! default agents and the ones a caller created: "SYSTEM for a default AI Agent created by Q
//! in Connect or CUSTOMER for an AI Agent created by calling AI Agent creation APIs"
//! (`smithy_query(query="operation",operation="ListAIAgents")`, member `origin`), and a page
//! reports ONE of those origins — the one the request names, or, when the request names none,
//! the agents the CALLER created. The page is bounded by `maxResults` and continued by the
//! `nextToken` the previous page handed back, so every agent of the selection is reported
//! exactly once across the pages; an assistant this account does not hold is not found rather
//! than an empty page, and a continuation token this listing cannot resume names no position
//! and is refused.
//!
//! The rows differ along what the rule generalises over: every `AIAgentType` the model
//! declares and so every configuration union member an agent can carry, how many agents the
//! assistant holds (none a caller created, one, three, every type at once), the page size (one
//! at a time, two at a time, the whole selection, a page larger than it), which value of the
//! modelled `Origin` selects the page (neither, each one), which assistant is addressed — a
//! second one holding agents of its own is what shows the listing is scoped to the parent the
//! route names — and the FORM of a token the listing cannot resume.
//!
//! Every assertion goes over the wire — only the HTTP status, the `x-amzn-errortype` header
//! and the JSON body are inspected — so a response that is not computed from persisted state
//! cannot pass.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::ai_agent::{configured_id, full_configuration, QUALIFIER_LATEST, TYPE_CONFIGURATIONS};
use super::body_schema_refusal::{call, router, ID, VALIDATION};

/// The `AIAgentType` the head-of-page rows are stated against and the `AIAgentConfiguration`
/// union member it is configured through — the pair [`TYPE_CONFIGURATIONS`] holds for it.
const AGENT_TYPE_MANUAL_SEARCH: &str = TYPE_CONFIGURATIONS[0].0;
const MANUAL_SEARCH_CONFIGURATION: &str = TYPE_CONFIGURATIONS[0].1;

/// The `Status` an AI agent this service holds reports
/// (`smithy_query(query="shape",shape="Status")`).
const STATUS_ACTIVE: &str = "ACTIVE";

/// The modelled error an assistant this account does not hold answers with
/// (`smithy_query(query="operation",operation="ListAIAgents")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The fixed sentence this endpoint refuses an unusable request parameter with, and the one it
/// answers an assistant it does not hold with. Written out here rather than imported from the
/// implementation, so the assertions pin the answer a client sees.
const MESSAGE_INVALID_PARAMETER: &str = "Invalid parameter";
const MESSAGE_ASSISTANT_NOT_FOUND: &str = "Assistant does not exist.";

/// Both values the modelled `Origin` declares
/// (`smithy_query(query="shape",shape="Origin")`): what the service provisioned with the
/// assistant, and what a caller created.
const ORIGIN_SYSTEM: &str = "SYSTEM";
const ORIGIN_CUSTOMER: &str = "CUSTOMER";

/// Both values the modelled `VisibilityStatus` declares
/// (`smithy_query(query="shape",shape="VisibilityStatus")`), spread across the created rows.
const VISIBILITY: [&str; 2] = ["SAVED", "PUBLISHED"];

/// A fresh assistant, answering the id its create minted.
async fn assistant(router: &smithy_server_runtime::MultiServiceRouter, name: &str) -> String {
    let (status, code, _, created) = call(
        router,
        "POST",
        "/assistants",
        Some(&json!({"name": name, "type": "AGENT"})),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case {name:?}: the assistant these rows nest under must be created, got {status} \
         {code:?} ({created})"
    );
    created
        .pointer("/assistant/assistantId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One AI agent of `assistant_id`, answering the `aiAgentId` and `aiAgentArn` its create
/// minted.
async fn create_agent(
    router: &smithy_server_runtime::MultiServiceRouter,
    assistant_id: &str,
    name: &str,
    agent_type: &str,
    visibility: &str,
) -> (String, String) {
    let (status, code, _, created) = call(
        router,
        "POST",
        &format!("/assistants/{assistant_id}/aiagents"),
        Some(&json!({
            "name": name,
            "type": agent_type,
            "visibilityStatus": visibility,
            "configuration": full_configuration(agent_type),
            "description": format!("listing row for {agent_type}"),
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case {name:?}: expected the create to be served, got {status} {code:?} ({created})"
    );
    (
        created
            .pointer("/aiAgent/aiAgentId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        created
            .pointer("/aiAgent/aiAgentArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// `GET /assistants/{assistantId}/aiagents`, with whatever query string `query` adds.
async fn list_agents(
    router: &smithy_server_runtime::MultiServiceRouter,
    assistant_id: &str,
    query: &str,
) -> (u16, String, String, Value) {
    call(
        router,
        "GET",
        &format!("/assistants/{assistant_id}/aiagents{query}"),
        None,
    )
    .await
}

/// The `aiAgentId`s of one page, in the order they were reported.
fn listed_ids(listed: &Value) -> Vec<String> {
    listed
        .pointer("/aiAgentSummaries")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary.get("aiAgentId").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Every summary of one page.
fn summaries(listed: &Value) -> Vec<Value> {
    listed
        .pointer("/aiAgentSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// RULE: every agent of the assistant the route names is reported, as the stored record
/// renders it, in ascending `aiAgentId` order, and another assistant's agents are not.
#[tokio::test]
async fn the_listing_reports_every_agent_of_the_assistant_it_names() {
    let router = router();

    let assistant_id = assistant(&router, "listing-assistant").await;

    // A SECOND assistant holding an agent of its own: the listing must not report it.
    let other_id = assistant(&router, "listing-assistant-other").await;
    let (other_agent, _) = create_agent(
        &router,
        &other_id,
        "listing-other-agent",
        TYPE_CONFIGURATIONS[0].0,
        VISIBILITY[0],
    )
    .await;

    // One agent of EVERY declared `AIAgentType`, each carrying that type's own configuration
    // union member, with the visibility statuses spread across the rows.
    let mut created: Vec<(String, String, &str)> = Vec::new();
    for (index, (agent_type, _)) in TYPE_CONFIGURATIONS.iter().enumerate() {
        let (id, arn) = create_agent(
            &router,
            &assistant_id,
            &format!("listing-agent-{index}"),
            agent_type,
            VISIBILITY[index % VISIBILITY.len()],
        )
        .await;
        created.push((id, arn, agent_type));
    }

    let (status, code, _, listed) = list_agents(&router, &assistant_id, "").await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"the whole listing\": expected HTTP 200, got {status} {code:?} ({listed})"
    );
    let reported: BTreeSet<String> = listed_ids(&listed).into_iter().collect();
    for (id, _, agent_type) in &created {
        assert!(
            reported.contains(id),
            "case {agent_type:?}: expected the created agent {id:?} to be listed, got {listed}"
        );
    }
    // EXACTLY the agents this caller created: a request naming no origin reports the caller's
    // own agents, so the defaults the service provisioned are no part of this page.
    assert_eq!(
        reported,
        created
            .iter()
            .map(|(id, _, _)| id.clone())
            .collect::<BTreeSet<String>>(),
        "case \"the whole listing\": expected exactly the agents this caller created, got \
         {listed}"
    );
    assert!(
        !reported.contains(&other_agent),
        "case \"another assistant's agent\": expected {other_agent:?} to be outside this \
         listing, got {listed}"
    );
    assert!(
        listed.pointer("/nextToken").is_none(),
        "case \"the whole listing\": a page that reported everything hands back no token, got \
         {listed}"
    );

    // The order is the `aiAgentId` order the cursor pages along, so a continuation can resume
    // at a position rather than at an arbitrary map entry.
    let order = listed_ids(&listed);
    let mut ascending = order.clone();
    ascending.sort();
    assert_eq!(
        order, ascending,
        "case \"the whole listing\": expected ascending aiAgentId order, got {order:?}"
    );

    // Each summary is the stored record: every member a read of the agent it summarises
    // reports, with the bare ARN its create minted — a listing addresses no version, so the
    // summary carries no version qualifier.
    for summary in summaries(&listed) {
        let id = summary
            .get("aiAgentId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (status, code, _, read) = call(
            &router,
            "GET",
            &format!("/assistants/{assistant_id}/aiagents/{id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {id:?}: every listed agent reads back, got {status} {code:?} ({read})"
        );
        for member in [
            "assistantId",
            "assistantArn",
            "name",
            "type",
            "configuration",
            "description",
            "visibilityStatus",
            "tags",
            "origin",
            "status",
            "modifiedTime",
        ] {
            assert_eq!(
                summary.get(member),
                read.pointer(&format!("/aiAgent/{member}")),
                "case {id:?}: expected the summary's {member} to be the record's own, got \
                 {summary}"
            );
        }
        if let Some((_, arn, agent_type)) = created.iter().find(|(created, _, _)| created == &id) {
            assert_eq!(
                summary.get("aiAgentArn").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {agent_type:?}: expected the summary's ARN to be the one the create \
                 minted, got {summary}"
            );
        }
    }
}

/// RULE: a page reports ONE origin — the one the request names, or the agents the CALLER
/// created when it names none — so the default agents the service provisioned are reported
/// only to a request that asks for them by naming `SYSTEM`.
#[tokio::test]
async fn the_listing_selects_by_the_origin_the_request_names() {
    let router = router();

    // A FRESH assistant first: a caller has created nothing, so both the CUSTOMER selection
    // and the page a request naming no origin at all gets are empty, while the SYSTEM one
    // still reports the agents the service provisioned.
    let assistant_id = assistant(&router, "listing-origin-assistant").await;
    for (case, query) in [
        ("a caller has created no agent yet", format!("?origin={ORIGIN_CUSTOMER}")),
        ("a fresh assistant, no origin at all", String::new()),
    ] {
        let (status, code, _, fresh) = list_agents(&router, &assistant_id, &query).await;
        assert_eq!(
            (status, code.as_str(), listed_ids(&fresh).as_slice()),
            (200, "", [].as_slice()),
            "case {case:?}: expected the empty page, got {status} {code:?} ({fresh})"
        );
        assert!(
            fresh.pointer("/nextToken").is_none(),
            "case {case:?}: an empty page continues nothing, got {fresh}"
        );
    }
    let (status, code, _, fresh_system) =
        list_agents(&router, &assistant_id, &format!("?origin={ORIGIN_SYSTEM}")).await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"the agents the service provisioned\": expected HTTP 200, got {status} {code:?} \
         ({fresh_system})"
    );
    let provisioned: BTreeSet<String> = listed_ids(&fresh_system).into_iter().collect();
    assert!(
        !provisioned.is_empty(),
        "case \"the agents the service provisioned\": a fresh assistant reports the default \
         agents the service gave it, got {fresh_system}"
    );

    // Three agents of a caller's own, spanning three types.
    let mut created: BTreeSet<String> = BTreeSet::new();
    for (index, (agent_type, _)) in TYPE_CONFIGURATIONS.iter().take(3).enumerate() {
        let (id, _) = create_agent(
            &router,
            &assistant_id,
            &format!("listing-origin-agent-{index}"),
            agent_type,
            VISIBILITY[index % VISIBILITY.len()],
        )
        .await;
        created.insert(id);
    }

    // (case, the origin the request names, the ids the page must report)
    let rows: Vec<(&str, String, BTreeSet<String>)> = vec![
        (
            "the agents a caller created",
            format!("?origin={ORIGIN_CUSTOMER}"),
            created.clone(),
        ),
        (
            "the agents the service provisioned",
            format!("?origin={ORIGIN_SYSTEM}"),
            provisioned.clone(),
        ),
        ("no origin at all", String::new(), created.clone()),
    ];

    for (case, query, expected) in rows {
        let (status, code, _, listed) = list_agents(&router, &assistant_id, &query).await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {case:?}: expected HTTP 200, got {status} {code:?} ({listed})"
        );
        let reported: BTreeSet<String> = listed_ids(&listed).into_iter().collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected exactly this selection, got {listed}"
        );
        // Every summary the selection reported carries the origin that selected it — and a
        // request that named none reports the caller's own agents, so no summary of that
        // page carries the service's origin.
        let expected_origin = query.strip_prefix("?origin=").unwrap_or(ORIGIN_CUSTOMER);
        for summary in summaries(&listed) {
            assert_eq!(
                summary.get("origin").and_then(Value::as_str),
                Some(expected_origin),
                "case {case:?}: expected every summary to carry origin {expected_origin:?}, \
                 got {summary}"
            );
        }
    }
}

/// RULE: the page is bounded by `maxResults` and continued by the token the previous page
/// handed back, and every agent of the selection is reported exactly once across the pages —
/// of the selection a request names and of the one it gets when it names no origin at all.
#[tokio::test]
async fn the_listing_pages_every_agent_exactly_once() {
    let router = router();

    let assistant_id = assistant(&router, "listing-paging-assistant").await;
    for (index, (agent_type, _)) in TYPE_CONFIGURATIONS.iter().take(3).enumerate() {
        create_agent(
            &router,
            &assistant_id,
            &format!("listing-paging-agent-{index}"),
            agent_type,
            VISIBILITY[index % VISIBILITY.len()],
        )
        .await;
    }

    // Each selection read in one page, which that selection's paged reads must add up to: the
    // caller's own agents (what a request naming no origin gets) and the larger collection the
    // service provisioned.
    for (selection, selector) in [
        ("no origin at all", ""),
        ("the agents the service provisioned", "?origin=SYSTEM"),
    ] {
        let (_, _, _, whole) = list_agents(&router, &assistant_id, selector).await;
        let expected: BTreeSet<String> = listed_ids(&whole).into_iter().collect();
        assert!(
            expected.len() >= 3,
            "case {selection:?}: this selection holds the rows the paging is stated against, \
             got {whole}"
        );
        page_through(&router, &assistant_id, selection, selector, &expected).await;
    }
}

/// Read one selection of `assistant_id` page by page at several page sizes, asserting every id
/// of `expected` is reported exactly once across the pages of each.
async fn page_through(
    router: &smithy_server_runtime::MultiServiceRouter,
    assistant_id: &str,
    selection: &str,
    selector: &str,
    expected: &BTreeSet<String>,
) {
    // The published bounds of `maxResults`
    // (`smithy_query(query="operation",operation="ListAIAgents")`: `range 1..100`) at the low
    // end, sizes inside the selection, its own size, and a page larger than it.
    for (size_case, page_size) in [
        ("one agent per page", 1usize),
        ("two at a time", 2),
        ("the whole selection in one page", expected.len()),
        ("a page larger than the selection", expected.len() + 5),
    ] {
        let case = format!("{selection}, {size_case}");
        let mut seen: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut query = match selector.strip_prefix('?') {
                None => format!("?maxResults={page_size}"),
                Some(pair) => format!("?{pair}&maxResults={page_size}"),
            };
            if let Some(token) = next.as_deref() {
                query.push_str(&format!("&nextToken={token}"));
            }
            let (status, code, _, listed) = list_agents(router, assistant_id, &query).await;
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case:?}: expected HTTP 200, got {status} {code:?} ({listed})"
            );
            let page = listed_ids(&listed);
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page may not be larger than maxResults, got {} entries in \
                 {listed}",
                page.len()
            );
            seen.extend(page);
            pages += 1;
            next = listed
                .pointer("/nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if next.is_none() {
                break;
            }
            assert!(
                pages <= expected.len(),
                "case {case:?}: the paging must terminate, got {pages} pages for {} agents",
                expected.len()
            );
        }
        let reported: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            (reported, seen.len()),
            (expected.clone(), expected.len()),
            "case {case:?}: expected every agent exactly once across the pages, got {seen:?}"
        );
    }
}

/// RULE: the parent is resolved before anything is listed, and a token this listing cannot
/// resume names no position — whatever form it takes, and whichever other sequence issued it.
#[tokio::test]
async fn the_listing_refuses_an_absent_assistant_and_a_token_it_cannot_resume() {
    let router = router();

    let (status, code, message, parsed) = list_agents(&router, ID, "").await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (404, NOT_FOUND, MESSAGE_ASSISTANT_NOT_FOUND),
        "case \"an assistant this account does not hold\": expected HTTP 404 {NOT_FOUND:?}, got \
         {status} {code:?} ({parsed})"
    );
    assert_eq!(
        parsed.get("resourceName").and_then(Value::as_str),
        Some(ID),
        "case \"an assistant this account does not hold\": expected the refusal to name the \
         resource the request addressed, got {parsed}"
    );

    let assistant_id = assistant(&router, "listing-token-assistant").await;
    let other_id = assistant(&router, "listing-token-assistant-other").await;

    // Two agents of a caller's own under each: a request naming no origin reports the caller's
    // agents, so a sequence of at least two is what makes the first page hand a token back.
    for (index, (agent_type, _)) in TYPE_CONFIGURATIONS.iter().take(2).enumerate() {
        for (parent, name) in [(&assistant_id, "listing-token-agent"), (&other_id, "listing-token-other-agent")] {
            create_agent(
                &router,
                parent,
                &format!("{name}-{index}"),
                agent_type,
                VISIBILITY[index % VISIBILITY.len()],
            )
            .await;
        }
    }

    // The token this listing issued for ANOTHER assistant: a position in that assistant's
    // sequence means nothing in this one.
    let (_, _, _, other_page) = list_agents(&router, &other_id, "?maxResults=1").await;
    let other_sequence = other_page
        .pointer("/nextToken")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !other_sequence.is_empty(),
        "case \"a token of another assistant's sequence\": the other assistant's first page \
         must hand one back, got {other_page}"
    );

    // (case, the token)
    let mut rows: Vec<(&str, String)> = vec![
        ("a one-character token", "x".to_string()),
        (
            "a sentence a caller wrote",
            "agents-page-that-was-never-served".to_string(),
        ),
        (
            "hexadecimal a caller wrote",
            "6162636465666768".to_string(),
        ),
        (
            "base64 a caller wrote",
            "YWdlbnRzLXBhZ2UtdGhhdC13YXMtbmV2ZXItc2VydmVk".to_string(),
        ),
    ];
    rows.push(("a token this listing issued for another assistant", other_sequence));

    for (case, token) in rows {
        let (status, code, message, parsed) =
            list_agents(&router, &assistant_id, &format!("?nextToken={token}")).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, VALIDATION, MESSAGE_INVALID_PARAMETER),
            "case {case:?}: expected HTTP 400 {VALIDATION:?} rather than a page, got {status} \
             {code:?} ({parsed})"
        );
    }

    // The other half of the same rule: the token this listing issued for THIS assistant
    // resumes it exactly where the first page ended.
    let (status, _, _, first_page) = list_agents(&router, &assistant_id, "?maxResults=1").await;
    let issued = first_page
        .pointer("/nextToken")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        status == 200 && !issued.is_empty(),
        "case \"the first page of this listing\": expected a continuation token, got {status} \
         ({first_page})"
    );
    let (status, code, _, whole) = list_agents(&router, &assistant_id, "").await;
    let all = listed_ids(&whole);
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"the whole listing\": expected HTTP 200, got {status} {code:?} ({whole})"
    );
    let (status, code, _, resumed) =
        list_agents(&router, &assistant_id, &format!("?maxResults=1&nextToken={issued}")).await;
    assert_eq!(
        (status, code.as_str(), listed_ids(&resumed).as_slice()),
        (200, "", all.get(1..2).unwrap_or_default()),
        "case \"the token this listing issued\": expected the agent after the first page, got \
         {resumed}"
    );
}

/// RULE: the page a request naming no origin gets holds the agents the CALLER created and
/// nothing else, so a caller's only agent is the element at position 0, reported member for
/// member out of the stored record — a configuration id included, with whatever qualifier the
/// create bound it under.
#[tokio::test]
async fn the_listing_reports_the_created_agent_at_the_head_of_the_page() {
    let router = router();

    // (case, the guardrail id the create binds) — the qualifier forms `UuidWithQualifier`
    // admits (`smithy_query(query="shape",shape="UuidWithQualifier")`: a lowercase-hex uuid
    // followed by `:[A-Z0-9_$]+`): the floating alias, a numbered version, a word qualifier.
    let rows = [
        (
            "the floating alias",
            format!("{}:{QUALIFIER_LATEST}", configured_id(22)),
        ),
        ("a numbered version", format!("{}:1", configured_id(23))),
        ("a word qualifier", format!("{}:PROD_1", configured_id(24))),
    ];

    for (index, (case, guardrail_id)) in rows.iter().enumerate() {
        let assistant_id = assistant(&router, &format!("listing-head-assistant-{index}")).await;
        let name = format!("listing-head-agent-{index}");
        let (status, code, _, created) = call(
            &router,
            "POST",
            &format!("/assistants/{assistant_id}/aiagents"),
            Some(&json!({
                "name": name,
                "type": AGENT_TYPE_MANUAL_SEARCH,
                "visibilityStatus": VISIBILITY[0],
                "configuration": { MANUAL_SEARCH_CONFIGURATION: {
                    "answerGenerationAIGuardrailId": guardrail_id,
                    "locale": "en_US",
                } },
            })),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {case:?}: expected the create to be served, got {status} {code:?} ({created})"
        );
        let agent_id = created
            .pointer("/aiAgent/aiAgentId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let agent_arn = created
            .pointer("/aiAgent/aiAgentArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        let (status, code, _, listed) = list_agents(&router, &assistant_id, "").await;
        assert_eq!(
            (status, code.as_str(), listed_ids(&listed).as_slice()),
            (200, "", [agent_id.clone()].as_slice()),
            "case {case:?}: expected the caller's own agent as the only element, got {listed}"
        );
        let head = summaries(&listed).into_iter().next().unwrap_or(Value::Null);
        for (member, expected) in [
            ("aiAgentId", agent_id.as_str()),
            ("aiAgentArn", agent_arn.as_str()),
            ("name", name.as_str()),
            ("type", AGENT_TYPE_MANUAL_SEARCH),
            ("origin", ORIGIN_CUSTOMER),
            ("visibilityStatus", VISIBILITY[0]),
            ("status", STATUS_ACTIVE),
        ] {
            assert_eq!(
                head.get(member).and_then(Value::as_str),
                Some(expected),
                "case {case:?}: expected the head element's {member} to be {expected:?}, got \
                 {head}"
            );
        }
        assert_eq!(
            head.get("tags"),
            Some(&json!({})),
            "case {case:?}: an untagged agent reports the empty tag map, got {head}"
        );
        assert_eq!(
            head.pointer(&format!(
                "/configuration/{MANUAL_SEARCH_CONFIGURATION}/answerGenerationAIGuardrailId"
            ))
            .and_then(Value::as_str),
            Some(guardrail_id.as_str()),
            "case {case:?}: expected the guardrail id the create bound, qualifier and all, got \
             {head}"
        );
    }
}
