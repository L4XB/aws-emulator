// SPDX-License-Identifier: CC0-1.0

//! The identifier members this service reads ITSELF, driven end to end over HTTP through
//! the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! # The rule
//!
//! **Amazon Bedrock reads the identifier submitted to such a member ahead of the
//! constraints the model declares for it, and answers 400 `ValidationException` whose
//! `$.message` is that resource family's own fixed sentence for a value it could not read —
//! never the `N validation error(s) detected: …` envelope a constraint violation is worded
//! in.** WHICH values "could not read" covers follows from the member's own modelled form:
//!
//! * a member that admits NOTHING BUT that resource's ARN
//!   (`AutomatedReasoningPolicyArn`) has no second spelling, so every value outside its
//!   form — outside its expression or outside its length — is one this service could not
//!   read, and draws the sentence;
//! * a member that admits a bare identifier BESIDE the ARN (`ModelInvocationJobIdentifier`,
//!   `TrustedAccessProgramIdentifier`) is handed one of two spellings: a value spelled as
//!   that resource's own ARN is one this service DOES read, so what the member's form
//!   refused is the shape of the resource id inside it, and only the MODELLED constraint
//!   states that; a value that is no such ARN draws the sentence.
//!
//! Both sides are recorded behaviour (`simparity-wire-aws-v1`), not modelled rules: the
//! model declares these shapes exactly as it declares the identifier shapes whose refusals
//! keep the constraint envelope, so nothing in it marks the difference.
//! `crate::state::SELF_READ_IDENTIFIER_SHAPES` is that catalog, keyed by the `@pattern` the
//! model declares for the shape reached at the member — so an entry reaches every operation,
//! member path and binding that reaches that shape, the ones a recorded cause names and the
//! ones it does not.
//!
//! The sentence an ARN of one of `crate::state::SELF_VALIDATED_RESOURCE_TYPES` naming
//! another Region draws, and the format sentence an in-region ARN of the wrong form draws,
//! are `tests/all/arn_inputs.rs`'s rule; what a readable identifier that names no resource
//! draws is `tests/all/job_identifier_refusals.rs`' and
//! `tests/all/refusal_message_fidelity.rs`'.
//!
//! # What the table below generalises over
//!
//! One row per independent input along the axes the rule spans: the member FORM (three
//! shapes, two of which admit a bare identifier beside the ARN and one of which does not),
//! the OPERATION and METHOD reaching it (nine operations over GET, POST, PUT and DELETE),
//! the BINDING carrying it (a URI path label, a label with a sub-resource segment behind it,
//! and a query parameter), the CONSTRAINT CLASS the value breaks (the member's `@pattern`,
//! its `@length` maximum and its `@length` minimum), and the FORM of the value (a filler
//! string, a bare identifier of the wrong case or length, an ARN of another service, an ARN
//! of the family whose resource id is not one, and the ARN of a resource of another
//! family).

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};
use crate::validation_message_wording::pattern_requirement;

/// What this service answers for a policy ARN it could not read
/// (`crate::state::ARN_INVALID_FOR_SERVICE_REGION`). Written out here rather than read off
/// the crate, so the recorded sentence is pinned by this suite independently of the constant
/// that produces it — and the full stop its absence is part of the text.
const POLICY_ARN_UNREADABLE: &str = "The provided ARN is invalid for the service region";

/// What this service answers for a batch inference job identifier it could not read
/// (`crate::state::JOB_ARN_INVALID`), pinned here for the same reason.
const JOB_ARN_INVALID: &str = "The provided ARN is invalid.";

/// What this service answers for a trusted access program identifier it could not read
/// (`crate::state::TRUSTED_ACCESS_PROGRAM_IDENTIFIER_INVALID`), pinned here for the same
/// reason.
const PROGRAM_IDENTIFIER_INVALID: &str = "Invalid trusted access program identifier.";

/// `AutomatedReasoningPolicyArn`'s `@pattern` as a requirement QUOTES it: the model anchors
/// both ends, so the expression the whole value must match is the model's own without them
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
const POLICY_ARN_EXPRESSION: &str = r"arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?";

/// `ModelInvocationJobIdentifier`'s `@pattern`, the same way
/// (`smithy_query(query="shape",shape="ModelInvocationJobIdentifier")`).
const JOB_IDENTIFIER_EXPRESSION: &str =
    r"((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:model-invocation-job/)?[a-z0-9]{12})";

/// `TrustedAccessProgramIdentifier`'s `@pattern`, the same way
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`).
const PROGRAM_IDENTIFIER_EXPRESSION: &str =
    r"([a-z0-9]+-[a-z0-9-]+|arn:aws(-[^:]+)?:bedrock::aws:trusted-access-program/[a-z0-9]+-[a-z0-9-]+)";

/// The `@length` maxima the three members declare
/// (`smithy_query(query="operation",operation="ExportAutomatedReasoningPolicyVersion,StopModelInvocationJob,PutTrustedAccessProgramAccountEnrollment")`).
const POLICY_ARN_MAX_LENGTH: usize = 2048;
const JOB_IDENTIFIER_MAX_LENGTH: usize = 1011;
const PROGRAM_IDENTIFIER_MAX_LENGTH: usize = 115;

/// The `@length` MINIMUM `TrustedAccessProgramIdentifier` declares — the one member of the
/// three whose minimum a value can fall below while still carrying something.
const PROGRAM_IDENTIFIER_MIN_LENGTH: usize = 3;

/// A well-formed `AutomatedReasoningPolicyArn` of the Region the suite addresses, naming the
/// policy id `id` (`[a-z0-9]{12}`).
fn policy_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/{id}")
}

/// A `model-invocation-job` ARN of the Region the suite addresses, naming `id` — which the
/// rows vary, so an ARN whose resource id is NOT one `ModelInvocationJobIdentifier` admits
/// is spelled the same way as one that is.
fn invocation_job_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:model-invocation-job/{id}")
}

/// A `trusted-access-program` ARN naming `id`: AWS owns the programs, so the ARN carries no
/// Region and the account field `aws`
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`).
fn program_arn(id: &str) -> String {
    format!("arn:aws:bedrock::aws:trusted-access-program/{id}")
}

/// `n` filler characters: the value a bound probe carries, which is no identifier of any
/// family.
fn filler(n: usize) -> String {
    "r".repeat(n)
}

/// What one request must be answered with.
#[derive(Debug)]
enum Expect {
    /// 400 `ValidationException` whose `$.message` is EXACTLY this sentence: the family's
    /// own, for an identifier this service could not read.
    Sentence(&'static str),
    /// 400 `ValidationException` whose `$.message` is EXACTLY the one-violation constraint
    /// envelope over the member's POSITION and this expression: the value is one this
    /// service READ, so only the member's own modelled form refused it, and that clause
    /// states the member by its position alone (`src/service/validation.rs`, rule 2 —
    /// `tests/all/refused_subject_follows_the_member_shape.rs` is that rule's own suite).
    PositionOnlyEnvelope {
        member: &'static str,
        expression: &'static str,
    },
    /// 400 `ValidationException` worded as the one-violation constraint envelope stating
    /// this member and this expression, whether or not the clause quotes the value: the
    /// value is one this service READ, so only the member's own modelled form refused it.
    PatternEnvelope {
        member: &'static str,
        expression: &'static str,
    },
    /// The identifier is one this service reads, so the request reaches the operation, which
    /// answers for the resource it names (a 404 for one nothing created, a 501 while the
    /// operation is scaffolded) instead of refusing the input.
    Read,
}

/// One request and the answer the rule demands.
struct Case {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    expect: Expect,
}

/// The `$.message` of `reply`'s error envelope, or the empty string when it carries none.
fn message(reply: &Reply) -> String {
    reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The whole message a one-violation constraint envelope states over a member reported by
/// its POSITION alone.
fn position_only(member: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: {}",
        pattern_requirement(expression)
    )
}

/// The clause a one-violation constraint envelope states about `member` and `expression`,
/// without the subject the clause opens with.
fn pattern_clause(member: &str, expression: &str) -> String {
    format!(
        "at '{member}' failed to satisfy constraint: {}",
        pattern_requirement(expression)
    )
}

/// Every request this suite drives, one row per form the rule distinguishes.
fn cases() -> Vec<Case> {
    let mut cases = vec![
        // ---- `AutomatedReasoningPolicyArn`: nothing but the ARN -------------------
        Case {
            // RECORDED: the export of a policy version, the operation the probe addressed.
            case: "a policy ARN past its member's length, exported (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&filler(POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            case: "a policy ARN inside that length and outside the expression, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&filler(POLICY_ARN_MAX_LENGTH - 1))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            // Inside the member's EXPRESSION and one character past its length: the only
            // value form that reaches the length class alone, so the sentence is answered
            // for the member's whole form and not for its expression only.
            case: "a well-formed policy ARN one character past its member's length, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&padded_policy_arn(POLICY_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            // The same form on ANOTHER operation and member binding: the catalog is keyed
            // by the SHAPE, so every member reaching it answers alike.
            case: "a policy ARN whose version suffix is not one, read",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}",
                label(&format!("{}:0", policy_arn("abcdef123456")))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            case: "a policy ARN whose policy id is not one, deleted",
            method: "DELETE",
            path: format!(
                "/automated-reasoning-policies/{}",
                label(&policy_arn("NOT-A-POLICY-ID"))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            case: "a policy named by a bare id rather than by an ARN, updated",
            method: "PATCH",
            path: format!("/automated-reasoning-policies/{}", label("abcdef123456")),
            body: Some(json!({ "policyDefinition": { "version": "1" } })),
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            // A QUERY parameter rather than a path label.
            case: "a policy ARN that is another service's, filtered on in a listing",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies?policyArn={}",
                label(&format!("arn:aws:iam::{ACCOUNT}:role/not-a-policy"))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            // The ARN of ANOTHER resource of this service: still no policy ARN, so still a
            // value this service could not read as the member's resource.
            case: "a job ARN submitted to a policy ARN, test cases listed",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/test-cases",
                label(&invocation_job_arn("abcdef123456"))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        // ---- `ModelInvocationJobIdentifier`: the ARN or a bare id ------------------
        Case {
            // RECORDED: the stop of a batch inference job, the operation the probe
            // addressed, with the filler value its bound probe carried.
            case: "a job identifier past its member's length, stopped (recorded)",
            method: "POST",
            path: format!(
                "/model-invocation-job/{}/stop",
                label(&filler(JOB_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            case: "a bare job id of the wrong case, read",
            method: "GET",
            path: format!("/model-invocation-job/{}", label("ABCDEF123456")),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            case: "a bare job id one character short, stopped",
            method: "POST",
            path: format!("/model-invocation-job/{}/stop", label("abcdef12345")),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            case: "another service's ARN submitted to a job identifier, read",
            method: "GET",
            path: format!(
                "/model-invocation-job/{}",
                label(&format!("arn:aws:iam::{ACCOUNT}:role/model-invocation-job"))
            ),
            body: None,
            expect: Expect::Sentence(JOB_ARN_INVALID),
        },
        Case {
            // RECORDED the other way round: the value IS the job's own ARN, so this service
            // read it and the MEMBER's modelled form is what refused the resource id inside
            // it.
            case: "a job ARN whose resource id is not one, read (recorded)",
            method: "GET",
            path: format!(
                "/model-invocation-job/{}",
                label(&invocation_job_arn("NOT-A-JOB-ID"))
            ),
            body: None,
            expect: Expect::PositionOnlyEnvelope {
                member: "jobIdentifier",
                expression: JOB_IDENTIFIER_EXPRESSION,
            },
        },
        Case {
            case: "a job ARN whose resource id is one character short, stopped",
            method: "POST",
            path: format!(
                "/model-invocation-job/{}/stop",
                label(&invocation_job_arn("abcdef12345"))
            ),
            body: None,
            expect: Expect::PositionOnlyEnvelope {
                member: "jobIdentifier",
                expression: JOB_IDENTIFIER_EXPRESSION,
            },
        },
        // ---- `TrustedAccessProgramIdentifier`: the id or the ARN -------------------
        Case {
            // RECORDED: the account application, the operation the probe addressed.
            case: "a program identifier carrying no hyphen, applied for (recorded)",
            method: "POST",
            path: format!(
                "/trusted-access-programs/{}/account-application",
                label("unknownprogram")
            ),
            body: None,
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            // RECORDED: the account enrollment, the second operation the probe addressed —
            // a PUT carrying a body, so the refusal is not a property of the method.
            case: "a program identifier of the wrong case, enrolled (recorded)",
            method: "PUT",
            path: format!(
                "/trusted-access-programs/{}/account-enrollment",
                label("Unknown-Program")
            ),
            body: Some(json!({ "optIn": "enabled" })),
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            case: "a program identifier below its member's length, read",
            method: "GET",
            path: format!(
                "/trusted-access-programs/{}",
                label(&"a".repeat(PROGRAM_IDENTIFIER_MIN_LENGTH - 1))
            ),
            body: None,
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            case: "a program identifier past its member's length, applied for",
            method: "POST",
            path: format!(
                "/trusted-access-programs/{}/account-application",
                label(&filler(PROGRAM_IDENTIFIER_MAX_LENGTH + 1))
            ),
            body: None,
            expect: Expect::Sentence(PROGRAM_IDENTIFIER_INVALID),
        },
        Case {
            // The value IS a program ARN, so this service read it: the member's own form is
            // what refused the program id inside it.
            case: "a program ARN whose program id carries no hyphen, enrolled",
            method: "PUT",
            path: format!(
                "/trusted-access-programs/{}/account-enrollment",
                label(&program_arn("unknownprogram"))
            ),
            body: Some(json!({ "optIn": "enabled" })),
            expect: Expect::PatternEnvelope {
                member: "programIdentifier",
                expression: PROGRAM_IDENTIFIER_EXPRESSION,
            },
        },
        // ---- the identifiers this service DOES read --------------------------------
        Case {
            case: "a well-formed policy ARN nothing minted, exported",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&policy_arn("abcdef123456"))
            ),
            body: None,
            expect: Expect::Read,
        },
        Case {
            // RECORDED: the ARN is well formed and inside the member's length, and its
            // PARTITION is not one this endpoint serves — the one field the expression leaves
            // unbounded is the partition's suffix, so padding it to the bound is padding that
            // field. An ARN of a partition this endpoint does not serve names no policy it
            // could address, so it is refused ahead of the lookup.
            case: "a well-formed policy ARN at its member's length bound, exported (recorded)",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/export",
                label(&padded_policy_arn(POLICY_ARN_MAX_LENGTH))
            ),
            body: None,
            expect: Expect::Sentence(POLICY_ARN_UNREADABLE),
        },
        Case {
            case: "a well-formed job ARN nothing minted, read",
            method: "GET",
            path: format!(
                "/model-invocation-job/{}",
                label(&invocation_job_arn("abcdef123456"))
            ),
            body: None,
            expect: Expect::Read,
        },
        Case {
            case: "a well-formed program identifier, applied for",
            method: "POST",
            path: format!(
                "/trusted-access-programs/{}/account-application",
                label("some-program")
            ),
            body: None,
            expect: Expect::Read,
        },
        Case {
            case: "a well-formed program ARN, enrolled",
            method: "PUT",
            path: format!(
                "/trusted-access-programs/{}/account-enrollment",
                label(&program_arn("some-program"))
            ),
            body: Some(json!({ "optIn": "enabled" })),
            expect: Expect::Read,
        },
    ];
    // The bare twelve-character id a `ModelInvocationJobIdentifier` admits beside the ARN,
    // resolved against the account and Region the request addresses: a value the member's
    // form ADMITS, so no constraint refuses it and the handler is what reports an identifier
    // it could not use — in the same sentence, so the layer that refuses a value this
    // service could not read does not change the words
    // (`tests/all/job_identifier_refusals.rs` is that layer's own rule).
    cases.push(Case {
        case: "a bare job id of the length its member admits that resolves to no job, read",
        method: "GET",
        path: format!("/model-invocation-job/{}", label("abcdef123456")),
        body: None,
        expect: Expect::Sentence(JOB_ARN_INVALID),
    });
    cases
}

/// A well-formed `AutomatedReasoningPolicyArn` of exactly `length` characters.
///
/// The partition's optional suffix (`arn:aws(-[^:]+)?`) is the one field the expression
/// leaves unbounded, so padding it is how a value reaches — or passes — the member's length
/// while staying inside its expression.
fn padded_policy_arn(length: usize) -> String {
    let base = policy_arn("abcdef123456");
    let padding = length - base.len() - 1;
    let arn = base.replacen("arn:aws:", &format!("arn:aws-{}:", "p".repeat(padding)), 1);
    assert_eq!(
        arn.len(),
        length,
        "the padded ARN must be exactly {length} characters, got {}",
        arn.len()
    );
    arn
}

/// Drive one row and assert the answer the rule demands.
async fn assert_row(emu: &Emulator, case: &Case) {
    let reply = emu
        .call(case.method, &case.path, case.body.clone())
        .await;
    match &case.expect {
        Expect::Sentence(sentence) => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            assert_eq!(
                &message(&reply),
                sentence,
                "case {:?}: expected the message {sentence:?}, got {:?}",
                case.case,
                message(&reply)
            );
        }
        Expect::PositionOnlyEnvelope { member, expression } => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            let expected = position_only(member, expression);
            assert_eq!(
                message(&reply),
                expected,
                "case {:?}: expected the message {expected:?}, got {:?}",
                case.case,
                message(&reply)
            );
        }
        Expect::PatternEnvelope { member, expression } => {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {:?}: expected 400 ValidationException, got {} {:?}",
                case.case,
                reply.status,
                reply.body
            );
            let answered = message(&reply);
            let clause = pattern_clause(member, expression);
            assert!(
                answered.starts_with("1 validation error detected: ") && answered.ends_with(&clause),
                "case {:?}: expected the one-violation envelope stating {clause:?}, got \
                 {answered:?}",
                case.case
            );
        }
        Expect::Read => {
            assert_ne!(
                reply.status, 400,
                "case {:?}: expected the identifier to be read and the request to reach the \
                 operation, got 400 with {:?}",
                case.case,
                message(&reply)
            );
        }
    }
}

/// RULE: an identifier this service reads itself is refused in its family's own fixed
/// sentence, while a value spelled as that family's own ARN keeps the member's modelled
/// constraint — over every member form, operation, binding, constraint class and value form
/// the rule spans.
#[tokio::test]
async fn an_identifier_this_service_reads_itself_is_refused_in_its_familys_own_sentence() {
    let emu = emulator();
    for case in cases() {
        assert_row(&emu, &case).await;
    }
}

/// RULE, the disclosure half: the family's sentence carries NOTHING of the request — not the
/// value submitted, not the member that carried it, not the expression that member declares
/// — which is what tells it apart from a constraint violation for a client branching on the
/// shape of the message.
#[tokio::test]
async fn the_familys_sentence_carries_no_part_of_the_request() {
    let emu = emulator();
    for case in cases() {
        if !matches!(case.expect, Expect::Sentence(_)) {
            continue;
        }
        let reply = emu.call(case.method, &case.path, case.body.clone()).await;
        let answered = message(&reply);
        for forbidden in [
            "validation error",
            "failed to satisfy constraint",
            "regular expression pattern",
            "arn:aws",
            "policyArn",
            "jobIdentifier",
            "programIdentifier",
            ACCOUNT,
            REGION,
        ] {
            assert!(
                !answered.contains(forbidden),
                "case {:?}: the sentence must not carry {forbidden:?}, got {answered:?}",
                case.case
            );
        }
    }
}

/// RULE, the catalog half: every entry is keyed by the expression the MODEL declares for the
/// shape reached at the member, so an entry that drifts from the model reaches nothing. Each
/// expression is compared against the one this suite reads off the model for the same shape.
#[test]
fn every_catalogued_form_is_the_expression_the_model_declares() {
    // (the shape, the expression the model declares for it, the sentence it answers)
    let rows: &[(&str, String, &str)] = &[
        (
            "AutomatedReasoningPolicyArn",
            format!("^{POLICY_ARN_EXPRESSION}$"),
            POLICY_ARN_UNREADABLE,
        ),
        (
            "ModelInvocationJobIdentifier",
            format!("^{JOB_IDENTIFIER_EXPRESSION}$"),
            JOB_ARN_INVALID,
        ),
        (
            "TrustedAccessProgramIdentifier",
            format!("^{PROGRAM_IDENTIFIER_EXPRESSION}$"),
            PROGRAM_IDENTIFIER_INVALID,
        ),
    ];
    for (shape, expression, sentence) in rows {
        let found = bedrock::state::self_read_identifier(expression);
        assert!(
            found.is_some_and(|entry| entry.sentence == *sentence),
            "case {shape}: the catalog must answer {sentence:?} for the expression the model \
             declares, got {found:?}"
        );
    }
    assert_eq!(
        bedrock::state::SELF_READ_IDENTIFIER_SHAPES.len(),
        rows.len(),
        "every catalogued form must be pinned by a row of this suite, and the catalog holds \
         {:?}",
        bedrock::state::SELF_READ_IDENTIFIER_SHAPES
    );
}
