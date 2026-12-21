// SPDX-License-Identifier: CC0-1.0

//! How a request HEADER whose member is a LIST is read, and what a PAGE BOUND past the member
//! its value is written for asks for.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour — status, the answer's own elements — rather than any codec's internals.
//!
//! The two rules under test:
//!
//! 1. **An EMPTY element of a comma-delimited list field carries no value and is ignored.** A
//!    header bound to a list member carries its values comma-delimited, and HTTP says what an
//!    empty element of such a list means: "a recipient MUST parse and ignore a reasonable
//!    number of empty list elements" (RFC 9110 §5.6.1). So a doubled comma, a leading one and a
//!    trailing one name exactly the entries spelled around them, and the request is served as
//!    the one that spelled them cleanly — never refused for an entry that is no value at all. A
//!    client whose serializer leaves a stray comma otherwise cannot read an object's attributes
//!    at all.
//! 2. **A page bound larger than the member it is written for can hold asks for no more than
//!    the ceiling the operation pages at.** "Sets the maximum number of parts to return"
//!    (`GetObjectAttributesRequest$MaxParts`) is a MAXIMUM, and a listing answers at most what
//!    it pages at however much larger a figure the caller asked for — so such a request is
//!    served under that ceiling rather than refused with a report about a number that does not
//!    fit a type.
//!
//! The rows span what each rule generalises over: WHERE the empty element sits (leading,
//! doubled in the middle, trailing, several at once) and how many entries the list holds beside
//! it, which list-valued header carries it (the attributes of an object's own read and the
//! optional attributes of a listing), and — for the bound — how far past the member's range the
//! figure is.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The bytes the object every row reads holds.
const BODY: &[u8] = b"list-header-subject";

/// The key that object is stored under.
const KEY: &str = "attributes/subject.bin";

/// The header `GetObjectAttributes` names the fields it wants in
/// (`smithy_query(query="operation",operation="GetObjectAttributes")` reports
/// `ObjectAttributes: {httpHeader: "x-amz-object-attributes"}`), and two values its
/// `ObjectAttributes` enum publishes (`smithy_query(query="shape",shape="ObjectAttributes")`
/// lists `ETag`, `Checksum`, `ObjectParts`, `StorageClass`, `ObjectSize`).
const OBJECT_ATTRIBUTES_HEADER: &str = "x-amz-object-attributes";

/// The header a LISTING names its optional fields in
/// (`ListObjectsV2Request$OptionalObjectAttributes`), and the one value that enum publishes
/// (`smithy_query(query="shape",shape="OptionalObjectAttributes")`).
const OPTIONAL_ATTRIBUTES_HEADER: &str = "x-amz-optional-object-attributes";
/// See [`OPTIONAL_ATTRIBUTES_HEADER`].
const RESTORE_STATUS: &str = "RestoreStatus";

/// `GET /<bucket>/<key>?attributes` with the attributes header spelled exactly as `header`
/// says — `GetObjectAttributes`.
async fn attributes(router: &MultiServiceRouter, name: &str, header: &str) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{KEY}?attributes"),
        &[(OBJECT_ATTRIBUTES_HEADER, header)],
        b"",
    )
    .await
}

/// `GET /<bucket>?list-type=2` with the optional-attributes header spelled exactly as
/// `header` says — `ListObjectsV2`.
async fn listing(router: &MultiServiceRouter, name: &str, header: &str) -> Answer {
    send_bytes(
        router,
        "GET",
        &format!("/{name}?list-type=2"),
        &[(OPTIONAL_ATTRIBUTES_HEADER, header)],
        b"",
    )
    .await
}

#[tokio::test]
async fn an_empty_element_of_a_list_header_is_ignored() {
    let router = router();
    let name = "list-header-empty-elements";
    bucket(&router, name).await;
    let stored = put_object(&router, name, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the subject object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // Every row names the same two fields, each spelling the list a different way: the clean
    // one, and the ones carrying empty elements an HTTP recipient ignores.
    let rows: [(&str, &str); 7] = [
        ("the two fields, cleanly", "ETag,ObjectSize"),
        ("the two fields with the space a client writes", "ETag, ObjectSize"),
        ("a trailing comma", "ETag,ObjectSize,"),
        ("a leading comma", ",ETag,ObjectSize"),
        ("a doubled comma between them", "ETag,,ObjectSize"),
        ("empty elements at both ends and in the middle", ",ETag,,ObjectSize,"),
        ("a trailing comma and a space", "ETag, ObjectSize, "),
    ];

    for (case, header) in rows {
        let answer = attributes(&router, name, header).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a list naming two published fields is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        // "Fields that you do not specify are not returned" (`…Request$ObjectAttributes`), so
        // the answer carries exactly the two the list named — which is what says the entries
        // around the empty elements were read.
        assert!(
            answer.element("ETag").is_some(),
            "case {case:?}: the answer must carry the ETag the list named, got body {:?}",
            text(&answer)
        );
        assert_eq!(
            answer.element("ObjectSize").as_deref(),
            Some(BODY.len().to_string().as_str()),
            "case {case:?}: the answer must carry the object's size, got {:?} in body {:?}",
            answer.element("ObjectSize"),
            text(&answer)
        );
        assert_eq!(
            answer.element("StorageClass"),
            None,
            "case {case:?}: a field the list did not name is not returned, got {:?}",
            answer.element("StorageClass")
        );
    }

    // The control, which is what keeps the rule from swallowing a value that is really wrong: a
    // list whose only elements are EMPTY names no field at all, and one naming a field outside
    // the published set names no field S3 could report — each refused rather than served.
    for (case, header) in [
        ("a list carrying nothing at all", ""),
        ("a list of empty elements alone", ",,"),
        ("a field outside the published set", "ETag,Nonesuch"),
    ] {
        let refused = attributes(&router, name, header).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
    }

    // And the same rule on the OTHER list-valued header of this service, which a listing reads
    // its optional fields from: whatever the listing answers the published field with, the
    // spellings carrying a stray comma answer exactly the same — the empty element changes
    // nothing about the entries the list named. (This emulator does not serve that member's
    // own functionality yet, so what the rows share is the answer about the MEMBER rather than
    // one about an attribute name that is not one.)
    let cleanly = listing(&router, name, RESTORE_STATUS).await;
    for (case, header) in [
        ("a trailing comma", format!("{RESTORE_STATUS},")),
        ("a leading comma", format!(",{RESTORE_STATUS}")),
        ("a doubled comma", format!("{RESTORE_STATUS},,{RESTORE_STATUS}")),
    ] {
        let answer = listing(&router, name, &header).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (cleanly.status, cleanly.error_code()),
            "case {case:?}: the spelling {header:?} must be answered exactly as the clean one, \
             got {} / {:?} against {} / {:?}",
            answer.status,
            answer.error_code(),
            cleanly.status,
            cleanly.error_code()
        );
    }
}

#[tokio::test]
async fn a_page_bound_past_the_members_range_is_served_at_the_ceiling() {
    let router = router();
    let name = "page-bound-past-the-range";
    bucket(&router, name).await;
    let stored = put_object(&router, name, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the subject object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // The rows differ along how large the bound is: inside the member's range, at the largest
    // figure it holds, one past it, and far past it. Every one of them asks for at most the
    // parts the answer pages at, so every one is served.
    let past_the_range = (i64::from(i32::MAX) + 1).to_string();
    let rows: [(&str, &str); 5] = [
        ("a bound inside the range", "1"),
        ("the ceiling a page of parts carries", "1000"),
        ("the largest figure the member holds", "2147483647"),
        ("one past the largest figure it holds", past_the_range.as_str()),
        ("far past it", "99999999999999999999"),
    ];

    for (case, bound) in rows {
        let answer = send_bytes(
            &router,
            "GET",
            &format!("/{name}/{KEY}?attributes"),
            &[
                (OBJECT_ATTRIBUTES_HEADER, "ETag,ObjectSize"),
                ("x-amz-max-parts", bound),
            ],
            b"",
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a page bound is a maximum, so the read is served, got {} with body \
             {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.element("ObjectSize").as_deref(),
            Some(BODY.len().to_string().as_str()),
            "case {case:?}: the answer must carry the fields the read asked for, got body {:?}",
            text(&answer)
        );
    }
}
