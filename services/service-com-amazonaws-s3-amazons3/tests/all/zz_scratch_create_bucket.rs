// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the SHAPE of the `CreateBucketConfiguration` document a create carries.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, error code, message, whether the bucket came into being) rather than any
//! handler's internals.
//!
//! RULE: `CreateBucket`'s payload IS the container
//! (`CreateBucketRequest$CreateBucketConfiguration`, the `@httpPayload`), and the published
//! schema declares, for each of its containers, the ELEMENTS that may stand inside it
//! (`smithy_query(query="closure",operation="CreateBucket")`: the four members of the container,
//! the two of `Location`, the two of `Bucket`, the tag list's `Tag` entries and a tag's `Key` and
//! `Value`). A document that states something the schema does not declare inside a container —
//! an element of another name, a single member twice, or CHARACTER DATA where the schema
//! declares elements — does not validate, and S3 refuses it 400 `MalformedXML` with that code's
//! own fixed sentence while creating no bucket. A codec reads such content by IGNORING it, so
//! the configuration the handler parses no longer says the caller wrote it: answering anything
//! about the placement it parsed to sends the client back with the same body.
//!
//! The rows differ along WHAT the document states that the schema does not declare and WHERE it
//! states it (the root container, a placement container, the tag container, a tag), along the
//! content it states OUTSIDE the root element at all — an XML document is a single root element
//! with a prolog and misc around it (XML 1.0 §2.1) — and the controls span the documents the
//! schema DOES admit: an empty container, a container whose children are written over several
//! lines, a value written as a CDATA section, a body with an XML declaration or a trailing
//! newline.

use super::bucket_lifecycle::{router, send};
use super::object_and_tagging_roundtrip::text;

/// The code and the fixed sentence S3 answers a document that does not validate with (Amazon S3
/// API Reference, *Error responses*: "MalformedXML — The XML you provided was not well-formed or
/// did not validate against our published schema"), written out here rather than read off the
/// handler.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

#[tokio::test]
async fn a_configuration_document_the_published_schema_does_not_declare_is_refused() {
    let router = router();

    // (case, the document, whether the create is served)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "character data where the root declares elements",
            String::from("<CreateBucketConfiguration>us-west-2</CreateBucketConfiguration>"),
            false,
        ),
        (
            "character data beside the element that carries it",
            String::from(
                "<CreateBucketConfiguration>us-west-2<LocationConstraint>us-west-2\
                 </LocationConstraint></CreateBucketConfiguration>",
            ),
            false,
        ),
        (
            "character data in the tag container",
            String::from(
                "<CreateBucketConfiguration><Tags>Environment=test<Tag><Key>Environment</Key>\
                 <Value>test</Value></Tag></Tags></CreateBucketConfiguration>",
            ),
            false,
        ),
        (
            "character data in a tag",
            String::from(
                "<CreateBucketConfiguration><Tags><Tag>Environment<Key>Environment</Key>\
                 <Value>test</Value></Tag></Tags></CreateBucketConfiguration>",
            ),
            false,
        ),
        (
            "character data in a placement container",
            String::from(
                "<CreateBucketConfiguration><Bucket>Directory<Type>Directory</Type>\
                 <DataRedundancy>SingleAvailabilityZone</DataRedundancy></Bucket>\
                 </CreateBucketConfiguration>",
            ),
            false,
        ),
        (
            "an element the schema does not declare",
            String::from(
                "<CreateBucketConfiguration><Unknown>us-west-2</Unknown>\
                 </CreateBucketConfiguration>",
            ),
            false,
        ),
        (
            "a single member stated twice",
            String::from(
                "<CreateBucketConfiguration><Tags><Tag><Key>Environment</Key><Value>test</Value>\
                 <Value>live</Value></Tag></Tags></CreateBucketConfiguration>",
            ),
            false,
        ),
        (
            "a second root element",
            String::from(
                "<CreateBucketConfiguration><LocationConstraint>us-west-2</LocationConstraint>\
                 </CreateBucketConfiguration><CreateBucketConfiguration/>",
            ),
            false,
        ),
        (
            "content after the root element closes",
            String::from(
                "<CreateBucketConfiguration></CreateBucketConfiguration>Environment=test",
            ),
            false,
        ),
        (
            "content before the root element",
            String::from(
                "Environment=test<CreateBucketConfiguration></CreateBucketConfiguration>",
            ),
            false,
        ),
        // The controls: documents the published schema admits, each of which carries character
        // data only where an element declares no child of its own, or only the whitespace that
        // surrounds markup.
        (
            "a container stating nothing at all",
            String::from("<CreateBucketConfiguration></CreateBucketConfiguration>"),
            true,
        ),
        (
            "a tag set written over several lines",
            String::from(
                "<CreateBucketConfiguration>\n  <Tags>\n    <Tag>\n      <Key>Environment</Key>\n \
                 <Value>test</Value>\n    </Tag>\n  </Tags>\n</CreateBucketConfiguration>",
            ),
            true,
        ),
        (
            "a tag value written as a CDATA section",
            String::from(
                "<CreateBucketConfiguration><Tags><Tag><Key>Environment</Key>\
                 <Value><![CDATA[test]]></Value></Tag></Tags></CreateBucketConfiguration>",
            ),
            true,
        ),
        (
            "a tag container holding no tag",
            String::from("<CreateBucketConfiguration><Tags></Tags></CreateBucketConfiguration>"),
            true,
        ),
        (
            "a document with a trailing newline",
            String::from("<CreateBucketConfiguration></CreateBucketConfiguration>\n"),
            true,
        ),
        (
            "a document with an XML declaration",
            String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><CreateBucketConfiguration>\
                 </CreateBucketConfiguration>",
            ),
            true,
        ),
    ];

    for (index, (case, document, served)) in rows.iter().enumerate() {
        let name = format!("create-configuration-shape-{index}");
        let answered = send(&router, "PUT", &format!("/{name}"), &[], document).await;
        let body = text(&answered);
        if *served {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected the create to be served, got {} with body {body:?}",
                answered.status
            );
            continue;
        }
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected the create to be refused 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            MALFORMED_XML,
            "case {case:?}: expected the code {MALFORMED_XML}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected that code's published sentence, got {:?}",
            answered.error_message()
        );
        // A refused create brings no bucket into being: the name it asked for holds nothing, so
        // a read of it answers that the bucket is not there.
        let head = send(&router, "HEAD", &format!("/{name}"), &[], "").await;
        assert_eq!(
            head.status, 404,
            "case {case:?}: a refused create must leave the name unheld, got {} for the read",
            head.status
        );
    }
}
