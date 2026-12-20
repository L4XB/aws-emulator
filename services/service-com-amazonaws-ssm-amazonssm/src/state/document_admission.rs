// SPDX-License-Identifier: CC0-1.0

//! What a document WRITE has to state for a document to be registered at all: the pairings of
//! `DocumentFormat` and `DocumentType` that hold together, the type a body past the legacy
//! schema has to name, and the document an AppConfig configuration is validated against.
//!
//! One concern — what a create and an update ADMIT — beside the content reading itself
//! ([`super::documents`]), so the rules a write is held to before anything parses its body live
//! in one place. Every name stays reachable as `crate::state::<name>` through [`super`]'s
//! re-export.

use super::*;

/// Why a `document_type` document's content may not be submitted in `document_format`, or
/// `None` when it may.
///
/// The format decides how the content is READ and the type decides what has to be read out of
/// it, so the two hold together or the body is no document of that type at all. Two pairings
/// cannot hold, each refused as what is wrong with it:
///
/// * a type whose content IS a Systems Manager schema document, submitted as `TEXT`. `TEXT`
///   content carries no document tree ([`parse_document_content`]) and so declares no
///   `schemaVersion`, while such a body has to declare one of the versions its type supports
///   ([`supported_schema_versions`]) — the REQUEST's own members cannot hold together, which is
///   the `ValidationException` half ([`FormatRejection::Format`]).
/// * the one type whose content is not a document tree at all — a Change Calendar entry, which
///   is an iCalendar body ([`change_calendar`]) — submitted as anything but `TEXT`. The CONTENT
///   could then never be the calendar the type names, which is the `InvalidDocumentContent`
///   half ([`FormatRejection::Content`]).
///
/// Every other pairing is one Systems Manager stores: an AppConfig configuration, a template or
/// a calendar body carries no Systems Manager schema, so it may be written as free text, and a
/// schema document may be written as either of the two formats a document tree is spelled in.
pub fn document_format_rejection(
    document_type: &str,
    document_format: &str,
) -> Option<FormatRejection> {
    if document_format == DOCUMENT_FORMAT_TEXT {
        return (!supported_schema_versions(document_type).is_empty()).then(|| {
            FormatRejection::Format(invalid_document_format_message(document_format))
        });
    }
    (document_type == change_calendar::CHANGE_CALENDAR_DOCUMENT_TYPE).then(|| {
        FormatRejection::Content(unsupported_document_format_message(document_format))
    })
}

/// Why a write's `DocumentFormat` and `DocumentType` cannot hold together, named by the
/// modelled error that reports it ([`document_format_rejection`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatRejection {
    /// The request's own members cannot hold together: a `ValidationException`, since
    /// `CreateDocument` models no error for a pairing of members.
    Format(String),
    /// The content could never be a document of that type in that format:
    /// `InvalidDocumentContent`.
    Content(String),
}

/// How this service states that the format a write declared is no format that document's TYPE
/// may be submitted in.
///
/// RECORDED BEHAVIOUR: the sentence is the fixed text `Invalid document format: ` and the
/// `DocumentFormat` the request carried, which is the only part of the request it echoes.
pub fn invalid_document_format_message(document_format: &str) -> String {
    format!("Invalid document format: {document_format}")
}

/// How this service states that the CONTENT of a document whose body is not a document tree
/// cannot be read in the format a write declared.
///
/// RECORDED BEHAVIOUR: the sentence is the fixed text `Document format '` and `' is not
/// supported.` around the `DocumentFormat` the request carried, which is the only part of the
/// request it echoes.
pub fn unsupported_document_format_message(document_format: &str) -> String {
    format!("Document format '{document_format}' is not supported.")
}

/// Whether a create of a `document_type` document has to name the document it REQUIRES.
///
/// "This parameter is used exclusively by AppConfig. When a user creates an AppConfig
/// configuration in an SSM document, the user must also specify a required document for
/// validation purposes. In this case, an `ApplicationConfiguration` document requires an
/// `ApplicationConfigurationSchema` document for validation purposes"
/// (`CreateDocument`'s `Requires` doc) — so the configuration document is the one type whose
/// create cannot be served without it: there would be nothing to validate the configuration
/// against. RECORDED BEHAVIOUR: a create of one naming no `Requires` is refused
/// ([`requires_document_required_message`]).
pub fn requires_a_required_document(document_type: &str) -> bool {
    document_type == APPLICATION_CONFIGURATION_DOCUMENT_TYPE
}

/// The document type whose content is an AppConfig configuration, which is validated against
/// the schema document it requires ([`requires_a_required_document`]). One of the modelled
/// `DocumentType` values (`crate::ops::types::DOCUMENT_TYPE_VALUES`).
pub const APPLICATION_CONFIGURATION_DOCUMENT_TYPE: &str = "ApplicationConfiguration";

/// What a create that has to name a required document and names none is refused with.
///
/// RECORDED BEHAVIOUR: fixed text naming the member by the shape it is carried in
/// (`DocumentRequires`) and the document TYPE the request stated, which is the only part of the
/// request the sentence carries.
pub fn requires_document_required_message(document_type: &str) -> String {
    format!(
        "DocumentRequires cannot be empty when creating a document of type {document_type}"
    )
}

/// What a create whose content declares a schema version its request states no `DocumentType`
/// for is refused with ([`document_type_required_for_schema`]).
///
/// RECORDED BEHAVIOUR: fixed text around the schema version the CONTENT declared, which is the
/// only part of the request the sentence carries.
pub fn document_type_required_message(schema_version: &str) -> String {
    format!("Document type is required for schema version {schema_version}")
}

/// Whether a create whose content declares `schema_version` has to state its `DocumentType`.
///
/// `DocumentType` carries a documented default ([`DEFAULT_DOCUMENT_TYPE`]), and that default is
/// the LEGACY generation's: a body in the legacy schema
/// ([`FROZEN_DOCUMENT_SCHEMA_VERSION`], the generation whose steps are agent plugin entries)
/// is a command document whatever else the request says, while every later generation is
/// written in a schema several document types share — so the type of such a body is not
/// something the service can assume and the create has to state it. RECORDED BEHAVIOUR: a
/// create of a schema 2.2 body naming no `DocumentType` is refused
/// `InvalidDocumentSchemaVersion` ([`document_type_required_message`]).
pub fn document_type_required_for_schema(schema_version: &str) -> bool {
    schema_version != FROZEN_DOCUMENT_SCHEMA_VERSION
}
