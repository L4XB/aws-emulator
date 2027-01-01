// SPDX-License-Identifier: CC0-1.0

//! Text a request field's own TYPE cannot read is refused with the error S3 publishes for that
//! field — never with the codec's report of a Rust type.
//!
//! The rule under test: a value a request carries in a QUERY PARAMETER, in a HEADER or inside
//! its DOCUMENT whose text the member it was written for cannot be read as — a word where an
//! integer is declared, a number past the range that integer holds, an element opened and
//! closed around nothing — is answered with the `<Code>`, the fixed `<Message>` and the
//! contextual members S3 publishes for THAT field, and never with the deserializer's own
//! sentence about the type it could not parse under a code no S3 client models. Where S3 reads
//! such a field as the NAME OF A STATE or as an ASK, it reads it case-insensitively and serves
//! the request rather than refusing it.
//!
//! The tables span what the rule generalises over rather than the one value that showed it:
//!
//! * the integer-argument table over every count and position this service takes as a query
//!   parameter and, per parameter, over the ways a text fails to be an integer of the member's
//!   own type (a word, a decimal, an exponent, a number one past the type's range, a number
//!   past the range a 64-bit integer holds) — and over the two surfaces that REQUIRE such a
//!   parameter, where the same text leaves the member unbound;
//! * the boolean rows over the spelling of a state (either case of either form) and over the
//!   texts that name no state at all;
//! * the retention-period rows over both units the period is stated in, each at the bound of
//!   what a period may be, one step past it, and stated with no text at all — beside the text
//!   that is no integer, which is the other refusal;
//! * the enum-header row over the part-scoped read's checksum mode.
//!
//! Every assertion drives a real HTTP request through the router the other suites in this
//! crate own, so what is pinned is the wire document.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The bytes every object in this suite holds.
const BODY: &[u8] = b"request-value-parse-subject";

/// The code S3 answers a value a request FIELD cannot carry with.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The code S3 answers a request it cannot carry out as given with.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a document that does not validate against its published schema with,
/// and that code's own fixed sentence.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The sentence S3 answers a header bound to a boolean member whose value is neither of the
/// two forms a boolean takes with.
const BOOLEAN_MESSAGE: &str = "Value should be either 'true' or 'false'";

/// Text no refusal in this suite may carry: the codec's own parse diagnostics, the framework's
/// constraint clause, and the generic code an XML-aware client cannot classify.
const LEAKED_TEXT: [&str; 6] = [
    "invalid bool",
    "invalid i32",
    "invalid digit found in string",
    "invalid integer",
    "failed to satisfy constraint",
    "ValidationException",
];

/// The ways a text fails to be an integer of a count's or a position's own `integer` type.
///
/// The last two are the ones a parse reports differently from the rest — a figure one step past
/// what the type holds, and one past what a 64-bit integer holds — and S3 states the same rule
/// for all of them.
const NOT_AN_INTEGER: &[(&str, &str)] = &[
    ("a word", "abc"),
    ("a decimal", "1.5"),
    ("an exponent", "1e3"),
    ("one past the type's range", "2147483648"),
    ("past a 64-bit range", "9223372036854775808"),
];

/// Assert that `answer` carries `code` at `status` with `message` as its sentence, that it
/// names each expected element, and that it leaks none of [`LEAKED_TEXT`].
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

/// The sentence S3 states for an integer ARGUMENT whose text is no integer at all, naming the
/// wire parameter the text arrived on.
fn not_an_integer_message(argument: &str) -> String {
    format!("Provided {argument} not an integer or within integer range")
}

/// One count or position this service takes as a QUERY PARAMETER: how the case names the call,
/// the request line it is driven with (`{value}` standing for the text under test), and the
/// parameter S3's document names when it refuses that text.
struct IntegerArgumentCase {
    call: &'static str,
    method: &'static str,
    uri: &'static str,
    argument: &'static str,
}

/// The counts and positions this suite drives, each with the query parameter the model binds it
/// from (`smithy_query(query="operation",operation="ListParts,ListMultipartUploads,ListObjects,
/// ListBuckets")` reports `MaxParts: {httpQuery: "max-parts"}`,
/// `MaxUploads: {httpQuery: "max-uploads"}`, `MaxKeys: {httpQuery: "max-keys"}` and
/// `MaxBuckets: {httpQuery: "max-buckets"}`).
///
/// Every one of them is OPTIONAL, so text the member cannot read leaves it unbound and the
/// listing is the place that refuses the text.
const INTEGER_ARGUMENT_CASES: &[IntegerArgumentCase] = &[
    IntegerArgumentCase {
        call: "ListParts",
        method: "GET",
        uri: "/{bucket}/{key}?uploadId={upload}&max-parts={value}",
        argument: "max-parts",
    },
    IntegerArgumentCase {
        call: "ListMultipartUploads",
        method: "GET",
        uri: "/{bucket}?uploads&max-uploads={value}",
        argument: "max-uploads",
    },
    IntegerArgumentCase {
        call: "ListObjects",
        method: "GET",
        uri: "/{bucket}?max-keys={value}",
        argument: "max-keys",
    },
    IntegerArgumentCase {
        call: "ListBuckets",
        method: "GET",
        uri: "/?max-buckets={value}",
        argument: "max-buckets",
    },
];

/// Start a multipart upload of `key` and answer the id it was given, which the part-scoped rows
/// address their upload by.
async fn start_upload(router: &MultiServiceRouter, bucket_name: &str, key: &str) -> String {
    let started = send(
        router,
        "POST",
        &format!("/{bucket_name}/{key}?uploads"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        started.status,
        200,
        "the upload must be initiated first, got {} with body {:?}",
        started.status,
        text(&started)
    );
    started
        .element("UploadId")
        .expect("the initiation reports the upload id")
}

#[tokio::test]
async fn an_integer_argument_that_is_no_integer_is_refused_by_naming_the_parameter() {
    let router = router();
    let bucket_name = "request-value-integer-argument";
    bucket(&router, bucket_name).await;
    let key = "subject.txt";
    put_object(&router, bucket_name, key, BODY, &[]).await;
    let upload = start_upload(&router, bucket_name, "parts.txt").await;

    for row in INTEGER_ARGUMENT_CASES {
        for (why, value) in NOT_AN_INTEGER {
            let uri = row
                .uri
                .replace("{bucket}", bucket_name)
                .replace("{key}", "parts.txt")
                .replace("{upload}", &upload)
                .replace("{value}", value);
            let case = format!("{}/{} as {why}", row.call, row.argument);
            let answer = send(&router, row.method, &uri, &[], "").await;
            assert_refusal(
                &case,
                &answer,
                400,
                INVALID_ARGUMENT,
                &not_an_integer_message(row.argument),
                &[
                    ("ArgumentName", Some(row.argument)),
                    ("ArgumentValue", Some(value)),
                ],
            );
        }
    }
}

#[tokio::test]
async fn an_integer_argument_a_call_requires_is_refused_by_naming_the_parameter_too() {
    let router = router();
    let bucket_name = "request-value-required-integer";
    bucket(&router, bucket_name).await;
    let key = "parts.txt";
    let upload = start_upload(&router, bucket_name, key).await;

    // The part WRITE and the part READ both address the part by a REQUIRED `partNumber`
    // (`smithy_query(query="operation",operation="UploadPart,GetPart")` reports
    // `PartNumber: {httpQuery: "partNumber", required: true}`), so text the member cannot read
    // leaves them with no part number at all — and S3 still names the parameter and echoes the
    // text, under the sentence the published range states.
    const PART_NUMBER_MESSAGE: &str = "Part number must be an integer between 1 and 10000, \
                                       inclusive";
    for (why, value) in NOT_AN_INTEGER {
        for (call, method) in [("UploadPart", "PUT"), ("GetPart", "GET")] {
            let uri = format!("/{bucket_name}/{key}?partNumber={value}&uploadId={upload}");
            let uri = match call {
                "GetPart" => format!("{uri}&part"),
                _ => uri,
            };
            let case = format!("{call}/partNumber as {why}");
            let answer = send_bytes(&router, method, &uri, &[], BODY).await;
            assert_refusal(
                &case,
                &answer,
                400,
                INVALID_ARGUMENT,
                PART_NUMBER_MESSAGE,
                &[
                    ("ArgumentName", Some("partNumber")),
                    ("ArgumentValue", Some(value)),
                ],
            );
        }
    }
}

/// The spellings of a state a boolean field is read as: both forms, in both cases.
const A_STATED_BOOLEAN: &[(&str, bool)] = &[
    ("true", true),
    ("TRUE", true),
    ("True", true),
    ("false", false),
    ("FALSE", false),
    ("False", false),
];

/// The texts that name no state at all.
const NOT_A_STATED_BOOLEAN: &[&str] = &["maybe", "yes", "1", ""];

#[tokio::test]
async fn a_boolean_header_is_read_as_the_state_it_names_in_any_case() {
    let router = router();
    let bucket_name = "request-value-boolean-header";
    bucket(&router, bucket_name).await;
    let key = "subject.txt";

    // The governance BYPASS a delete acts under: "indicates whether S3 Object Lock should
    // bypass Governance-mode restrictions" (`DeleteObjectRequest$BypassGovernanceRetention`).
    // The bucket under test has NO Object Lock, so a delete that STATES the field is refused for
    // what the field asks of such a bucket — the Object Lock precondition it violated, naming the
    // header — whichever state it names: the spelling of the state is READ rather than reported
    // as a value nothing could parse, which is what this suite is about, and the refusal that
    // follows is the same one for both states ([`super::object_delete_governance_bypass_field`]
    // pins the rule itself).
    const BYPASS_HEADER: &str = "x-amz-bypass-governance-retention";
    const WITHOUT_LOCK_MESSAGE: &str =
        "x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.";
    for (spelling, _) in A_STATED_BOOLEAN {
        put_object(&router, bucket_name, key, BODY, &[]).await;
        let answer = send(
            &router,
            "DELETE",
            &format!("/{bucket_name}/{key}"),
            &[(BYPASS_HEADER, spelling)],
            "",
        )
        .await;
        assert_refusal(
            &format!("DELETE/{BYPASS_HEADER} as {spelling:?}"),
            &answer,
            400,
            INVALID_ARGUMENT,
            WITHOUT_LOCK_MESSAGE,
            &[("ArgumentName", Some(BYPASS_HEADER))],
        );
    }

    // And a text naming no state at all is refused for the header, with the fixed sentence that
    // states the two forms and the `<ArgumentName>` the caller has to re-spell.
    for stated in NOT_A_STATED_BOOLEAN {
        put_object(&router, bucket_name, key, BODY, &[]).await;
        let answer = send(
            &router,
            "DELETE",
            &format!("/{bucket_name}/{key}"),
            &[(BYPASS_HEADER, stated)],
            "",
        )
        .await;
        assert_refusal(
            &format!("DELETE/{BYPASS_HEADER} as {stated:?}"),
            &answer,
            400,
            INVALID_ARGUMENT,
            BOOLEAN_MESSAGE,
            &[
                ("ArgumentName", Some(BYPASS_HEADER)),
                ("ArgumentValue", None),
            ],
        );
    }
}

#[tokio::test]
async fn a_boolean_field_that_only_asks_for_something_is_served_whatever_it_states() {
    let router = router();
    let bucket_name = "request-value-boolean-ask";
    bucket(&router, bucket_name).await;
    put_object(&router, bucket_name, "subject.txt", BODY, &[]).await;

    // The notification write's own ask: "skips validation of Amazon SQS, Amazon SNS, and
    // Lambda destinations" (`PutBucketNotificationConfigurationRequest$
    // SkipDestinationValidation`). A text naming no state asks for no skip, so the
    // configuration is stored and the write answers.
    for stated in NOT_A_STATED_BOOLEAN.iter().chain(["true", "TRUE"].iter()) {
        let answer = send(
            &router,
            "PUT",
            &format!("/{bucket_name}?notification"),
            &[("x-amz-skip-destination-validation", stated)],
            "<NotificationConfiguration></NotificationConfiguration>",
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {stated:?}: the notification write is served whatever the ask states, got {} \
             with body {:?}",
            answer.status,
            text(&answer)
        );
    }

    // And the listing's own ask: "if you want to return the owner field with each key in the
    // result, then set the FetchOwner field to true" (`ListObjectsV2Request$FetchOwner`).
    for stated in NOT_A_STATED_BOOLEAN.iter().chain(["true", "TRUE"].iter()) {
        let answer = send(
            &router,
            "GET",
            &format!("/{bucket_name}?list-type=2&fetch-owner={stated}"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {stated:?}: the listing is served whatever the ask states, got {} with body \
             {:?}",
            answer.status,
            text(&answer)
        );
    }
}

/// One default-retention period a configuration states: the element, the text it carries, and
/// the count the refusal echoes for it.
struct PeriodCase {
    element: &'static str,
    stated: &'static str,
    echoed: &'static str,
}

/// The periods that name no period at all — a count at the bound of what a period may be
/// (zero), one step past it (a negative count), and an element opened and closed around
/// nothing, in each of the two units the schema declares
/// (`smithy_query(query="shape",shape="DefaultRetention")` reports `Days` and `Years`).
const NOT_A_PERIOD: &[PeriodCase] = &[
    PeriodCase {
        element: "Days",
        stated: "0",
        echoed: "0",
    },
    PeriodCase {
        element: "Days",
        stated: "-1",
        echoed: "-1",
    },
    PeriodCase {
        element: "Days",
        stated: "",
        echoed: "0",
    },
    PeriodCase {
        element: "Years",
        stated: "0",
        echoed: "0",
    },
    PeriodCase {
        element: "Years",
        stated: "-1",
        echoed: "-1",
    },
    PeriodCase {
        element: "Years",
        stated: "",
        echoed: "0",
    },
];

/// An Object Lock configuration whose default retention runs in `element` for `stated`.
fn object_lock_configuration(element: &str, stated: &str) -> String {
    format!(
        "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled><Rule>\
         <DefaultRetention><Mode>GOVERNANCE</Mode><{element}>{stated}</{element}>\
         </DefaultRetention></Rule></ObjectLockConfiguration>"
    )
}

#[tokio::test]
async fn a_default_retention_period_that_is_no_period_names_the_element_and_the_count() {
    let router = router();
    let bucket_name = "request-value-retention-period";
    send(
        &router,
        "PUT",
        &format!("/{bucket_name}"),
        &[("x-amz-bucket-object-lock-enabled", "true")],
        "",
    )
    .await;

    const NOT_POSITIVE_MESSAGE: &str = "Default retention period must be a positive integer \
                                        value.";
    for row in NOT_A_PERIOD {
        let answer = send(
            &router,
            "PUT",
            &format!("/{bucket_name}?object-lock"),
            &[],
            &object_lock_configuration(row.element, row.stated),
        )
        .await;
        assert_refusal(
            &format!("{} as {:?}", row.element, row.stated),
            &answer,
            400,
            INVALID_ARGUMENT,
            NOT_POSITIVE_MESSAGE,
            &[
                ("ArgumentName", Some(row.element)),
                ("ArgumentValue", Some(row.echoed)),
            ],
        );
    }

    // And a period whose text is no integer at all is a document that does not validate against
    // the published schema, which is the other refusal entirely.
    for element in ["Days", "Years"] {
        for stated in ["abc", "1.5"] {
            let answer = send(
                &router,
                "PUT",
                &format!("/{bucket_name}?object-lock"),
                &[],
                &object_lock_configuration(element, stated),
            )
            .await;
            assert_refusal(
                &format!("{element} as {stated:?}"),
                &answer,
                400,
                MALFORMED_XML,
                MALFORMED_XML_MESSAGE,
                &[],
            );
        }
    }

    // A period the rule CAN use is still stored, so the rows above refuse a value rather than
    // the document they travelled in.
    let settled = send(
        &router,
        "PUT",
        &format!("/{bucket_name}?object-lock"),
        &[],
        &object_lock_configuration("Days", "1"),
    )
    .await;
    assert_eq!(
        settled.status,
        200,
        "a positive period is stored, got {} with body {:?}",
        settled.status,
        text(&settled)
    );
}

#[tokio::test]
async fn a_metadata_configuration_document_the_schema_cannot_read_is_the_families_own_refusal() {
    let router = router();
    let bucket_name = "request-value-metadata-configuration";
    bucket(&router, bucket_name).await;

    // The journal table's record-expiration day count is an `integer`
    // (`smithy_query(query="shape",shape="RecordExpiration")` reports
    // `Days: {target: RecordExpirationDays, type: integer}`), so a text that is no integer is a
    // document this API family cannot carry out — which that family answers with one terse code
    // and sentence of its own, however the document failed.
    for stated in ["abc", "1.5", ""] {
        let answer = send(
            &router,
            "POST",
            &format!("/{bucket_name}?metadataConfiguration"),
            &[],
            &format!(
                "<MetadataConfiguration><JournalTableConfiguration><RecordExpiration>\
                 <Expiration>ENABLED</Expiration><Days>{stated}</Days></RecordExpiration>\
                 </JournalTableConfiguration></MetadataConfiguration>"
            ),
        )
        .await;
        assert_refusal(
            &format!("CreateBucketMetadataConfiguration/Days as {stated:?}"),
            &answer,
            400,
            INVALID_REQUEST,
            "Request invalid",
            &[],
        );
    }
}

#[tokio::test]
async fn a_checksum_mode_outside_its_enum_names_the_header_on_the_part_read() {
    let router = router();
    let bucket_name = "request-value-checksum-mode";
    bucket(&router, bucket_name).await;
    let key = "parts.txt";
    let upload = start_upload(&router, bucket_name, key).await;

    // "To retrieve the checksum, this mode must be enabled" (`GetPartRequest$ChecksumMode`,
    // whose `ChecksumMode` enum publishes `ENABLED` alone), so a value naming no mode asks for
    // nothing S3 can carry out: the part-scoped read answers it as the bad argument it is,
    // naming the header and the value as sent.
    for stated in ["DISABLED", "enabled-ish", "", "1"] {
        let answer = send(
            &router,
            "GET",
            &format!("/{bucket_name}/{key}?partNumber=1&uploadId={upload}&part"),
            &[("x-amz-checksum-mode", stated)],
            "",
        )
        .await;
        assert_refusal(
            &format!("GetPart/x-amz-checksum-mode as {stated:?}"),
            &answer,
            400,
            INVALID_ARGUMENT,
            "Value for x-amz-checksum-mode is invalid.",
            &[
                ("ArgumentName", Some("x-amz-checksum-mode")),
                ("ArgumentValue", Some(stated)),
            ],
        );
    }
}
