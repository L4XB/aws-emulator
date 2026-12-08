// SPDX-License-Identifier: CC0-1.0

//! The published restrictions on a BUCKET's tag set, and what attribute-based access control
//! does to the plane that writes one.
//!
//! The rules under test:
//!
//! * **A tag key in the namespace AWS keeps for its own tags is refused however it is
//!   spelled.** "You can't edit, delete, or add tags with the `aws:` prefix" (AWS *Tagging
//!   your resources*, *Tag restrictions*) reserves the PREFIX, not one spelling of it, so a
//!   key differing from it only in letter case names a tag in that same namespace and is
//!   refused too — 400 `InvalidTag` with the offending key in the `<TagKey>` of the document
//!   and the tag set the resource already carried left exactly as it was. The same rule judges
//!   the `Tags` a `CreateBucket` asks a bucket to come into being with, and such a create
//!   makes no bucket. WHICH sentence it earns follows from the key's own spelling, which is
//!   recorded behaviour: a key carrying the prefix as it is PUBLISHED names a system tag (the
//!   tagging write says a requester may not write one, the create that a user-defined key may
//!   not start with it), while any other CASE of the prefix is not even the spelling such a
//!   tag would carry, which one sentence states for every path.
//! * **A tag key that states nothing is an invalid tag KEY wherever the set arrives.**
//!   `Tag$Key` targets `ObjectKey`, `length {min 1}`
//!   (`smithy_query(query="shape",shape="Tag")`), so an empty key names no tag a resource
//!   could carry: 400 `InvalidTag` under that refusal's own fixed sentence, on the `Tagging`
//!   document of a tagging write and on the `Tags` of a create alike.
//! * **The published length bounds count UTF-16 code units.** The restrictions state them in
//!   "Unicode characters", and a letter outside the Basic Multilingual Plane is one scalar
//!   value written as a surrogate PAIR — so it counts twice, and a key or value within the
//!   bound by scalar values can be past it. Recorded behaviour.
//! * **ABAC closes the tag-set WRITES of a bucket and leaves the READ open.** "Sets the tags
//!   for a general purpose bucket if attribute based access control (ABAC) is not enabled for
//!   the bucket. When you enable ABAC for a general purpose bucket, you can no longer use this
//!   operation for that bucket and must use the `TagResource` or `UntagResource` operations
//!   instead" (`PutBucketTagging`'s own documentation, and the identical sentence on
//!   `DeleteBucketTagging`): both writes are refused for the state the bucket is in, each
//!   naming the operation its own direction is served by, while `GetBucketTagging` keeps
//!   reporting the tags the bucket carries — which is what an ABAC policy is written against.
//! * **An ABAC status outside the published pair is refused.** `BucketAbacStatus` publishes
//!   `Enabled` and `Disabled` (`smithy_query(query="shape",shape="BucketAbacStatus")`), so a
//!   container naming anything else — a case variant among them — describes no state the
//!   property can be in and is refused 400 with the bucket's status left as it was.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour and the state a later read reports.

use service_com_amazonaws_s3_amazons3::state::{
    BAD_REQUEST_CODE, INVALID_TAG_CODE, INVALID_TAG_KEY_MESSAGE, MALFORMED_XML_CODE,
    MALFORMED_XML_MESSAGE, MAX_TAG_KEY_CHARS, MAX_TAG_VALUE_CHARS,
    MIS_CASED_RESERVED_TAG_KEY_MESSAGE, RESERVED_TAG_KEY_PREFIX, TAGGING_UNDER_ABAC_MESSAGE,
    TAG_REJECTION_STATUS, USER_DEFINED_RESERVED_TAG_KEY_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{head_bucket, router, send, Answer};
use super::bucket_tagging::{delete_bucket_tagging, get_bucket_tagging, put_bucket_tagging, tag, tag_set_of};
use super::object_and_tagging_roundtrip::{bucket, text};
use super::object_tagging::{get_object_tagging, object, put_object_tagging};

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The status a served `PutBucketTagging` answers, and the one a served `PutObjectTagging`
/// answers: the 204 and the 200 their models state.
const BUCKET_TAGGING_SERVED: u16 = 204;
const OBJECT_TAGGING_SERVED: u16 = 200;

/// The fixed sentence S3's BUCKET tagging path states for a key spelled with the published
/// prefix: a key there names a tag the service generates, which a requester may neither add
/// nor update.
const SYSTEM_TAGS_SENTENCE: &str = "System tags cannot be added/updated by requester";

/// A letter OUTSIDE the Basic Multilingual Plane: `U+10400 DESERET CAPITAL LETTER LONG I`, one
/// Unicode scalar value written as a surrogate pair, so it is TWO UTF-16 code units. A letter,
/// so the published character class admits it and what judges it is the length alone.
const SUPPLEMENTARY_LETTER: char = '\u{10400}';

/// A letter INSIDE that plane — one code unit — so a row can show the same bound counting it
/// once.
const BASIC_PLANE_LETTER: char = '\u{30ed}';

/// `PUT /<bucket>?abac` — `PutBucketAbac`, with the status as its whole payload.
async fn put_bucket_abac(router: &MultiServiceRouter, bucket: &str, status: &str) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?abac"),
        &[],
        &format!("<AbacStatus xmlns=\"{XMLNS}\"><Status>{status}</Status></AbacStatus>"),
    )
    .await
}

/// `GET /<bucket>?abac` — `GetBucketAbac`, answered as the `Status` it reports.
async fn bucket_abac_status(router: &MultiServiceRouter, bucket: &str) -> Option<String> {
    let read = send(router, "GET", &format!("/{bucket}?abac"), &[], "").await;
    assert_eq!(
        read.status,
        200,
        "the ABAC status of {bucket:?} must be reported, got {} with body {:?}",
        read.status,
        text(&read)
    );
    read.element("Status")
}

/// `PUT /<bucket>` carrying the `Tags` a create asks the bucket to come into being with.
async fn create_bucket_with_tags(
    router: &MultiServiceRouter,
    bucket: &str,
    tags: &[(String, String)],
) -> Answer {
    let mut body = format!("<CreateBucketConfiguration xmlns=\"{XMLNS}\"><Tags>");
    for (key, value) in tags {
        body.push_str(&format!(
            "<Tag><Key>{key}</Key><Value>{value}</Value></Tag>"
        ));
    }
    body.push_str("</Tags></CreateBucketConfiguration>");
    send(router, "PUT", &format!("/{bucket}"), &[], &body).await
}

/// RULE: the reservation is of the `aws:` PREFIX, so every case variant of it is refused —
/// with the bucket path's own sentence, naming the key, and changing nothing.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_in_every_case_it_is_spelled() {
    let router = router();
    let bucket_name = "reserved-key-cases";
    bucket(&router, bucket_name).await;
    let stored = vec![tag("owner", "platform"), tag("cost-centre", "7")];
    let seeded = put_bucket_tagging(&router, bucket_name, &stored).await;
    assert_eq!(
        seeded.status,
        BUCKET_TAGGING_SERVED,
        "the tag set the refusals must leave alone has to be stored first, got {} with body {:?}",
        seeded.status,
        text(&seeded)
    );

    // The rows differ along the CASE the prefix is spelled in (the published spelling, upper
    // case, two mixed cases), the key after it (none, one segment, several), and the keys the
    // rule ADMITS: the same letters without the colon, the prefix away from the start, and a
    // colon in a key that does not carry it. The SENTENCE follows from the spelling: the
    // published one names a system tag a requester may not write, any other case of it the
    // spelling rule itself.
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "the published spelling",
            format!("{RESERVED_TAG_KEY_PREFIX}costcentre"),
            Some(SYSTEM_TAGS_SENTENCE),
        ),
        (
            "the published spelling before several segments",
            format!("{RESERVED_TAG_KEY_PREFIX}cloudformation:stack-name"),
            Some(SYSTEM_TAGS_SENTENCE),
        ),
        (
            "the prefix in upper case",
            "AWS:costcentre".to_string(),
            Some(MIS_CASED_RESERVED_TAG_KEY_MESSAGE),
        ),
        (
            "the prefix capitalised",
            "Aws:costcentre".to_string(),
            Some(MIS_CASED_RESERVED_TAG_KEY_MESSAGE),
        ),
        (
            "the prefix in mixed case",
            "aWs:costcentre".to_string(),
            Some(MIS_CASED_RESERVED_TAG_KEY_MESSAGE),
        ),
        (
            "the prefix alone, upper case",
            "AWS:".to_string(),
            Some(MIS_CASED_RESERVED_TAG_KEY_MESSAGE),
        ),
        (
            "an upper-case prefix before several segments",
            "AWS:cloudformation:stack-name".to_string(),
            Some(MIS_CASED_RESERVED_TAG_KEY_MESSAGE),
        ),
        ("the same letters without the colon", "awsome".to_string(), None),
        ("the prefix away from the start", "team-AWS:notes".to_string(), None),
        (
            "a colon in a key that does not carry it",
            "team:notes".to_string(),
            None,
        ),
    ];

    for (case, key, refused) in rows {
        let tags = vec![tag(&key, "v")];
        let answer = put_bucket_tagging(&router, bucket_name, &tags).await;
        match refused {
            Some(sentence) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    (400, INVALID_TAG_CODE.to_string(), sentence.to_string()),
                    "case {case:?}: expected the reserved-prefix refusal for {key:?}, got {:?} \
                     with body {:?}",
                    (answer.status, answer.error_code(), answer.error_message()),
                    text(&answer)
                );
                assert_eq!(
                    answer.element("TagKey").as_deref(),
                    Some(key.as_str()),
                    "case {case:?}: the document must name the offending key, got body {:?}",
                    text(&answer)
                );
                assert_eq!(
                    tag_set_of(&get_bucket_tagging(&router, bucket_name).await),
                    stored,
                    "case {case:?}: a refused tag set must leave the stored one alone"
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    BUCKET_TAGGING_SERVED,
                    "case {case:?}: the rule admits {key:?}, expected HTTP \
                     {BUCKET_TAGGING_SERVED}, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                // Put the stored set back, so the next row is judged against the same state.
                put_bucket_tagging(&router, bucket_name, &stored).await;
            }
        }
    }
}

/// RULE: a create whose `Tags` carry a reserved key is refused and makes no bucket — whatever
/// case the prefix is spelled in, with the sentence that spelling earns.
#[tokio::test]
async fn a_create_naming_a_reserved_tag_key_is_refused_and_creates_nothing() {
    let router = router();
    for (index, (case, key, sentence)) in [
        (
            "the published spelling",
            format!("{RESERVED_TAG_KEY_PREFIX}team"),
            USER_DEFINED_RESERVED_TAG_KEY_MESSAGE,
        ),
        (
            "the prefix in upper case",
            "AWS:team".to_string(),
            MIS_CASED_RESERVED_TAG_KEY_MESSAGE,
        ),
        (
            "the prefix in mixed case",
            "aWs:team".to_string(),
            MIS_CASED_RESERVED_TAG_KEY_MESSAGE,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let bucket_name = format!("reserved-key-create-{index}");
        let answer = create_bucket_with_tags(&router, &bucket_name, &[tag(&key, "platform")]).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, INVALID_TAG_CODE.to_string(), sentence.to_string()),
            "case {case:?}: expected the reserved-prefix refusal for {key:?}, got {:?} with \
             body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
        let held = head_bucket(&router, &bucket_name).await;
        assert_eq!(
            held.status, 404,
            "case {case:?}: the refused create must leave no bucket behind, got {}",
            held.status
        );
    }
}

/// RULE: a tag key that states nothing is refused as an invalid tag KEY on every path a tag
/// set arrives on — and a create carrying one makes no bucket.
#[tokio::test]
async fn an_empty_tag_key_is_refused_as_an_invalid_tag_key() {
    let router = router();
    let bucket_name = "empty-tag-key";
    bucket(&router, bucket_name).await;
    object(&router, bucket_name, "tagged.csv").await;

    // The element spelled EMPTY, which the model's own floor refuses, on each of the three
    // paths a tag set reaches the store on.
    let empty = vec![tag("", "v")];
    let on_create = create_bucket_with_tags(&router, "empty-tag-key-create", &empty).await;
    let on_bucket = put_bucket_tagging(&router, bucket_name, &empty).await;
    let on_object = put_object_tagging(&router, bucket_name, "tagged.csv", &empty).await;
    for (call, answer) in [
        ("CreateBucket", &on_create),
        ("PutBucketTagging", &on_bucket),
        ("PutObjectTagging", &on_object),
    ] {
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                400,
                INVALID_TAG_CODE.to_string(),
                INVALID_TAG_KEY_MESSAGE.to_string()
            ),
            "case {call}: an empty tag key is the invalid-tag-key refusal, got {:?} with body \
             {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(answer)
        );
    }
    let held = head_bucket(&router, "empty-tag-key-create").await;
    assert_eq!(
        held.status, 404,
        "the refused create must leave no bucket behind, got {}",
        held.status
    );
}

/// RULE: the published length bounds count UTF-16 code units, so a supplementary-plane letter
/// counts twice — on a bucket's tag set and on an object's alike.
#[tokio::test]
async fn tag_length_bounds_count_utf16_code_units() {
    let router = router();
    let bucket_name = "tag-utf16-bounds";
    bucket(&router, bucket_name).await;
    object(&router, bucket_name, "tagged.csv").await;

    // Each row is a tag whose key or value sits exactly AT the bound or one unit past it,
    // built from letters of one plane or the other: the supplementary letter counts two units,
    // the basic-plane letter one.
    let half_key = MAX_TAG_KEY_CHARS / 2;
    let half_value = MAX_TAG_VALUE_CHARS / 2;
    let rows: Vec<(&str, (String, String), bool)> = vec![
        (
            "a key of supplementary letters exactly at the bound",
            tag(
                &SUPPLEMENTARY_LETTER.to_string().repeat(half_key),
                "v",
            ),
            true,
        ),
        (
            "a key of supplementary letters one letter past the bound",
            tag(
                &SUPPLEMENTARY_LETTER.to_string().repeat(half_key + 1),
                "v",
            ),
            false,
        ),
        (
            "a key of basic-plane letters exactly at the bound",
            tag(
                &BASIC_PLANE_LETTER.to_string().repeat(MAX_TAG_KEY_CHARS),
                "v",
            ),
            true,
        ),
        (
            "a key of basic-plane letters one letter past the bound",
            tag(
                &BASIC_PLANE_LETTER
                    .to_string()
                    .repeat(MAX_TAG_KEY_CHARS + 1),
                "v",
            ),
            false,
        ),
        (
            "a value of supplementary letters exactly at the bound",
            tag("key", &SUPPLEMENTARY_LETTER.to_string().repeat(half_value)),
            true,
        ),
        (
            "a value of supplementary letters one letter past the bound",
            tag(
                "key",
                &SUPPLEMENTARY_LETTER.to_string().repeat(half_value + 1),
            ),
            false,
        ),
        (
            "a value of basic-plane letters exactly at the bound",
            tag(
                "key",
                &BASIC_PLANE_LETTER.to_string().repeat(MAX_TAG_VALUE_CHARS),
            ),
            true,
        ),
        (
            "a value of basic-plane letters one letter past the bound",
            tag(
                "key",
                &BASIC_PLANE_LETTER
                    .to_string()
                    .repeat(MAX_TAG_VALUE_CHARS + 1),
            ),
            false,
        ),
    ];

    for (case, pair, admitted) in rows {
        let tags = vec![pair.clone()];
        let on_object = put_object_tagging(&router, bucket_name, "tagged.csv", &tags).await;
        let on_bucket = put_bucket_tagging(&router, bucket_name, &tags).await;
        for (call, answer, served) in [
            ("PutObjectTagging", &on_object, OBJECT_TAGGING_SERVED),
            ("PutBucketTagging", &on_bucket, BUCKET_TAGGING_SERVED),
        ] {
            match admitted {
                true => assert_eq!(
                    answer.status, served,
                    "case {case:?}/{call}: a tag within the bound must be stored, expected HTTP \
                     {served}, got {} with body {:?}",
                    answer.status,
                    text(answer)
                ),
                false => {
                    assert_eq!(
                        (answer.status, answer.error_code()),
                        (400, INVALID_TAG_CODE.to_string()),
                        "case {case:?}/{call}: a tag past the bound is refused, got {:?} with \
                         body {:?}",
                        (answer.status, answer.error_code()),
                        text(answer)
                    );
                }
            }
        }
        // What the two resources hold afterwards says the same thing the answers did: an
        // admitted tag is there to be read back, a refused one was never stored.
        let held_by_object = tag_set_of(&get_object_tagging(&router, bucket_name, "tagged.csv", "").await);
        let held_by_bucket = tag_set_of(&get_bucket_tagging(&router, bucket_name).await);
        for (call, held) in [
            ("GetObjectTagging", &held_by_object),
            ("GetBucketTagging", &held_by_bucket),
        ] {
            assert_eq!(
                held.contains(&pair),
                admitted,
                "case {case:?}/{call}: expected the tag to be stored: {admitted}, got {} tag(s) \
                 of which the lengths are {:?}",
                held.len(),
                held.iter()
                    .map(|(key, value)| (key.chars().count(), value.chars().count()))
                    .collect::<Vec<_>>()
            );
        }
    }
}

/// RULE: while ABAC is enabled the tag-set WRITES are closed and the READ stays open; turning
/// it off opens them again.
#[tokio::test]
async fn bucket_abac_closes_the_tag_set_writes_and_leaves_the_read_open() {
    let router = router();
    let bucket_name = "abac-tagging-gate";
    bucket(&router, bucket_name).await;
    let stored = vec![tag("owner", "platform")];
    let seeded = put_bucket_tagging(&router, bucket_name, &stored).await;
    assert_eq!(
        seeded.status, BUCKET_TAGGING_SERVED,
        "the tag set the bucket carries under ABAC must be stored first, got {} with body {:?}",
        seeded.status,
        text(&seeded)
    );

    let enabled = put_bucket_abac(&router, bucket_name, "Enabled").await;
    assert_eq!(
        enabled.status,
        200,
        "ABAC must be enabled on {bucket_name:?}, got {} with body {:?}",
        enabled.status,
        text(&enabled)
    );

    // Both writes of the plane, each refused for the state the bucket is in and told which
    // operations do the work instead.
    let write = put_bucket_tagging(&router, bucket_name, &[tag("team", "platform")]).await;
    let removal = delete_bucket_tagging(&router, bucket_name).await;
    for (call, answer) in [
        ("PutBucketTagging", &write),
        ("DeleteBucketTagging", &removal),
    ] {
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                TAG_REJECTION_STATUS,
                BAD_REQUEST_CODE.to_string(),
                TAGGING_UNDER_ABAC_MESSAGE.to_string()
            ),
            "case {call} under ABAC: expected the refusal naming the operations to use \
             instead, got {:?} with body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(answer)
        );
    }
    // ...while the READ keeps reporting the tags the bucket carries, which is what an ABAC
    // policy is written against.
    let read = get_bucket_tagging(&router, bucket_name).await;
    assert_eq!(
        read.status, 200,
        "GetBucketTagging must still be served under ABAC, got {} with body {:?}",
        read.status,
        text(&read)
    );
    assert_eq!(
        tag_set_of(&read),
        stored,
        "the refused writes must leave the bucket's tag set exactly as it was, got {:?}",
        tag_set_of(&read)
    );

    // Turning ABAC off opens the plane again, which is what makes the refusal the bucket's
    // STATE rather than the operation.
    let disabled = put_bucket_abac(&router, bucket_name, "Disabled").await;
    assert_eq!(
        disabled.status,
        200,
        "ABAC must be disabled again, got {} with body {:?}",
        disabled.status,
        text(&disabled)
    );
    let reopened = put_bucket_tagging(&router, bucket_name, &[tag("team", "platform")]).await;
    assert_eq!(
        reopened.status, BUCKET_TAGGING_SERVED,
        "with ABAC off the tagging write must be served again, got {} with body {:?}",
        reopened.status,
        text(&reopened)
    );
}

/// RULE: an `AbacStatus` naming anything but a published `BucketAbacStatus` value is refused
/// 400 and the bucket's status is left as it was.
#[tokio::test]
async fn an_abac_status_outside_the_published_pair_is_refused() {
    let router = router();
    let bucket_name = "abac-status-values";
    bucket(&router, bucket_name).await;

    // The published pair is accepted; every other spelling — each published value in another
    // case, a value of the other family's vocabulary, and nothing at all — is refused.
    let rows: [(&str, &str, bool); 8] = [
        ("the published Enabled", "Enabled", true),
        ("the published Disabled", "Disabled", true),
        ("Enabled in lower case", "enabled", false),
        ("Enabled in upper case", "ENABLED", false),
        ("Disabled in lower case", "disabled", false),
        ("Disabled capitalised oddly", "DisAbled", false),
        ("a value of no vocabulary at all", "Suspended", false),
        ("no value at all", "", false),
    ];

    // The status the bucket carries, which a refusal may not change: a bucket no put has
    // touched carries `Disabled`.
    let mut in_force = "Disabled".to_string();
    for (case, status, accepted) in rows {
        let answer = put_bucket_abac(&router, bucket_name, status).await;
        match accepted {
            true => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {case:?}: a published status must be accepted, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                in_force = status.to_string();
            }
            false => assert_eq!(
                (answer.status, answer.error_code(), answer.error_message()),
                (
                    400,
                    MALFORMED_XML_CODE.to_string(),
                    MALFORMED_XML_MESSAGE.to_string()
                ),
                "case {case:?}: a status outside the published pair must be refused, got {:?} \
                 with body {:?}",
                (answer.status, answer.error_code(), answer.error_message()),
                text(&answer)
            ),
        }
        assert_eq!(
            bucket_abac_status(&router, bucket_name).await.as_deref(),
            Some(in_force.as_str()),
            "case {case:?}: expected the bucket to carry the ABAC status {in_force:?}"
        );
    }
}
