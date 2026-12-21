// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of the error document a refused write of this service answers with: where in it
//! the contextual members sit.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] and [`super::object_and_tagging_roundtrip`] own), so what is
//! pinned is the document a client parses rather than any serializer's internals.
//!
//! The rule under test, asserted over the refusal classes [`super::write_refusal_error_members`]
//! drives one by one: S3's error document is
//! `<Error><Code/><Message/><the class's own members/><RequestId/><HostId/></Error>` — so every
//! contextual member is a CHILD of the one `<Error>` element, written after the message and
//! before the request-correlation elements. A client reads them at `Error.<Member>`, which is
//! the path an SDK error object and the AWS CLI surface them by: a member written anywhere
//! else in the body is a member no client sees, however well its value is computed.

use service_com_amazonaws_s3_amazons3::state::content_md5;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The children of the `<Error>` element of `answer`, as element names in document order, or
/// `None` when the body carries no `<Error>` element at all.
///
/// Read by slicing on the element's own tags — the reading [`Answer::element`] makes of one
/// member — because what is asserted here is the NESTING: a member outside `<Error>` is
/// outside the slice and so absent from the list.
fn error_children(answer: &Answer) -> Option<Vec<String>> {
    let body = text(answer);
    let (_, inside) = body.split_once("<Error>")?;
    let (inside, _) = inside.split_once("</Error>")?;
    Some(
        inside
            .split('<')
            .filter_map(|fragment| fragment.split_once('>').map(|(name, _)| name.to_string()))
            .filter(|name| !name.starts_with('/'))
            .collect(),
    )
}

/// RULE: every contextual member a refused write names is a child of `<Error>`, written after
/// `<Message>` and before the request-correlation elements.
#[tokio::test]
async fn every_contextual_member_is_a_child_of_the_error_element() {
    let router = router();
    let bucket_name = "error-document-shape-bucket";
    bucket(&router, bucket_name).await;
    let key = "shape/object.bin";
    let written = put_object(&router, bucket_name, key, b"stored", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the subject object must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // A digest of other bytes, so each write below is refused for its digest; and a value no
    // digest decodes from, for the refusal that echoes the header instead.
    let other = content_md5(b"bytes this request did not carry");

    // (case, the answer, the members that class's document carries between the message and the
    // correlation elements) — one row per refusal class this service writes members for.
    let object = put_object(
        &router,
        bucket_name,
        key,
        b"payload",
        &[("content-md5", other.as_str())],
    )
    .await;
    let unreadable = put_object(
        &router,
        bucket_name,
        key,
        b"payload",
        &[("content-md5", "not a digest!")],
    )
    .await;
    let tagging = send_bytes(
        &router,
        "PUT",
        &format!("/{bucket_name}?tagging"),
        &[
            ("content-type", "application/xml"),
            ("content-md5", other.as_str()),
        ],
        b"<Tagging><TagSet/></Tagging>",
    )
    .await;
    let logging = send(
        &router,
        "PUT",
        &format!("/{bucket_name}?logging"),
        &[],
        "<BucketLoggingStatus xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LoggingEnabled><TargetBucket>logs-nowhere</TargetBucket>\
         <TargetPrefix>logs/</TargetPrefix></LoggingEnabled></BucketLoggingStatus>",
    )
    .await;

    let rows: [(&str, &Answer, &[&str]); 4] = [
        (
            "a digest that is not the payload's, in a handler",
            &object,
            &["ExpectedDigest", "CalculatedDigest"],
        ),
        (
            "a digest that could not be read at all",
            &unreadable,
            &["Content-MD5"],
        ),
        (
            "a digest that is not the payload's, at the seam in front of a handler",
            &tagging,
            &["ExpectedDigest", "CalculatedDigest"],
        ),
        (
            "a logging status refused for its delivery target",
            &logging,
            &["TargetBucket"],
        ),
    ];

    for (case, answer, members) in rows {
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(answer)
        );
        let children = error_children(answer)
            .unwrap_or_else(|| panic!("case {case:?}: expected an <Error> element, got {:?}", text(answer)));
        let mut expected = vec!["Code".to_string(), "Message".to_string()];
        expected.extend(members.iter().map(|member| (*member).to_string()));
        expected.extend(["RequestId".to_string(), "HostId".to_string()]);
        assert_eq!(
            children, expected,
            "case {case:?}: expected the document's children to be {expected:?}, got \
             {children:?} in body {:?}",
            text(answer)
        );
    }
}
