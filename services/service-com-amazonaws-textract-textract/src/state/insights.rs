// SPDX-License-Identifier: CC0-1.0

//! What a document insights job EXTRACTS from the document it was pointed at, and where it
//! writes that extraction.
//!
//! `StartDocumentInsights` "analyzes a document using the configuration defined by a
//! project or a set of blueprints" and `OutputConfiguration$S3Uri` is "[t]he Amazon S3 URI
//! where the analysis results are written", so a job is real work with a real artefact:
//! the document's bytes are read from the object store this emulator holds
//! ([`super::read_submitted_document`], the one path every other read path of this service
//! reads a document through), the content is derived from THAT text, and the result is
//! written back as an object the caller can fetch with `GetObject`. Nothing here is
//! echoed from the request or synthesised to look computed — an element only ever describes
//! text that was really read out of the document.
//!
//! ## What the configuration decides
//!
//! The project's `ExtractionConfiguration` is the whole contract for the output:
//!
//! * `Granularity$Types` says at which levels content is extracted — the whole document,
//!   each page, each structural element, each line, each word — so the output carries one
//!   entry per item at each level the request asked for and nothing at a level it did not;
//! * `BoundingBox$State` says whether each entry carries the geometry the item was read
//!   at; `DISABLED` omits it rather than reporting a box nothing measured;
//! * `OutputFormat$TextFormat$Types` says which renderings of the document's text the
//!   output carries, and `OutputFormat$AdditionalFileFormat$State` whether a second object
//!   carrying the document's plain text is written beside the primary one.
//!
//! A blueprint adds the CUSTOM half: its schema "defines the fields to extract and their
//! expected structure" (`CreateBlueprintRequest$Schema`), so each field the schema names is
//! looked up in the document's own labelled fields ([`super::fields`], the same reading
//! `FORMS` analysis and a `QUERIES` answer come from) and reported with the value and the
//! confidence that field was read with. A field the document does not carry is reported as
//! absent; nothing is invented to fill it.
//!
//! ## What a job does NOT carry out
//!
//! A project may also ask for a generative summary or a figure caption, for personally
//! identifiable information to be detected and redacted, or for a multi-document packet to
//! be split — capabilities this emulator does not have ([`unapplied_configurations`]). Such
//! a job still writes the extraction it CAN derive and then settles into the modelled
//! `PARTIAL_SUCCESS`, with `ErrorType` and `ErrorMessage` naming exactly the members that
//! asked: a caller asking for `DETECTION_AND_REDACTION` is told the output was not
//! redacted, rather than handed unredacted content under an unqualified success.
//!
//! ## What bounds one job
//!
//! Every factor a caller chooses is capped before the work is done: the document's bytes by
//! [`super::MAX_S3_DOCUMENT_BYTES`], the items it expands into by
//! [`super::MAX_BLOCKS_PER_DOCUMENT`], and the fields one schema can ask for by
//! [`super::intelligence::MAX_BLUEPRINT_FIELDS`]. The read itself runs on the blocking
//! pool, where it occupies no async worker.
//!
//! ## What one job leaves behind
//!
//! The `OutputConfiguration` names a PLACE, so a job's results are objects of that place,
//! under a folder named by the job's own identifier: its [`STANDARD_OUTPUT_OBJECT`], its
//! [`CUSTOM_OUTPUT_OBJECT`] where blueprints were in play, and the
//! [`JOB_METADATA_OBJECT`] that names them — which is the location `GetDocumentInsights`
//! reports, so a caller holding only the `JobArn` fetches an object that is really there.
//!
//! Whether that place can be written at all is established BEFORE the job is taken on, by
//! writing the access-check object there ([`probe_output_prefix`]): a location the object
//! store refuses the write under refuses the submit, so the caller learns it at the call
//! site rather than from a job that failed afterwards. So does the FORMAT of the input
//! document — an object carrying no document this service reads refuses the submit too, and
//! no job is created for either.

use std::collections::HashSet;
use std::time::SystemTime;

use ::serde_json::{json, Map, Value};

use crate::ops::types::{
    BoundingBoxConfiguration, ExtractionConfiguration, ExtractionGranularity, OutputFormat,
    OutputAdditionalFileFormat, OutputTextFormat,
};

use super::intelligence::{ProjectConfiguration, MAX_BLUEPRINT_FIELDS};
use super::{DocumentContent, DocumentRef, DocumentRead, FeatureSet, S3Ref, Unreadable};

/// The `State` value that turns a configuration knob on, from the modelled `State` enum
/// (`ENABLED | DISABLED`).
pub const STATE_ENABLED: &str = "ENABLED";

/// The `State` value that turns it off.
pub const STATE_DISABLED: &str = "DISABLED";

/// `ExtractionGranularityType$DOCUMENT`: the whole document as one item.
pub const GRANULARITY_DOCUMENT: &str = "DOCUMENT";

/// `ExtractionGranularityType$PAGE`.
pub const GRANULARITY_PAGE: &str = "PAGE";

/// `ExtractionGranularityType$ELEMENT`: the structural items of a page.
pub const GRANULARITY_ELEMENT: &str = "ELEMENT";

/// `ExtractionGranularityType$LINE`.
pub const GRANULARITY_LINE: &str = "LINE";

/// `ExtractionGranularityType$WORD`.
pub const GRANULARITY_WORD: &str = "WORD";

/// `OutputTextFormatType$PLAIN_TEXT`.
pub const TEXT_FORMAT_PLAIN_TEXT: &str = "PLAIN_TEXT";

/// `OutputTextFormatType$MARKDOWN`.
pub const TEXT_FORMAT_MARKDOWN: &str = "MARKDOWN";

/// `OutputTextFormatType$HTML`.
pub const TEXT_FORMAT_HTML: &str = "HTML";

/// `OutputTextFormatType$CSV`.
pub const TEXT_FORMAT_CSV: &str = "CSV";

/// The `BlockType`s an `ELEMENT`-granularity extraction reports.
///
/// The items of a page ABOVE a line: the one `KEY_VALUE_SET` pair of a labelled field and
/// the `TABLE` and its `CELL`s of a run of rows — the structural blocks this service
/// derives (`super::blocks`).
const ELEMENT_BLOCK_TYPES: &[&str] = &["KEY_VALUE_SET", "TABLE", "CELL", "MERGED_CELL"];

/// The message a job carries when the service itself could not finish it — the document
/// was read and the result could not be stored.
///
/// The sentence AWS states `InternalServerError` with: "Amazon Textract experienced a
/// service issue. Try your call again."
pub const SERVICE_ISSUE_MESSAGE: &str =
    "Amazon Textract experienced a service issue. Try your call again.";

/// The `ErrorType` that names a failure the service itself had.
pub const INTERNAL_ERROR_TYPE: &str = "InternalServerError";

/// The message `GetDocumentInsights` refuses a `JobArn` that names no job with.
///
/// The insights read takes a `JobArn` — a NAME for a job — rather than the `JobId` the older
/// asynchronous analysis operations poll with, and Amazon Textract states the two refusals
/// differently: a job this read cannot find is reported as not found, while a `JobId` passed
/// to one of those operations is reported as an invalid identifier
/// ([`crate::state::INVALID_JOB_ID_MESSAGE`]). Fixed text for that one failure: it names
/// neither the ARN it was sent nor the job it did not find, because the caller's own request
/// already carries the ARN.
pub const JOB_NOT_FOUND_MESSAGE: &str = "The requested job was not found.";

/// The `ValidationException` message `StartDocumentInsights` refuses an input document in
/// an unsupported format with.
///
/// `InputConfiguration$S3Uri` is "[t]he Amazon S3 URI of the input document", and the
/// format of what that object holds is a fact about the document that holds BEFORE any of
/// it is analyzed — so it is established when the job is submitted and answered as the
/// modelled `ValidationException`, not reported minutes later on a job AWS never ran.
/// Fixed text for that one failure: it names neither the object nor the format it is in.
pub const UNSUPPORTED_INPUT_FORMAT_MESSAGE: &str =
    "The format of the input document isn't supported.";

/// The `AccessDeniedException` message `StartDocumentInsights` refuses an output location
/// it cannot write under with.
///
/// `OutputConfiguration$S3Uri` is "[t]he Amazon S3 URI where the analysis results are
/// written", so whether that place can be written is checked before the job is taken on
/// ([`probe_output_prefix`]). Fixed text: it names what the caller should check, and
/// carries neither the bucket nor the prefix it was sent.
pub const OUTPUT_NOT_WRITABLE_MESSAGE: &str =
    "Access Denied. Check S3 URIs and read/write permissions.";

/// The `ErrorType` a job carries when part of what the project asked for is a capability
/// this emulator does not have.
///
/// The job's `Status` is then the modelled `PARTIAL_SUCCESS`: the extraction output WAS
/// written, so the job neither failed nor can claim the rest was done.
pub const UNSUPPORTED_CONFIGURATION_ERROR_TYPE: &str = "UnsupportedConfiguration";

/// The configurations a project can ask for that this emulator does not carry out, named as
/// the members of the project that asked for them.
///
/// A generative summary and a figure caption are produced by a generative model this
/// emulator does not run; detecting and redacting personally identifiable information, and
/// splitting a multi-document packet into its documents, are analyses it does not perform.
/// The extraction it CAN derive is still written, so a job asking for any of these settles
/// into the modelled `PARTIAL_SUCCESS` naming exactly these members rather than reporting an
/// unqualified success for work nothing did — a caller asking for
/// `DETECTION_AND_REDACTION` is told the output was not redacted.
///
/// A configuration set to `DISABLED`, or absent, asks for nothing and is not named.
#[must_use]
pub fn unapplied_configurations(configuration: &ProjectConfiguration) -> Vec<&'static str> {
    let mut unapplied: Vec<&'static str> = Vec::new();
    if let Some(generative) = &configuration.generative {
        if generative
            .summarization
            .as_ref()
            .is_some_and(|summarization| summarization.state == STATE_ENABLED)
        {
            unapplied.push("GenerativeConfiguration.Summarization");
        }
        if generative
            .figure_caption
            .as_ref()
            .is_some_and(|caption| caption.state == STATE_ENABLED)
        {
            unapplied.push("GenerativeConfiguration.FigureCaption");
        }
    }
    if configuration
        .sensitive_data
        .as_ref()
        .is_some_and(|sensitive| sensitive.detection_mode != SENSITIVE_DATA_DISABLED)
    {
        unapplied.push("SensitiveDataConfiguration");
    }
    if configuration
        .splitter
        .as_ref()
        .is_some_and(|splitter| splitter.state == STATE_ENABLED)
    {
        unapplied.push("SplitterConfiguration");
    }
    unapplied
}

/// The `SensitiveDataDetectionMode` that asks for no detection at all, from the modelled
/// `SensitiveDataDetectionMode` enum (`DETECTION | DETECTION_AND_REDACTION | DISABLED`).
pub const SENSITIVE_DATA_DISABLED: &str = "DISABLED";

/// The sentence a `PARTIAL_SUCCESS` job states its reason with: that the extraction output
/// was written, and which of the project's configurations were not applied.
///
/// The fixed text is this class's; the variable part is the member names the project itself
/// asked those capabilities for ([`unapplied_configurations`]), so nothing is quoted that
/// the caller did not configure.
#[must_use]
pub fn unapplied_message(unapplied: &[&'static str]) -> String {
    format!(
        "The extraction output was written. Amazon Textract did not apply: {}.",
        unapplied.join(", ")
    )
}

/// The extraction configuration a job runs under when the request named no project.
///
/// `StartDocumentInsights` takes `ProjectArn` as optional, so a job can be submitted with
/// blueprints alone, and AWS documents no default for that case. This is therefore a
/// CHOSEN default, and the widest one: content at every granularity the model declares,
/// with the geometry each item was read at, rendered as plain text. A project that wants
/// less says so in its own `ExtractionConfiguration`.
#[must_use]
pub fn default_extraction() -> ExtractionConfiguration {
    ExtractionConfiguration {
        bounding_box: BoundingBoxConfiguration {
            state: STATE_ENABLED.to_string(),
        },
        granularity: ExtractionGranularity {
            types: Some(
                [
                    GRANULARITY_DOCUMENT,
                    GRANULARITY_PAGE,
                    GRANULARITY_ELEMENT,
                    GRANULARITY_LINE,
                    GRANULARITY_WORD,
                ]
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            ),
        },
        output_format: OutputFormat {
            additional_file_format: OutputAdditionalFileFormat {
                state: STATE_DISABLED.to_string(),
            },
            text_format: OutputTextFormat {
                types: Some(vec![TEXT_FORMAT_PLAIN_TEXT.to_string()]),
            },
        },
    }
}

// ---------------------------------------------------------------------------
// The S3 locations a job reads from and writes to
// ---------------------------------------------------------------------------

/// An Amazon S3 location an `S3Uri` names: the bucket, and the key path after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Location {
    pub bucket: String,
    /// The key path, empty when the URI named the bucket alone.
    pub key: String,
}

impl S3Location {
    /// The OBJECT an `InputConfiguration$S3Uri` names: a bucket and a non-empty key.
    ///
    /// Read through the tree's ONE reading of an `s3://` URI
    /// ([`::service_common::s3_uri::object_address`]) rather than split here, so a location
    /// this service takes a document from is resolved exactly as every other service
    /// resolves one: the URI's shape by the maintained URL parser, the bucket held to the
    /// names Amazon S3 holds a bucket under, and the key taken as the raw bytes after the
    /// authority.
    #[must_use]
    pub fn object(s3_uri: &str) -> Option<Self> {
        ::service_common::s3_uri::object_address(s3_uri).map(|(bucket, key)| Self { bucket, key })
    }

    /// The PLACE an `OutputConfiguration$S3Uri` names: a bucket and the path under it, which
    /// may be empty — the bucket root. The same one reading
    /// ([`::service_common::s3_uri::bucket_and_prefix`]), because a job's results land in a
    /// place rather than at an object the caller already named.
    #[must_use]
    pub fn place(s3_uri: &str) -> Option<Self> {
        ::service_common::s3_uri::bucket_and_prefix(s3_uri)
            .map(|(bucket, key)| Self { bucket, key })
    }
}

/// The name of the object one job's own METADATA is written to, under the folder its
/// identifier names below the location the `OutputConfiguration` asked for.
///
/// `OutputConfiguration$S3Uri` is "[t]he Amazon S3 URI where the analysis results are
/// written" — a PLACE — and `GetDocumentInsightsResponse$OutputConfiguration` reports the
/// location of the results of THIS job, so the results are objects of that place: the
/// prefix, the job's own identifier, and the names below. The metadata is what a caller
/// holding only the `JobArn` reads first: it names where each output of the job was written.
pub const JOB_METADATA_OBJECT: &str = "job_metadata.json";

/// The name of the object carrying the STANDARD extraction of the job's one segment — what
/// the project's `ExtractionConfiguration` asked for.
///
/// The index is the segment's: one submitted object is one asset, and splitting a
/// multi-document packet into several segments is a capability this emulator does not have
/// ([`unapplied_configurations`]), so a job has the one segment `0`.
pub const STANDARD_OUTPUT_OBJECT: &str = "standard_output/0/result.json";

/// The name of the additional plain-text object, written alongside the primary output when
/// `AdditionalFileFormat` asks for it.
pub const STANDARD_TEXT_OBJECT: &str = "standard_output/0/result.txt";

/// The name of the object carrying the CUSTOM extraction of the job's one segment: the
/// fields the blueprints in play asked for.
pub const CUSTOM_OUTPUT_OBJECT: &str = "custom_output/0/result.json";

/// The `job_status` a job's own metadata document records.
///
/// The metadata document is not a modelled shape, so its vocabulary is its own rather than
/// the modelled `JobStatus`'s: it is written only once the outputs it names are all stored,
/// so what it records is that the job's asset was processed. A job that produced no output
/// writes no metadata document at all, and what part of a project's configuration was not
/// carried out is reported by `GetDocumentInsights` as the job's `ErrorType` /
/// `ErrorMessage`, not here.
pub const JOB_METADATA_STATUS_PROCESSED: &str = "PROCESSED";

/// The `custom_status` a segment carries when a blueprint extracted it: the segment's
/// custom output was produced, and `custom_path` names where it was written.
pub const CUSTOM_STATUS_MATCH: &str = "MATCH";

/// The `custom_status` a segment carries when no blueprint extracted it — none was in play,
/// or none matched — so the segment names no custom output.
pub const CUSTOM_STATUS_NO_MATCH: &str = "NO_MATCH";

/// The key one of a job's output objects takes under the location its `OutputConfiguration`
/// named.
///
/// The URI names WHERE the results are written, and a job's results are its own, so they
/// live under a folder named by the job's identifier: two jobs writing to one location never
/// overwrite each other, and a caller holding only the `JobArn` can compute the key.
#[must_use]
pub fn output_key(location: &S3Location, job_id: &str, object: &str) -> String {
    let prefix = &location.key;
    if prefix.is_empty() {
        format!("{job_id}/{object}")
    } else {
        format!("{}/{job_id}/{object}", prefix.trim_end_matches('/'))
    }
}

/// The `S3Uri` of one of a job's output objects: the bucket the results were written to and
/// the key [`output_key`] gives them — which is what `GetDocumentInsights` reports and what
/// the job's own metadata names, so a caller fetches an object that is really there rather
/// than the prefix it asked for.
#[must_use]
pub fn output_s3_uri(location: &S3Location, job_id: &str, object: &str) -> String {
    format!(
        "s3://{}/{}",
        location.bucket,
        output_key(location, job_id, object)
    )
}

/// The object Amazon Textract leaves under an output prefix it has established it can write
/// to.
///
/// The one thing about the check that is this service's: WHERE such an object stands under a
/// location's path, and the write that establishes the location, are the workspace's
/// ([`::service_common::s3_access_check`]).
pub const ACCESS_CHECK_OBJECT: &str = ".s3_access_check";

/// The key the access-check object takes under the location an `OutputConfiguration` named.
#[must_use]
pub fn access_check_key(location: &S3Location) -> String {
    ::service_common::s3_access_check::check_object_key(&location.key, ACCESS_CHECK_OBJECT)
}

// ---------------------------------------------------------------------------
// Running a job
// ---------------------------------------------------------------------------

/// What a job extracts with: the project's extraction configuration (or the default), the
/// blueprints in play, and the configurations the project asked for that this emulator does
/// not carry out.
#[derive(Debug, Clone)]
pub struct JobPlan {
    pub extraction: ExtractionConfiguration,
    /// One entry per blueprint the job runs under, in the order the request listed them,
    /// each carrying the schema of the version it pinned.
    pub blueprints: Vec<super::intelligence::JobBlueprint>,
    /// The members of the project that asked for a capability this emulator does not have
    /// ([`unapplied_configurations`]). Non-empty makes the job's own outcome the modelled
    /// `PARTIAL_SUCCESS`.
    pub unapplied: Vec<&'static str>,
}

/// What running a job established.
#[derive(Debug)]
pub enum RunOutcome {
    /// The document was read, the output written, and everything the project asked for was
    /// carried out.
    Succeeded,
    /// The document was read and the output written, and part of what the project asked for
    /// is a capability this emulator does not have: the job reports the modelled
    /// `PARTIAL_SUCCESS` with this reason, so nothing claims the rest was done.
    PartiallySucceeded {
        error_type: String,
        error_message: String,
    },
    /// The job was taken on and could not be run to completion. The caller stores this on
    /// the job, which reports it as `ErrorType` / `ErrorMessage`.
    Failed {
        error_type: String,
        error_message: String,
    },
    /// Amazon Textract cannot take the submit on, and the reason is a fact established
    /// about the request: the object store answered that it holds no such object, or the
    /// object it holds is over a documented size limit. The submit is refused and no job
    /// is created.
    NotTakenOn(Unreadable),
    /// The output location the request named cannot be written under: the object store
    /// ANSWERED that the access check it was asked to write there is not permitted. The
    /// submit is refused and no job is created.
    OutputNotWritable,
    /// The read did not complete — a panic or a cancellation on the blocking pool, which
    /// says nothing about the document and is answered as the server fault it is.
    DidNotComplete,
}

/// Read the document `input` names, extract it under `plan`, and write the result under
/// `output`.
///
/// This is the whole job, done when it is submitted: the document is read once and the
/// output is stored once, so what `GetDocumentInsights` later reports is backed by an
/// object a caller can really fetch. Only the job's `IN_PROGRESS` -> terminal transition is
/// left to the clock.
pub async fn run_job(
    state: &::engine::ServiceState<super::ComAmazonawsTextractTextractState>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    job_id: &str,
    input: &S3Location,
    output: &S3Location,
    plan: &JobPlan,
) -> RunOutcome {
    let reference = DocumentRef {
        s3: Some(S3Ref {
            bucket: input.bucket.clone(),
            name: input.key.clone(),
            version: None,
        }),
        bytes_digest: None,
    };
    let content = match super::read_submitted_document(
        state,
        ctx,
        &reference,
        None,
        super::Reads::EveryPage,
    )
    .await
    {
        DocumentRead::Read(content) => content,
        DocumentRead::NotTakenOn(reason) => return RunOutcome::NotTakenOn(reason),
        // The FORMAT of the input document is established before the job is taken on, so
        // an object carrying no document this service analyzes refuses the submit rather
        // than failing a job nothing should have created
        // ([`UNSUPPORTED_INPUT_FORMAT_MESSAGE`]). Every other reason the text could not be
        // read is the job's own.
        DocumentRead::Unreadable(Unreadable::UnsupportedFormat) => {
            return RunOutcome::NotTakenOn(Unreadable::UnsupportedFormat)
        }
        DocumentRead::Unreadable(reason) => {
            return RunOutcome::Failed {
                error_type: error_type_of(&reason).to_string(),
                error_message: reason.message().to_string(),
            }
        }
        DocumentRead::DidNotComplete => return RunOutcome::DidNotComplete,
    };
    // The items the document would expand into are capped BEFORE any of them is built, so
    // the work one submit can cause is bounded by a constant rather than by the caller.
    if super::exceeds_block_ceiling(&content.pages, 0) {
        return RunOutcome::NotTakenOn(Unreadable::TooLarge(format!(
            "the document expands into more than {} items, the most this emulator extracts \
             from one document",
            super::MAX_BLOCKS_PER_DOCUMENT
        )));
    }

    // Whether the results CAN be written where the request asked for them is established
    // before the job is taken on, by writing the access-check object there: a location the
    // object store answers it would not take the write into refuses the submit, so a caller
    // learns it at the call site rather than from a job that failed afterwards.
    match probe_output_prefix(ctx, output).await {
        ::service_common::s3_access_check::CheckedLocation::Writable => {}
        // The store ANSWERED about this location: it holds no such bucket, or the write is
        // not permitted. Either way the results cannot be written where the request asked.
        ::service_common::s3_access_check::CheckedLocation::BucketAbsent
        | ::service_common::s3_access_check::CheckedLocation::Denied => {
            return RunOutcome::OutputNotWritable
        }
        // Nothing was established about the location, so the submit is taken on and the
        // write below reports what really happened.
        ::service_common::s3_access_check::CheckedLocation::Unestablished => ::tracing::warn!(
            "a document insights job's output location could not be checked"
        ),
    }

    let identity = reference.identity_key();
    // Each output of the job is its own object, and the job's metadata names them: the
    // standard extraction the project's configuration asked for, the custom extraction the
    // blueprints asked for, and the additional plain-text rendering when one was asked for.
    let custom = custom_output_document(&identity, &content, plan);
    let mut written: Vec<(&'static str, Vec<u8>)> = vec![(
        STANDARD_OUTPUT_OBJECT,
        ::serde_json::to_vec_pretty(&standard_output_document(&identity, &content, plan))
            .unwrap_or_default(),
    )];
    if let Some(custom) = &custom {
        written.push((
            CUSTOM_OUTPUT_OBJECT,
            ::serde_json::to_vec_pretty(custom).unwrap_or_default(),
        ));
    }
    // `AdditionalFileFormat` "[c]ontrols whether an additional file format is produced
    // alongside the primary output": the additional file is the document's text, as text.
    if plan.extraction.output_format.additional_file_format.state == STATE_ENABLED {
        written.push((STANDARD_TEXT_OBJECT, plain_text(&content).into_bytes()));
    }
    // The extraction this emulator CAN derive is written either way; what part of the
    // project it could not carry out is reported as the job's own reason.
    let outcome = if plan.unapplied.is_empty() {
        RunOutcome::Succeeded
    } else {
        RunOutcome::PartiallySucceeded {
            error_type: UNSUPPORTED_CONFIGURATION_ERROR_TYPE.to_string(),
            error_message: unapplied_message(&plan.unapplied),
        }
    };
    // The metadata is written LAST: it is the record that the outputs it points at are all
    // there, and it names where each of them was written.
    written.push((
        JOB_METADATA_OBJECT,
        ::serde_json::to_vec_pretty(&job_metadata_document(
            job_id,
            input,
            output,
            custom.is_some(),
        ))
        .unwrap_or_default(),
    ));
    for (object, body) in written {
        if let Err(reason) = put_object(ctx, output, &output_key(output, job_id, object), body).await
        {
            ::tracing::warn!(
                object = object,
                reason = %reason,
                "a document insights job's output could not be stored"
            );
            return RunOutcome::Failed {
                error_type: INTERNAL_ERROR_TYPE.to_string(),
                error_message: SERVICE_ISSUE_MESSAGE.to_string(),
            };
        }
    }
    outcome
}

/// The modelled Amazon Textract error that names why a document could not be read, which a
/// failed job reports as its `ErrorType`.
#[must_use]
pub fn error_type_of(reason: &Unreadable) -> &'static str {
    match reason {
        Unreadable::UnsupportedFormat => "UnsupportedDocumentException",
        Unreadable::S3Unreadable(_) => "InvalidS3ObjectException",
        Unreadable::TooLarge(_) => "DocumentTooLargeException",
        Unreadable::InvalidInput => "InvalidParameterException",
    }
}

/// Establish whether the results of a job can be written under `location`, by writing the
/// access-check object there.
///
/// The write, and what its answer establishes, are the workspace's one destination check
/// ([`::service_common::s3_access_check::store_check_object`]) — a real write through the
/// same in-process client the job's own output goes through, so what it establishes is
/// exactly what the output write would meet, including the bucket's own policy, which the
/// object store evaluates. The object is LEFT where it was written: it is the evidence that
/// the check ran.
pub async fn probe_output_prefix(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    location: &S3Location,
) -> ::service_common::s3_access_check::CheckedLocation {
    let region = super::request_region(ctx.parts());
    ::service_common::s3_access_check::store_check_object(
        &super::s3_source::s3_client(ctx, &region),
        &location.bucket,
        &access_check_key(location),
        // The job's own output writes declare no checksum either.
        None,
    )
    .await
}

/// Store `body` as the object `key` of `location`'s bucket.
///
/// Through the SAME in-process client the read path uses
/// ([`super::s3_source::s3_client`]), so the object store a job writes to is the one this
/// emulator serves and the one a caller's `GetObject` reads: no socket, no outbound
/// request, no host resolution.
///
/// The write declares no `Content-Type`: a job's output is stored as the bytes it is,
/// so a caller reading one back is served the media type the object store reports for an
/// object written without one rather than a type this service picked for it.
async fn put_object(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    location: &S3Location,
    key: &str,
    body: Vec<u8>,
) -> Result<(), String> {
    let region = super::request_region(ctx.parts());
    super::s3_source::s3_client(ctx, &region)
        .put_object()
        .bucket(&location.bucket)
        .key(key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(body))
        .send()
        .await
        .map(|_| ())
        .map_err(|error| {
            ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
        })
}

// ---------------------------------------------------------------------------
// The output documents
// ---------------------------------------------------------------------------

/// One job's own metadata: what it named the outputs it wrote, which is the object a caller
/// holding only the `JobArn` reads first.
///
/// `output_metadata` carries one entry per ASSET the job analyzed — a submit names one
/// input object, so one asset, reported with the location that object was READ from
/// (`asset_input_path`) — and each asset's `segment_metadata` one entry per segment of it,
/// which is the one segment `0` here (see [`STANDARD_OUTPUT_OBJECT`]). Each segment names
/// where its standard extraction was written and whether a blueprint extracted it
/// (`custom_status`), naming the custom extraction's own location where one did, so every
/// path in this document is an object that really exists.
#[must_use]
pub fn job_metadata_document(
    job_id: &str,
    input: &S3Location,
    output: &S3Location,
    has_custom_output: bool,
) -> Value {
    let mut segment = ::serde_json::Map::new();
    segment.insert(
        "standard_path".to_string(),
        json!(output_s3_uri(output, job_id, STANDARD_OUTPUT_OBJECT)),
    );
    // The segment reports whether a blueprint extracted it either way; the path is named
    // only where one did, because only then is there a custom output object to point at.
    // Whether a blueprint that extracted NO field of its schema should report no match
    // instead is the blueprint-inference path's own question, not this index's.
    if has_custom_output {
        segment.insert(
            "custom_path".to_string(),
            json!(output_s3_uri(output, job_id, CUSTOM_OUTPUT_OBJECT)),
        );
        segment.insert("custom_status".to_string(), json!(CUSTOM_STATUS_MATCH));
    } else {
        segment.insert("custom_status".to_string(), json!(CUSTOM_STATUS_NO_MATCH));
    }
    json!({
        "job_id": job_id,
        "job_status": JOB_METADATA_STATUS_PROCESSED,
        "s3_bucket": output.bucket,
        "s3_prefix": output_key(output, job_id, "").trim_end_matches('/'),
        "output_metadata": [{
            "asset_id": 0,
            // Where the asset was read from, as the two parts of that location: the job's
            // own `InputConfiguration`, resolved to the object it named.
            "asset_input_path": {
                "s3_bucket": input.bucket,
                "s3_key": input.key,
            },
            "segment_metadata": [Value::Object(segment)],
        }],
    })
}

/// The STANDARD extraction of one document — everything the project's
/// `ExtractionConfiguration` asked for — as the object a job writes.
///
/// `key` is the document's identity, which is what the item identifiers are derived from,
/// so re-reading one document twice describes it identically.
#[must_use]
pub fn standard_output_document(key: &str, content: &DocumentContent, plan: &JobPlan) -> Value {
    let levels = granularity_levels(&plan.extraction.granularity);
    let with_geometry = plan.extraction.bounding_box.state == STATE_ENABLED;
    json!({
        "DocumentMetadata": { "Pages": content.page_count() },
        "Granularity": levels,
        "Elements": elements(key, content, &levels, with_geometry),
        "Text": text_renderings(content, &plan.extraction.output_format.text_format),
    })
}

/// The CUSTOM extraction of one document: the blueprint the document MATCHED, the class that
/// blueprint describes, and the fields its schema asked for with the values the document
/// carries for them.
///
/// `None` for a job that ran under no blueprint: nothing asked for a custom extraction, so
/// there is none to write and the job's metadata names none.
///
/// Where a job names several blueprints, the one the document matched is the one whose
/// schema the document ANSWERS most of — the share of its fields that were really read off
/// the page — with the order the request listed them breaking a tie. Nothing is matched on
/// the blueprint's name or on anything but what the document carries.
#[must_use]
pub fn custom_output_document(
    key: &str,
    content: &DocumentContent,
    plan: &JobPlan,
) -> Option<Value> {
    let extractions = custom_extractions(key, content, &plan.blueprints);
    let matched = extractions.into_iter().reduce(|best, candidate| {
        if candidate.confidence > best.confidence {
            candidate
        } else {
            best
        }
    })?;
    Some(matched.document(content.page_count()))
}

/// The granularity levels a job extracts at.
///
/// `ExtractionGranularity$Types` are "[t]he granularity levels at which Amazon Textract
/// extracts content, from the whole document down to individual lines of text"; a
/// configuration that names none chooses no narrower set, so every level the model declares
/// is extracted.
///
/// The levels a request DID name are taken as a set ([`distinct`]): a level is a level,
/// however many times it is listed, so the content is extracted at each one once and the
/// work one job can ask for is bounded by the number of levels the model declares rather
/// than by the length of the list the request sent.
fn granularity_levels(granularity: &ExtractionGranularity) -> Vec<String> {
    match &granularity.types {
        Some(types) if !types.is_empty() => distinct(types),
        _ => default_extraction()
            .granularity
            .types
            .unwrap_or_default(),
    }
}

/// The values of `requested`, each once, in the order they were first named.
///
/// Every member of one of these lists is a value of a modelled enum — the boundary validator
/// refuses any other before a handler runs — so a list taken as a set holds at most as many
/// members as that enum declares, whatever the length of the list the request carried.
/// Each value then drives its own pass over the document exactly once.
fn distinct(requested: &[String]) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    requested
        .iter()
        .filter(|value| seen.insert(value.as_str()))
        .cloned()
        .collect()
}

/// One entry per item the document carries at each requested level.
fn elements(
    key: &str,
    content: &DocumentContent,
    levels: &[String],
    with_geometry: bool,
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    if levels.iter().any(|level| level == GRANULARITY_DOCUMENT) {
        // The whole document is not a block of a page, so it is reported from the text
        // itself: one item, carrying every page's text in reading order.
        out.push(json!({
            "Type": GRANULARITY_DOCUMENT,
            "Text": plain_text(content),
            "Confidence": content.confidence,
        }));
    }
    // The block types the requested levels name, as a SET: the membership test below runs
    // once per derived block, so it is a lookup rather than a scan of the caller's list.
    let wanted: HashSet<&str> = levels
        .iter()
        .filter(|level| *level != GRANULARITY_DOCUMENT)
        .flat_map(|level| match level.as_str() {
            GRANULARITY_ELEMENT => ELEMENT_BLOCK_TYPES.to_vec(),
            other => vec![other],
        })
        .collect();
    if wanted.is_empty() {
        return out;
    }
    // ONE derivation of the document's blocks, the same one every read path of this
    // service answers from, with the structural features on so an `ELEMENT` level has
    // something to report.
    let features = FeatureSet {
        forms: true,
        tables: true,
        // The layout of a page is no granularity level this operation reports
        // ([`ELEMENT_BLOCK_TYPES`]), so deriving its blocks here would be work for a block
        // type nothing asks for.
        layout: false,
    };
    for block in super::blocks(key, content, features) {
        let block_type = block.block_type.clone().unwrap_or_default();
        if !wanted.contains(block_type.as_str()) {
            continue;
        }
        let mut item = Map::new();
        item.insert("Type".to_string(), Value::from(block_type));
        if let Some(page) = block.page {
            item.insert("Page".to_string(), Value::from(page));
        }
        if let Some(text) = &block.text {
            item.insert("Text".to_string(), Value::from(text.clone()));
        }
        if let Some(confidence) = block.confidence {
            item.insert("Confidence".to_string(), Value::from(confidence));
        }
        if let Some(entity_types) = &block.entity_types {
            item.insert("EntityTypes".to_string(), Value::from(entity_types.clone()));
        }
        if with_geometry {
            if let Some(geometry) = &block.geometry {
                item.insert("Geometry".to_string(), geometry_value(geometry));
            }
        }
        out.push(Value::Object(item));
    }
    out
}

/// A block's `Geometry` as the output records it: the box around the item, the fine-grained
/// outline inside that box, and the angle the item was read at.
fn geometry_value(geometry: &crate::ops::types::Geometry) -> Value {
    let mut out = Map::new();
    if let Some(box_) = &geometry.bounding_box {
        out.insert(
            "BoundingBox".to_string(),
            json!({
                "Width": box_.width,
                "Height": box_.height,
                "Left": box_.left,
                "Top": box_.top,
            }),
        );
    }
    if let Some(polygon) = &geometry.polygon {
        out.insert(
            "Polygon".to_string(),
            Value::from(
                polygon
                    .iter()
                    .map(|point| json!({ "X": point.x, "Y": point.y }))
                    .collect::<Vec<Value>>(),
            ),
        );
    }
    if let Some(rotation) = geometry.rotation_angle {
        out.insert("RotationAngle".to_string(), Value::from(rotation));
    }
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// The text renderings
// ---------------------------------------------------------------------------

/// The document's text in each requested format.
///
/// `OutputTextFormat$Types` are "[t]he text formats produced in the extraction output"; a
/// format naming none produces the document's plain text, which is what its text is when
/// nothing else was asked for.
///
/// The formats a request named are taken as a set ([`distinct`]): each rendering is a pass
/// over the whole document, and one format names one rendering however many times it is
/// listed, so the work is bounded by the number of formats the model declares rather than by
/// the length of the list the request carried.
fn text_renderings(content: &DocumentContent, text_format: &OutputTextFormat) -> Value {
    let requested = match &text_format.types {
        Some(types) if !types.is_empty() => distinct(types),
        _ => vec![TEXT_FORMAT_PLAIN_TEXT.to_string()],
    };
    let mut out = Map::new();
    for format in requested {
        let rendered = match format.as_str() {
            TEXT_FORMAT_MARKDOWN => Some(markdown_text(content)),
            TEXT_FORMAT_HTML => Some(html_text(content)),
            TEXT_FORMAT_CSV => Some(csv_text(content)),
            TEXT_FORMAT_PLAIN_TEXT => Some(plain_text(content)),
            // A value outside the modelled enum never reaches here: the boundary
            // validator refuses it before the handler runs.
            _ => None,
        };
        if let Some(rendered) = rendered {
            out.insert(format, Value::from(rendered));
        }
    }
    Value::Object(out)
}

/// The document's text as text: its pages in reading order, separated by a blank line.
#[must_use]
pub fn plain_text(content: &DocumentContent) -> String {
    content.pages.join("\n\n")
}

/// The document's text as Markdown: each page under a heading naming it, its lines beneath.
fn markdown_text(content: &DocumentContent) -> String {
    let mut out = String::new();
    for (index, page) in content.pages.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(&format!("## Page {}\n\n", index + 1));
        for line in page.lines() {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The document's text as HTML: one section per page, one paragraph per line.
///
/// Every line is escaped with the `html-escape` crate, so a document whose text carries
/// markup is reported as that text rather than as markup.
fn html_text(content: &DocumentContent) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html>\n<body>\n");
    for (index, page) in content.pages.iter().enumerate() {
        out.push_str(&format!(
            "<section><h2>Page {}</h2>\n",
            index + 1
        ));
        for line in page.lines() {
            out.push_str(&format!(
                "<p>{}</p>\n",
                ::html_escape::encode_text(line)
            ));
        }
        out.push_str("</section>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

/// The document's text as CSV: a row per line, naming the page and the line it was read at.
///
/// Written with the `csv` crate, so a line carrying a separator or a quote is quoted the
/// way the format requires rather than breaking the row.
fn csv_text(content: &DocumentContent) -> String {
    let mut rows: Vec<[String; 3]> = vec![[
        "Page".to_string(),
        "Line".to_string(),
        "Text".to_string(),
    ]];
    for (page_index, page) in content.pages.iter().enumerate() {
        for (line_index, line) in page.lines().enumerate() {
            rows.push([
                (page_index + 1).to_string(),
                (line_index + 1).to_string(),
                line.to_string(),
            ]);
        }
    }
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    for row in &rows {
        if writer.write_record(row).is_err() {
            return String::new();
        }
    }
    writer
        .into_inner()
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The custom, blueprint-driven half
// ---------------------------------------------------------------------------

/// One entry per blueprint the job runs under: the fields its schema asks for, each with
/// the value the document carries for it, and how much of the schema the document answered.
///
/// [`MAX_BLUEPRINT_FIELDS`] is the budget for the WHOLE job rather than for one schema, so
/// the work a submit can cause is bounded by a constant even when it names the thousand
/// blueprints `BlueprintItems` allows.
fn custom_extractions(
    key: &str,
    content: &DocumentContent,
    blueprints: &[super::intelligence::JobBlueprint],
) -> Vec<CustomExtraction> {
    // The document's own labelled fields, read ONCE for every blueprint: the same reading
    // `FORMS` analysis reports and a `QUERIES` answer comes from.
    let fields = super::fields(key, content);
    let mut budget = MAX_BLUEPRINT_FIELDS;
    blueprints
        .iter()
        .map(|blueprint| {
            let wanted = schema_fields(&blueprint.schema, budget);
            budget = budget.saturating_sub(wanted.len());
            let read: Vec<ReadField> = wanted
                .iter()
                .map(|name| {
                    let answer =
                        best_field(&field_query(name), &fields).map(|(field, score)| ReadAnswer {
                            value: field.value.clone(),
                            // Confidence in the value is the confidence its own characters
                            // were read with, scaled by how much of the field name the
                            // document's label accounts for, as a share of certainty.
                            confidence: ((score * field.value_confidence) / 100.0).clamp(0.0, 1.0),
                            page_number: field.page_number,
                        });
                    ReadField {
                        name: (*name).clone(),
                        answer,
                    }
                })
                .collect();
            let answered = read.iter().filter(|field| field.answer.is_some()).count();
            CustomExtraction {
                blueprint_arn: blueprint.blueprint_arn.clone(),
                blueprint_name: blueprint.blueprint_name.clone(),
                document_class: schema_class(&blueprint.schema),
                // How much of what the schema asked for the document really answered, which
                // is what makes one blueprint the document's match rather than another.
                confidence: if read.is_empty() {
                    0.0
                } else {
                    answered as f32 / read.len() as f32
                },
                read,
            }
        })
        .collect()
}

/// One field a blueprint's schema asked for, as the document answered it.
struct ReadField {
    name: String,
    /// Nothing, for a field the document does not carry.
    answer: Option<ReadAnswer>,
}

/// What the document answered one field with.
struct ReadAnswer {
    value: String,
    /// The share of certainty the value was read with.
    confidence: f32,
    /// The page it was read on, counted from 1 as every page number of this service is.
    page_number: i32,
}

/// What one blueprint extracted from the document.
struct CustomExtraction {
    blueprint_arn: String,
    blueprint_name: String,
    document_class: String,
    /// The share of the schema's fields the document answered.
    confidence: f32,
    /// Each field the schema asked for, with what the document answered it with.
    read: Vec<ReadField>,
}

impl CustomExtraction {
    /// This extraction as the custom output object a job writes.
    fn document(&self, pages: i32) -> Value {
        let mut inference: ::serde_json::Map<String, Value> = ::serde_json::Map::new();
        let mut explainability: ::serde_json::Map<String, Value> = ::serde_json::Map::new();
        for field in &self.read {
            match &field.answer {
                Some(answer) => {
                    inference.insert(field.name.clone(), json!(answer.value));
                    explainability.insert(
                        field.name.clone(),
                        json!({
                            "success": true,
                            "confidence": answer.confidence,
                            "page_indices": [answer.page_number.saturating_sub(1)],
                        }),
                    );
                }
                // The document carries no such field. Reported as absent — nothing is
                // invented to fill it.
                None => {
                    inference.insert(field.name.clone(), Value::Null);
                    explainability.insert(
                        field.name.clone(),
                        json!({ "success": false, "confidence": 0.0 }),
                    );
                }
            }
        }
        json!({
            "matched_blueprint": {
                "arn": self.blueprint_arn,
                "name": self.blueprint_name,
                "confidence": self.confidence,
            },
            "document_class": { "type": self.document_class },
            // The whole document is one segment: splitting a packet into several is a
            // capability this emulator does not have ([`unapplied_configurations`]).
            "split_document": {
                "page_indices": (0..pages.max(0)).collect::<Vec<i32>>(),
            },
            "inference_result": Value::Object(inference),
            "explainability_info": [Value::Object(explainability)],
        })
    }
}

/// The class of document a blueprint schema describes, as its `class` member names it.
fn schema_class(schema: &str) -> String {
    ::serde_json::from_str::<Value>(schema)
        .ok()
        .and_then(|parsed| {
            parsed
                .get("class")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// The WORDS a blueprint schema's property name states, as the label of a document's field
/// spells them.
///
/// A property names the field to extract and the document states that field under a label,
/// so the name is matched to the label by its words. A name spelled with separators states
/// its words with those (`vendor_name`), and one spelled in camel or Pascal case states them
/// by capitalisation (`RoomNumber` is "Room Number", `POBox` is "PO Box") — so a capital
/// that starts a word is read as a word boundary before the name is matched. Nothing else
/// about the name is changed: the field is REPORTED under the name the schema spelled.
fn field_query(name: &str) -> String {
    let characters: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + name.len() / 4);
    for (index, character) in characters.iter().enumerate() {
        let previous = index.checked_sub(1).map(|before| characters[before]);
        let next = characters.get(index + 1).copied();
        let starts_a_word = previous.is_some_and(|previous| {
            // A capital after a lower-case letter or a digit, a digit after a letter, and
            // the last capital of a run that is followed by a lower-case letter — the three
            // places a word begins inside a camel- or Pascal-cased name.
            (character.is_uppercase() && (previous.is_lowercase() || previous.is_numeric()))
                || (character.is_numeric() && previous.is_alphabetic())
                || (character.is_uppercase()
                    && previous.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
        });
        if starts_a_word {
            out.push(' ');
        }
        out.push(*character);
    }
    out
}

/// The field names a blueprint schema asks for, at most `budget` of them.
///
/// A schema "defines the fields to extract and their expected structure"
/// (`CreateBlueprintRequest$Schema`), and `CreateBlueprint` accepts only a JSON object, so
/// the fields are the members of its `properties` object. Parsed with `serde_json` — the
/// schema is caller-supplied text, so nothing here hand-reads it — and capped by the
/// caller's remaining budget, which bounds the work one submit can ask for.
fn schema_fields(schema: &str, budget: usize) -> Vec<String> {
    let Ok(Value::Object(parsed)) = ::serde_json::from_str::<Value>(schema) else {
        return Vec::new();
    };
    let Some(Value::Object(properties)) = parsed.get("properties") else {
        return Vec::new();
    };
    properties.keys().take(budget).cloned().collect()
}

/// The document's field that answers `name`, and the share of `name`'s terms its label
/// carries.
///
/// Term-overlap retrieval over the document's own labelled fields, the same rule a
/// `QUERIES` answer is found by: no value is reported unless a field's label really carries
/// at least [`super::MIN_QUERY_MATCH`] of the name's terms.
fn best_field<'a>(name: &str, fields: &'a [super::Field]) -> Option<(&'a super::Field, f32)> {
    let wanted = super::terms(name);
    if wanted.is_empty() {
        return None;
    }
    let mut best: Option<(&super::Field, f32)> = None;
    for field in fields {
        let matched = wanted
            .iter()
            .filter(|term| field.label_terms.contains(term.as_str()))
            .count();
        let score = matched as f32 / wanted.len() as f32;
        if score >= super::MIN_QUERY_MATCH && best.is_none_or(|(_, previous)| score > previous) {
            best = Some((field, score));
        }
    }
    best
}

/// The instant a job whose submit is answered at `now` has its `IN_PROGRESS` -> terminal
/// transition due.
///
/// The same span every other asynchronous job of this service settles over
/// ([`super::JOB_COMPLETION_DELAY`]), so two kinds of job started together settle together.
/// It is never zero, and it is measured from the instant the submit is ANSWERED rather than
/// from the instant it arrived: a caller that polls `GetDocumentInsights` the moment it has
/// the `JobArn` still observes `IN_PROGRESS`, however long reading the document took.
#[must_use]
pub fn settles_at(now: SystemTime) -> SystemTime {
    now + super::JOB_COMPLETION_DELAY
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a list of modelled enum values a request carried names each of its values ONCE,
    /// in the order it first named them — so one value drives one pass over the document
    /// however many times the request repeated it, and the passes a job makes are bounded by
    /// the enum rather than by the length of the list.
    #[test]
    fn a_requested_value_list_names_each_value_once() {
        // Rows differ along what the rule generalises over: how many repeats, where they
        // sit, whether every value is the same one, and a list with none.
        let rows: &[(&str, &[&str], &[&str])] = &[
            (
                "no repeat at all",
                &[TEXT_FORMAT_PLAIN_TEXT, TEXT_FORMAT_MARKDOWN],
                &[TEXT_FORMAT_PLAIN_TEXT, TEXT_FORMAT_MARKDOWN],
            ),
            (
                "one value repeated beside others",
                &[
                    TEXT_FORMAT_MARKDOWN,
                    TEXT_FORMAT_PLAIN_TEXT,
                    TEXT_FORMAT_MARKDOWN,
                    TEXT_FORMAT_HTML,
                ],
                &[TEXT_FORMAT_MARKDOWN, TEXT_FORMAT_PLAIN_TEXT, TEXT_FORMAT_HTML],
            ),
            (
                "the same value many times over",
                &[
                    GRANULARITY_LINE,
                    GRANULARITY_LINE,
                    GRANULARITY_LINE,
                    GRANULARITY_LINE,
                ],
                &[GRANULARITY_LINE],
            ),
            (
                "every level the model declares, each twice",
                &[
                    GRANULARITY_DOCUMENT,
                    GRANULARITY_DOCUMENT,
                    GRANULARITY_PAGE,
                    GRANULARITY_PAGE,
                    GRANULARITY_ELEMENT,
                    GRANULARITY_ELEMENT,
                    GRANULARITY_LINE,
                    GRANULARITY_LINE,
                    GRANULARITY_WORD,
                    GRANULARITY_WORD,
                ],
                &[
                    GRANULARITY_DOCUMENT,
                    GRANULARITY_PAGE,
                    GRANULARITY_ELEMENT,
                    GRANULARITY_LINE,
                    GRANULARITY_WORD,
                ],
            ),
            ("a list that names nothing", &[], &[]),
        ];
        for (case, requested, expected) in rows {
            let requested: Vec<String> =
                requested.iter().map(|value| (*value).to_string()).collect();
            let actual = distinct(&requested);
            let expected: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the levels a configuration names are what the extraction reports, each once; a
    /// configuration naming none chooses no narrower set, so every level the model declares
    /// is extracted.
    #[test]
    fn the_granularity_levels_are_the_ones_the_configuration_names() {
        let every_level = default_extraction()
            .granularity
            .types
            .unwrap_or_default();
        /// One row: the case, the levels the configuration names, and the levels extracted.
        type Row = (&'static str, Option<Vec<String>>, Vec<String>);
        let rows: Vec<Row> = vec![
            ("a configuration naming no levels", None, every_level.clone()),
            (
                "a configuration naming an empty list",
                Some(Vec::new()),
                every_level,
            ),
            (
                "a configuration naming one level twice",
                Some(vec![
                    GRANULARITY_PAGE.to_string(),
                    GRANULARITY_PAGE.to_string(),
                ]),
                vec![GRANULARITY_PAGE.to_string()],
            ),
        ];
        for (case, types, expected) in rows {
            let actual = granularity_levels(&ExtractionGranularity { types });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
