// SPDX-License-Identifier: CC0-1.0

//! The schema an `OwnershipControls` DOCUMENT has to validate against before any of it is
//! read, and how S3 refuses one that does not.
//!
//! `PutBucketOwnershipControls`'s payload IS the container, and what it names decides whether
//! the bucket accepts an access control list at all ([`Bucket::acls_disabled`]) — so a
//! document the service would have refused must not reach the record. A codec reads an element
//! it does not know by IGNORING it, so a document that misspells, misnests or invents one, or
//! that names a single member of a rule twice, parses to controls MISSING what that element
//! was meant to carry or carrying one of the several values it named, and the parsed input no
//! longer says the caller spelled it.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which
//! is the only place an element the codec ignored still exists, and walked by the one reading
//! of that question this service has ([`super::document_fault`]), so this document and every
//! other document of this service cannot drift apart on what "validates" means.

use super::*;

/// Every element the published `OwnershipControls` schema declares, with the elements each one
/// may contain — the ROOT element first.
///
/// Source: the `OwnershipControls` shape closure
/// (`smithy_query(query="shape",shape="OwnershipControls,OwnershipControlsRule",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the root is the `@httpPayload` member's own shape, its one list member is spelled with that
/// member's `xmlName` (`Rule`), and the rule's one member targets the `ObjectOwnership` enum,
/// so it is a LEAF — it carries text, not elements.
pub const OWNERSHIP_CONTROLS_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("OwnershipControls", &["Rule"]),
    ("Rule", &["ObjectOwnership"]),
];

/// The child element each of [`OWNERSHIP_CONTROLS_DOCUMENT_SCHEMA`]'s containers REQUIRES.
///
/// Source: the same closure, whose `required` members are `OwnershipControls$Rules` and
/// `OwnershipControlsRule$ObjectOwnership`. A container that names none of them does not
/// validate against the published schema, however well spelled the children it does name are.
pub const OWNERSHIP_CONTROLS_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("OwnershipControls", "Rule"),
    ("Rule", "ObjectOwnership"),
];

/// The one child of [`OWNERSHIP_CONTROLS_DOCUMENT_SCHEMA`] a container may name MORE THAN
/// ONCE: the rules of the container, which are its one LIST member. `ObjectOwnership` is a
/// single member of the rule, which a document may state once — restXml writes a single member
/// one element, so a second element of that name is a child the published schema does not
/// declare there a second time.
pub const OWNERSHIP_CONTROLS_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] =
    &[("OwnershipControls", "Rule")];

/// The three tables above as the one schema an ownership-controls document is walked against.
const OWNERSHIP_CONTROLS_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: OWNERSHIP_CONTROLS_DOCUMENT_SCHEMA,
    required: OWNERSHIP_CONTROLS_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: OWNERSHIP_CONTROLS_DOCUMENT_REPEATABLE_ELEMENTS,
};

/// Whether S3 would refuse the ownership-controls `document` for its SHAPE: an element the
/// published schema does not declare where it arrived, a single member named twice, a
/// container naming none of a child it requires, or bytes no XML reader can walk at all.
///
/// The refusal such a document earns is the one S3 answers every document that does not
/// validate — [`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED
/// published sentence ([`MALFORMED_XML_MESSAGE`]), with nothing of the request in it — so this
/// reports WHETHER the document validates and the handler words the one refusal, exactly as
/// [`public_access_block_document_is_malformed`] does for the Block Public Access document.
#[must_use]
pub fn ownership_controls_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&OWNERSHIP_CONTROLS_DOCUMENT, document).is_some()
}
