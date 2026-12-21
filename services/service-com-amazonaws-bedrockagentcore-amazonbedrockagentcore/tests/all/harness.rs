// SPDX-License-Identifier: CC0-1.0

//! What every suite in this crate's test target needs, in ONE place.
//!
//! A suite reaches it as `use super::harness::label;` — `tests/all.rs` is the test
//! target's crate root, so each suite is a sibling module of this one.

use std::time::Duration;

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_common::agentcore_resources::AgentCoreResourceInventory;

/// The reserved metadata keys AgentCore reports on every memory record, beside whatever the
/// request that wrote the record stored on it: what kind of record it is, what kind of
/// strategy produced it, and the two instants the record's state carries.
///
/// The same four keys for every suite that reads a record back, so no two of them can
/// disagree about what a record's metadata carries.
pub(crate) const PROVENANCE_METADATA_KEYS: [&str; 4] = [
    "x-amz-agentcore-memory-recordType",
    "x-amz-agentcore-memory-strategyType",
    "x-amz-agentcore-memory-createdAt",
    "x-amz-agentcore-memory-updatedAt",
];

/// The prefix every reserved metadata key carries, which is what tells the service's own
/// entries from the caller's.
pub(crate) const PROVENANCE_METADATA_PREFIX: &str = "x-amz-agentcore-memory-";

/// The entries of a reported `metadata` map the CALLER stored: the reported map without the
/// service's own reserved keys. `Value::Null` when nothing of the caller's is left, which is
/// how a record the request stored no metadata of its own on reads.
pub(crate) fn caller_metadata(reported: &Value) -> Value {
    let Some(entries) = reported.as_object() else {
        return Value::Null;
    };
    let kept: serde_json::Map<String, Value> = entries
        .iter()
        .filter(|(key, _)| !key.starts_with(PROVENANCE_METADATA_PREFIX))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if kept.is_empty() {
        Value::Null
    } else {
        Value::Object(kept)
    }
}

/// Every reserved entry is reported, each with the kind of value its key carries: the two
/// kind entries as strings and the two instants as timestamps, with the record kind this
/// plane stores.
pub(crate) fn assert_provenance_metadata(case: &str, reported: &Value) {
    for key in PROVENANCE_METADATA_KEYS {
        let entry = &reported[key];
        assert!(
            !entry.is_null(),
            "case {case:?}: expected the reserved metadata entry {key:?}, got {reported:?}"
        );
        let kind = if key.ends_with("At") {
            "dateTimeValue"
        } else {
            "stringValue"
        };
        assert!(
            !entry[kind].is_null(),
            "case {case:?}: expected {key:?} to carry a {kind}, got {entry:?}"
        );
    }
    assert_eq!(
        reported["x-amz-agentcore-memory-recordType"]["stringValue"],
        json!("BASE"),
        "case {case:?}: expected the record kind this plane stores, got {reported:?}"
    );
}

/// Everything outside RFC 3986's unreserved set (`ALPHA / DIGIT / "-" / "." / "_" /
/// "~"`), which is exactly what an AWS SDK escapes in a URI path segment or query value.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Percent-encode one `@httpLabel` / `@httpQuery` value the way an AWS SDK does, so an
/// `eventId`'s `#`, a memory ARN's `:` and `/`, and any other punctuation reach the
/// server as part of the value rather than as URI syntax.
pub(crate) fn label(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

/// The memory strategy every container this harness stands up holds, unless a suite asks for
/// its own: a container created through `CreateMemory` with one strategy, which is what gives
/// it somewhere for long-term content to go.
///
/// The strategy carries no namespace template, so nothing is derived from the container's
/// messages: what it adds is the strategy a long-term write needs the container to have, not
/// an extraction pipeline.
pub(crate) const FIXTURE_STRATEGY: &str = "fixtureStrategy-0123456789";

/// The metadata keys every container this harness stands up INDEXES, unless a suite asks for
/// its own: a container created through `CreateMemory` with `indexedKeys`, which is what lets
/// a metadata filter be evaluated on them.
pub(crate) const FIXTURE_INDEXED_KEYS: [&str; 4] = ["topic", "tags", "confidence", "observedAt"];

/// Create an AgentCore Memory container the way the CONTROL plane's `CreateMemory` does: by
/// registering it in the ONE shared inventory in the engine — which is where this data plane,
/// whose own API creates no container, resolves the parent of a write against — and holding
/// the container's own record in the plane that OWNS it, with one memory strategy
/// ([`FIXTURE_STRATEGY`]) and the metadata keys it indexes ([`FIXTURE_INDEXED_KEYS`]).
pub(crate) fn create_memory(engine: &engine::InMemoryEngine, memory_id: &str) {
    create_memory_configured(engine, memory_id, &[FIXTURE_STRATEGY], &FIXTURE_INDEXED_KEYS);
}

/// Create an AgentCore Memory container WITH memory strategies of a suite's own choosing,
/// the way the CONTROL plane's `CreateMemory` does when the request asks for some: a strategy
/// a data-plane write names resolves to one the container has, and no other strategy does.
///
/// The strategies carry no namespace template, so nothing is derived from the container's
/// messages: what this fixture chooses is the strategy ASSOCIATION a record may be grouped
/// under, not an extraction pipeline.
pub(crate) fn create_memory_with_strategies(
    engine: &engine::InMemoryEngine,
    memory_id: &str,
    strategy_ids: &[&str],
) {
    create_memory_configured(engine, memory_id, strategy_ids, &FIXTURE_INDEXED_KEYS);
}

/// Create an AgentCore Memory container indexing the metadata keys a suite names and nothing
/// else — the fixture for the rule that a metadata filter is evaluated through the
/// container's own index.
pub(crate) fn create_memory_indexing(
    engine: &engine::InMemoryEngine,
    memory_id: &str,
    indexed_keys: &[&str],
) {
    create_memory_configured(engine, memory_id, &[FIXTURE_STRATEGY], indexed_keys);
}

/// The one write behind the three fixtures above: the container in the shared inventory, and
/// its record — strategies, indexed keys and all — in the plane that owns containers.
fn create_memory_configured(
    engine: &engine::InMemoryEngine,
    memory_id: &str,
    strategy_ids: &[&str],
    indexed_keys: &[&str],
) {
    use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

    engine
        .state::<AgentCoreResourceInventory>()
        .lock()
        .register_memory(memory_id);
    let state = control::state::service_state(engine).expect("the control plane state");
    let now = std::time::SystemTime::now();
    let mut store = state.lock();
    store.memories.insert(
        memory_id.to_string(),
        control::state::MemoryRecord {
            id: memory_id.to_string(),
            arn: control::state::memory_arn("us-east-1", memory_id),
            name: memory_id.to_string(),
            description: None,
            encryption_key_arn: None,
            memory_execution_role_arn: None,
            event_expiry_duration: 7,
            created_at: now,
            updated_at: now,
            transient_status: control::state::MEMORY_STATUS_ACTIVE.to_string(),
            settled_status: control::state::MEMORY_STATUS_ACTIVE.to_string(),
            settles_at: now,
            strategies: strategy_ids
                .iter()
                .map(|strategy_id| {
                    control::ops::types::MemoryStrategy {
                        strategy_id: (*strategy_id).to_string(),
                        name: (*strategy_id).to_string(),
                        status: Some(control::state::MEMORY_STRATEGY_STATUS_ACTIVE.to_string()),
                        ..Default::default()
                    }
                })
                .collect(),
            creating_strategy_ids: std::collections::BTreeSet::new(),
            deleting_strategy_ids: std::collections::BTreeMap::new(),
            // `MetadataValueType`'s values are STRING | STRINGLIST | NUMBER (source:
            // smithy_query query="shape" shape="MetadataValueType"); which of them a key is
            // indexed as decides nothing this plane reads, so every fixture key is indexed as
            // a string.
            indexed_keys: Some(
                indexed_keys
                    .iter()
                    .map(|key| control::ops::types::IndexedKey {
                        key: (*key).to_string(),
                        r#type: "STRING".to_string(),
                    })
                    .collect(),
            ),
            namespace_keys: None,
            stream_delivery_resources: None,
            tags: std::collections::BTreeMap::new(),
            removal_due_at: None,
            // A container this fixture stands up is the caller's own: no resource of the
            // control plane manages it.
            managed_by_resource_arn: None,
            // No extraction job of this container has failed, which is what the control
            // plane reports as its extraction health.
            failed_extraction_jobs: std::collections::BTreeMap::new(),
        },
    );
}

/// Delete an AgentCore Memory container the way the CONTROL plane's `DeleteMemory` does:
/// the account no longer holds it, so every data-plane call addressing something inside it
/// is refused however much this plane still has indexed under its id.
pub(crate) fn delete_memory(engine: &engine::InMemoryEngine, memory_id: &str) {
    engine
        .state::<AgentCoreResourceInventory>()
        .lock()
        .forget_memory(memory_id);
}

/// Create a code interpreter the way the CONTROL plane's `CreateCodeInterpreter` does,
/// in the same inventory and for the same reason. The interpreter the service provides to
/// every account needs no such call: the inventory holds it without a registration.
pub(crate) fn create_code_interpreter(engine: &engine::InMemoryEngine, code_interpreter_id: &str) {
    engine
        .state::<AgentCoreResourceInventory>()
        .lock()
        .register_code_interpreter(code_interpreter_id);
}

/// Delete a code interpreter the way the CONTROL plane's `DeleteCodeInterpreter` does: the
/// account can no longer run code in it, so nothing may start a session on it again.
pub(crate) fn delete_code_interpreter(engine: &engine::InMemoryEngine, code_interpreter_id: &str) {
    engine
        .state::<AgentCoreResourceInventory>()
        .lock()
        .forget_code_interpreter(code_interpreter_id);
}

/// Create a workload identity the way the CONTROL plane's `CreateWorkloadIdentity` does: by
/// holding the record in the plane that OWNS workload identities, which is where this data
/// plane — whose own API creates none — resolves the identity a token request names. A name
/// that plane holds no record for is not the caller account's, and no token is minted for it.
pub(crate) fn create_workload_identity(
    engine: &engine::InMemoryEngine,
    region: &str,
    name: &str,
) {
    let state = service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state::service_state(engine)
        .expect("the control plane state");
    let now = std::time::SystemTime::now();
    let mut store = state.lock();
    store.workload_identities.insert(
        name.to_string(),
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state::WorkloadIdentityRecord {
            name: name.to_string(),
            workload_identity_arn: service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state::workload_identity_arn(region, name),
            allowed_resource_oauth2_return_urls: Vec::new(),
            tags: std::collections::BTreeMap::new(),
            created_at: now,
            updated_at: now,
        },
    );
}

/// What every mint of the AgentCore identity plane hands its caller back: an OPAQUE
/// credential.
///
/// `workloadAccessToken` targets `WorkloadIdentityTokenType` — documented as "An opaque token
/// representing the identity of both the workload and the user", `@length` 1..131072, with NO
/// `@pattern` — where the `userToken` the same API is HANDED is pinned to three
/// `.`-separated base64url segments (source: smithy_query query="shape"
/// shape="WorkloadIdentityTokenType,UserTokenType"). So a minted token is one run of
/// characters a holder reads nothing out of: not the compact serialization of a JOSE token,
/// nothing a JWT reader accepts, and nothing that decodes to a document.
///
/// Held here once, so every suite that drives a mint states the same expectation of the value
/// it answered.
pub(crate) fn assert_opaque_workload_access_token(case: &str, token: &str) {
    // `WorkloadIdentityTokenType` is len 1..131072.
    assert!(
        (1..=131_072).contains(&token.len()),
        "case {case:?}: expected a token inside the modelled 1..131072 length, got {} characters",
        token.len()
    );
    assert!(
        !token.contains('.'),
        "case {case:?}: an opaque token carries no '.'-separated segments, got {token:?}"
    );
    assert!(
        token.chars().all(|character| character.is_ascii_graphic()),
        "case {case:?}: expected one run of printable characters a bearer header can carry, got \
         {token:?}"
    );
    // The reading every consumer of a JWT makes: an opaque credential is not one of them.
    let read = service_common::jwt::read(token);
    assert!(
        read.is_err(),
        "case {case:?}: expected a value no JWT reader accepts, got {read:?}"
    );
    // And nothing comes out of it whatever else a holder tries: the whole value decodes to no
    // document either.
    let decoded = service_common::jwt::decode_base64url(token)
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
    assert!(
        decoded.is_none(),
        "case {case:?}: expected a value that decodes to no document, got {decoded:?}"
    );
}

/// Move a stored browser session's creation instant `by` further into the past, so a case
/// reaches the far side of a time-to-live without sleeping for it. This is the test
/// reaching into the store the handlers share, not an emulator behaviour.
pub(crate) fn age_browser_session(
    engine: &engine::InMemoryEngine,
    browser: &str,
    session_id: &str,
    by: Duration,
) {
    let state = service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::state::service_state(
        engine,
    )
    .expect("the service state");
    let mut store = state.lock();
    let session = store
        .browser_session_mut(browser, session_id)
        .expect("the session that was just started");
    session.created_at -= by;
}
