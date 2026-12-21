// SPDX-License-Identifier: CC0-1.0

//! WHICH values a conditional delete's `If-Match` names an entity tag with — and what the
//! delete answers for a value that names none.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour — status, error code, message, the contextual members — and what the key holds
//! afterwards.
//!
//! The rule under test, from the member that carries the condition: "deletes the object if the
//! ETag (entity tag) value provided during the delete operation matches the ETag of the object
//! in S3. If the ETag values do not match, the operation returns a `412 Precondition Failed`
//! error", and "`If-Match` does accept a string value of an '*' (asterisk) character to denote
//! a match of any ETag" (`DeleteObjectRequest$IfMatch`). So the value is ONE entity tag or the
//! wildcard:
//!
//! * the one tag may be sent with or without the double quotes HTTP's quoted-string syntax
//!   wraps a tag in, and it is matched against the object's own tag;
//! * a value that names no single tag — a comma-separated list of candidates, a tag marked
//!   weak — is a condition that does not hold: 412, and nothing of the key is removed. A
//!   delete that answers 204 for such a value has removed the object the caller was guarding;
//! * a value that is EMPTY carries no tag to compare at all, which is a field the request
//!   could not state rather than a comparison that failed: 400 `InvalidArgument` with the
//!   sentence that condition publishes and the `<ArgumentName>` naming the field the caller
//!   has to fill in or drop. The empty QUOTED STRING is empty too — the quotes are HTTP's
//!   syntax, not part of the tag.
//!
//! The rows span what the rule generalises over: how the value spells the tag (quoted,
//! unquoted, the wildcard), how it fails to name one (a list whose first candidate is the
//! object's own tag, a list whose last one is, a weak tag), and how it is empty (nothing at
//! all, whitespace, the empty quoted string).

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"conditional-delete-value-subject";

/// The field the condition arrives on, as the model binds it
/// (`smithy_query(query="operation",operation="DeleteObject")` reports
/// `IfMatch: {httpHeader: "If-Match"}`), which is also what the refusal of an empty one names.
const IF_MATCH: &str = "If-Match";

/// The code S3 answers a request field carrying a value it cannot accept with, and the
/// sentence it answers an empty condition with — fixed text naming the field.
const INVALID_ARGUMENT_CODE: &str = "InvalidArgument";
/// See [`INVALID_ARGUMENT_CODE`].
const EMPTY_CONDITION_MESSAGE: &str =
    "The value provided for the If-Match query parameter cannot be empty for this API.";

/// The code and the fixed sentence S3 answers a condition that was judged and did not hold
/// with.
const PRECONDITION_FAILED_CODE: &str = "PreconditionFailed";
/// See [`PRECONDITION_FAILED_CODE`].
const PRECONDITION_FAILED_MESSAGE: &str =
    "At least one of the pre-conditions you specified did not hold";

/// An entity tag of the shape S3 reports that no object of these fixtures carries.
const FOREIGN_TAG: &str = "\"deadbeefdeadbeefdeadbeefdeadbeef\"";

/// `DELETE /<bucket>/<key>` carrying `If-Match: <value>`.
async fn conditional_delete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    value: &str,
) -> Answer {
    send(
        router,
        "DELETE",
        &format!("/{name}/{key}"),
        &[(IF_MATCH, value)],
        "",
    )
    .await
}

/// How a row spells the value of its condition, given the object's own entity tag.
enum Value {
    /// The object's own tag, as a read reports it.
    Quoted,
    /// That same tag without the quotes HTTP wraps it in — the same tag by value.
    Unquoted,
    /// The wildcard, which "denote[s] a match of any ETag".
    Wildcard,
    /// A tag of the right shape that is no object's.
    Foreign,
    /// A comma-separated LIST holding the object's own tag among others, which names no ONE
    /// tag.
    ListHoldingTheTag,
    /// The same list the other way round, so the position of the object's own tag in it
    /// cannot be what decides the answer.
    ListEndingInTheTag,
    /// The object's own tag marked WEAK, which names no tag a condition on `If-Match` can be
    /// met by.
    Weak,
    /// Literal text the row carries as it is — the empty forms.
    Literal(&'static str),
}

impl Value {
    /// The header value this row sends for an object whose entity tag is `tag`.
    fn spelled(&self, tag: &str) -> String {
        match self {
            Self::Quoted => tag.to_string(),
            Self::Unquoted => tag.trim_matches('"').to_string(),
            Self::Wildcard => "*".to_string(),
            Self::Foreign => FOREIGN_TAG.to_string(),
            Self::ListHoldingTheTag => format!("{tag}, {FOREIGN_TAG}"),
            Self::ListEndingInTheTag => format!("{FOREIGN_TAG}, {tag}"),
            Self::Weak => format!("W/{tag}"),
            Self::Literal(text) => (*text).to_string(),
        }
    }
}

/// What the delete answers a row's value with.
enum Answered {
    /// Carried out: 204, and the key holds nothing afterwards.
    CarriedOut,
    /// Refused as a condition that did not hold: 412, and the object survives.
    Unmet,
    /// Refused as a field that states no condition: 400 `InvalidArgument`, and the object
    /// survives.
    Empty,
}

#[tokio::test]
async fn a_conditional_delete_names_one_entity_tag_or_the_wildcard() {
    let router = router();
    let name = "conditional-delete-values";
    bucket(&router, name).await;

    let rows: Vec<(&str, Value, Answered)> = vec![
        ("the object's own tag, quoted", Value::Quoted, Answered::CarriedOut),
        ("the object's own tag, unquoted", Value::Unquoted, Answered::CarriedOut),
        ("the wildcard, which matches any tag", Value::Wildcard, Answered::CarriedOut),
        ("a tag that is no object's", Value::Foreign, Answered::Unmet),
        (
            "a list whose first candidate is the object's own tag",
            Value::ListHoldingTheTag,
            Answered::Unmet,
        ),
        (
            "a list whose last candidate is the object's own tag",
            Value::ListEndingInTheTag,
            Answered::Unmet,
        ),
        ("the object's own tag marked weak", Value::Weak, Answered::Unmet),
        ("a value carrying nothing at all", Value::Literal(""), Answered::Empty),
        ("a value carrying only whitespace", Value::Literal(" "), Answered::Empty),
        (
            "the empty quoted string, which spells no tag",
            Value::Literal("\"\""),
            Answered::Empty,
        ),
    ];

    for (index, (case, value, answered)) in rows.iter().enumerate() {
        // A key of its own per row, so what one row deleted cannot change the next.
        let key = format!("conditioned/row-{index}.bin");
        let stored = put_object(&router, name, &key, BODY, &[]).await;
        assert_eq!(
            stored.status, 200,
            "case {case:?}: the fixture write must succeed, got {} with body {:?}",
            stored.status,
            text(&stored)
        );
        let tag = stored
            .header("etag")
            .unwrap_or_else(|| panic!("case {case:?}: a stored object reports its entity tag"));

        let spelled = value.spelled(&tag);
        let answer = conditional_delete(&router, name, &key, &spelled).await;
        let after = get_object(&router, name, &key, "", &[]).await;

        match answered {
            Answered::CarriedOut => {
                assert_eq!(
                    answer.status, 204,
                    "case {case:?}: the value names the object's tag, so the delete is carried \
                     out, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                assert_eq!(
                    after.status, 404,
                    "case {case:?}: the key must hold nothing afterwards, got {}",
                    after.status
                );
            }
            Answered::Unmet => {
                assert_eq!(
                    answer.status, 412,
                    "case {case:?}: the value names no one tag the object carries, so the delete \
                     is refused, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                assert_eq!(
                    answer.error_code(),
                    PRECONDITION_FAILED_CODE,
                    "case {case:?}: expected the code {PRECONDITION_FAILED_CODE}, got {:?}",
                    answer.error_code()
                );
                assert_eq!(
                    answer.error_message(),
                    PRECONDITION_FAILED_MESSAGE,
                    "case {case:?}: expected the published sentence, got {:?}",
                    answer.error_message()
                );
                // The sentence says only that "at least one" condition failed, so the
                // `<Condition>` is what names the field that did.
                assert_eq!(
                    answer.element("Condition").as_deref(),
                    Some(IF_MATCH),
                    "case {case:?}: the refusal must name the condition that failed, got {:?} in \
                     body {:?}",
                    answer.element("Condition"),
                    text(&answer)
                );
                assert_eq!(
                    after.status, 200,
                    "case {case:?}: a refused delete must leave the object exactly as it was, got \
                     {}",
                    after.status
                );
                assert_eq!(
                    after.body.as_ref(),
                    BODY,
                    "case {case:?}: the surviving object must hold the bytes it was written with"
                );
            }
            Answered::Empty => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: a field carrying no tag states no condition, got {} with body \
                     {:?}",
                    answer.status,
                    text(&answer)
                );
                assert_eq!(
                    answer.error_code(),
                    INVALID_ARGUMENT_CODE,
                    "case {case:?}: expected the code {INVALID_ARGUMENT_CODE}, got {:?}",
                    answer.error_code()
                );
                assert_eq!(
                    answer.error_message(),
                    EMPTY_CONDITION_MESSAGE,
                    "case {case:?}: expected the published sentence, got {:?}",
                    answer.error_message()
                );
                assert_eq!(
                    answer.element("ArgumentName").as_deref(),
                    Some(IF_MATCH),
                    "case {case:?}: the refusal must name the field, got {:?} in body {:?}",
                    answer.element("ArgumentName"),
                    text(&answer)
                );
                assert_eq!(
                    after.status, 200,
                    "case {case:?}: a refused delete must leave the object exactly as it was, got \
                     {}",
                    after.status
                );
            }
        }
    }
}
