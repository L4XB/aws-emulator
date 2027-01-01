// SPDX-License-Identifier: CC0-1.0

//! What `CreateBucket` answers a `CreateBucketConfiguration` whose `DataRedundancy` states a
//! value the model does not publish.
//!
//! The rule under test: `BucketInfo$DataRedundancy` is an enum whose whole vocabulary is
//! `SingleAvailabilityZone` and `SingleLocalZone`
//! (`smithy_query(query="shape",shape="DataRedundancy")`, which is what
//! [`service_com_amazonaws_s3_amazons3::ops::types::DATA_REDUNDANCY_VALUES`] carries), so a
//! document stating anything else for that element does not validate against the schema this API
//! publishes for the payload — whatever KIND of bucket the rest of the document describes. Such a
//! create is refused HTTP 400 `MalformedXML` under that code's own fixed sentence and NO bucket
//! comes into being, so a following `HeadBucket` on the same name answers no 200.
//!
//! A value the vocabulary DOES admit is a different class: the document validates, and what can
//! still be wrong with it is that the redundancy named is not the one the zone the bucket is
//! placed in has — which S3 answers by naming the member at fault (`InvalidRequest` with the
//! `DataRedundancy` sentence). Both classes are rows here, because the whole point of the rule is
//! which of the two a caller is told.
//!
//! Why it matters: a client that relies on S3 to reject a malformed `CreateBucketConfiguration`
//! otherwise gets a bucket it never validly asked for, under a redundancy the service does not
//! support, and the refusal class it codes against never arrives while the name is consumed.
//!
//! The rows differ along what the rule generalises over: the FORM the unpublished value takes (a
//! value naming nothing at all, the spelling of a published value in another case, a published
//! value of the sibling `Type` member, a published value with text appended, and the element
//! spelled with nothing in it), and the SURFACE the rest of the document describes (a general
//! purpose create naming the Region the bucket goes in, a document carrying the `Bucket`
//! container alone, and a directory bucket's full placement). Every assertion drives a real HTTP
//! request through the router, so what is pinned is the wire document.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_in_region, Answer};
use super::object_and_tagging_roundtrip::text;

/// The Region whose endpoint every create here is addressed to, and whose zone the directory
/// names state. NOT `us-east-1`: that is the Region `BucketLocationConstraint` publishes no value
/// for, so a document naming a Region names another one.
const REGION: &str = "us-west-2";

/// A zone of [`REGION`] S3 Express One Zone is offered in — "an example AZ ID value is
/// `usw2-az1`" (`LocationInfo$Name`).
const ZONE: &str = "usw2-az1";

/// The code S3 answers a document that does not validate against the schema this API publishes
/// for it, and that code's own fixed sentence — no part of it comes from the request.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The code S3 answers a configuration member it cannot carry out, and the sentence that names
/// the `Bucket` configuration's `DataRedundancy` as the member at fault.
const INVALID_REQUEST: &str = "InvalidRequest";
/// See [`INVALID_REQUEST`].
const INVALID_DATA_REDUNDANCY_MESSAGE: &str =
    "Invalid Data Redundancy value for Bucket configuration.";

/// The redundancy a directory bucket in an Availability Zone is kept with, which is the one
/// published value such a placement validates with.
const SINGLE_AVAILABILITY_ZONE: &str = "SingleAvailabilityZone";

/// The other value the member publishes, which names the redundancy of a LOCAL Zone — a
/// published value that is not the one an Availability Zone placement has.
const SINGLE_LOCAL_ZONE: &str = "SingleLocalZone";

/// What a create must answer: served, or refused with a code and its sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The create is served and the bucket comes into being.
    Served,
    /// The create is refused with this code and this sentence, and nothing is recorded.
    Refused(&'static str, &'static str),
}

/// Which surface the rest of the document describes — the half of the request the unpublished
/// value travels in.
#[derive(Debug, Clone, Copy)]
enum Surface {
    /// A general purpose create: the document names the Region the bucket goes in, and carries
    /// the `Bucket` container beside it, which is the shape the report cited.
    RegionAndBucket,
    /// The `Bucket` container alone, with nothing placing the bucket.
    BucketAlone,
    /// A directory bucket's full placement: the zone and the kind of bucket, under a name
    /// carrying that zone and the suffix reserved to directory buckets.
    DirectoryPlacement,
}

impl Surface {
    /// The part of a bucket name that says which surface this is, so one row's name is never
    /// another's.
    fn slug(self) -> &'static str {
        match self {
            Self::RegionAndBucket => "region",
            Self::BucketAlone => "bucket",
            Self::DirectoryPlacement => "zone",
        }
    }

    /// The name such a create asks for: a directory bucket's name states the zone it is placed
    /// in and ends in the reserved suffix, and every other name is a general purpose bucket's.
    fn name(self, base: &str) -> String {
        match self {
            Self::DirectoryPlacement => format!("{base}--{ZONE}--x-s3"),
            _ => base.to_string(),
        }
    }

    /// The `CreateBucketConfiguration` such a create carries, stating `redundancy` in its
    /// `Bucket` container.
    fn document(self, redundancy: &str) -> String {
        let bucket = match self {
            Self::DirectoryPlacement => format!(
                "<Bucket><DataRedundancy>{redundancy}</DataRedundancy><Type>Directory</Type>\
                 </Bucket>"
            ),
            _ => format!("<Bucket><DataRedundancy>{redundancy}</DataRedundancy></Bucket>"),
        };
        let placement = match self {
            Self::RegionAndBucket => format!("<LocationConstraint>{REGION}</LocationConstraint>"),
            Self::BucketAlone => String::new(),
            Self::DirectoryPlacement => {
                format!("<Location><Type>AvailabilityZone</Type><Name>{ZONE}</Name></Location>")
            }
        };
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             {placement}{bucket}</CreateBucketConfiguration>"
        )
    }
}

/// `PUT /<bucket>` with `document` as the body, addressed to [`REGION`]'s own endpoint.
async fn create(router: &MultiServiceRouter, name: &str, document: &str) -> Answer {
    send_in_region(router, REGION, "PUT", &format!("/{name}"), &[], document).await
}

/// `HEAD /<bucket>` at that same endpoint — how a create is read back, and how a refused one is
/// shown to have recorded nothing.
async fn head(router: &MultiServiceRouter, name: &str) -> Answer {
    send_in_region(router, REGION, "HEAD", &format!("/{name}"), &[], "").await
}

/// Every value the rows state for the element, each with what makes it wrong (or right): the
/// unpublished ones the schema refusal is about, and the published ones that tell that class
/// apart from the member refusal.
///
/// Asserted below to agree with the published vocabulary, so the table cannot drift from the
/// model's own enum.
const VALUES: [(&str, &str); 7] = [
    ("a value naming no redundancy at all", "TripleRegion"),
    (
        "a published value spelled in another case",
        "singleavailabilityzone",
    ),
    (
        "a value the SIBLING member publishes",
        // `BucketInfo$Type` publishes `Directory`
        // (`smithy_query(query="shape",shape="BucketType")`), which is no redundancy.
        "Directory",
    ),
    (
        "a published value with text appended",
        "SingleAvailabilityZoneAndAnother",
    ),
    ("the element spelled with nothing in it", ""),
    ("the published value the zone has", SINGLE_AVAILABILITY_ZONE),
    ("the published value the OTHER kind of zone has", SINGLE_LOCAL_ZONE),
];

/// What the create stating `redundancy` on `surface` must answer.
///
/// An unpublished value is the document refusal on every surface. A published one leaves the
/// document validating, and what is answered then is that surface's own judgement: a directory
/// placement is refused for the member when the redundancy is not the one its zone has and
/// served when it is, and a general purpose document states a `Bucket` container no create of one
/// can carry out, which is served as the create its placement states — or, with nothing placing
/// the bucket at all, is no configuration the schema declares for that name.
fn expected(surface: Surface, redundancy: &str) -> Expected {
    let published = service_com_amazonaws_s3_amazons3::ops::types::DATA_REDUNDANCY_VALUES
        .contains(&redundancy);
    match (published, surface) {
        (false, _) => Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        (true, Surface::BucketAlone) => Expected::Refused(MALFORMED_XML, MALFORMED_XML_MESSAGE),
        (true, Surface::RegionAndBucket) => Expected::Served,
        (true, Surface::DirectoryPlacement) if redundancy == SINGLE_AVAILABILITY_ZONE => {
            Expected::Served
        }
        (true, Surface::DirectoryPlacement) => {
            Expected::Refused(INVALID_REQUEST, INVALID_DATA_REDUNDANCY_MESSAGE)
        }
    }
}

/// RULE: a `CreateBucketConfiguration` stating a `DataRedundancy` outside the vocabulary the
/// model publishes does not validate against the published schema, so the create is refused
/// `MalformedXML` and no bucket comes into being — on every surface, while a published value
/// leaves the document validating.
#[tokio::test]
async fn a_redundancy_outside_the_published_vocabulary_is_refused_as_a_malformed_document() {
    let router = router();

    // The table's own reading of the vocabulary, against the model's: the two published values it
    // names are the whole of it, so nothing here is judged against a set that has drifted.
    let published = service_com_amazonaws_s3_amazons3::ops::types::DATA_REDUNDANCY_VALUES;
    assert_eq!(
        published.len(),
        2,
        "case \"the published vocabulary\": expected the two values the model publishes, got \
         {published:?}"
    );
    for value in [SINGLE_AVAILABILITY_ZONE, SINGLE_LOCAL_ZONE] {
        assert!(
            published.contains(&value),
            "case \"the published vocabulary\": {value:?} must be one of {published:?}"
        );
    }

    let surfaces = [
        Surface::RegionAndBucket,
        Surface::BucketAlone,
        Surface::DirectoryPlacement,
    ];
    for (index, (form, redundancy)) in VALUES.iter().enumerate() {
        for surface in surfaces {
            let case = format!("{form} in {surface:?}");
            let name = surface.name(&format!("redundancy-{index}-{}", surface.slug()));
            let answered = create(&router, &name, &surface.document(redundancy)).await;
            let body = text(&answered);
            let Expected::Refused(code, message) = expected(surface, redundancy) else {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?} ({name:?}): this document validates and places the bucket, \
                     expected HTTP 200, got {} with body {body:?}",
                    answered.status
                );
                let read = head(&router, &name).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: the created bucket must read back, got HTTP {}",
                    read.status
                );
                continue;
            };
            assert_eq!(
                (
                    answered.status,
                    answered.error_code().as_str(),
                    answered.error_message().as_str()
                ),
                (400, code, message),
                "case {case:?} ({name:?}): expected 400 {code} {message:?}, got {} {:?} with body \
                 {body:?}",
                answered.status,
                answered.error_code()
            );
            // Nothing was recorded: the name holds no bucket afterwards, so the create consumed
            // neither the name nor a redundancy S3 cannot keep a bucket with.
            let read = head(&router, &name).await;
            assert_ne!(
                read.status, 200,
                "case {case:?}: a refused create must leave no bucket behind, got HTTP {} from \
                 the read",
                read.status
            );
        }
    }
}
