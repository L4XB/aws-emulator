// SPDX-License-Identifier: CC0-1.0

//! The refusal of a value the tag plane's `Arn` member cannot be read as an ARN from.
//!
//! RULE under test: a value carried on the member whose value is the resource ITSELF — the
//! member this model names `Arn` and targets at its generic ARN shape (`len 20..1600`,
//! pattern `^arn:\S+$`) — is refused, before anything is looked up or written, with this
//! service's own modelled `InvalidRequestException` (HTTP 400) stating `Invalid ARN: ` and
//! the value the request carried, whenever that value is not an Amazon Resource Name: it
//! breaks the member's declared expression, falls outside its declared length bounds, or is
//! not a well-formed resource ARN. The framework's synthetic `ValidationException`, which no
//! operation of this model declares, never reaches such a caller, and such a request is never
//! served.
//!
//! The rows differ along what that rule generalises over: the OPERATION the member is bound
//! to (every one of this model's that takes it), and HOW the value fails — the scheme
//! (absent, another one, the wrong case), the field count, an empty field the form requires,
//! whitespace, and each side of each declared length bound. The accepted side is asserted
//! beside it, so the refusal cannot swallow the ARNs the plane serves.
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`], so what is
//! asserted is what an SDK sees.

use serde_json::{json, Value};

use crate::harness::{member_of, Emulator, ACCOUNT, REGION};

/// `Arn`'s modelled length bounds, from
/// `smithy_query(query="shape",shape="com.amazonaws.transfer#Arn")`: `len 20..1600`.
const ARN_MIN_LENGTH: usize = 20;
const ARN_MAX_LENGTH: usize = 1600;

/// This service's own client error for a malformed request
/// (`smithy_query(query="shape",shape="com.amazonaws.transfer#InvalidRequestException")`:
/// `@error("client")`, `@httpError(400)`).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The shortest well-formed resource ARN form there is: a partition-global, account-less
/// ARN, whose resource field is what [`sized_arn`] pads to reach a stated length.
const SHORTEST_ARN_FORM: &str = "arn:aws:s3:::";

/// A well-formed ARN whose resource field is padded to make the whole value exactly
/// `characters` characters long.
fn sized_arn(characters: usize) -> String {
    assert!(
        characters > SHORTEST_ARN_FORM.len(),
        "a padded ARN cannot be shorter than its own prefix plus a resource"
    );
    format!(
        "{SHORTEST_ARN_FORM}{}",
        "b".repeat(characters - SHORTEST_ARN_FORM.len())
    )
}

/// Every request of the tag plane, each carrying `arn` as the resource it addresses: the
/// operations this model binds the resource-ARN member to.
fn tag_plane_requests(arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("ListTagsForResource", json!({"Arn": arn})),
        (
            "TagResource",
            json!({"Arn": arn, "Tags": [{"Key": "env", "Value": "prod"}]}),
        ),
        ("UntagResource", json!({"Arn": arn, "TagKeys": ["env"]})),
    ]
}

/// The values this service cannot read as a resource ARN, each with why.
fn values_that_are_not_an_arn() -> Vec<(&'static str, String)> {
    vec![
        (
            "a resource reference with no scheme at all",
            "transfer:server/s-0123456789abcdef0".to_string(),
        ),
        (
            "another scheme",
            "urn:aws:transfer::profile/p-0123456789abcdef0".to_string(),
        ),
        (
            "the scheme in upper case, which the expression is case-sensitive about",
            "ARN:aws:transfer::profile/p-0123456789abcdef0".to_string(),
        ),
        (
            "too few fields to be read as an ARN",
            format!("arn:aws:transfer:{}", "x".repeat(140)),
        ),
        (
            "too few fields, and past the declared maximum as well",
            format!("arn:aws:transfer:{}", "x".repeat(ARN_MAX_LENGTH)),
        ),
        (
            "an empty partition",
            format!("arn::transfer:{REGION}:{ACCOUNT}:server/s-0123456789abcdef0"),
        ),
        (
            "an empty vendor",
            format!("arn:aws::{REGION}:{ACCOUNT}:server/s-0123456789abcdef0"),
        ),
        (
            "an empty resource",
            format!("arn:aws:transfer:{REGION}:{ACCOUNT}:"),
        ),
        (
            "whitespace inside the resource, which the expression forbids",
            format!("arn:aws:transfer:{REGION}:{ACCOUNT}:server/s 0123456789abcde"),
        ),
        (
            "one character under the declared minimum",
            sized_arn(ARN_MIN_LENGTH - 1),
        ),
        (
            "one character over the declared maximum",
            sized_arn(ARN_MAX_LENGTH + 1),
        ),
        (
            "far past the declared maximum",
            sized_arn(ARN_MAX_LENGTH * 4),
        ),
    ]
}

/// RULE: every operation of the tag plane refuses a value its `Arn` member cannot be read as
/// an ARN from with HTTP 400, `InvalidRequestException`, and `Invalid ARN: ` followed by the
/// value the request carried, verbatim.
#[tokio::test]
async fn a_value_that_is_no_arn_is_refused_with_the_class_and_the_value() {
    let emulator = Emulator::new();

    for (why, value) in values_that_are_not_an_arn() {
        for (operation, request) in tag_plane_requests(&value) {
            let case = format!("{operation}: {why}");
            let answer = emulator.call(operation, request).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with body {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected {INVALID_REQUEST_EXCEPTION}, got body {}",
                answer.body
            );
            let stated = member_of(&answer.body, "Message")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                stated,
                format!("Invalid ARN: {value}"),
                "case {case:?}: expected the class and the submitted value, got {stated:?}"
            );
        }
    }
}

/// RULE, the accepted side: a value that IS a well-formed resource ARN within the member's
/// declared bounds reaches the operation, so the refusal above cannot swallow the ARNs the
/// tag plane serves — a read answers 200 (it models no not-found, so an ARN nothing answers
/// to simply has no tags) and a write answers the modelled not-found for an ARN no stored
/// resource carries, never an ARN refusal.
///
/// The rows span an ARN of this service, an ARN of another service, a partition-global ARN,
/// an ARN in another partition, the `type:id` resource form, and each declared length bound
/// exactly.
#[tokio::test]
async fn a_well_formed_arn_within_the_bounds_reaches_the_operation() {
    let emulator = Emulator::new();

    let rows: Vec<(&str, String)> = vec![
        (
            "an ARN of this service naming a server",
            format!("arn:aws:transfer:{REGION}:{ACCOUNT}:server/s-fffffffffffffffff"),
        ),
        (
            "an ARN of another service entirely",
            "arn:aws:s3:::tag-plane-bucket".to_string(),
        ),
        (
            "an ARN in another partition",
            format!("arn:aws-cn:transfer:cn-north-1:{ACCOUNT}:server/s-fffffffffffffffff"),
        ),
        (
            "a resource field written in the type:id form",
            format!("arn:aws:transfer:{REGION}:{ACCOUNT}:server:s-fffffffffffffffff"),
        ),
        ("exactly the declared minimum", sized_arn(ARN_MIN_LENGTH)),
        ("exactly the declared maximum", sized_arn(ARN_MAX_LENGTH)),
    ];

    for (case, arn) in rows {
        let listed = emulator
            .call("ListTagsForResource", json!({"Arn": &arn}))
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected the read to be served, got {} with body {}",
            listed.status, listed.body
        );
        assert_eq!(
            member_of(&listed.body, "Arn").as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the requested Arn echoed, got {}",
            listed.body
        );

        for (operation, request) in tag_plane_requests(&arn)
            .into_iter()
            .filter(|(operation, _)| *operation != "ListTagsForResource")
        {
            let answer = emulator.call(operation, request).await;
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: expected {operation} to reach the lookup, got {}",
                answer.body
            );
        }
    }
}

/// RULE, applied where the resource EXISTS: a tag write and a read addressed at the ARN a
/// resource's own reader reports are served, and the set written is the set read back — so
/// the ARN gate sits in front of the plane rather than in it.
#[tokio::test]
async fn the_gate_leaves_the_tag_plane_of_a_stored_resource_untouched() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;
    let described = emulator
        .call("DescribeServer", json!({"ServerId": &server_id}))
        .await;
    let arn = member_of(described.body.get("Server").unwrap_or(&Value::Null), "Arn")
        .as_str()
        .expect("the created server reports its Arn")
        .to_string();

    let written = emulator
        .call(
            "TagResource",
            json!({"Arn": &arn, "Tags": [{"Key": "env", "Value": "prod"}]}),
        )
        .await;
    assert_eq!(
        written.status, 200,
        "case \"a stored server\": expected TagResource 200, got {} with body {}",
        written.status, written.body
    );

    let listed = emulator
        .call("ListTagsForResource", json!({"Arn": &arn}))
        .await;
    assert_eq!(
        member_of(&listed.body, "Tags"),
        &json!([{"Key": "env", "Value": "prod"}]),
        "case \"a stored server\": expected the written set read back, got {}",
        listed.body
    );
}
