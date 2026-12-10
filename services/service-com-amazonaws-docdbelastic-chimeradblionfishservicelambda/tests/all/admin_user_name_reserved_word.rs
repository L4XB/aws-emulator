// SPDX-License-Identifier: CC0-1.0

//! The third constraint `CreateClusterInput$adminUserName` documents, end to end over
//! HTTP: an administrator name the database engine reserves for itself is refused.
//!
//! The member documents three constraints — "Must be from 1 to 63 letters or numbers",
//! "The first character must be a letter" and "Cannot be a reserved word" — and this
//! suite asserts the third over a TABLE: every word the crate's catalog holds, each in
//! several spellings, is refused with HTTP 400 `ValidationException` and stores no
//! cluster, while a name that merely resembles one of those words is accepted and
//! round-trips through `GetCluster`. The rows differ along what the rule generalises
//! over — which reserved word, the case it is written in, and how far an accepted name
//! sits from a reserved one — and the catalog itself drives the table, so a word added
//! to it is covered without editing this suite.
//!
//! A fourth test pins the three constraints' sentences apart: breaking the length bound,
//! the character form and the reserved-word rule are three different refusals.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region the suite signs with.
const REGION: &str = "us-east-2";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Percent-encode one `@httpLabel` value, the way an AWS SDK does.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Send one request and return its status and parsed JSON body (`Value::Null` when the
/// body is empty).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{method} {path}: body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of an error response (`__type`, bare or namespaced).
fn error_code(body: &Value) -> String {
    let raw = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// A `CreateCluster` body with every required member, the administrator name being the
/// one under test.
fn create_body(cluster_name: &str, admin_user_name: &str) -> Value {
    json!({
        "clusterName": cluster_name,
        "authType": "PLAIN_TEXT",
        "adminUserName": admin_user_name,
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
    })
}

/// Assert a refusal is HTTP 400 `ValidationException` and return its `message`.
fn refusal_message(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: a refused value is HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {body}"
    );
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal must carry `message`, got {body}"))
        .to_string()
}

/// The sentence this service states for an administrator name the engine reserves.
fn reserved_word_sentence(rejected: &str) -> String {
    format!("Invalid Input - '{rejected}'. AdminUserName cannot be a reserved word.")
}

/// Every cluster name `ListClusters` reports.
async fn listed_cluster_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, response) = call(router, "GET", "/clusters", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusters must answer 200, got {status} with {response}"
    );
    response["clusters"]
        .as_array()
        .map(|clusters| {
            clusters
                .iter()
                .filter_map(|cluster| cluster["clusterName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert the catalogue holds only words a well-formed `adminUserName` could carry — one
/// or more ASCII letters or digits, starting with a letter — which is what makes the
/// reserved-word refusal reachable at all: a word outside that form is refused by the
/// member's character sentence before the reserved-word branch is reached, and is also
/// what lets the rows below be derived from each word.
fn assert_catalogue_is_reachable() {
    assert!(
        !state::RESERVED_ADMIN_USER_NAMES.is_empty(),
        "the reserved-word catalogue must hold at least one word, got {:?}",
        state::RESERVED_ADMIN_USER_NAMES
    );
    for word in state::RESERVED_ADMIN_USER_NAMES {
        assert!(
            word.chars().count() > 1
                && word.chars().all(|character| character.is_ascii_alphanumeric())
                && word.starts_with(|character: char| character.is_ascii_alphabetic()),
            "case {word:?}: a catalogue entry must itself be a well-formed adminUserName, or \
             the member's character rule refuses it before the reserved-word rule is reached"
        );
    }
}

/// The spellings one reserved word is written in, each with the label of its case.
///
/// A reserved word is reserved whatever case a request spells it in, so the rows cover
/// the published spelling, the upper-case one, the capitalised one and a spelling in no
/// uniform case at all.
fn spellings(word: &str) -> Vec<(String, String)> {
    let capitalised = {
        let mut chars = word.chars();
        match chars.next() {
            Some(first) => first.to_ascii_uppercase().to_string() + &chars.as_str().to_lowercase(),
            None => String::new(),
        }
    };
    let alternating: String = word
        .chars()
        .enumerate()
        .map(|(index, character)| {
            if index % 2 == 0 {
                character.to_ascii_uppercase()
            } else {
                character.to_ascii_lowercase()
            }
        })
        .collect();
    vec![
        ("as published".to_string(), word.to_string()),
        ("upper case".to_string(), word.to_ascii_uppercase()),
        ("capitalised".to_string(), capitalised),
        ("mixed case".to_string(), alternating),
    ]
}

#[tokio::test]
async fn a_reserved_administrator_name_is_refused_in_every_case_it_is_spelled() {
    let router = emulator();
    assert_catalogue_is_reachable();

    let mut row = 0usize;
    for word in state::RESERVED_ADMIN_USER_NAMES {
        for (written_as, spelling) in spellings(word) {
            let case = format!("adminUserName {spelling:?} ({written_as} spelling of {word:?})");
            let cluster_name = format!("reserved{row}");
            let (status, response) = call(
                &router,
                "POST",
                "/cluster",
                Some(create_body(&cluster_name, &spelling)),
            )
            .await;
            let message = refusal_message(&case, status, &response);
            assert_eq!(
                message,
                reserved_word_sentence(&spelling),
                "case {case:?}: expected the service's reserved-word sentence, got {message:?}"
            );
            row += 1;
        }
    }

    // A refused create mints nothing: not one of the names those requests asked for is
    // in state afterwards.
    let listed = listed_cluster_names(&router, "after the refusals").await;
    assert!(
        listed.is_empty(),
        "a refused create must store no cluster, got {listed:?}"
    );
}

#[tokio::test]
async fn an_administrator_name_near_a_reserved_word_is_accepted_and_round_trips() {
    // One group of rows per reserved word, each a name that differs from it — a digit
    // appended, a letter prefixed, its last character dropped, the word doubled — plus
    // ordinary administrator names at and inside the documented length bound, so the
    // accept is about the word and not about the member.
    assert_catalogue_is_reachable();
    let mut accepted: Vec<(String, String)> = Vec::new();
    for word in state::RESERVED_ADMIN_USER_NAMES {
        let shortened: String = word.chars().take(word.chars().count() - 1).collect();
        accepted.push((format!("a digit appended to {word:?}"), format!("{word}1")));
        accepted.push((format!("a letter before {word:?}"), format!("x{word}")));
        accepted.push((format!("{word:?} without its last character"), shortened));
        accepted.push((format!("{word:?} doubled"), format!("{word}{word}")));
    }
    accepted.push(("an ordinary administrator".to_string(), "dbadmin".to_string()));
    accepted.push(("a single letter".to_string(), "u".to_string()));
    accepted.push((
        "at the documented length bound".to_string(),
        "a".to_string() + &"1".repeat(62),
    ));

    let router = emulator();
    for (row, (case, admin_user_name)) in accepted.iter().enumerate() {
        let cluster_name = format!("accepted{row}");
        let (status, response) = call(
            &router,
            "POST",
            "/cluster",
            Some(create_body(&cluster_name, admin_user_name)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {admin_user_name:?} is not a reserved word, so CreateCluster must \
             answer 200, got {status} with {response}"
        );
        assert_eq!(
            response["cluster"]["adminUserName"].as_str(),
            Some(admin_user_name.as_str()),
            "case {case:?}: the accepted administrator must be echoed, got {response}"
        );

        // And it is what the reader reports for the cluster afterwards.
        let cluster_arn = response["cluster"]["clusterArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created cluster must carry clusterArn"))
            .to_string();
        let path = format!("/cluster/{}", label(&cluster_arn));
        let (status, read) = call(&router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCluster must answer 200, got {status} with {read}"
        );
        assert_eq!(
            read["cluster"]["adminUserName"].as_str(),
            Some(admin_user_name.as_str()),
            "case {case:?}: the stored administrator must be the requested one, got {read}"
        );
    }
}

#[tokio::test]
async fn each_documented_constraint_is_refused_with_its_own_sentence() {
    // The member documents three constraints, so a value may break any one of them: the
    // rows below break one each, including names that CONTAIN a reserved word but break
    // the character form instead.
    assert_catalogue_is_reachable();
    let reserved = state::RESERVED_ADMIN_USER_NAMES
        .first()
        .expect("the reserved-word catalogue holds at least one word");
    // The same word with a hyphen after its first character: a value that carries a
    // reserved word but breaks the character form, split on CHARACTERS so a catalogue
    // entry is never sliced inside one.
    let hyphenated = {
        let mut characters = reserved.chars();
        let first = characters.next().expect("a non-empty catalogue entry");
        format!("{first}-{}", characters.as_str())
    };
    let rows: Vec<(String, String, String)> = vec![
        (
            "empty, outside the length bound".to_string(),
            String::new(),
            "Invalid Input - 'adminUserName'. AdminUserName must contain from 1 to 63 letters or \
             numbers."
                .to_string(),
        ),
        (
            "one character past the length bound".to_string(),
            "a".repeat(64),
            "Invalid Input - 'adminUserName'. AdminUserName must contain from 1 to 63 letters or \
             numbers."
                .to_string(),
        ),
        (
            "a leading digit".to_string(),
            "1admin".to_string(),
            "Invalid Input - '1admin'. AdminUserName must begin with a letter and contain only \
             letters or numbers."
                .to_string(),
        ),
        (
            format!("{reserved:?} with a hyphen in it"),
            hyphenated.clone(),
            format!(
                "Invalid Input - '{hyphenated}'. AdminUserName must begin with a letter and \
                 contain only letters or numbers."
            ),
        ),
        (
            format!("the reserved word {reserved:?}"),
            (*reserved).to_string(),
            reserved_word_sentence(reserved),
        ),
    ];

    let router = emulator();
    for (row, (case, admin_user_name, expected)) in rows.iter().enumerate() {
        let (status, response) = call(
            &router,
            "POST",
            "/cluster",
            Some(create_body(&format!("sentence{row}"), admin_user_name)),
        )
        .await;
        let message = refusal_message(case, status, &response);
        assert_eq!(
            &message, expected,
            "case {case:?}: each constraint has its own sentence, got {message:?}"
        );
    }
}
