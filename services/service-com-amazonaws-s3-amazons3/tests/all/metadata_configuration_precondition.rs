// SPDX-License-Identifier: CC0-1.0

//! WHEN an update of one of an S3 Metadata configuration's tables is judged against the
//! CONFIGURATION it addresses, relative to what its own document asks for.
//!
//! The rule: each of the three table updates acts on a table of an existing configuration —
//! "to use this operation, the bucket must have an existing Amazon S3 Metadata configuration"
//! (each operation's own documentation) — so the RESOURCE such a request addresses is resolved
//! before what the document asks for is judged: a bucket carrying no configuration is answered
//! `MetadataConfigurationNotFound` at HTTP 404, with the addressed bucket in the `<BucketName>`
//! member, rather than with a refusal of the state the payload asks for. A caller told its
//! payload cannot be carried out, where the real condition is that the bucket has no
//! configuration yet, rewrites a document that was never the problem — and the status is what
//! decides whether it provisions its way out (404) or rewrites its request (400).
//!
//! What stays AHEAD of that resource: a value outside a set the PUBLISHED SCHEMA confines it to
//! is refused by the request boundary, before any handler runs, and so before the configuration
//! is looked up — recorded behaviour for exactly these payloads (`xml_payload_semantic_refusals`
//! pins the refusal itself). So this suite spans both halves: which refusals the configuration's
//! absence now precedes, and which ones still precede it.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH update the request is — the annotation table's, the inventory table's and the
//!   journal table's, every operation that updates a table of one configuration;
//! * WHICH rule the document breaks, and WHICH layer owns it: a pair the HANDLER refuses (an
//!   encryption configuration beside a state that leaves no table behind, the KMS key that
//!   algorithm needs, a retention outside the published day range), a value outside a closed
//!   enum of the payload, which the BOUNDARY refuses, and a document that breaks no rule at
//!   all;
//! * the FORM of the bucket name the request addresses (hyphenated, and dotted), which the
//!   envelope has to carry back as sent;
//! * the ADDRESS FORM (path style, and virtual-hosted style, where the bucket is the first
//!   label of the host and the path is the subresource alone).

use super::bucket_lifecycle::{create_bucket, router, send, send_bytes_to_host, Answer};
use super::bucket_metadata_configuration::{
    create_metadata_configuration, get_metadata_configuration, XMLNS,
};
use super::object_and_tagging_roundtrip::text;

/// The code Amazon S3 answers a call addressing the S3 Metadata configuration of a bucket that
/// carries none with, that code's own FIXED sentence, and the status it is rendered with.
/// Spelled out here rather than read from the service's own constants, so this suite pins the
/// wire contract a client branches on and not the implementation's spelling of it — as every
/// code and sentence below is.
const NOT_FOUND_CODE: &str = "MetadataConfigurationNotFound";
/// See [`NOT_FOUND_CODE`].
const NOT_FOUND_MESSAGE: &str = "The metadata configuration was not found";
/// See [`NOT_FOUND_CODE`] — a resource that is not there, not a request that is malformed.
const NOT_FOUND_STATUS: u16 = 404;

/// The code the S3 Metadata configuration APIs answer every semantic refusal of their payloads
/// with — a request they cannot carry out as given — and the status every one of them is
/// rendered at.
const INVALID_REQUEST_CODE: &str = "InvalidRequest";
/// See [`INVALID_REQUEST_CODE`].
const INVALID_REQUEST_STATUS: u16 = 400;

/// The TERSE sentence that code carries where the refusal states nothing but that the request,
/// as given, is not one S3 can carry out.
const TERSE_INVALID_REQUEST_MESSAGE: &str = "Request invalid";

/// The sentence it carries for an update that takes the ANNOTATION table away while also
/// carrying an encryption configuration for it: fixed text naming the combination refused and
/// the member to drop, about the table of the configuration the request was about.
const ANNOTATION_DISABLE_WITH_ENCRYPTION_MESSAGE: &str =
    "When you're disabling an annotation table, you can't change its encryption configuration. \
     To disable the annotation table, remove the encryption configuration from the request, and \
     then try again.";

/// See [`ANNOTATION_DISABLE_WITH_ENCRYPTION_MESSAGE`] — the same sentence about the INVENTORY
/// table, the other table of a configuration whose update carries that container.
const INVENTORY_DISABLE_WITH_ENCRYPTION_MESSAGE: &str =
    "When you're disabling an inventory table, you can't change its encryption configuration. \
     To disable the inventory table, remove the encryption configuration from the request, and \
     then try again.";

/// The sentence it carries for a metadata table whose encryption names the KMS algorithm with
/// no key ARN beside it: fixed text naming the member to set and the two values
/// `TableSseAlgorithm` publishes.
const KMS_KEY_REQUIRED_MESSAGE: &str =
    "When sseAlgorithm is set to \"aws:kms\", you must specify a value for KmsKeyArn. Either \
     set sseAlgorithm to \"AES256\", or specify the KmsKeyArn value, and then try again.";

/// And the sentence it carries for journal table record expiration that states no usable
/// retention period: fixed text naming the member, the published range and what to do next.
const INVALID_RECORD_EXPIRATION_MESSAGE: &str =
    "When RecordExpiration is set to ENABLED, the Days value must be specified. This value \
     must be a whole number from 7 to 2147483647. Specify a valid Days value, and then try \
     again.";

/// The code Amazon S3 answers a request that carried NO body where the operation requires a
/// document with, and that code's own sentence (Amazon S3 API Reference, *Error responses*).
const MISSING_REQUEST_BODY_CODE: &str = "MissingRequestBodyError";
/// See [`MISSING_REQUEST_BODY_CODE`].
const MISSING_REQUEST_BODY_MESSAGE: &str = "Request Body is empty";

/// A value no closed enum of this model publishes: `TableSseAlgorithm` publishes
/// [aws:kms, AES256], and `AnnotationConfigurationState`, `InventoryConfigurationState` and
/// `ExpirationState` each publish [ENABLED, DISABLED]
/// (`smithy_query(query="shape",shape="TableSseAlgorithm,ExpirationState,AnnotationConfigurationState,InventoryConfigurationState")`).
const OUTSIDE_EVERY_VOCABULARY: &str = "NOT_A_PUBLISHED_VALUE";

/// The `MetadataConfiguration` the bucket that DOES carry one is created with: a journal table
/// with its record expiration off, which is the whole of what a configuration must state
/// (`MetadataConfiguration$JournalTableConfiguration` is its only required member).
fn starting_configuration() -> String {
    format!(
        "<MetadataConfiguration xmlns=\"{XMLNS}\"><JournalTableConfiguration>\
         <RecordExpiration><Expiration>DISABLED</Expiration></RecordExpiration>\
         </JournalTableConfiguration></MetadataConfiguration>"
    )
}

/// An `EncryptionConfiguration` naming `algorithm`, with a KMS key ARN beside it only when the
/// row asks for one — the member that pair is refused for when the algorithm is the KMS one.
fn encryption_of(algorithm: &str, key: Option<&str>) -> String {
    let key = key
        .map(|key| format!("<KmsKeyArn>{key}</KmsKeyArn>"))
        .unwrap_or_default();
    format!(
        "<EncryptionConfiguration><SseAlgorithm>{algorithm}</SseAlgorithm>{key}\
         </EncryptionConfiguration>"
    )
}

/// An `AnnotationTableConfigurationUpdates` document naming `state`, with `encryption` inside
/// it when the row carries one and the `Role` when it names one.
fn annotation_updates(state: &str, encryption: Option<String>, role: Option<&str>) -> String {
    let encryption = encryption.unwrap_or_default();
    let role = role
        .map(|role| format!("<Role>{role}</Role>"))
        .unwrap_or_default();
    format!(
        "<AnnotationTableConfiguration xmlns=\"{XMLNS}\">\
         <ConfigurationState>{state}</ConfigurationState>{encryption}{role}\
         </AnnotationTableConfiguration>"
    )
}

/// An `InventoryTableConfigurationUpdates` document naming `state`, with `encryption` inside it
/// when the row carries one.
fn inventory_updates(state: &str, encryption: Option<String>) -> String {
    let encryption = encryption.unwrap_or_default();
    format!(
        "<InventoryTableConfiguration xmlns=\"{XMLNS}\">\
         <ConfigurationState>{state}</ConfigurationState>{encryption}\
         </InventoryTableConfiguration>"
    )
}

/// A `JournalTableConfigurationUpdates` document naming `expiration`, with the retention `Days`
/// beside it when the row states one.
fn journal_updates(expiration: &str, days: Option<u32>) -> String {
    let days = days
        .map(|days| format!("<Days>{days}</Days>"))
        .unwrap_or_default();
    format!(
        "<JournalTableConfiguration xmlns=\"{XMLNS}\"><RecordExpiration>\
         <Expiration>{expiration}</Expiration>{days}</RecordExpiration>\
         </JournalTableConfiguration>"
    )
}

/// One row: which update the request is, the document it carries, and the refusal that very
/// same request earns once the bucket DOES carry a configuration.
struct Row {
    case: &'static str,
    /// The subresource the update addresses.
    subresource: &'static str,
    /// The document the request carries.
    payload: String,
    /// The `<Code>` and `<Message>` the same request earns against a bucket that carries a
    /// configuration — `None` for a document that breaks no rule of its own, where what it is
    /// answered depends on the configuration's own lifecycle rather than on the payload.
    once_configured: Option<(&'static str, &'static str)>,
}

/// The rows whose document breaks a rule the HANDLER owns, or breaks none at all: every one of
/// them is answered about the configuration that is not there.
fn handler_rule_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the annotation table, an encryption configuration beside a disable",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates("DISABLED", Some(encryption_of("AES256", None)), None),
            once_configured: Some((
                INVALID_REQUEST_CODE,
                ANNOTATION_DISABLE_WITH_ENCRYPTION_MESSAGE,
            )),
        },
        Row {
            case: "the annotation table, the KMS algorithm with no key ARN beside it",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates("ENABLED", Some(encryption_of("aws:kms", None)), None),
            once_configured: Some((INVALID_REQUEST_CODE, KMS_KEY_REQUIRED_MESSAGE)),
        },
        Row {
            case: "the inventory table, an encryption configuration beside a disable",
            subresource: "metadataInventoryTable",
            payload: inventory_updates("DISABLED", Some(encryption_of("AES256", None))),
            once_configured: Some((
                INVALID_REQUEST_CODE,
                INVENTORY_DISABLE_WITH_ENCRYPTION_MESSAGE,
            )),
        },
        Row {
            case: "the journal table, a retention below the published floor",
            subresource: "metadataJournalTable",
            payload: journal_updates("ENABLED", Some(1)),
            once_configured: Some((INVALID_REQUEST_CODE, INVALID_RECORD_EXPIRATION_MESSAGE)),
        },
        Row {
            case: "the annotation table, a document breaking no rule at all",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates("DISABLED", None, None),
            once_configured: None,
        },
        Row {
            case: "the inventory table, a document breaking no rule at all",
            subresource: "metadataInventoryTable",
            payload: inventory_updates("DISABLED", None),
            once_configured: None,
        },
        Row {
            case: "the journal table, a document breaking no rule at all",
            subresource: "metadataJournalTable",
            payload: journal_updates("ENABLED", Some(7)),
            once_configured: None,
        },
    ]
}

/// The rows whose document carries a value outside a set the PUBLISHED SCHEMA confines it to:
/// each is refused by the request boundary, which is ahead of the configuration the call
/// addresses — so these keep that refusal on a bucket carrying no configuration at all.
fn boundary_rule_rows() -> Vec<(&'static str, &'static str, String)> {
    vec![
        (
            "the annotation table, its encryption algorithm outside its enum",
            "metadataAnnotationTable",
            annotation_updates(
                "ENABLED",
                Some(encryption_of(OUTSIDE_EVERY_VOCABULARY, None)),
                None,
            ),
        ),
        (
            "the annotation table, its state outside its enum",
            "metadataAnnotationTable",
            annotation_updates(OUTSIDE_EVERY_VOCABULARY, None, None),
        ),
        (
            "the inventory table, its state outside its enum",
            "metadataInventoryTable",
            inventory_updates(OUTSIDE_EVERY_VOCABULARY, None),
        ),
        (
            "the journal table, its record expiration outside its enum",
            "metadataJournalTable",
            journal_updates(OUTSIDE_EVERY_VOCABULARY, None),
        ),
    ]
}

/// The bucket row `index` addresses: a hyphenated name and a dotted one, both names a create
/// records, so the envelope has to carry back whichever form the request addressed.
fn bucket_of(prefix: &str, index: usize) -> String {
    match index % 2 {
        0 => format!("{prefix}-{index}"),
        _ => format!("{prefix}.{index}"),
    }
}

/// Create `bucket` and fail the case loudly when the create did not take.
async fn given_a_bucket(router: &smithy_server_runtime::MultiServiceRouter, case: &str, bucket: &str) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the bucket {bucket:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

/// Assert `answer` is the refusal a call addressing the configuration `bucket` has not got
/// earns: the fixed code and sentence of that class, at that class's status, naming the bucket
/// the request addressed.
fn assert_the_configuration_is_not_found(answer: &Answer, case: &str, bucket: &str) {
    assert_eq!(
        answer.status, NOT_FOUND_STATUS,
        "case {case:?}: expected HTTP {NOT_FOUND_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        NOT_FOUND_CODE,
        "case {case:?}: expected the code {NOT_FOUND_CODE:?}, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        NOT_FOUND_MESSAGE,
        "case {case:?}: expected the sentence {NOT_FOUND_MESSAGE:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("BucketName").as_deref(),
        Some(bucket),
        "case {case:?}: the error document must name the bucket the request addressed, got \
         {:?} in {:?}",
        answer.element("BucketName"),
        text(answer)
    );
}

/// RULE: an update of a table of an S3 Metadata configuration sent to a bucket carrying none is
/// answered about the configuration that is not there, whatever rule of its own its document
/// breaks — and the very same document is judged for that rule once the bucket has a
/// configuration, so the payload's refusal is ordered after the resource rather than lost.
#[tokio::test]
async fn the_missing_configuration_is_answered_before_the_payloads_own_rules() {
    let router = router();

    // The neighbour that DOES carry a configuration, so each row can send its very same
    // request to a bucket that gets past the resource.
    let configured = "metadata-precondition-configured";
    given_a_bucket(&router, "the configured neighbour", configured).await;
    let recorded =
        create_metadata_configuration(&router, configured, &[], &starting_configuration()).await;
    assert_eq!(
        recorded.status, 200,
        "the neighbour's configuration must be recorded, got {} with body {:?}",
        recorded.status,
        text(&recorded)
    );

    for (index, row) in handler_rule_rows().iter().enumerate() {
        let Row {
            case,
            subresource,
            payload,
            once_configured,
        } = row;
        let bucket = bucket_of("metadata-precondition", index);
        given_a_bucket(&router, case, &bucket).await;

        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket}?{subresource}"),
            &[],
            payload,
        )
        .await;
        assert_the_configuration_is_not_found(&refused, case, &bucket);

        // The refusal wrote nothing: the bucket still carries no configuration, so a read of
        // it is refused the same way.
        let read = get_metadata_configuration(&router, &bucket, &[]).await;
        assert_eq!(
            read.error_code(),
            NOT_FOUND_CODE,
            "case {case:?}: the refused update must have recorded no configuration, got {} \
             with body {:?}",
            read.status,
            text(&read)
        );

        // The SAME request against the bucket that HAS a configuration is never answered
        // about a configuration that is not there — and where the document breaks a rule of
        // its own, it is answered about THAT.
        let answered = send(
            &router,
            "PUT",
            &format!("/{configured}?{subresource}"),
            &[],
            payload,
        )
        .await;
        assert_ne!(
            answered.error_code(),
            NOT_FOUND_CODE,
            "case {case:?}: a bucket that carries a configuration must never be answered \
             about one that is not there, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        if let Some((code, message)) = once_configured {
            assert_eq!(
                answered.status, INVALID_REQUEST_STATUS,
                "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS} for the document's own \
                 rule, got {} with body {:?}",
                answered.status,
                text(&answered)
            );
            assert_eq!(
                answered.error_code(),
                *code,
                "case {case:?}: expected the code {code:?} for the document's own rule, got \
                 {:?} in {:?}",
                answered.error_code(),
                text(&answered)
            );
            assert_eq!(
                answered.error_message(),
                *message,
                "case {case:?}: expected the sentence {message:?}, got {:?}",
                answered.error_message()
            );
        }
    }

    // The neighbour still carries the configuration it was given: no row's refusal took it
    // away.
    let held = get_metadata_configuration(&router, configured, &[]).await;
    assert_eq!(
        held.status, 200,
        "the configured bucket must still report its configuration, got {} with body {:?}",
        held.status,
        text(&held)
    );
}

/// RULE: a value outside a set the published schema confines it to is refused by the request
/// boundary, which stands ahead of the configuration the call addresses — so such a request is
/// answered about the VALUE even on a bucket that carries no configuration at all.
#[tokio::test]
async fn a_value_outside_its_published_set_is_refused_ahead_of_the_configuration() {
    let router = router();

    for (index, (case, subresource, payload)) in boundary_rule_rows().iter().enumerate() {
        let bucket = bucket_of("metadata-precondition-boundary", index);
        given_a_bucket(&router, case, &bucket).await;

        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket}?{subresource}"),
            &[],
            payload,
        )
        .await;
        assert_eq!(
            refused.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_REQUEST_CODE,
            "case {case:?}: expected the code {INVALID_REQUEST_CODE:?}, got {:?} in {:?}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            TERSE_INVALID_REQUEST_MESSAGE,
            "case {case:?}: expected the sentence {TERSE_INVALID_REQUEST_MESSAGE:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// RULE: the configuration is resolved for the bucket the request ADDRESSES, in either address
/// form — a virtual-hosted-style request names its bucket in the first label of its host, and
/// its refusal names that same bucket.
#[tokio::test]
async fn a_virtual_hosted_request_is_judged_by_the_bucket_its_host_names() {
    let router = router();
    let case = "the virtual-hosted-style address";
    let bucket = "metadata-precondition-host";
    given_a_bucket(&router, case, bucket).await;

    let refused = send_bytes_to_host(
        &router,
        "PUT",
        &format!("{bucket}.s3.us-east-1.amazonaws.com"),
        "/?metadataAnnotationTable",
        &[("content-type", "application/xml")],
        annotation_updates("DISABLED", Some(encryption_of("AES256", None)), None).as_bytes(),
    )
    .await;
    assert_the_configuration_is_not_found(&refused, case, bucket);
}

/// RULE: the BODY of the request is judged before the resource it addresses — a request that
/// sent no body where the operation requires a document, and one whose body is not that
/// document, keep the refusal of their body rather than being answered about a configuration.
/// A body that DID arrive and that this family cannot read is the one refusal it publishes for
/// a request it cannot carry out as given, whatever is wrong with that body; a body that never
/// arrived is the refusal every operation of this service answers an absent document with.
#[tokio::test]
async fn a_body_the_schema_cannot_read_keeps_its_own_refusal() {
    let router = router();
    let bucket = "metadata-precondition-body";
    given_a_bucket(&router, "the body rows", bucket).await;

    for subresource in [
        "metadataAnnotationTable",
        "metadataInventoryTable",
        "metadataJournalTable",
    ] {
        let target = format!("/{bucket}?{subresource}");

        let absent = send(&router, "PUT", &target, &[], "").await;
        assert_eq!(
            absent.status, INVALID_REQUEST_STATUS,
            "case {subresource:?}/\"no body at all\": expected HTTP \
             {INVALID_REQUEST_STATUS}, got {} with body {:?}",
            absent.status,
            text(&absent)
        );
        assert_eq!(
            absent.error_code(),
            MISSING_REQUEST_BODY_CODE,
            "case {subresource:?}/\"no body at all\": expected the code \
             {MISSING_REQUEST_BODY_CODE:?}, got {:?} in {:?}",
            absent.error_code(),
            text(&absent)
        );
        assert_eq!(
            absent.error_message(),
            MISSING_REQUEST_BODY_MESSAGE,
            "case {subresource:?}/\"no body at all\": expected the sentence \
             {MISSING_REQUEST_BODY_MESSAGE:?}, got {:?}",
            absent.error_message()
        );

        let unreadable = send(&router, "PUT", &target, &[], "not a document").await;
        assert_eq!(
            unreadable.status, INVALID_REQUEST_STATUS,
            "case {subresource:?}/\"a body that is not the document\": expected HTTP \
             {INVALID_REQUEST_STATUS}, got {} with body {:?}",
            unreadable.status,
            text(&unreadable)
        );
        assert_eq!(
            unreadable.error_code(),
            INVALID_REQUEST_CODE,
            "case {subresource:?}/\"a body that is not the document\": expected the code \
             {INVALID_REQUEST_CODE:?}, got {:?} in {:?}",
            unreadable.error_code(),
            text(&unreadable)
        );
    }
}
