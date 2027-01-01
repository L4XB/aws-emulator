// SPDX-License-Identifier: CC0-1.0

//! What a `CreateBucket` is refused for when its `CreateBucketConfiguration` is incomplete, and
//! WHICH half of the request each refusal sends the caller to.
//!
//! The rules under test, each stated one level above the document that showed it:
//!
//! * a create that sends NO configuration at all is a well-formed request —
//!   `CreateBucketConfiguration` is not a required member of `CreateBucketRequest`
//!   (`smithy_query(query="operation",operation="CreateBucket")`) — so it asks for the one
//!   Region the UNSPECIFIED constraint stands for ("if you don't specify a Region, the bucket is
//!   created in the US East (N. Virginia) Region (us-east-1) by default",
//!   `CreateBucketConfiguration$LocationConstraint`): an endpoint for another Region cannot
//!   serve that request and answers for the LOCATION, in the sentence that reads "the
//!   unspecified location constraint", rather than for a body the request did not owe. The one
//!   create that DOES owe one is a DIRECTORY bucket's: such a bucket is placed by the `Location`
//!   of its configuration, which is the only thing that can place it, so a bodyless create under
//!   a directory bucket's name is refused for the BODY it is missing;
//! * every element a DIRECTORY bucket's configuration must state and does not — the `Location`'s
//!   `Type` and `Name`, the `Bucket`'s `DataRedundancy` and `Type` — is refused by NAMING that
//!   member, not as a document that did not validate: the document is well formed and what the
//!   caller adds is one element;
//! * a value a configuration member does not publish is a different class — such a document does
//!   not validate against the published schema at all, which is the subject of
//!   [`crate::create_bucket_redundancy_vocabulary`];
//! * and the NAME a create asks for is judged BEFORE any value of the document it carries: a
//!   name S3 can hold no bucket under is refused `InvalidBucketName` with the rejected name in
//!   `<BucketName>` however the configuration beside it is spelled, because no document makes
//!   such a create servable.
//!
//! Why it matters: a caller told its XML is malformed re-serializes a document that validates,
//! and one told its name is illegal renames a bucket whose name was never the fault. Each
//! sentence names the one element to change.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! document.

use super::bucket_lifecycle::{head_bucket, router, send_in_region, Answer};
use super::object_and_tagging_roundtrip::text;
use smithy_server_runtime::MultiServiceRouter;

/// The code S3 answers a configuration member it cannot carry out.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3's published error list states for a name it can hold no bucket under, and the
/// sentence it publishes beside it.
const INVALID_BUCKET_NAME: &str = "InvalidBucketName";
/// See [`INVALID_BUCKET_NAME`].
const INVALID_BUCKET_NAME_MESSAGE: &str = "The specified bucket is not valid.";

/// The code and the sentence S3's published error list states for a request that sent no
/// document where one is needed.
const MISSING_REQUEST_BODY: &str = "MissingRequestBodyError";
/// See [`MISSING_REQUEST_BODY`].
const MISSING_REQUEST_BODY_MESSAGE: &str = "Request Body is empty";

/// The code S3 answers a create whose location the endpoint it reached cannot serve.
const ILLEGAL_LOCATION_CONSTRAINT: &str = "IllegalLocationConstraintException";

/// The Region whose endpoint the directory creates are addressed to, and whose zones their
/// names state.
const REGION: &str = "us-east-1";

/// A zone of [`REGION`] S3 Express One Zone is offered in — "an example AZ ID value is
/// `usw2-az1`" (`LocationInfo$Name`), read for this Region off the published set.
const ZONE: &str = "use1-az4";

/// `PUT /<bucket>` at `region`'s own endpoint, carrying `document` (the empty string for a
/// create that sends none).
async fn create(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    document: &str,
) -> Answer {
    send_in_region(router, region, "PUT", &format!("/{name}"), &[], document).await
}

/// A `CreateBucketConfiguration` carrying exactly the elements a row states, in the order the
/// model declares the container's members — so a row leaves an element out by naming `None`.
fn configuration(
    location_type: Option<&str>,
    zone_id: Option<&str>,
    data_redundancy: Option<&str>,
    bucket_type: Option<&str>,
) -> String {
    let element = |name: &str, value: Option<&str>| match value {
        Some(value) => format!("<{name}>{value}</{name}>"),
        None => String::new(),
    };
    format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <Location>{}{}</Location><Bucket>{}{}</Bucket></CreateBucketConfiguration>",
        element("Type", location_type),
        element("Name", zone_id),
        element("DataRedundancy", data_redundancy),
        element("Type", bucket_type)
    )
}

/// RULE: every element a directory create's configuration must state and does not is refused by
/// NAMING that member — the document itself is never blamed for it.
///
/// The rows differ along what the rule generalises over: WHICH element is missing (each member
/// of each of the two containers) and the FORM in which it is missing (left out, and spelled with
/// nothing in it), spanning both containers rather than the one member the report cited.
#[tokio::test]
async fn a_directory_configuration_is_refused_by_naming_the_member_at_fault() {
    let router = router();

    // (case, the configuration, the sentence the refusal carries)
    let rows: [(&str, String, &str); 5] = [
        (
            "no location Type",
            configuration(None, Some(ZONE), Some("SingleAvailabilityZone"), Some("Directory")),
            "Missing Type in Location Configuration.",
        ),
        (
            "no DataRedundancy",
            configuration(Some("AvailabilityZone"), Some(ZONE), None, Some("Directory")),
            "Missing DataRedundancy in Bucket Configuration.",
        ),
        (
            "no bucket Type",
            configuration(
                Some("AvailabilityZone"),
                Some(ZONE),
                Some("SingleAvailabilityZone"),
                None,
            ),
            "Missing Bucket Type in Bucket Configuration.",
        ),
        (
            "no location Name",
            configuration(
                Some("AvailabilityZone"),
                None,
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            "Missing Name value in Location Configuration.",
        ),
        (
            "a location Name spelled with nothing in it",
            configuration(
                Some("AvailabilityZone"),
                Some(""),
                Some("SingleAvailabilityZone"),
                Some("Directory"),
            ),
            "Missing Name value in Location Configuration.",
        ),
    ];

    for (index, (case, document, sentence)) in rows.iter().enumerate() {
        let name = format!("cbcfg{index}--{ZONE}--x-s3");
        let refused = create(&router, REGION, &name, document).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code().as_str(),
                refused.error_message().as_str()
            ),
            (400, INVALID_REQUEST, *sentence),
            "case {case:?}: expected 400 {INVALID_REQUEST} {sentence:?}, got {} {:?} {:?}",
            refused.status,
            refused.error_code(),
            refused.error_message()
        );
        // A refused create leaves nothing behind: the name holds no bucket afterwards.
        let read = head_bucket(&router, &name).await;
        assert_ne!(
            read.status, 200,
            "case {case:?}: a refused create must leave no bucket behind, got HTTP {} from the \
             read",
            read.status
        );
    }

    // And the configuration every one of those rows is a row of: with each element stated, the
    // create is served and the bucket reads back in the zone it was placed in.
    let name = format!("cbcfg-served--{ZONE}--x-s3");
    let served = create(
        &router,
        REGION,
        &name,
        &configuration(
            Some("AvailabilityZone"),
            Some(ZONE),
            Some("SingleAvailabilityZone"),
            Some("Directory"),
        ),
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case \"every element stated\": expected HTTP 200, got {} with body {:?}",
        served.status,
        text(&served)
    );
    let read = send_in_region(&router, REGION, "HEAD", &format!("/{name}"), &[], "").await;
    assert_eq!(
        (
            read.status,
            read.header("x-amz-bucket-location-name").as_deref()
        ),
        (200, Some(ZONE)),
        "case \"every element stated\": the created bucket must report its zone, got {} and {:?}",
        read.status,
        read.header("x-amz-bucket-location-name")
    );
}

/// RULE: the NAME a create asks for is judged before any VALUE of the configuration it carries,
/// so a name S3 can hold no bucket under is refused `InvalidBucketName` — naming the rejected
/// name — whatever that document says.
///
/// The rows differ along what the rule generalises over: which sentence of the published
/// directory-bucket naming rules the name breaks (its character class, a zone the endpoint's
/// Region does not hold, no zone before the reserved suffix), each sent with a configuration
/// whose value the published set does not admit — the document fault that would otherwise be
/// answered instead — in both the forms such a value arrives in (a value the document spells,
/// and the element stated with nothing in it).
#[tokio::test]
async fn the_requested_name_is_judged_before_the_configurations_values() {
    let router = router();

    // (case, the name the create asks for, the zone its configuration names, the redundancy it
    // states)
    let rows: [(&str, String, &str, &str); 4] = [
        (
            "a base name carrying an upper-case letter",
            format!("Cased--{ZONE}--x-s3"),
            ZONE,
            "TripleAvailabilityZone",
        ),
        (
            // A zone of ANOTHER Region than the endpoint the create reached: that endpoint
            // places a bucket in its own Region alone.
            "a zone of another Region than the endpoint",
            "elsewhere--usw2-az1--x-s3".to_string(),
            "usw2-az1",
            "TripleAvailabilityZone",
        ),
        (
            "the reserved suffix with no zone before it",
            "zoneless--x-s3".to_string(),
            ZONE,
            "TripleAvailabilityZone",
        ),
        (
            // The other form a redundancy can be wrong in — the element stated with nothing in
            // it — under a name those rules do not admit either: the NAME is still what the
            // refusal is about.
            "a base name carrying an upper-case letter, beside an empty redundancy",
            format!("CasedEmpty--{ZONE}--x-s3"),
            ZONE,
            "",
        ),
    ];

    for (case, name, zone, redundancy) in rows {
        let refused = create(
            &router,
            REGION,
            &name,
            // A redundancy the published set does not admit, which under a name S3 CAN hold a
            // bucket under is refused as a document that does not validate
            // ([`crate::create_bucket_redundancy_vocabulary`]).
            &configuration(
                Some("AvailabilityZone"),
                Some(zone),
                Some(redundancy),
                Some("Directory"),
            ),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code().as_str(),
                refused.error_message().as_str()
            ),
            (400, INVALID_BUCKET_NAME, INVALID_BUCKET_NAME_MESSAGE),
            "case {case:?} ({name:?}): expected 400 {INVALID_BUCKET_NAME} \
             {INVALID_BUCKET_NAME_MESSAGE:?}, got {} {:?} {:?}",
            refused.status,
            refused.error_code(),
            refused.error_message()
        );
        // The name refusal names the rejected name, which is the one thing that tells a caller
        // which name to change.
        let named = refused.element("BucketName");
        assert_eq!(
            named.as_deref(),
            Some(name.as_str()),
            "case {case:?}: the name refusal must name the rejected bucket, got {named:?} in \
             {:?}",
            text(&refused)
        );
    }
}

/// RULE: a create that sends NO configuration owes none, so an endpoint that cannot place a
/// bucket in the Region the unspecified constraint means answers for that LOCATION — except
/// under a DIRECTORY bucket's name, where the configuration is the only thing that could place
/// the bucket and what the request lacks is the body.
///
/// The rows differ along what the rule generalises over: the kind of bucket the name states, and
/// the Region the endpoint serves (the one the unspecified constraint means, where such a create
/// is servable at all, and two others).
#[tokio::test]
async fn a_bodyless_create_is_answered_by_what_its_name_asks_for() {
    let router = router();

    // (case, the endpoint's Region, the name, the code and sentence the refusal carries — `None`
    // for a create that is served)
    type Row = (&'static str, &'static str, String, Option<(&'static str, String)>);
    let unspecified = || {
        (
            ILLEGAL_LOCATION_CONSTRAINT,
            "The unspecified location constraint is incompatible for the region specific \
             endpoint this request was sent to."
                .to_string(),
        )
    };
    let rows: [Row; 5] = [
        (
            "a general purpose name at the endpoint of the Region an absent constraint means",
            "us-east-1",
            "bodyless-default".to_string(),
            None,
        ),
        (
            "a general purpose name at another Region's endpoint",
            "us-west-2",
            "bodyless-west".to_string(),
            Some(unspecified()),
        ),
        (
            "a general purpose name at a third Region's endpoint",
            "eu-west-1",
            "bodyless-europe".to_string(),
            Some(unspecified()),
        ),
        (
            "a directory bucket's name at its own Region's endpoint",
            "us-west-2",
            "bodyless--usw2-az1--x-s3".to_string(),
            Some((
                MISSING_REQUEST_BODY,
                MISSING_REQUEST_BODY_MESSAGE.to_string(),
            )),
        ),
        (
            "a directory bucket's name in another Region's zone",
            "eu-west-1",
            "bodyless--euw1-az1--x-s3".to_string(),
            Some((
                MISSING_REQUEST_BODY,
                MISSING_REQUEST_BODY_MESSAGE.to_string(),
            )),
        ),
    ];

    for (case, region, name, refusal) in rows {
        let answered = create(&router, region, &name, "").await;
        let Some((code, message)) = refusal else {
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: this endpoint places a bucket in the Region an absent \
                 constraint means, expected HTTP 200, got {} with body {:?}",
                answered.status,
                text(&answered)
            );
            continue;
        };
        assert_eq!(
            (
                answered.status,
                answered.error_code(),
                answered.error_message()
            ),
            (400, code.to_string(), message.clone()),
            "case {case:?} ({name:?}): expected 400 {code} {message:?}, got {} {:?} {:?}",
            answered.status,
            answered.error_code(),
            answered.error_message()
        );
        let read = head_bucket(&router, &name).await;
        assert_ne!(
            read.status, 200,
            "case {case:?}: a refused create must leave no bucket behind, got HTTP {} from the \
             read",
            read.status
        );
    }
}
