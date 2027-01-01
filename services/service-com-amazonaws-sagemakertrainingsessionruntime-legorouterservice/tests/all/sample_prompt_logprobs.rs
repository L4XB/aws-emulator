// SPDX-License-Identifier: CC0-1.0

//! What a `sample` sampling operation serves for the PROMPT's own log-probabilities.
//!
//! RULE: `SampleResponse$promptLogprobs` is "the per-token log-probabilities for the input
//! prompt. Populated only when includePromptLogprobs is true" and
//! `SampleResponse$topkPromptLogprobs` "the top-k log-probabilities per prompt token, as a
//! list of lists. Populated only when topkPromptLogprobs is greater than 0"
//! (smithy_query(query="shape",shape="SampleConfig,SampleResponse,TokenLogprob")), so a
//! completed `sample` honours each switch on its own: one score per prompt token that HAS
//! one — every token after the first, which has no preceding token to be conditioned on —
//! and one row of exactly as many ranked `{tokenId, logprob}` candidates as were asked for
//! per scored position, best first, the position's own token among them carrying the
//! position's own score. Those scores are the prompt's, so they are the very ones the
//! sibling `computeLogprobs` surface reports for the identical prompt.
//!
//! No language model runs in this emulator, so the score itself is the one the
//! maximum-entropy distribution over the served vocabulary gives a token (see the crate's
//! `state::prompt_logprobs`): what is asserted here is the modelled SHAPE of the answer, the
//! invariants of a log-probability and its ranking, and the agreement of the two surfaces.
//!
//! The rows span what the rule generalises over rather than one recorded call: a prompt of
//! one token, of a few and of many; one chunk and several; each switch set on its own, both
//! together and neither; and several candidate counts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sagemakertrainingsessionruntime_legorouterservice::EmulatedService;

/// The Region every call here signs for.
const REGION: &str = "us-west-2";

/// How many polls a terminal status is waited for, and how long each one waits. Far above
/// the service's own execution span, so a loaded host still reaches the condition: the loop
/// waits for the STATUS, never for a fixed time.
const POLL_BUDGET: u32 = 400;
/// See [`POLL_BUDGET`].
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far two reports of one prompt's score may differ and still agree: the surfaces
/// report one distribution, so the tolerance is only for the double they each round to.
const AGREEMENT: f64 = 0.05;

/// One emulator: a shared engine with this service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Register `name` the way the SageMaker control plane's `CreateTrainingSession` does,
    /// which is the only thing that makes a training session exist.
    fn create_session(&self, name: &str) {
        self.engine
            .state::<service_common::training_sessions::TrainingSessionDirectory>()
            .lock()
            .register(service_common::training_sessions::TrainingSessionRecord {
                name: name.to_string(),
                arn: engine::emulator_arn("sagemaker", REGION, &format!("training-session/{name}")),
                // "The session must be in Running or Blocked state to accept requests."
                lifecycle: service_common::training_sessions::TrainingSessionLifecycle::settled(
                    "Running",
                ),
                // Of a base model family this emulator publishes no context window for, so
                // the prompts below are scored rather than refused for their length.
                base_model_arn: format!(
                    "arn:aws:sagemaker:{REGION}:aws:hub-content/SageMakerPublicHub/Model/\
                     meta-textgeneration-llama-3-8b/1.0.0"
                ),
            });
    }
}

/// What the emulator answered.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn member(&self, member: &str) -> String {
        self.json()
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

async fn call(emulator: &Emulator, method: &str, path: &str, body: &[u8]) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/aws4_request, \
         SignedHeaders=host, Signature=00"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://training-session-runtime.sagemaker.{REGION}.amazonaws.com{path}"
        ))
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the test request builds");
    let response = emulator.router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: response.body().to_vec(),
    }
}

/// Submit one sampling operation and answer the operation id it minted.
async fn submit(emulator: &Emulator, session: &str, config: Value, case: &str) -> String {
    let body = serde_json::to_vec(&json!({"operationConfig": config})).expect("serializes");
    let answer = call(
        emulator,
        "POST",
        &format!("/v1/training-sessions/{session}/sampling-operations"),
        &body,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: the submit must be accepted, got {} {}",
        answer.status,
        answer.text()
    );
    let id = answer.member("operationId");
    assert!(
        !id.is_empty(),
        "case {case:?}: the submit must mint an operation id, got {}",
        answer.text()
    );
    id
}

/// Poll `id` until it reaches a terminal status, and answer that poll.
async fn poll_to_terminal(emulator: &Emulator, session: &str, id: &str, case: &str) -> Answer {
    for _ in 0..POLL_BUDGET {
        let answer = call(
            emulator,
            "GET",
            &format!("/v1/training-sessions/{session}/sampling-operations/{id}"),
            &[],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: a poll of a stored operation must answer HTTP 200, got {} {}",
            answer.status,
            answer.text()
        );
        // "Poll this operation until the status reaches a terminal state (Completed,
        // Failed, or Skipped)" — the wait is for the CONDITION, not for a duration.
        if matches!(answer.member("status").as_str(), "Completed" | "Failed" | "Skipped") {
            return answer;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the operation reached no terminal status within the poll budget");
}

/// A `prompt` of the given chunks, each carrying its token ids.
fn prompt(chunks: &[Vec<i32>]) -> Value {
    let chunks: Vec<Value> = chunks
        .iter()
        .map(|tokens| json!({"tokens": tokens, "type": "encoded_text"}))
        .collect();
    json!({"chunks": chunks})
}

/// A `sample` configuration over `chunks`, asking for the prompt members as `include` and
/// `topk` say.
fn sample_config(chunks: &[Vec<i32>], include: Option<bool>, topk: Option<i32>) -> Value {
    let mut config = json!({
        "prompt": prompt(chunks),
        "numSamples": 1,
        "samplingParams": {"maxTokens": 512, "temperature": 0.0},
    });
    if let Some(include) = include {
        config["includePromptLogprobs"] = json!(include);
    }
    if let Some(topk) = topk {
        config["topkPromptLogprobs"] = json!(topk);
    }
    json!({"sample": config})
}

/// The served `sample` result of a settled operation.
fn sample_result(body: &Value) -> Value {
    body["operationResult"]["sample"].clone()
}

/// The `promptLogprobs` list as it arrived on the wire, and `None` when the member is
/// absent.
fn prompt_logprobs(result: &Value) -> Option<Vec<f64>> {
    result.get("promptLogprobs")?.as_array().map(|entries| {
        entries
            .iter()
            .map(|entry| entry.as_f64().expect("a score is a JSON number"))
            .collect()
    })
}

/// The `topkPromptLogprobs` rows as they arrived on the wire, each entry a
/// `(tokenId, logprob)` pair, and `None` when the member is absent.
fn topk_rows(result: &Value) -> Option<Vec<Vec<(i64, f64)>>> {
    let rows = result.get("topkPromptLogprobs")?.as_array()?;
    Some(
        rows.iter()
            .map(|row| {
                row.as_array()
                    .expect("a row is a list")
                    .iter()
                    .map(|entry| {
                        (
                            entry["tokenId"].as_i64().expect("tokenId is an integer"),
                            entry["logprob"].as_f64().expect("logprob is a number"),
                        )
                    })
                    .collect()
            })
            .collect(),
    )
}

/// One row of the table: a prompt, and what the configuration asked for.
struct Row {
    case: &'static str,
    chunks: Vec<Vec<i32>>,
    /// `includePromptLogprobs`, and `None` for a submit that omits the member.
    include: Option<bool>,
    /// `topkPromptLogprobs`, and `None` for a submit that omits the member.
    topk: Option<i32>,
}

/// The table: every combination of the two switches the rule turns on, over prompts of
/// differing token counts and chunkings.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "neither member asked for",
            chunks: vec![vec![12194, 11, 1495, 382, 261, 4705]],
            include: None,
            topk: None,
        },
        Row {
            case: "includePromptLogprobs explicitly false",
            chunks: vec![vec![12194, 11, 1495]],
            include: Some(false),
            topk: Some(0),
        },
        Row {
            case: "only the prompt scores, six tokens in one chunk",
            chunks: vec![vec![12194, 11, 1495, 382, 261, 4705]],
            include: Some(true),
            topk: None,
        },
        Row {
            case: "only the top-k rows, two candidates",
            chunks: vec![vec![12194, 11, 1495, 382, 261, 4705]],
            include: None,
            topk: Some(2),
        },
        Row {
            case: "both members, two candidates",
            chunks: vec![vec![12194, 11, 1495, 382, 261, 4705]],
            include: Some(true),
            topk: Some(2),
        },
        Row {
            case: "both members, a single candidate",
            chunks: vec![vec![464, 3290, 4062, 318]],
            include: Some(true),
            topk: Some(1),
        },
        Row {
            case: "both members, five candidates over three chunks",
            chunks: vec![vec![1], vec![2, 3, 4], vec![5, 6]],
            include: Some(true),
            topk: Some(5),
        },
        Row {
            case: "a single-token prompt, which has no scored position",
            chunks: vec![vec![464]],
            include: Some(true),
            topk: Some(3),
        },
        Row {
            case: "a two-token prompt, which has exactly one",
            chunks: vec![vec![464, 3290]],
            include: Some(true),
            topk: Some(2),
        },
        Row {
            case: "forty tokens spread over four chunks",
            chunks: (0..4)
                .map(|chunk| ((chunk * 10 + 1)..=(chunk * 10 + 10)).collect())
                .collect(),
            include: Some(true),
            topk: Some(2),
        },
    ]
}

/// RULE: a completed `sample` populates `promptLogprobs` exactly when
/// `includePromptLogprobs` is true and `topkPromptLogprobs` exactly when the count asked
/// for is greater than zero — one score per prompt token after the first, and one row of
/// that many ranked candidates per scored position, the position's own token among them
/// carrying the position's own score.
#[tokio::test]
async fn a_sample_serves_the_prompt_scores_its_config_asked_for() {
    let emulator = Emulator::new();
    let session = "prompt-scored";
    emulator.create_session(session);

    for row in rows() {
        let Row {
            case,
            chunks,
            include,
            topk,
        } = row;
        let tokens: Vec<i32> = chunks.iter().flatten().copied().collect();
        // The first prompt token has no preceding token, so it is the one position with no
        // conditional score.
        let scored = tokens.len().saturating_sub(1);
        let id = submit(
            &emulator,
            session,
            sample_config(&chunks, include, topk),
            case,
        )
        .await;
        let answer = poll_to_terminal(&emulator, session, &id, case).await;
        let body = answer.json();
        assert_eq!(
            answer.member("status"),
            "Completed",
            "case {case:?}: a sample the emulator serves must complete, got {body}"
        );
        let result = sample_result(&body);
        assert!(
            result["sequences"].as_array().is_some_and(|s| !s.is_empty()),
            "case {case:?}: the result carries the sequences it generated, got {body}"
        );

        let scores = prompt_logprobs(&result);
        assert_eq!(
            scores.is_some(),
            include == Some(true),
            "case {case:?}: promptLogprobs is populated only when includePromptLogprobs is \
             true, got {result}"
        );
        if let Some(scores) = scores.as_ref() {
            assert_eq!(
                scores.len(),
                scored,
                "case {case:?}: expected one score per prompt token after the first \
                 ({scored}), got {}",
                scores.len()
            );
            for (index, score) in scores.iter().enumerate() {
                assert!(
                    score.is_finite() && *score <= 0.0,
                    "case {case:?}: position {} must carry a finite log-probability no \
                     greater than zero, got {score}",
                    index + 1
                );
            }
        }

        let rows = topk_rows(&result);
        assert_eq!(
            rows.is_some(),
            topk.is_some_and(|count| count > 0),
            "case {case:?}: topkPromptLogprobs is populated only when the count asked for \
             is greater than zero, got {result}"
        );
        let Some(rows) = rows else {
            continue;
        };
        let candidates = usize::try_from(topk.unwrap_or_default()).unwrap_or_default();
        assert_eq!(
            rows.len(),
            scored,
            "case {case:?}: expected one row per scored position ({scored}), got {}",
            rows.len()
        );
        for (index, candidates_of_position) in rows.iter().enumerate() {
            let position = index + 1;
            assert_eq!(
                candidates_of_position.len(),
                candidates,
                "case {case:?}: position {position} must carry exactly {candidates} \
                 candidate(s), got {candidates_of_position:?}"
            );
            for pair in candidates_of_position.windows(2) {
                assert!(
                    pair[0].1 >= pair[1].1,
                    "case {case:?}: position {position} must rank its candidates best \
                     first, got {candidates_of_position:?}"
                );
            }
            let best = candidates_of_position
                .first()
                .map(|(_, logprob)| *logprob)
                .expect("a row asked for at least one candidate has one");
            let own = candidates_of_position
                .iter()
                .find(|(token_id, _)| *token_id == i64::from(tokens[position]))
                .map(|(_, logprob)| *logprob);
            assert!(
                own.is_some(),
                "case {case:?}: position {position} must report its own token \
                 {} among its candidates, got {candidates_of_position:?}",
                tokens[position]
            );
            if let Some(scores) = scores.as_ref() {
                let score = scores[index];
                assert!(
                    score <= best,
                    "case {case:?}: position {position} cannot score above its best \
                     candidate, got {score} against {best}"
                );
                assert!(
                    own.is_some_and(|own| (own - score).abs() <= 1e-4),
                    "case {case:?}: position {position} must carry the same score as its \
                     own candidate entry, got {score} against {own:?}"
                );
            }
        }
    }
}

/// The vocabulary this service speaks, which is how many candidates there are to rank:
/// `cl100k_base`'s 100,256 byte-pair tokens (the crate's `state::VOCABULARY_TOKENS`).
const VOCABULARY_TOKENS: i32 = 100_256;

/// The most `{tokenId, logprob}` entries one response carries, the bound the emulator states
/// for the product of the two counts a request chooses (the crate's
/// `state::MAX_TOPK_PROMPT_ENTRIES`).
const MAX_TOPK_PROMPT_ENTRIES: i32 = 1_000_000;

/// RULE: the top-k report holds one row per scored prompt token and one entry per candidate
/// asked for, so a request that asks for more candidates than the vocabulary has to rank, or
/// for more entries in all than one response carries, is REFUSED at the submit — with the
/// 400 `ValidationException` this surface reports a configuration its prose rules out —
/// rather than served with fewer rows or fewer candidates than it asked for.
#[tokio::test]
async fn a_top_k_report_bigger_than_a_response_carries_is_refused() {
    let emulator = Emulator::new();
    let session = "bounded";
    emulator.create_session(session);

    // A prompt of `tokens` tokens has `tokens - 1` scored positions, so the rows sit either
    // side of both bounds: at the vocabulary and one past it, and at the entry ceiling and
    // past it.
    let rows: Vec<(&str, i32, i32, bool)> = vec![
        ("a thousand candidates over two positions", 3, 1_000, true),
        (
            "a candidate for every token of the vocabulary",
            2,
            VOCABULARY_TOKENS,
            true,
        ),
        (
            "one more candidate than the vocabulary holds",
            2,
            VOCABULARY_TOKENS + 1,
            false,
        ),
        (
            "far more candidates than the vocabulary holds",
            2,
            MAX_TOPK_PROMPT_ENTRIES,
            false,
        ),
        ("exactly as many entries as one response carries", 11, 100_000, true),
        ("more entries than one response carries", 21, 100_000, false),
    ];

    for (case, tokens, topk, accepted) in rows {
        let chunks = vec![(1..=tokens).collect()];
        let body = serde_json::to_vec(&json!({
            "operationConfig": sample_config(&chunks, Some(false), Some(topk)),
        }))
        .expect("the body serializes");
        let answer = call(
            &emulator,
            "POST",
            &format!("/v1/training-sessions/{session}/sampling-operations"),
            &body,
        )
        .await;
        if accepted {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: a report inside both bounds is accepted, got {} {}",
                answer.status,
                answer.text()
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: a report past a bound is refused at the submit, got {} {}",
            answer.status,
            answer.text()
        );
        let message = answer
            .json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            message.contains("topkPromptLogprobs"),
            "case {case:?}: the refusal names the member it is about, got {message:?}"
        );
    }
}

/// RULE: the prompt's scores are the PROMPT's, so the two surfaces that report them —
/// `sample`'s `promptLogprobs` and `computeLogprobs`' `logprobs` — agree on the identical
/// prompt: `computeLogprobs` reports one entry per token with the first unscored, and the
/// entries after it are the ones `sample` reports.
#[tokio::test]
async fn a_sample_and_compute_logprobs_agree_on_one_prompt() {
    let emulator = Emulator::new();
    let session = "agreeing";
    emulator.create_session(session);

    // The prompts differ along what the rule generalises over: how many tokens they carry
    // and how they are chunked.
    let prompts: Vec<(&str, Vec<Vec<i32>>)> = vec![
        ("six tokens in one chunk", vec![vec![12194, 11, 1495, 382, 261, 4705]]),
        ("two tokens", vec![vec![464, 3290]]),
        (
            "nine tokens over three chunks",
            vec![vec![464], vec![3290, 4062, 318, 257, 1332], vec![329, 262, 2746]],
        ),
    ];

    for (case, chunks) in prompts {
        let tokens: usize = chunks.iter().map(Vec::len).sum();

        let sampled = submit(
            &emulator,
            session,
            sample_config(&chunks, Some(true), Some(2)),
            case,
        )
        .await;
        let sampled = poll_to_terminal(&emulator, session, &sampled, case).await;
        let sampled = prompt_logprobs(&sample_result(&sampled.json()))
            .unwrap_or_else(|| panic!("case {case:?}: the sample must report promptLogprobs"));

        let computed = submit(
            &emulator,
            session,
            json!({"computeLogprobs": {"prompt": prompt(&chunks)}}),
            case,
        )
        .await;
        let computed = poll_to_terminal(&emulator, session, &computed, case).await;
        let computed_body = computed.json();
        let computed: Vec<Option<f64>> = computed_body["operationResult"]["computeLogprobs"]
            ["logprobs"]
            .as_array()
            .map(|entries| entries.iter().map(Value::as_f64).collect())
            .unwrap_or_default();

        assert_eq!(
            computed.len(),
            tokens,
            "case {case:?}: computeLogprobs reports one entry per prompt token, got {}",
            computed.len()
        );
        assert_eq!(
            computed.first().copied(),
            Some(None),
            "case {case:?}: the first prompt token has no context, so it carries no score, \
             got {computed:?}"
        );
        assert_eq!(
            sampled.len(),
            tokens - 1,
            "case {case:?}: the sample reports the positions that have a score, got {}",
            sampled.len()
        );
        for (index, score) in sampled.iter().enumerate() {
            let Some(other) = computed[index + 1] else {
                panic!(
                    "case {case:?}: computeLogprobs must score position {}, got {computed:?}",
                    index + 1
                );
            };
            assert!(
                (score - other).abs() <= AGREEMENT,
                "case {case:?}: the two surfaces must agree on position {}, got {score} \
                 against {other}",
                index + 1
            );
        }
    }
}
