// SPDX-License-Identifier: CC0-1.0

//! The schema an `AccessControlPolicy` DOCUMENT has to validate against before any of it is
//! read, and how S3 refuses one that does not.
//!
//! `PutBucketAcl` and `PutObjectAcl` carry it as their payload, and what it names becomes the
//! resource's whole access control list — WHO holds WHICH permission. A codec reads an element
//! it does not know by IGNORING it, so a document that misspells, misnests or invents one, or
//! that names a single member of a grant twice, parses to an ACL missing the grant that
//! element was meant to carry or carrying one of the several values it named: the resource
//! would be left granting something the caller never wrote, and a later read would report that
//! back. S3 answers instead that the document did not validate against the published schema.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which
//! is the only place an element the codec ignored still exists, and walked by the one reading
//! of that question this service has ([`super::document_fault`]), so this document and every
//! other document of this service cannot drift apart on what "validates" means.

use super::*;

/// Every element the published `AccessControlPolicy` schema declares, with the elements each
/// one may contain — the ROOT element first.
///
/// Source: the `AccessControlPolicy` shape closure
/// (`smithy_query(query="shape",shape="AccessControlPolicy,Grants,Grant,Grantee,Owner",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the grants arrive in the container the list member's `xmlName` spells
/// (`AccessControlList`), each entry under the list member's own `xmlName` (`Grant`), and the
/// grantee and owner carry their four and two string members. `Grantee$Type` is NOT among them:
/// the model marks it `@xmlAttribute` with the `xmlName` `xsi:type`, so a document states the
/// kind of grantee as an ATTRIBUTE of `<Grantee>` rather than as an element inside it
/// (`crate::service::wire` normalizes the two for the codec).
pub const ACL_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("AccessControlPolicy", &["AccessControlList", "Owner"]),
    ("AccessControlList", &["Grant"]),
    ("Grant", &["Grantee", "Permission"]),
    ("Grantee", &["DisplayName", "EmailAddress", "ID", "URI"]),
    ("Owner", &["DisplayName", "ID"]),
];

/// The one child of [`ACL_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the grants of
/// the access control list, which are the closure's one LIST member ("a list of grants",
/// `AccessControlPolicy$Grants`). Every other declared child is a single member of the
/// structure it arrives in, so a document naming one of them twice does not validate against
/// the published schema.
pub const ACL_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[("AccessControlList", "Grant")];

/// The two tables above as the one schema an ACL document is walked against.
///
/// It REQUIRES no child: the model marks no member of this closure `@required` except the
/// grantee's `Type`, which is an attribute rather than an element. What the ACL itself owes —
/// an `Owner` container naming the resource's owner, and a grant that names both a grantee and
/// a permission — is a rule about the ACL rather than about the shape of the document, which
/// the operations judge through [`AclRejection`] and answer under the same code.
const ACL_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: ACL_DOCUMENT_SCHEMA,
    required: &[],
    repeatable: ACL_DOCUMENT_REPEATABLE_ELEMENTS,
};

/// Whether S3 would refuse the ACL `document` for its SHAPE: an element the published schema
/// does not declare where it arrived, a single member named twice, or bytes no XML reader can
/// walk at all.
///
/// The refusal such a document earns is the one S3 answers an ACL that does not validate —
/// [`MALFORMED_ACL_CODE`] at [`ACL_REFUSAL_STATUS`], under that code's own FIXED published
/// sentence ([`MALFORMED_ACL_MESSAGE`]) — so this reports WHETHER the document validates and
/// each ACL write words the one refusal, the same one it answers a grant naming no grantee or
/// no permission with.
///
/// `false` for a body carrying NO document at all: the ACL of these two writes may be named in
/// the request's HEADERS instead ("you can choose to set the ACL on an object using either the
/// request body or the headers", `PutObjectAcl`'s own documentation), so such a request sent
/// no document to validate — whether one was owed is the question its own operation answers.
#[must_use]
pub fn acl_document_is_malformed(document: &[u8]) -> bool {
    if document.iter().all(u8::is_ascii_whitespace) {
        return false;
    }
    document_fault(&ACL_DOCUMENT, document).is_some()
}
