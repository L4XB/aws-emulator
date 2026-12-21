// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH refusal Secrets Manager answers a malformed request with,
//! driven over the wire through the multi-service router.
//!
//! The rules under test, each a property of a CLASS of requests rather than of one
//! recorded request:
//!
//! * an identifier past the size a `SecretId` may be is refused for its SIZE, with the
//!   service's own parameter refusal, at every operation addressed to a secret; a shorter
//!   identifier is judged by what it IS;
//! * a `Name` outside the characters a name is stated to be built from is a value that
//!   failed the rules for that member (the constraint refusal stating the set), while a
//!   name built from them that a caller may not have — the reserved `<service>!<name>`
//!   namespace — is the create's own parameter refusal;
//! * a `rate()` rotation interval is held to the bounds of the UNIT it states, and each
//!   unit's refusal states both of its bounds;
//! * an enumerated type's admitted values are stated in the order the service states that
//!   set, whatever order the model declares them in;
//! * several requirements of ONE member are stated with the EXPRESSION it must match
//!   first;
//! * a create answers the version id it stakes, then the name it was asked for, then the
//!   rest of the request.
//!
//! Every test is a TABLE over what its rule generalises — the operation, the length of an
//! identifier at each published bound and one past it, which rule a name breaks, the unit
//! and the magnitude of an interval, and which pair of faults one request carries.

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    rate_in_days_out_of_bounds_message, rate_in_hours_out_of_bounds_message,
    secret_already_exists_message, system_tag_message, BOTH_SECRET_VALUES_MESSAGE,
    INVALID_CREATE_SECRET_NAME_MESSAGE, INVALID_SECRET_NAME_MESSAGE,
    MISSING_CLIENT_REQUEST_TOKEN_MESSAGE, MIN_ROTATION_INTERVAL_HOURS,
    ROTATION_INTERVAL_DAYS_CEILING, ROTATION_INTERVAL_DAYS_FLOOR,
    ROTATION_INTERVAL_HOURS_CEILING, SECRET_ID_SIZE_LIMIT, SECRET_ID_TOO_LONG_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::secret_client_request_token::{call, emulator, fresh_token, ok, refusal};
use crate::secret_rotation::LAMBDA_ARN;

/// The wire error codes this suite asserts: the constraint refusal the framework envelope
/// carries, and the two of this service's own modelled errors the rows below state.
const CONSTRAINT: &str = "ValidationException";
const PARAMETER: &str = "InvalidParameterException";
const REQUEST: &str = "InvalidRequestException";
const EXISTS: &str = "ResourceExistsException";

/// Send one request that must be refused with a 400, and return its code and message.
async fn err(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    case: &str,
) -> (String, String) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {status} with body {parsed}"
    );
    refusal(&parsed)
}

/// Assert the code and the message one refusal carries.
fn refused(case: &str, answered: (String, String), code: &str, message: &str) {
    assert_eq!(
        (answered.0.as_str(), answered.1.as_str()),
        (code, message),
        "case {case:?}: expected {code} {message:?}, got {answered:?}"
    );
}

/// A string of `length` repetitions of `character`, for the identifiers and names whose
/// LENGTH is what a row is about.
fn run(character: &str, length: usize) -> String {
    character.repeat(length)
}

/// Create a secret holding one value, named by the caller.
async fn create(router: &MultiServiceRouter, name: &str, case: &str) {
    ok(
        router,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": "the-current-value",
            "ClientRequestToken": fresh_token(),
        }),
        case,
    )
    .await;
}

/// RULE: an identifier LONGER than the size a `SecretId` may be is refused for its size,
/// with the service's own parameter refusal and the one sentence naming the member; an
/// identifier within that size is judged by what it is, so one that is neither an ARN nor a
/// name it could create carries the sentence stating what a name may be built from.
///
/// The rows run over the LENGTH at the bound and either side of it — including a length
/// past `SecretIdType`'s own modelled ceiling, which the request boundary answers rather
/// than the handler — and over the operations addressed to one secret, since the size is a
/// property of the member and not of the operation.
#[tokio::test]
async fn an_identifier_past_the_size_a_secret_id_may_be_is_refused_for_its_size() {
    // (case, how long the identifier is, the code and the sentence it is refused with)
    let lengths: &[(&str, usize, &str, &str)] = &[
        (
            "one short of the size limit",
            SECRET_ID_SIZE_LIMIT - 1,
            CONSTRAINT,
            INVALID_SECRET_NAME_MESSAGE,
        ),
        (
            "at the size limit",
            SECRET_ID_SIZE_LIMIT,
            PARAMETER,
            SECRET_ID_TOO_LONG_MESSAGE,
        ),
        (
            "one past the size limit",
            SECRET_ID_SIZE_LIMIT + 1,
            PARAMETER,
            SECRET_ID_TOO_LONG_MESSAGE,
        ),
        (
            // `SecretIdType` is modelled @length 1..2048, so this one breaks the model's
            // own ceiling as well: the answer is the same refusal.
            "past the modelled ceiling too",
            SECRET_ID_SIZE_LIMIT * 2,
            PARAMETER,
            SECRET_ID_TOO_LONG_MESSAGE,
        ),
    ];
    let operations: &[(&str, Value)] = &[
        ("DescribeSecret", json!({})),
        ("GetSecretValue", json!({})),
        ("DeleteSecret", json!({})),
        ("ListSecretVersionIds", json!({})),
        ("DeleteResourcePolicy", json!({})),
        ("GetResourcePolicy", json!({})),
    ];

    let router = emulator();
    create(&router, "sized-identifiers", "setup").await;
    for (length_case, length, code, message) in lengths {
        let secret_id = run("a", *length);
        for (operation, extra) in operations {
            let case = format!("{operation} with an identifier {length_case}");
            let mut body = extra.clone();
            body["SecretId"] = json!(secret_id);
            let answered = err(&router, operation, &body, &case).await;
            refused(&case, answered, code, message);
        }
    }
}

/// RULE: `CreateSecret` answers a `Name` outside the characters a name is stated to be
/// built from with the constraint refusal stating that set, and a name BUILT from them that
/// this create may not have — the reserved `<service>!<name>` namespace, which is the
/// owning service's own create to carry — with its modelled parameter refusal.
///
/// The rows run over which rule the name breaks and over the shape of the offending part:
/// the character set by punctuation, by a non-ASCII letter and by an ARN-shaped name, and
/// the reserved namespace by the prefixes different services name their secrets under.
#[tokio::test]
async fn a_create_separates_a_name_outside_the_character_set_from_one_it_may_not_have() {
    // (case, the Name the create carries, the code and the sentence it is refused with)
    let refusals: &[(&str, String, &str, &str)] = &[
        (
            "a space",
            "my secret".to_string(),
            CONSTRAINT,
            INVALID_SECRET_NAME_MESSAGE,
        ),
        (
            "a percent sign",
            "my%secret".to_string(),
            CONSTRAINT,
            INVALID_SECRET_NAME_MESSAGE,
        ),
        (
            "a non-ascii letter",
            "Ünicorn".to_string(),
            CONSTRAINT,
            INVALID_SECRET_NAME_MESSAGE,
        ),
        (
            "an ARN-shaped name",
            "arn:aws:secretsmanager:::secret:x".to_string(),
            CONSTRAINT,
            INVALID_SECRET_NAME_MESSAGE,
        ),
        (
            "a database service's reserved prefix",
            "rds!db-ABCDEFGHIJ".to_string(),
            PARAMETER,
            INVALID_CREATE_SECRET_NAME_MESSAGE,
        ),
        (
            "an event bus service's reserved prefix",
            "events!connection/emu/one".to_string(),
            PARAMETER,
            INVALID_CREATE_SECRET_NAME_MESSAGE,
        ),
        (
            "the mark with no service before it",
            "!db-ABCDEFGHIJ".to_string(),
            PARAMETER,
            INVALID_CREATE_SECRET_NAME_MESSAGE,
        ),
        (
            "the mark inside an otherwise ordinary name",
            "ordinary!name".to_string(),
            PARAMETER,
            INVALID_CREATE_SECRET_NAME_MESSAGE,
        ),
    ];

    let router = emulator();
    for (case, name, code, message) in refusals {
        let answered = err(
            &router,
            "CreateSecret",
            &json!({
                "Name": name,
                "SecretString": "v",
                "ClientRequestToken": fresh_token(),
            }),
            case,
        )
        .await;
        refused(case, answered, code, message);
    }

    // The contrast: every character the set states, in a name a caller may have, is
    // created — so the rows above are refused for the rule each names and not for being
    // punctuated at all.
    let accepted = "a-name_1.2+3=4@5/6";
    let created = ok(
        &router,
        "CreateSecret",
        &json!({
            "Name": accepted,
            "SecretString": "v",
            "ClientRequestToken": fresh_token(),
        }),
        "a name built from the stated set",
    )
    .await;
    assert_eq!(
        created.get("Name").and_then(Value::as_str),
        Some(accepted),
        "case \"a name built from the stated set\": expected the stored Name back, got {created}"
    );
}

/// RULE: a `rate()` rotation interval is held to the bounds of the unit it states — at
/// least four hours and less than a day for a rate in hours, and more than nothing and less
/// than the thousand-day ceiling for a rate in days — and each unit's refusal is one
/// sentence stating both of its bounds, whichever of them the rate fell outside.
///
/// The rows run over the unit and over the magnitude at each published bound and one past
/// it.
#[tokio::test]
async fn a_rate_schedule_is_held_to_the_bounds_of_the_unit_it_states() {
    let hours_refusal = rate_in_hours_out_of_bounds_message();
    let days_refusal = rate_in_days_out_of_bounds_message();
    // (case, the expression the rules state, the sentence it is refused with or None for
    // an interval the service schedules)
    let rows: Vec<(String, String, Option<&str>)> = vec![
        (
            "no hours at all".to_string(),
            "rate(0 hours)".to_string(),
            Some(hours_refusal.as_str()),
        ),
        (
            "one hour short of the floor".to_string(),
            format!("rate({} hours)", MIN_ROTATION_INTERVAL_HOURS - 1),
            Some(hours_refusal.as_str()),
        ),
        (
            "at the four-hour floor".to_string(),
            format!("rate({MIN_ROTATION_INTERVAL_HOURS} hours)"),
            None,
        ),
        (
            "one hour short of the ceiling".to_string(),
            format!("rate({} hours)", ROTATION_INTERVAL_HOURS_CEILING - 1),
            None,
        ),
        (
            "at the ceiling the hours stop short of".to_string(),
            format!("rate({ROTATION_INTERVAL_HOURS_CEILING} hours)"),
            Some(hours_refusal.as_str()),
        ),
        (
            "one hour past that ceiling".to_string(),
            format!("rate({} hours)", ROTATION_INTERVAL_HOURS_CEILING + 1),
            Some(hours_refusal.as_str()),
        ),
        (
            "no days at all".to_string(),
            format!("rate({ROTATION_INTERVAL_DAYS_FLOOR} days)"),
            Some(days_refusal.as_str()),
        ),
        (
            "one day, the shortest a rate in days states".to_string(),
            format!("rate({} day)", ROTATION_INTERVAL_DAYS_FLOOR + 1),
            None,
        ),
        (
            "one day short of the thousand-day ceiling".to_string(),
            format!("rate({} days)", ROTATION_INTERVAL_DAYS_CEILING - 1),
            None,
        ),
        (
            "at the thousand-day ceiling".to_string(),
            format!("rate({ROTATION_INTERVAL_DAYS_CEILING} days)"),
            Some(days_refusal.as_str()),
        ),
        (
            "one day past that ceiling".to_string(),
            format!("rate({} days)", ROTATION_INTERVAL_DAYS_CEILING + 1),
            Some(days_refusal.as_str()),
        ),
    ];

    let router = emulator();
    for (index, (case, expression, sentence)) in rows.iter().enumerate() {
        let name = format!("rated-{index}");
        create(&router, &name, case).await;
        let body = json!({
            "SecretId": name,
            "RotationLambdaARN": LAMBDA_ARN,
            "RotationRules": {"ScheduleExpression": expression},
            // Nothing is staged, so the row is about the schedule alone.
            "RotateImmediately": false,
        });
        match sentence {
            Some(sentence) => {
                let answered = err(&router, "RotateSecret", &body, case).await;
                refused(case, answered, PARAMETER, sentence);
            }
            None => {
                let (status, parsed) = call(&router, "RotateSecret", &body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected {expression} to be scheduled, got {status} with \
                     body {parsed}"
                );
            }
        }
    }
}

/// RULE: a clause stating the values an enumerated type admits lists them in the order the
/// SERVICE states that set, which is a property of the type rather than of the request —
/// the rejected value is the request's, the bracketed set is not.
///
/// The rows differ along the rejected value, including one that differs from an admitted
/// value only in case.
#[tokio::test]
async fn the_replica_restriction_set_is_stated_in_the_order_the_service_states_it() {
    let router = emulator();
    create(&router, "restricted", "setup").await;
    for value in ["AnyOrg", "sameorg", ""] {
        let case = format!("a replica restriction of {value:?}");
        let answered = err(
            &router,
            "AssociateCrossAccountReplica",
            &json!({
                "SecretId": "restricted",
                "CrossAccountReplicaARN":
                    "arn:aws:secretsmanager:us-west-2:123456789012:secret:replica-AbCdEf",
                "ReplicaRestriction": value,
            }),
            &case,
        )
        .await;
        refused(
            &case,
            answered,
            CONSTRAINT,
            &format!(
                "1 validation error detected: Value '{value}' at 'replicaRestriction' failed to \
                 satisfy constraint: Member must satisfy enum value set: [NoRestriction, SameOrg]"
            ),
        );
    }
}

/// RULE: where one member broke several of its requirements, the clauses state the
/// EXPRESSION the value must match before the bounds on it — the expression is the shape of
/// the value and every other requirement is a measure of it.
///
/// The rows run over which requirements one value breaks: both at once, the expression
/// alone, and a bound alone.
#[tokio::test]
async fn several_requirements_of_one_member_state_the_expression_first() {
    // The requirements `ResourcePolicyNameType` declares for `PolicyName`
    // (`smithy_query(query="operation",operation="DeleteResourcePolicy")`: @length 1..64,
    // @pattern "^[0-9A-Za-z\\-\\_]+$").
    const POLICY_NAME_MAX: usize = 64;
    let pattern_clause = |value: &str| {
        format!(
            "Value '{value}' at 'policyName' failed to satisfy constraint: Member must satisfy \
             regular expression pattern: [0-9A-Za-z\\-\\_]+"
        )
    };
    let length_clause = |value: &str, requirement: &str| {
        format!(
            "Value '{value}' at 'policyName' failed to satisfy constraint: Member must have \
             length {requirement}"
        )
    };
    let over_long = run("p", POLICY_NAME_MAX + 1);
    // A clause echoes the value only up to the bound this service holds an echo to, and
    // states that bounded prefix followed by the service's own elision marker — a value
    // that broke a MAXIMUM is by definition longer than the member may hold (the table of
    // those choices lives in this service's `validation` module).
    let echoed_over_long = format!("{} ...", run("p", 64));
    // (case, the PolicyName the request carries, the whole sentence it is refused with)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a name breaking both the expression and the floor",
            String::new(),
            format!(
                "2 validation errors detected: {}; {}",
                pattern_clause(""),
                length_clause("", "greater than or equal to 1")
            ),
        ),
        (
            "a name breaking the expression alone",
            "policy name".to_string(),
            format!("1 validation error detected: {}", pattern_clause("policy name")),
        ),
        (
            "a name breaking the ceiling alone",
            over_long.clone(),
            format!(
                "1 validation error detected: {}",
                length_clause(
                    &echoed_over_long,
                    &format!("less than or equal to {POLICY_NAME_MAX}")
                )
            ),
        ),
    ];

    let router = emulator();
    create(&router, "policy-names", "setup").await;
    for (case, policy_name, sentence) in &rows {
        let answered = err(
            &router,
            "DeleteResourcePolicy",
            &json!({"SecretId": "policy-names", "PolicyName": policy_name}),
            case,
        )
        .await;
        refused(case, answered, CONSTRAINT, sentence);
    }
}

/// RULE: a create answers the version id it stakes first, then the NAME it was asked for,
/// and only then the rest of what the request carried — a caller whose request is also
/// malformed is told the name is taken, which is what sends it to read the existing secret
/// or to pick another name.
///
/// The rows run over which pair of faults one request carries and over whether the name is
/// one the account already holds a secret under.
#[tokio::test]
async fn a_create_answers_the_staked_version_then_the_taken_name_then_the_rest() {
    let router = emulator();
    let taken = "already-held";
    create(&router, taken, "setup").await;
    let reserved_tag = "aws:reserved";
    let both_values = |name: &str| {
        json!({
            "Name": name,
            "SecretString": "v",
            "SecretBinary": "dg==",
            "ClientRequestToken": fresh_token(),
        })
    };
    let reserved_tagged = |name: &str| {
        json!({
            "Name": name,
            "SecretString": "v",
            "ClientRequestToken": fresh_token(),
            "Tags": [{"Key": reserved_tag, "Value": "v"}],
        })
    };

    // (case, the create's body, the code and the sentence it is answered with)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "no token on a name the account already holds",
            json!({"Name": taken, "SecretString": "v", "SecretBinary": "dg=="}),
            REQUEST,
            MISSING_CLIENT_REQUEST_TOKEN_MESSAGE.to_string(),
        ),
        (
            "both value members on a name the account already holds",
            both_values(taken),
            EXISTS,
            secret_already_exists_message(taken),
        ),
        (
            "a reserved tag key on a name the account already holds",
            reserved_tagged(taken),
            EXISTS,
            secret_already_exists_message(taken),
        ),
        (
            "both value members on a free name",
            both_values("free-both-values"),
            PARAMETER,
            BOTH_SECRET_VALUES_MESSAGE.to_string(),
        ),
        (
            "a reserved tag key on a free name",
            reserved_tagged("free-reserved-tag"),
            PARAMETER,
            system_tag_message(reserved_tag),
        ),
    ];

    for (case, body, code, sentence) in &rows {
        let answered = err(&router, "CreateSecret", body, case).await;
        refused(case, answered, code, sentence);
    }

    // Nothing above was stored: the secret the rows share is still the one the setup
    // created, and no row's own name became a secret.
    for name in ["free-both-values", "free-reserved-tag"] {
        let (status, parsed) = call(&router, "DescribeSecret", &json!({"SecretId": name})).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected a refused create to store nothing, got {status} with body \
             {parsed}"
        );
    }
}
