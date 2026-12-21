// SPDX-License-Identifier: CC0-1.0

//! A value the published schema cannot READ is refused with the error S3 publishes for the
//! field it arrived in — never with the codec's own report of a Rust type.
//!
//! The rule under test: a value a request carries in a HEADER, in a QUERY PARAMETER or inside
//! its DOCUMENT that the member it was written for cannot be read as — text where a boolean,
//! an integer or an instant is declared, or an integer outside the range the member publishes
//! — is answered with the `<Code>`, the fixed `<Message>` and the contextual members S3
//! publishes for THAT field, and never with the deserializer's own sentence about the type it
//! could not parse under a code no S3 client models. A value the schema CAN read but a
//! published rule rejects is answered FIRST, which is what a request carrying both earns.
//!
//! The tables span what the rule generalises over rather than the one value that showed it:
//!
//! * the boolean-header table over the OPERATIONS that bind one and must CARRY OUT what it
//!   names and, per operation, over the ways a text fails to be one of the two forms a boolean
//!   takes (another word, a differently cased spelling of one of them, a number, the empty
//!   value) — plus the two forms themselves, which are served;
//! * the precedence rows over a request that breaks BOTH rules at once, one per published
//!   refusal the readable value earns (an unknown metadata directive, a storage class outside
//!   the published set);
//! * the conditional-size rows over the two conditional members S3 serves for directory
//!   buckets alone and over the ways their text fails to be read, against a general purpose
//!   bucket, which serves neither;
//! * the directory-bucket page-bound rows over each published bound of the range, one step
//!   past each end, and text that is no integer at all;
//! * the document rows over the integer member of a CORS rule and over the website document
//!   that states a redirect-all rule beside another member while also naming a scheme no
//!   redirect can be made over.
//!
//! Every assertion drives a real HTTP request through the router the other suites in this
//! crate own, so what is pinned is the wire document.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_cors::{get_cors, put_cors};
use super::bucket_lifecycle::{create_bucket, router, send, send_bytes_signed, Answer};
use super::bucket_website::{get_website, put_website};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_copy::copy_object;

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"unreadable-value-subject";

/// The code S3 answers a value a request FIELD cannot carry with.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The code S3 answers a document that does not validate against its published schema with,
/// and that code's own fixed sentence.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The code S3 answers a request asking for functionality it does not implement for the
/// resource addressed with, the status it carries, and that code's own fixed sentence for a
/// HEADER that asked.
const NOT_IMPLEMENTED: &str = "NotImplemented";
/// See [`NOT_IMPLEMENTED`].
const NOT_IMPLEMENTED_STATUS: u16 = 501;
/// See [`NOT_IMPLEMENTED`].
const NOT_IMPLEMENTED_HEADER_MESSAGE: &str =
    "A header you provided implies functionality that is not implemented";

/// The sentence S3 answers a header bound to a boolean member whose value is neither of the
/// two forms a boolean takes with.
const BOOLEAN_MESSAGE: &str = "Value should be either 'true' or 'false'";

/// Text no refusal in this suite may carry: the codec's own parse diagnostics, the
/// framework's constraint clause, and the generic code an XML-aware client cannot classify.
const LEAKED_TEXT: [&str; 5] = [
    "invalid bool",
    "invalid digit found in string",
    "invalid integer",
    "failed to satisfy constraint",
    "ValidationException",
];

/// The ways a text fails to be one of the two forms a boolean takes — the class the
/// boolean-header rule is about. Nothing here is `true` or `false`.
const NOT_A_BOOLEAN: &[(&str, &str)] = &[
    ("another word", "maybe"),
    ("an upper-cased form", "TRUE"),
    ("a capitalised form", "False"),
    ("a number", "1"),
    ("a yes", "yes"),
    ("no value at all", ""),
];

/// The two forms a boolean takes, which every one of those headers is SERVED with.
const A_BOOLEAN: &[&str] = &["true", "false"];

/// The ways a text fails to be an integer of a page bound's own type.
const NOT_AN_INTEGER: &[(&str, &str)] = &[
    ("a word", "many"),
    ("a decimal", "1.5"),
    ("an exponent", "1e3"),
    ("a value past the type's range", "2147483648"),
    ("a radix prefix", "0x10"),
];

/// Assert that `answer` carries `code` at `status` with `message` as its sentence, that it
/// names `element` (when one is expected) with `value`, and that it leaks none of
/// [`LEAKED_TEXT`].
fn assert_refusal(
    case: &str,
    answer: &Answer,
    status: u16,
    code: &str,
    message: &str,
    named: &[(&str, Option<&str>)],
) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the {code:?} code, got {:?} with body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the published sentence {message:?}, got {:?}",
        answer.error_message()
    );
    for (element, expected) in named {
        assert_eq!(
            answer.element(element).as_deref(),
            *expected,
            "case {case:?}: expected <{element}> to be {expected:?}, got {:?} in {:?}",
            answer.element(element),
            text(answer)
        );
    }
    let body = text(answer);
    for leaked in LEAKED_TEXT {
        assert!(
            !body.contains(leaked),
            "case {case:?}: the answer must not carry {leaked:?}, got {body:?}"
        );
    }
}

/// One operation that binds a boolean header: how the case names it, the header the model
/// binds, and the header that member needs beside it for the rest of the request to be one
/// the API serves.
struct BooleanHeaderCase {
    call: &'static str,
    header: &'static str,
    beside: &'static [(&'static str, &'static str)],
}

/// The operations this suite drives a boolean header through, each with the header the model
/// binds for it (`smithy_query(query="operation",operation="PutObject,CopyObject,DeleteObject,
/// PutBucketPolicy")` reports `BucketKeyEnabled:
/// {httpHeader: "x-amz-server-side-encryption-bucket-key-enabled"}`,
/// `BypassGovernanceRetention: {httpHeader: "x-amz-bypass-governance-retention"}` and
/// `ConfirmRemoveSelfBucketAccess:
/// {httpHeader: "x-amz-confirm-remove-self-bucket-access"}`).
///
/// Each of them names something the call must CARRY OUT, which is why an unreadable value is a
/// refusal: the bypass a delete acts under, the bucket key a write stores the object with, the
/// access a policy write confirms it is removing. The one boolean header of `CreateBucket` is
/// not here — it merely ASKS for Object Lock on the bucket being minted, and such a create is
/// served whatever the flag states (recorded behaviour, pinned by
/// [`super::zz_probe`]).
const BOOLEAN_HEADER_CASES: &[BooleanHeaderCase] = &[
    BooleanHeaderCase {
        call: "PutObject",
        header: "x-amz-server-side-encryption-bucket-key-enabled",
        // An S3 Bucket Key is a member only SSE-KMS has: "Server Side Encryption with AWS KMS
        // managed key requires HTTP header x-amz-server-side-encryption : aws:kms", so the
        // algorithm travels beside it — else the request breaks THAT published rule and says
        // nothing about the value the flag carried.
        beside: &[("x-amz-server-side-encryption", "aws:kms")],
    },
    BooleanHeaderCase {
        call: "CopyObject",
        header: "x-amz-server-side-encryption-bucket-key-enabled",
        beside: &[("x-amz-server-side-encryption", "aws:kms")],
    },
    BooleanHeaderCase {
        call: "DeleteObject",
        header: "x-amz-bypass-governance-retention",
        beside: &[],
    },
    BooleanHeaderCase {
        call: "PutBucketPolicy",
        header: "x-amz-confirm-remove-self-bucket-access",
        beside: &[],
    },
];

/// Drive `case`'s operation with its boolean header carrying `value`, against the bucket and
/// key this suite holds.
async fn boolean_header_request(
    router: &MultiServiceRouter,
    case: &BooleanHeaderCase,
    bucket_name: &str,
    key: &str,
    value: &str,
) -> Answer {
    let mut all: Vec<(&str, &str)> = vec![(case.header, value)];
    all.extend_from_slice(case.beside);
    let headers = all.as_slice();
    match case.call {
        "PutObject" => put_object(router, bucket_name, key, BODY, headers).await,
        "CopyObject" => {
            copy_object(
                router,
                bucket_name,
                "copied-destination",
                &format!("/{bucket_name}/{key}"),
                headers,
            )
            .await
        }
        "DeleteObject" => {
            send(
                router,
                "DELETE",
                &format!("/{bucket_name}/{key}"),
                headers,
                "",
            )
            .await
        }
        "CreateBucket" => {
            send(
                router,
                "PUT",
                &format!("/{bucket_name}-lock-{value_slug}", value_slug = slug(value)),
                headers,
                "",
            )
            .await
        }
        _ => {
            send(
                router,
                "PUT",
                &format!("/{bucket_name}?policy"),
                headers,
                &bucket_policy(bucket_name),
            )
            .await
        }
    }
}

/// A bucket-name-safe rendering of `value`, so the create rows each address a NAME of their
/// own rather than re-creating one bucket.
fn slug(value: &str) -> String {
    let slug: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match slug.is_empty() {
        true => "empty".to_string(),
        false => slug,
    }
}

/// A policy document the bucket-policy write accepts, so a row that is SERVED really stores
/// one.
fn bucket_policy(bucket_name: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Sid":"owner","Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::000000000000:root"}},"Action":"s3:GetObject","Resource":"arn:aws:s3:::{bucket_name}/*"}}]}}"#
    )
}

#[tokio::test]
async fn a_boolean_header_that_is_neither_form_is_refused_by_naming_the_header() {
    let router = router();
    let bucket_name = "unreadable-boolean-header";
    bucket(&router, bucket_name).await;
    let key = "subject.txt";
    let stored = put_object(&router, bucket_name, key, BODY, &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the subject object must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    for row in BOOLEAN_HEADER_CASES {
        for (why, value) in NOT_A_BOOLEAN {
            let case = format!("{}/{} as {why}", row.call, row.header);
            let answer = boolean_header_request(&router, row, bucket_name, key, value).await;
            assert_refusal(
                &case,
                &answer,
                400,
                INVALID_ARGUMENT,
                BOOLEAN_MESSAGE,
                // The sentence states the two forms the value had to be one of, so the header
                // alone says what the caller must re-spell: no value is echoed beside it.
                &[("ArgumentName", Some(row.header)), ("ArgumentValue", None)],
            );
        }

        // The object the refused calls addressed is still there: a request refused for a
        // value nothing could read must not have written, copied or deleted anything.
        let read = get_object(&router, bucket_name, key, "", &[]).await;
        assert_eq!(
            read.status,
            200,
            "case {}: a refused call must leave the object exactly as it was, got {} with body \
             {:?}",
            row.call,
            read.status,
            text(&read)
        );
    }
}

#[tokio::test]
async fn either_form_of_a_boolean_header_is_served() {
    let router = router();
    let bucket_name = "readable-boolean-header";
    bucket(&router, bucket_name).await;
    // The governance BYPASS asks for a governance-mode retention to be LIFTED, which only a
    // bucket with S3 Object Lock can hold: on a bucket without it the field is refused for
    // what it asks rather than for the boolean it carries, so the row that binds it is driven
    // against a bucket that has Object Lock enabled — the header
    // `CreateBucket` takes it at creation through ("specifies whether you want S3 Object Lock
    // to be enabled for the new bucket", `CreateBucketRequest$ObjectLockEnabledForBucket`).
    let locked = "readable-boolean-header-locked";
    send(
        &router,
        "PUT",
        &format!("/{locked}"),
        &[("x-amz-bucket-object-lock-enabled", "true")],
        "",
    )
    .await;

    for row in BOOLEAN_HEADER_CASES {
        let bucket_name = match row.header == "x-amz-bypass-governance-retention" {
            true => locked,
            false => bucket_name,
        };
        for value in A_BOOLEAN {
            // Each row writes its own key, so a served DELETE row cannot take another row's
            // subject away.
            let key = format!("{}-{value}.txt", slug(row.call));
            let stored = put_object(&router, bucket_name, &key, BODY, &[]).await;
            assert_eq!(
                stored.status,
                200,
                "case {}/{value}: the subject object must be stored first, got {} with body {:?}",
                row.call,
                stored.status,
                text(&stored)
            );
            let case = format!("{}/{} as {value}", row.call, row.header);
            let answer = boolean_header_request(&router, row, bucket_name, &key, value).await;
            assert!(
                (200..300).contains(&answer.status),
                "case {case:?}: a boolean the member can read is served, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
        }
    }
}

#[tokio::test]
async fn a_value_a_published_rule_rejects_is_answered_before_one_nothing_can_read() {
    let router = router();
    let bucket_name = "unreadable-value-precedence";
    bucket(&router, bucket_name).await;
    let key = "subject.txt";
    put_object(&router, bucket_name, key, BODY, &[]).await;

    // A copy that names a metadata directive outside the published set AND a bucket-key flag
    // nothing can read: the directive is a value the schema reads and a published rule
    // rejects, so it is what the copy is refused for ("Unknown metadata directive.", the
    // sentence `MetadataDirective`'s own set publishes).
    let answer = copy_object(
        &router,
        bucket_name,
        "precedence-destination",
        &format!("/{bucket_name}/{key}"),
        &[
            ("x-amz-metadata-directive", "MERGE"),
            (
                "x-amz-server-side-encryption-bucket-key-enabled",
                "maybe",
            ),
        ],
    )
    .await;
    assert_refusal(
        "CopyObject/an unknown directive beside an unreadable boolean",
        &answer,
        400,
        INVALID_ARGUMENT,
        "Unknown metadata directive.",
        &[
            ("ArgumentName", Some("x-amz-metadata-directive")),
            ("ArgumentValue", Some("MERGE")),
        ],
    );

    // And a write that names a storage class outside the published set beside the same
    // unreadable flag: the class is what the write is refused for, under the code S3
    // publishes for one, naming the class asked for in the member its document carries.
    let answer = put_object(
        &router,
        bucket_name,
        "precedence-written.txt",
        BODY,
        &[
            ("x-amz-storage-class", "ULTRA"),
            (
                "x-amz-server-side-encryption-bucket-key-enabled",
                "maybe",
            ),
        ],
    )
    .await;
    assert_refusal(
        "PutObject/an unpublished storage class beside an unreadable boolean",
        &answer,
        400,
        "InvalidStorageClass",
        "The storage class you specified is not valid",
        &[("StorageClassRequested", Some("ULTRA"))],
    );
}

/// The two conditional members S3 serves for DIRECTORY buckets alone, each with a text the
/// member's own type cannot read (`DeleteObjectRequest$IfMatchSize` is a `long`,
/// `$IfMatchLastModifiedTime` a `timestamp`).
const DIRECTORY_BUCKET_ONLY_CONDITIONS: &[(&str, &[&str])] = &[
    ("x-amz-if-match-size", &["abc", "1.5", "", "9e9"]),
    (
        "x-amz-if-match-last-modified-time",
        &["abc", "yesterday", "", "2026-13-45T99:99:99Z"],
    ),
];

#[tokio::test]
async fn a_conditional_a_general_purpose_bucket_cannot_serve_names_the_header_whatever_it_carries()
{
    let router = router();
    let bucket_name = "unreadable-conditional-size";
    bucket(&router, bucket_name).await;
    let key = "conditional.txt";
    put_object(&router, bucket_name, key, BODY, &[]).await;

    for (header, values) in DIRECTORY_BUCKET_ONLY_CONDITIONS {
        for value in *values {
            let case = format!("DeleteObject/{header} as {value:?}");
            let answer = send(
                &router,
                "DELETE",
                &format!("/{bucket_name}/{key}"),
                &[(header, value)],
                "",
            )
            .await;
            assert_refusal(
                &case,
                &answer,
                NOT_IMPLEMENTED_STATUS,
                NOT_IMPLEMENTED,
                NOT_IMPLEMENTED_HEADER_MESSAGE,
                &[("Header", Some(header))],
            );
            let read = get_object(&router, bucket_name, key, "", &[]).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?}: a refused delete must leave the object exactly as it was, got \
                 {} with body {:?}",
                read.status,
                text(&read)
            );
        }
    }
}

/// The credential scope a client of the S3 EXPRESS control endpoint presents, and the host it
/// addresses — the surface `ListDirectoryBuckets` is served on.
const S3_EXPRESS_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3express/aws4_request, \
     SignedHeaders=host, Signature=not-verified";
/// See [`S3_EXPRESS_AUTHORIZATION`].
const S3_EXPRESS_CONTROL_HOST: &str = "s3express-control.us-east-1.amazonaws.com";

/// The published bounds of that listing's page size (`MaxDirectoryBuckets`:
/// `range {min 0, max 1000}`).
const MAX_DIRECTORY_BUCKETS_BOUNDS: (i32, i32) = (0, 1_000);

/// `GET /?x-id=ListDirectoryBuckets` with `query` appended, signed for that endpoint.
async fn list_directory_buckets(router: &MultiServiceRouter, query: &str) -> Answer {
    send_bytes_signed(
        router,
        S3_EXPRESS_AUTHORIZATION,
        "GET",
        S3_EXPRESS_CONTROL_HOST,
        &format!("/?x-id=ListDirectoryBuckets{query}"),
        &[],
        b"",
    )
    .await
}

#[tokio::test]
async fn a_directory_bucket_page_bound_outside_its_range_names_the_parameter_and_the_bounds() {
    let router = router();
    let (minimum, maximum) = MAX_DIRECTORY_BUCKETS_BOUNDS;
    let outside_bounds =
        format!("Argument max-directory-buckets must be an integer between {minimum} and {maximum}");

    // An INTEGER outside the published range: each bound one step past, and far past.
    for value in [
        (minimum - 1).to_string(),
        (maximum + 1).to_string(),
        "-1000".to_string(),
        i32::MAX.to_string(),
    ] {
        let case = format!("ListDirectoryBuckets/max-directory-buckets {value}");
        let answer = list_directory_buckets(&router, &format!("&max-directory-buckets={value}")).await;
        assert_refusal(
            &case,
            &answer,
            400,
            INVALID_ARGUMENT,
            &outside_bounds,
            &[
                ("ArgumentName", Some("max-directory-buckets")),
                ("ArgumentValue", Some(value.as_str())),
            ],
        );
    }

    // And text that is no integer of the member's type at all, which states no bound: the
    // sentence says so and says nothing about the type that could not read it.
    for (why, value) in NOT_AN_INTEGER {
        let case = format!("ListDirectoryBuckets/max-directory-buckets as {why}");
        let answer = list_directory_buckets(&router, &format!("&max-directory-buckets={value}")).await;
        assert_refusal(
            &case,
            &answer,
            400,
            INVALID_ARGUMENT,
            "Provided max-directory-buckets not an integer or within integer range",
            &[
                ("ArgumentName", Some("max-directory-buckets")),
                ("ArgumentValue", Some(value)),
            ],
        );
    }

    // Every bound the range admits is SERVED, as is the parameter stated with no value, which
    // asks for no bound at all.
    for value in [minimum.to_string(), "1".to_string(), maximum.to_string(), String::new()] {
        let case = format!("ListDirectoryBuckets/max-directory-buckets {value:?}");
        let answer = list_directory_buckets(&router, &format!("&max-directory-buckets={value}")).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: a bound the range admits is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
    }
}

#[tokio::test]
async fn a_document_value_the_published_schema_cannot_read_is_refused_as_a_malformed_document() {
    let router = router();
    let bucket_name = "unreadable-document-value";
    bucket(&router, bucket_name).await;

    // `CORSRule$MaxAgeSeconds` is an integer member (`smithy_query(query="shape",
    // shape="CORSRule")`), so an element carrying anything else is a document that does not
    // validate against the published schema — whatever the rest of the rule says.
    let rule = |max_age: &str| {
        format!(
            "<CORSRule><AllowedMethod>GET</AllowedMethod>\
             <AllowedOrigin>https://example.com</AllowedOrigin>\
             <MaxAgeSeconds>{max_age}</MaxAgeSeconds></CORSRule>"
        )
    };
    for (why, value) in NOT_AN_INTEGER {
        let case = format!("PutBucketCors/MaxAgeSeconds as {why}");
        let answer = put_cors(&router, bucket_name, &rule(value)).await;
        assert_refusal(
            &case,
            &answer,
            400,
            MALFORMED_XML,
            MALFORMED_XML_MESSAGE,
            &[],
        );
    }

    // An integer the member CAN read is stored and reported back, so the rows above are
    // about the value and not about the rule they travelled in.
    let stored = put_cors(&router, bucket_name, &rule("3000")).await;
    assert_eq!(
        stored.status,
        200,
        "a readable age is stored, got {} with body {:?}",
        stored.status,
        text(&stored)
    );
    let read = get_cors(&router, bucket_name).await;
    assert_eq!(
        read.element("MaxAgeSeconds").as_deref(),
        Some("3000"),
        "the stored rule reports the age it was written with, got {:?} in {:?}",
        read.element("MaxAgeSeconds"),
        text(&read)
    );
}

#[tokio::test]
async fn a_website_document_states_its_whole_document_rule_before_one_about_a_value() {
    let router = router();
    let bucket_name = "unreadable-website-order";
    create_bucket(&router, bucket_name, None, None).await;

    // "If you specify this property, you can't specify any other property"
    // (`WebsiteConfiguration$RedirectAllRequestsTo`) is a rule about the DOCUMENT as a whole,
    // so it is what such a document is refused for even when a value inside it also breaks a
    // rule of its own — here a `Protocol` naming no scheme a redirect can be made over.
    for (why, redirect_all) in [
        (
            "a scheme no redirect can be made over",
            "<RedirectAllRequestsTo><HostName>www.example.com</HostName>\
             <Protocol>ftp</Protocol></RedirectAllRequestsTo>",
        ),
        (
            "an empty scheme",
            "<RedirectAllRequestsTo><HostName>www.example.com</HostName>\
             <Protocol></Protocol></RedirectAllRequestsTo>",
        ),
    ] {
        let case = format!("PutBucketWebsite/redirect-all beside routing rules and {why}");
        let document = format!(
            "{redirect_all}<RoutingRules><RoutingRule><Redirect>\
             <HostName>other.example.com</HostName></Redirect></RoutingRule></RoutingRules>"
        );
        let answer = put_website(&router, bucket_name, &document).await;
        assert_refusal(
            &case,
            &answer,
            400,
            INVALID_ARGUMENT,
            "RedirectAllRequestsTo cannot be provided in conjunction with other Routing Rules.",
            &[
                ("ArgumentName", Some("RedirectAllRequestsTo")),
                ("ArgumentValue", Some("not null")),
            ],
        );
        let read = get_website(&router, bucket_name).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused put stores no configuration, got {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}

#[tokio::test]
async fn a_conditional_write_the_api_does_not_serve_names_the_header_and_the_value_it_refuses() {
    let router = router();
    let bucket_name = "unreadable-conditional-write";
    bucket(&router, bucket_name).await;

    // `If-None-Match` "expects the '*' (asterisk) character"
    // (`PutObjectRequest$IfNoneMatch`), so any other value asks for a write conditioned on
    // WHICH representation the key holds: the 501 names the header, and the additional
    // message is where the refusal says it is the VALUE of that header this API does not take.
    for value in ["\"an-entity-tag\"", "*,*", "W/\"weak\"", "abc"] {
        let case = format!("PutObject/If-None-Match as {value:?}");
        let answer = put_object(
            &router,
            bucket_name,
            "conditional-write.txt",
            BODY,
            &[("If-None-Match", value)],
        )
        .await;
        assert_refusal(
            &case,
            &answer,
            NOT_IMPLEMENTED_STATUS,
            NOT_IMPLEMENTED,
            NOT_IMPLEMENTED_HEADER_MESSAGE,
            &[
                ("Header", Some("If-None-Match")),
                (
                    "additionalMessage",
                    Some("We don't accept the provided value of If-None-Match header for this API"),
                ),
            ],
        );
    }

    // The one form the member takes is served.
    let served = put_object(
        &router,
        bucket_name,
        "conditional-served.txt",
        BODY,
        &[("If-None-Match", "*")],
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "the one form the member takes is served, got {} with body {:?}",
        served.status,
        text(&served)
    );
}

#[tokio::test]
async fn an_sse_c_header_set_missing_its_key_says_which_of_the_two_values_is_missing() {
    let router = router();
    let bucket_name = "unreadable-sse-c-pair";
    bucket(&router, bucket_name).await;
    let key = "sse-c-subject.txt";
    put_object(&router, bucket_name, key, BODY, &[]).await;

    // The three SSE-C headers carry ONE key, and each sentence states what about those two
    // values the request got wrong: a set that names the algorithm S3 serves and no key is
    // missing the KEY, not the algorithm, and a set carrying a key that is not one the
    // algorithm takes is told about that key rather than asked for one.
    for (why, headers, message) in [
        (
            "the algorithm alone",
            vec![("x-amz-server-side-encryption-customer-algorithm", "AES256")],
            "Requests specifying Server Side Encryption with Customer provided keys must \
             provide an appropriate secret key.",
        ),
        (
            "the algorithm and an empty key",
            vec![
                ("x-amz-server-side-encryption-customer-algorithm", "AES256"),
                ("x-amz-server-side-encryption-customer-key", ""),
            ],
            "Requests specifying Server Side Encryption with Customer provided keys must \
             provide an appropriate secret key.",
        ),
        (
            "the algorithm and a key of the wrong length",
            vec![
                ("x-amz-server-side-encryption-customer-algorithm", "AES256"),
                ("x-amz-server-side-encryption-customer-key", "c2hvcnQ="),
            ],
            // A key that is THERE and is not one the algorithm takes is its own sentence: the
            // caller has a key to fix rather than one to supply.
            "The secret key was invalid for the specified algorithm.",
        ),
    ] {
        let case = format!("CopyObject/SSE-C with {why}");
        let answer = copy_object(
            &router,
            bucket_name,
            "sse-c-destination.txt",
            &format!("/{bucket_name}/{key}"),
            &headers,
        )
        .await;
        assert_refusal(
            &case,
            &answer,
            400,
            INVALID_ARGUMENT,
            message,
            &[("ArgumentName", Some("x-amz-server-side-encryption"))],
        );
    }

    // And a set that names no algorithm S3 serves is missing the ALGORITHM, which is the
    // other sentence — so the pair is about which value was wrong rather than about the
    // family. The key it carries is a usable one (the Base64 of 32 zero bytes), because the
    // KEY is the half S3 answers for first when both are wrong.
    let answer = copy_object(
        &router,
        bucket_name,
        "sse-c-destination.txt",
        &format!("/{bucket_name}/{key}"),
        &[(
            "x-amz-server-side-encryption-customer-key",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        )],
    )
    .await;
    assert_refusal(
        "CopyObject/SSE-C with a key and no algorithm",
        &answer,
        400,
        INVALID_ARGUMENT,
        "Requests specifying Server Side Encryption with Customer provided keys must provide a \
         valid encryption algorithm.",
        &[("ArgumentName", Some("x-amz-server-side-encryption"))],
    );
}
