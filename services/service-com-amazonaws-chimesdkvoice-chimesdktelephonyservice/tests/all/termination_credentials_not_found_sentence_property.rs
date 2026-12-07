// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SENTENCE the read of a Voice Connector's TERMINATION
//! CREDENTIALS is refused with when the connector id its URI label carries resolves to no
//! stored connector.
//!
//! The rule pinned here: this service words a not-found refusal for the RESOURCE PATH the
//! request addressed, so the credentials read states one fixed sentence whose ONLY variable
//! part is the connector id, echoed verbatim from the request's URI label and carried bare —
//! never the sentence another path of the same service states. Status (404) and error class
//! (`NotFoundException`, `@httpError 404` —
//! `smithy_query(query="operation", operation="ListVoiceConnectorTerminationCredentials")`)
//! are the model's and are shared by every lookup failure of this service, so the message is
//! the only thing that tells a client WHICH lookup failed.
//!
//! The id is the one thing the rule generalises over, and the modelled
//! `VoiceConnectorId` pattern
//! (`^([a-z0-9]{21,22}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$`) admits
//! far more spellings than any table could list, so the first case below is a PROPERTY check
//! over ids DRAWN from that pattern — both branches, both short-form lengths, every character
//! each branch admits — rather than over the one id a recording happened to carry. The second
//! case drives the same path with an id the EMULATOR minted and a delete then removed, and
//! pins that the refusal reports only: nothing of the store changes because a miss was read.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it.

use std::collections::BTreeSet;

use serde_json::json;

use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The class a lookup failure of this read is answered under: the shape the model declares
/// for it (`smithy_query(query="operation",
/// operation="ListVoiceConnectorTerminationCredentials")` lists `NotFoundException`,
/// `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// Every character the modelled pattern's SHORT branch admits, `[a-z0-9]`.
/// Source: `smithy_query(query="operation",
/// operation="ListVoiceConnectorTerminationCredentials")`, member `VoiceConnectorId`.
const SHORT_FORM_CHARACTERS: &[char] = &[
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
];

/// Every character the modelled pattern's UUID branch admits inside a group, `[0-9a-f]`.
/// Same source as [`SHORT_FORM_CHARACTERS`].
const HEX_CHARACTERS: &[char] = &[
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
];

/// The seed the drawn ids come from, so a failure names a reproducible draw and no case
/// depends on the host's entropy. ChaCha takes 32 bytes.
const GENERATOR_SEED: &str = "chime-voice-term-creds-404-seedx";

/// How many ids are drawn. Bounded: each costs a handful of in-process dispatches.
const GENERATED_CASES: usize = 32;

/// The sentence this read states for a connector id that resolves to nothing: the fixed text,
/// then the id the request's URI label carried, bare.
///
/// Recorded for this path in the `chime-sdk-voice-voice-connector-not-found-and-list` and
/// `chime-sdk-voice-voice-connector-not-found-errors` traces of the `simparity-wire-aws-v1`
/// corpus; the model fixes no message text, so the wording is recorded behaviour and the id is
/// the template's only variable part.
fn expected_credentials_message(voice_connector_id: &str) -> String {
    format!("Could not find VoiceConnector for {voice_connector_id}")
}

/// `/voice-connectors/{VoiceConnectorId}/termination/credentials` — the read's own route
/// (`smithy_query(query="operation",
/// operation="ListVoiceConnectorTerminationCredentials")`, `http.uri`).
fn credentials_path(voice_connector_id: &str) -> String {
    format!("/voice-connectors/{voice_connector_id}/termination/credentials")
}

/// The `Message` member of a refusal, or a panic naming the case.
fn message_of(reply: &Reply, case: &str) -> String {
    reply.json(case)["Message"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a Message member, got {}",
                reply.json(case)
            )
        })
        .to_string()
}

/// Which branch of the modelled pattern an id was drawn from, so one draw landing in a single
/// branch cannot pass the property below.
#[derive(Debug, Default)]
struct Forms {
    short: usize,
    uuid: usize,
}

/// Ids drawn from the modelled `VoiceConnectorId` pattern: either branch, with the short
/// branch spelled at both admitted lengths and every character of each branch's class
/// reachable, so what decides a case is the id's spelling and nothing else.
fn connector_id_strategy() -> impl proptest::strategy::Strategy<Value = String> {
    use proptest::strategy::Strategy;

    let short = proptest::collection::vec(proptest::sample::select(SHORT_FORM_CHARACTERS), 21..=22)
        .prop_map(|characters| characters.into_iter().collect::<String>());
    let uuid = proptest::collection::vec(proptest::sample::select(HEX_CHARACTERS), 32).prop_map(
        |characters| {
            let hex: String = characters.into_iter().collect();
            format!(
                "{}-{}-{}-{}-{}",
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..]
            )
        },
    );
    proptest::prop_oneof![short, uuid]
}

/// [`GENERATED_CASES`] ids from [`connector_id_strategy`], drawn with [`GENERATOR_SEED`].
/// Nothing is written to disk: failure persistence is off and the drawn ids are values.
fn generated_connector_ids() -> Vec<String> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        GENERATOR_SEED.len(),
        32,
        "the generator's seed is 32 bytes, got {}",
        GENERATOR_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            cases: GENERATED_CASES as u32,
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, GENERATOR_SEED.as_bytes()),
    );
    let strategy = connector_id_strategy();
    (0..GENERATED_CASES)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {GENERATOR_SEED:?}: case {case} could not be drawn: {error}")
                })
                .current()
        })
        .collect()
}

/// For every drawn id that names no stored connector, the credentials read states ITS sentence:
/// 404, the modelled class, the fixed text, and the id echoed verbatim and bare — and a
/// sentence that is not the one the read of the connector ITSELF states for the same id, so the
/// refusal cannot be coming from the shared top-level constructor.
#[tokio::test]
async fn the_credentials_read_states_its_own_sentence_for_every_drawn_absent_id() {
    let router = emulator();
    let mut forms = Forms::default();

    for (case_index, id) in generated_connector_ids().into_iter().enumerate() {
        let case = format!("seed {GENERATOR_SEED:?} case {case_index} (id {id:?})");
        let expected = expected_credentials_message(&id);

        let reply = call(&router, "GET", &credentials_path(&id), None).await;
        assert_eq!(
            reply.status,
            404,
            "case {case:?}: expected HTTP 404, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let class = reply.error_code(&case);
        assert_eq!(
            class, NOT_FOUND_CLASS,
            "case {case:?}: expected the {NOT_FOUND_CLASS} class, got {class:?}"
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(NOT_FOUND_CLASS),
            "case {case:?}: expected x-amzn-errortype {NOT_FOUND_CLASS}, got {:?}",
            reply.error_type
        );
        let message = message_of(&reply, &case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The id is the template's only variable part: it is echoed verbatim, and nothing
        // decorates it — this path carries it bare where the top-level connector read quotes
        // the id it could not resolve.
        assert_eq!(
            message.strip_prefix("Could not find VoiceConnector for "),
            Some(id.as_str()),
            "case {case:?}: expected the fixed text followed by the requested id, got {message:?}"
        );
        assert!(
            !message.contains('\'') && !message.contains('"'),
            "case {case:?}: expected the id carried bare, got {message:?}"
        );

        // Same id, same miss, a different path: the connector read's own sentence. A read
        // answering the credentials path with that sentence would be the shared constructor
        // leaking into this path.
        let connector = call(&router, "GET", &format!("/voice-connectors/{id}"), None).await;
        assert_eq!(
            connector.status, 404,
            "case {case:?}: expected HTTP 404 from the connector read, got {}",
            connector.status
        );
        let connector_message = message_of(&connector, &case);
        assert_ne!(
            message, connector_message,
            "case {case:?}: expected the credentials read to state a sentence of its own, got the \
             connector read's {connector_message:?}"
        );

        // The refusal reports: asking again states the same sentence.
        let again = call(&router, "GET", &credentials_path(&id), None).await;
        let repeated = message_of(&again, &case);
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second read to state {message:?}, got {repeated:?}"
        );

        if id.contains('-') {
            forms.uuid += 1;
        } else {
            forms.short += 1;
        }
    }

    assert!(
        forms.short > 0 && forms.uuid > 0,
        "seed {GENERATOR_SEED:?}: expected the {GENERATED_CASES} drawn ids to span both branches \
         of the modelled pattern, got {forms:?}"
    );
}

/// The sentence is stated for a MISS only, and stating it changes nothing a later caller sees:
/// a connector the emulator minted is READ (200, its stored user names), the same id states
/// this path's sentence once a delete has removed the connector, and the store still holds
/// exactly the connectors the creates made — the refused reads minted nothing.
#[tokio::test]
async fn a_stored_connector_is_read_and_the_sentence_follows_its_delete() {
    let router = emulator();
    let case = "a minted connector, read then deleted";

    let mut minted: Vec<String> = Vec::new();
    for name in ["credentials-sentence-one", "credentials-sentence-two"] {
        let created = call(
            &router,
            "POST",
            "/voice-connectors",
            Some(json!({ "Name": name, "RequireEncryption": true })),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: expected the create to answer HTTP 201, got {} with body {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        minted.push(
            created.json(case)["VoiceConnector"]["VoiceConnectorId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a minted VoiceConnectorId, got {}",
                        created.json(case)
                    )
                })
                .to_string(),
        );
    }
    let (read_then_deleted, kept) = (minted[0].clone(), minted[1].clone());

    let written = call(
        &router,
        "POST",
        &format!("{}?operation=put", credentials_path(&read_then_deleted)),
        Some(json!({ "Credentials": [{ "Username": "sentence-user", "Password": "Pass-Sentence" }] })),
    )
    .await;
    assert_eq!(
        written.status,
        204,
        "case {case:?}: expected the credential write to answer HTTP 204, got {} with body {:?}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );

    let read = call(
        &router,
        "GET",
        &credentials_path(&read_then_deleted),
        None,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected HTTP 200 for a stored connector, got {} with body {:?}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        read.json(case)["Usernames"],
        json!(["sentence-user"]),
        "case {case:?}: expected the stored user name reported, got {}",
        read.json(case)
    );

    let deleted = call(
        &router,
        "DELETE",
        &format!("/voice-connectors/{read_then_deleted}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: expected the connector delete to answer HTTP 204, got {} with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );

    // The id the EMULATOR minted, now naming no connector: this path's own sentence, with that
    // id as its variable part.
    let after_delete = call(
        &router,
        "GET",
        &credentials_path(&read_then_deleted),
        None,
    )
    .await;
    assert_eq!(
        after_delete.status,
        404,
        "case {case:?}: expected HTTP 404 after the delete, got {} with body {:?}",
        after_delete.status,
        String::from_utf8_lossy(&after_delete.body)
    );
    let message = message_of(&after_delete, case);
    assert_eq!(
        message,
        expected_credentials_message(&read_then_deleted),
        "case {case:?}: expected {:?}, got {message:?}",
        expected_credentials_message(&read_then_deleted)
    );

    // Nothing the refused reads touched became a connector: the store holds the one create the
    // delete left behind, and no record keyed by a read id.
    let listed = call(&router, "GET", "/voice-connectors", None).await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: expected the list to answer HTTP 200, got {} with body {:?}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    let held: BTreeSet<String> = listed.json(case)["VoiceConnectors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {}", listed.json(case)))
        .iter()
        .map(|connector| {
            connector["VoiceConnectorId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        held,
        BTreeSet::from([kept.clone()]),
        "case {case:?}: expected only the surviving connector {kept:?} held, got {held:?}"
    );
}
