// SPDX-License-Identifier: CC0-1.0

//! The configuration a harness reports is the caller's REQUEST COMPLETED BY the service's
//! own defaults — driven end to end over the wire path (a `restJson1` request through the
//! multi-service router into the mounted service), so what is asserted is what a client
//! sees.
//!
//! THE RULE UNDER TEST: `Harness` marks `model`, `systemPrompt`, `tools`, `skills`,
//! `allowedTools`, `truncation` and `environment` `@required` while
//! `CreateHarnessRequest` leaves every one of them optional
//! (`smithy_query(query="shape",shape="Harness,CreateHarnessRequest",\
//! model_path="services/\
//! service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/\
//! com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`), so a
//! member the request omits is reported as the default the SERVICE applies for it, stored
//! once at create time and reported identically by every operation that returns a harness.
//! A member the request DOES name is reported as the caller set it. The resources the
//! service manages for a harness — the AgentCore Runtime it runs on and the AgentCore
//! Memory it manages — are named for the harness under the service's fixed prefix, and the
//! managed memory is a memory resource this account really holds.
//!
//! The rows span what the rule generalises over: which members the create omits (all of
//! them, some of them, none of them), which model provider it configures (Bedrock with and
//! without an `apiFormat`, OpenAI, none at all), which memory configuration it asks for
//! (none, opted out, managed with strategies and a retention of its own), which truncation
//! strategy it names and whether it names the per-invocation ceilings (`timeoutSeconds`,
//! `maxIterations`) the service otherwise applies.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/HarnessRole";

/// An API key ARN inside `ApiKeyArn`'s pattern, for the OpenAI row.
const API_KEY_ARN: &str = "arn:aws:bedrock-agentcore:us-east-1:000000000000:token-vault/\
                           default/apikeycredentialprovider/openai";

/// The fixed text the service puts before a harness's own name when it names a resource it
/// manages for that harness.
const MANAGED_PREFIX: &str = "harness_";

/// How long a row waits for a clock-owed transition before giving up, and how long it waits
/// between two looks. Generous: a row waits for the CONDITION, so it finishes as soon as
/// the transition is due.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The ratio the default truncation configuration summarises at. Compared with a tolerance
/// because the member targets `Float`: the shortest decimal of the nearest `f32` is not the
/// decimal literal itself.
const DEFAULT_SUMMARY_RATIO: f64 = 0.3;
const RATIO_TOLERANCE: f64 = 1e-6;

/// One answer: the status, the error code and the parsed body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service: what the router routes on, and what the
/// handlers read the ARN Region from.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        code: response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The member at `pointer`, or `Value::Null` when the body carries none.
fn at(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// Create a harness named `name` carrying `extra` beside the two `@required` members, and
/// return the harness the create reported.
async fn create(router: &MultiServiceRouter, case: &str, name: &str, extra: Value) -> Value {
    let mut body = json!({"harnessName": name, "executionRoleArn": ROLE_ARN});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            body[key] = value;
        }
    }
    let answer = send(router, "POST", "/harnesses", Some(&body)).await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: the create is served, got {} {:?} with {}",
        answer.status, answer.code, answer.body
    );
    at(&answer.body, "/harness")
}

/// `GET /harnesses/{harnessId}`.
async fn read(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let answer = send(router, "GET", &format!("/harnesses/{id}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the stored harness reads back, got {} {:?} with {}",
        answer.status, answer.code, answer.body
    );
    at(&answer.body, "/harness")
}

/// `GET /memories/{memoryId}/details` — the route `GetMemory` is bound at.
async fn read_memory(router: &MultiServiceRouter, memory_id: &str) -> Answer {
    send(router, "GET", &format!("/memories/{memory_id}/details"), None).await
}

/// The `memoryId` a `MemoryArn` ends in.
fn memory_id_of(arn: &str) -> String {
    arn.rsplit('/')
        .next()
        .unwrap_or_else(|| panic!("a memory ARN ends in its memoryId, got {arn:?}"))
        .to_string()
}

/// One create row: what it carries beside the two `@required` members, the members the
/// harness must then report exactly, and the members nothing may report.
struct Row {
    case: &'static str,
    name: &'static str,
    extra: fn() -> Value,
    expected: fn() -> Vec<(&'static str, Value)>,
    absent: &'static [&'static str],
    /// Whether this row's harness carries the truncation configuration the SERVICE
    /// defaults to, whose `summaryRatio` is compared with a tolerance.
    default_truncation: bool,
}

/// RULE: every member of a harness the request leaves out is reported as the default the
/// service applies for it, and every member the request names is reported as the caller set
/// it — by the create and by the read alike.
#[tokio::test]
async fn a_created_harness_reports_the_defaults_the_service_applies() {
    let rows = [
        Row {
            case: "no optional member at all",
            name: "defaultedHarness",
            extra: || json!({}),
            expected: || {
                vec![
                    ("/allowedTools", json!(["*"])),
                    ("/timeoutSeconds", json!(3600)),
                    ("/maxIterations", json!(75)),
                    ("/truncation/strategy", json!("summarization")),
                    (
                        "/truncation/config/summarization/preserveRecentMessages",
                        json!(10),
                    ),
                    (
                        "/memory/managedMemoryConfiguration/strategies",
                        json!(["SEMANTIC", "SUMMARIZATION"]),
                    ),
                    (
                        "/memory/managedMemoryConfiguration/eventExpiryDuration",
                        json!(30),
                    ),
                    // `model` is `@required` on the resource and optional on the request, so
                    // a harness created without one is stored with the model the service
                    // RESOLVES for it: a Bedrock configuration naming a cross-region
                    // inference profile the published Bedrock catalog offers in this Region
                    // (`tests/all/harness_default_model.rs` resolves that id through the
                    // service that owns models), called through the format a Bedrock model
                    // with no `apiFormat` of its own is called through.
                    (
                        "/model/bedrockModelConfig/apiFormat",
                        json!("converse_stream"),
                    ),
                ]
            },
            // The service defaults no sampling parameter inside the model it resolved: those
            // are the caller's to tune.
            absent: &[
                "/model/bedrockModelConfig/temperature",
                "/model/bedrockModelConfig/topP",
                "/model/bedrockModelConfig/maxTokens",
            ],
            default_truncation: true,
        },
        Row {
            case: "a Bedrock model naming no apiFormat",
            name: "bedrockHarness",
            extra: || json!({"model": {"bedrockModelConfig": {"modelId": "amazon.nova-pro-v1:0"}}}),
            expected: || {
                vec![
                    (
                        "/model/bedrockModelConfig/apiFormat",
                        json!("converse_stream"),
                    ),
                    ("/model/bedrockModelConfig/modelId", json!("amazon.nova-pro-v1:0")),
                    ("/allowedTools", json!(["*"])),
                    ("/timeoutSeconds", json!(3600)),
                    ("/maxIterations", json!(75)),
                ]
            },
            absent: &[],
            default_truncation: true,
        },
        Row {
            case: "a Bedrock model naming an apiFormat of its own",
            name: "responsesHarness",
            extra: || {
                json!({"model": {"bedrockModelConfig": {
                    "modelId": "amazon.nova-pro-v1:0",
                    "apiFormat": "responses"
                }}})
            },
            expected: || vec![("/model/bedrockModelConfig/apiFormat", json!("responses"))],
            absent: &[],
            default_truncation: true,
        },
        Row {
            case: "an OpenAI model, a provider the service defaults no format for",
            name: "openAiHarness",
            extra: || {
                json!({"model": {"openAiModelConfig": {
                    "modelId": "gpt-4o",
                    "apiKeyArn": API_KEY_ARN
                }}})
            },
            expected: || vec![("/model/openAiModelConfig/modelId", json!("gpt-4o"))],
            absent: &["/model/openAiModelConfig/apiFormat"],
            default_truncation: true,
        },
        Row {
            case: "every defaulted member named by the request",
            name: "configuredHarness",
            extra: || {
                json!({
                    "allowedTools": ["@builtin", "@docs/search"],
                    "timeoutSeconds": 45,
                    "maxIterations": 7,
                    "truncation": {"strategy": "sliding_window", "config": {"slidingWindow": {
                        "messagesCount": 12
                    }}},
                    "memory": {"disabled": {}},
                })
            },
            expected: || {
                vec![
                    ("/allowedTools", json!(["@builtin", "@docs/search"])),
                    ("/timeoutSeconds", json!(45)),
                    ("/maxIterations", json!(7)),
                    ("/truncation/strategy", json!("sliding_window")),
                    ("/truncation/config/slidingWindow/messagesCount", json!(12)),
                    ("/memory/disabled", json!({})),
                ]
            },
            // A caller who opted out of memory manages none, so no managed configuration
            // is reported for the harness.
            absent: &["/memory/managedMemoryConfiguration"],
            default_truncation: false,
        },
        Row {
            case: "a managed memory the request configures itself",
            name: "memorableHarness",
            extra: || {
                json!({"memory": {"managedMemoryConfiguration": {
                    "strategies": ["EPISODIC"],
                    "eventExpiryDuration": 7
                }}})
            },
            expected: || {
                vec![
                    (
                        "/memory/managedMemoryConfiguration/strategies",
                        json!(["EPISODIC"]),
                    ),
                    (
                        "/memory/managedMemoryConfiguration/eventExpiryDuration",
                        json!(7),
                    ),
                ]
            },
            absent: &[],
            default_truncation: true,
        },
        Row {
            case: "an empty allowed-tool list, which is the caller's own",
            name: "lockedDownHarness",
            extra: || json!({"allowedTools": []}),
            expected: || vec![("/allowedTools", json!([]))],
            absent: &[],
            default_truncation: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let created = create(&router, case, row.name, (row.extra)()).await;
        let id = created["harnessId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a harnessId, got {created}"))
            .to_string();
        let read_back = read(&router, case, &id).await;

        // The create and the read are projections of ONE stored record, so both are held to
        // every expectation.
        for (reported, source) in [(&created, "the create"), (&read_back, "the read")] {
            for (pointer, expected) in (row.expected)() {
                assert_eq!(
                    at(reported, pointer),
                    expected,
                    "case {case:?}: {source} reports {expected} at {pointer}, got {}",
                    at(reported, pointer)
                );
            }
            for pointer in row.absent {
                assert_eq!(
                    at(reported, pointer),
                    Value::Null,
                    "case {case:?}: {source} reports nothing at {pointer}, got {}",
                    at(reported, pointer)
                );
            }
            if row.default_truncation {
                let ratio = at(reported, "/truncation/config/summarization/summaryRatio")
                    .as_f64()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: {source} reports the default summaryRatio, got {}",
                            at(reported, "/truncation")
                        )
                    });
                assert!(
                    (ratio - DEFAULT_SUMMARY_RATIO).abs() < RATIO_TOLERANCE,
                    "case {case:?}: {source} summarises at {DEFAULT_SUMMARY_RATIO}, got {ratio}"
                );
            }
            // The runtime the harness runs on is the service's to name: the harness's own
            // name, and its own id, under the fixed prefix.
            let environment = "/environment/agentCoreRuntimeEnvironment";
            assert_eq!(
                at(reported, &format!("{environment}/agentRuntimeName")),
                json!(format!("{MANAGED_PREFIX}{}", row.name)),
                "case {case:?}: {source} names the managed runtime for the harness, got {}",
                at(reported, environment)
            );
            let runtime_id = format!("{MANAGED_PREFIX}{id}");
            assert_eq!(
                at(reported, &format!("{environment}/agentRuntimeId")),
                json!(runtime_id),
                "case {case:?}: {source} reports the managed runtime's id, got {}",
                at(reported, environment)
            );
            assert_eq!(
                at(reported, &format!("{environment}/agentRuntimeArn")),
                json!(format!(
                    "arn:aws:bedrock-agentcore:{REGION}:{}:runtime/{runtime_id}",
                    engine::EMULATOR_ACCOUNT_ID
                )),
                "case {case:?}: {source} reports the managed runtime's ARN, got {}",
                at(reported, environment)
            );
        }
    }
}

/// RULE: the managed memory a harness reports is a memory resource this account HOLDS —
/// `GetMemory` resolves the ARN the harness carries, and the memory names the harness that
/// manages it.
#[tokio::test]
async fn the_managed_memory_a_harness_reports_is_a_memory_this_account_holds() {
    // (case, the memory configuration the create carries, the strategy types the memory
    // must hold, the retention it must carry)
    let rows: Vec<(&str, &str, Value, Value, Value)> = vec![
        (
            "the configuration the service defaults to",
            "backedHarness",
            json!({}),
            json!(["SEMANTIC", "SUMMARIZATION"]),
            json!(30),
        ),
        (
            "a configuration naming its own strategies and retention",
            "backedOwnHarness",
            json!({"memory": {"managedMemoryConfiguration": {
                "strategies": ["SEMANTIC", "USER_PREFERENCE"],
                "eventExpiryDuration": 90
            }}}),
            json!(["SEMANTIC", "USER_PREFERENCE"]),
            json!(90),
        ),
    ];

    for (case, name, extra, strategy_types, retention) in rows {
        let router = router();
        let created = create(&router, case, name, extra).await;
        let arn = at(&created, "/memory/managedMemoryConfiguration/arn")
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a managed memory is reported with its ARN, got {created}")
            })
            .to_string();
        let memory_id = memory_id_of(&arn);

        let answer = read_memory(&router, &memory_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the memory the harness manages is a memory this account holds, \
             got {} {:?} with {}",
            answer.status, answer.code, answer.body
        );
        let memory = at(&answer.body, "/memory");
        assert_eq!(
            at(&memory, "/arn"),
            json!(arn),
            "case {case:?}: the memory reports the ARN the harness carries, got {memory}"
        );
        assert_eq!(
            at(&memory, "/name"),
            json!(format!("{MANAGED_PREFIX}{name}")),
            "case {case:?}: the managed memory is named for the harness, got {memory}"
        );
        assert_eq!(
            at(&memory, "/managedByResourceArn"),
            at(&created, "/arn"),
            "case {case:?}: the memory names the harness that manages it, got {memory}"
        );
        assert_eq!(
            at(&memory, "/eventExpiryDuration"),
            retention,
            "case {case:?}: the memory retains events for what the harness asked, got {memory}"
        );
        let held: Vec<Value> = at(&memory, "/strategies")
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the memory reports its strategies, got {memory}"))
            .iter()
            .map(|strategy| at(strategy, "/type"))
            .collect();
        assert_eq!(
            Value::from(held.clone()),
            strategy_types,
            "case {case:?}: the memory holds one strategy per type the harness enabled, got \
             {held:?}"
        );
    }
}

/// RULE: `deleteManagedMemory` decides what the harness's own deletion does to the memory
/// it manages — deleted with the harness by default, disassociated and left in the account
/// when the request asks for that.
#[tokio::test]
async fn deleting_a_harness_deletes_or_disassociates_the_memory_it_manages() {
    // (case, the name, the query the delete carries, whether the memory is deleted)
    let rows: [(&str, &str, &str, bool); 3] = [
        ("deleteManagedMemory unset, which defaults to true", "defaultDeleteHarness", "", true),
        (
            "deleteManagedMemory=true",
            "explicitDeleteHarness",
            "?deleteManagedMemory=true",
            true,
        ),
        (
            "deleteManagedMemory=false, which disassociates",
            "keepMemoryHarness",
            "?deleteManagedMemory=false",
            false,
        ),
    ];

    for (case, name, query, deleted) in rows {
        let router = router();
        let created = create(&router, case, name, json!({})).await;
        let id = created["harnessId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a harnessId, got {created}"))
            .to_string();
        let memory_id = memory_id_of(
            at(&created, "/memory/managedMemoryConfiguration/arn")
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a managed memory is reported with its ARN, got {created}")
                }),
        );

        let answer = send(&router, "DELETE", &format!("/harnesses/{id}{query}"), None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the delete is served, got {} {:?} with {}",
            answer.status, answer.code, answer.body
        );

        if deleted {
            // The deletion is ACCEPTED, and the removal of the memory is the clock's: the
            // memory reports DELETING until the span it owes passes and then resolves no
            // more. A row waits for THAT condition rather than for a duration.
            let deadline = Instant::now() + DEADLINE;
            loop {
                let answer = read_memory(&router, &memory_id).await;
                if answer.status == 404 {
                    break;
                }
                assert_eq!(
                    (answer.status, at(&answer.body, "/memory/status")),
                    (200, json!("DELETING")),
                    "case {case:?}: the memory the harness managed is being deleted, got {} with \
                     {}",
                    answer.status,
                    answer.body
                );
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: the memory the harness managed was never removed"
                );
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        } else {
            let answer = read_memory(&router, &memory_id).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a disassociated memory stays in the account, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                at(&answer.body, "/memory/managedByResourceArn"),
                Value::Null,
                "case {case:?}: a disassociated memory is managed by nothing, got {}",
                answer.body
            );
            assert_ne!(
                at(&answer.body, "/memory/status"),
                json!("DELETING"),
                "case {case:?}: a disassociated memory is not being deleted, got {}",
                answer.body
            );
        }
    }
}

/// RULE: the memory store is bounded whoever grows it — a harness whose managed memory
/// would take the account past the ceiling `CreateMemory` refuses at is refused with the
/// same modelled `ServiceQuotaExceededException`, and no harness is created for it.
#[tokio::test]
async fn a_managed_memory_past_the_memory_ceiling_is_the_modelled_quota_error() {
    let case = "the memory store at its ceiling";
    let router = router();

    // Fill the store through the memory plane's own create, which is where the ceiling is
    // declared; the loop stops as soon as the ceiling answers, so the row does not depend on
    // what that number is.
    let mut held = 0usize;
    let answer = loop {
        let answer = send(
            &router,
            "POST",
            "/memories/create",
            Some(&json!({"name": format!("fillerMemory{held}"), "eventExpiryDuration": 7})),
        )
        .await;
        if answer.status != 202 {
            break answer;
        }
        held += 1;
        assert!(
            held <= 100_000,
            "case {case:?}: the memory store never reported a ceiling"
        );
    };
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (402, "ServiceQuotaExceededException"),
        "case {case:?}: the memory store reports its ceiling as the modelled quota error, got \
         {} {:?} with {}",
        answer.status,
        answer.code,
        answer.body
    );

    // A harness whose managed memory cannot be created is refused the same way, rather than
    // reporting a managed memory nothing holds.
    let refused = send(
        &router,
        "POST",
        "/harnesses",
        Some(&json!({"harnessName": "cappedHarness", "executionRoleArn": ROLE_ARN})),
    )
    .await;
    assert_eq!(
        (refused.status, refused.code.as_str()),
        (402, "ServiceQuotaExceededException"),
        "case {case:?}: a harness whose managed memory is past the ceiling is the modelled \
         quota error, got {} {:?} with {}",
        refused.status,
        refused.code,
        refused.body
    );
    assert_eq!(
        refused.body["message"], answer.body["message"],
        "case {case:?}: one store is reported full in one sentence, got {}",
        refused.body
    );

    // Nothing the refused create left behind: the name is still this account's to use, which
    // it would not be had the refused create stored a harness.
    let read_back = send(&router, "GET", "/harnesses/cappedHarness-abcdefghij", None).await;
    assert_eq!(
        read_back.status, 404,
        "case {case:?}: the refused create stored no harness, got {} with {}",
        read_back.status, read_back.body
    );
}

/// RULE: a harness manages a memory only while its configuration says so — an update that
/// points the harness at another memory, or at none, disassociates the memory it managed:
/// the memory stays in the account, managed by nothing, and the harness's own deletion no
/// longer touches it.
#[tokio::test]
async fn an_update_away_from_managed_memory_disassociates_the_memory_it_managed() {
    // (case, the name, the memory configuration the update points the harness at)
    let rows: [(&str, &str, Value); 2] = [
        (
            "an update that opts out of memory",
            "optedOutHarness",
            json!({"optionalValue": {"disabled": {}}}),
        ),
        (
            "an update that clears the member",
            "clearedMemoryHarness",
            json!({}),
        ),
    ];

    for (case, name, memory) in rows {
        let router = router();
        let created = create(&router, case, name, json!({})).await;
        let id = created["harnessId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a harnessId, got {created}"))
            .to_string();
        let memory_id = memory_id_of(
            at(&created, "/memory/managedMemoryConfiguration/arn")
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a managed memory is reported with its ARN, got {created}")
                }),
        );

        let answer = send(
            &router,
            "PATCH",
            &format!("/harnesses/{id}"),
            Some(&json!({"memory": memory})),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the update is served, got {} {:?} with {}",
            answer.status, answer.code, answer.body
        );
        assert_eq!(
            at(&answer.body, "/harness/memory/managedMemoryConfiguration"),
            Value::Null,
            "case {case:?}: the harness manages no memory any more, got {}",
            answer.body
        );

        let read_memory_answer = read_memory(&router, &memory_id).await;
        assert_eq!(
            read_memory_answer.status, 200,
            "case {case:?}: the disassociated memory stays in the account, got {} with {}",
            read_memory_answer.status, read_memory_answer.body
        );
        assert_eq!(
            at(&read_memory_answer.body, "/memory/managedByResourceArn"),
            Value::Null,
            "case {case:?}: the disassociated memory is managed by nothing, got {}",
            read_memory_answer.body
        );

        // The harness no longer claims it, so its own deletion leaves it alone.
        let deleted = send(&router, "DELETE", &format!("/harnesses/{id}"), None).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: the delete is served, got {} {:?} with {}",
            deleted.status, deleted.code, deleted.body
        );
        let deadline = Instant::now() + DEADLINE;
        loop {
            let after = read_memory(&router, &memory_id).await;
            assert_eq!(
                after.status, 200,
                "case {case:?}: a memory the harness had disassociated outlives the harness, \
                 got {} with {}",
                after.status, after.body
            );
            // The memory's own CREATING -> ACTIVE transition is the clock's, so the row looks
            // again until it is due rather than waiting a fixed time.
            if at(&after.body, "/memory/status") == json!("ACTIVE") {
                break;
            }
            assert_ne!(
                at(&after.body, "/memory/status"),
                json!("DELETING"),
                "case {case:?}: the harness's delete left the disassociated memory alone, got {}",
                after.body
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the disassociated memory never reached ACTIVE"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// RULE: an UPDATE reports the same completed configuration a create does — the member it
/// names completed with the service's defaults, the member it omits retained — and a
/// managed memory it asks for is backed by the memory the harness manages.
#[tokio::test]
async fn an_update_reports_the_same_completed_configuration_a_create_does() {
    let case = "an update that names a model and a managed memory";
    let router = router();
    let created = create(&router, case, "updatedDefaultsHarness", json!({})).await;
    let id = created["harnessId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a harnessId, got {created}"))
        .to_string();
    let memory_arn = at(&created, "/memory/managedMemoryConfiguration/arn");

    let answer = send(
        &router,
        "PATCH",
        &format!("/harnesses/{id}"),
        Some(&json!({
            "model": {"bedrockModelConfig": {"modelId": "amazon.nova-lite-v1:0"}},
            "memory": {"optionalValue": {"managedMemoryConfiguration": {
                "strategies": ["SEMANTIC", "EPISODIC"],
                "eventExpiryDuration": 14
            }}},
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the update is served, got {} {:?} with {}",
        answer.status, answer.code, answer.body
    );
    let updated = at(&answer.body, "/harness");
    assert_eq!(
        at(&updated, "/model/bedrockModelConfig/apiFormat"),
        json!("converse_stream"),
        "case {case:?}: the update completes the model it stored, got {updated}"
    );
    // The members the update did not name are the create's defaults, still.
    assert_eq!(
        at(&updated, "/allowedTools"),
        json!(["*"]),
        "case {case:?}: a member the update omits keeps the default the create applied, got \
         {updated}"
    );
    assert_eq!(
        at(&updated, "/timeoutSeconds"),
        json!(3600),
        "case {case:?}: a member the update omits keeps the default the create applied, got \
         {updated}"
    );
    assert_eq!(
        at(&updated, "/maxIterations"),
        json!(75),
        "case {case:?}: a member the update omits keeps the default the create applied, got \
         {updated}"
    );
    // The harness manages ONE memory: the update reconfigures it rather than reporting a
    // second ARN nothing created.
    assert_eq!(
        at(&updated, "/memory/managedMemoryConfiguration/arn"),
        memory_arn,
        "case {case:?}: the update keeps the memory the harness manages, got {updated}"
    );
    assert_eq!(
        at(&updated, "/memory/managedMemoryConfiguration/eventExpiryDuration"),
        json!(14),
        "case {case:?}: the update applies the retention it named, got {updated}"
    );
    assert_eq!(
        at(&updated, "/memory/managedMemoryConfiguration/strategies"),
        json!(["SEMANTIC", "EPISODIC"]),
        "case {case:?}: the update applies the strategies it named, got {updated}"
    );

    // The memory itself carries what the harness says it does.
    let memory_id = memory_id_of(
        memory_arn
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the harness reports a memory ARN")),
    );
    let answer = read_memory(&router, &memory_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the memory the harness manages still resolves, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        at(&answer.body, "/memory/eventExpiryDuration"),
        json!(14),
        "case {case:?}: the memory retains events for what the update asked, got {}",
        answer.body
    );
    let types: Vec<Value> = at(&answer.body, "/memory/strategies")
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the memory reports its strategies"))
        .iter()
        .map(|strategy| at(strategy, "/type"))
        .collect();
    assert!(
        types.contains(&json!("EPISODIC")),
        "case {case:?}: the strategy the update added exists on the memory, got {types:?}"
    );

    // And the read reports exactly what the update answered.
    let read_back = read(&router, case, &id).await;
    for pointer in [
        "/model",
        "/allowedTools",
        "/timeoutSeconds",
        "/maxIterations",
        "/truncation",
        "/memory",
    ] {
        assert_eq!(
            at(&read_back, pointer),
            at(&updated, pointer),
            "case {case:?}: the read reports the {pointer} the update persisted, got {read_back}"
        );
    }
}
