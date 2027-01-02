// SPDX-License-Identifier: CC0-1.0

//! The XML readers a suite of this crate needs BESIDE the three
//! [`crate::recorder_pipeline_wire`] already holds: every occurrence of a repeated element,
//! the entities an answer's text is escaped with decoded back, the block of an element whose
//! own tag carries attributes, and the pairing of a keyed list read from the member that
//! carries both halves.
//!
//! The credential scope, the form encoder and the single-element reader are NOT written
//! again here: this crate's one integration-test target already holds them in
//! `recorder_pipeline_wire`, so they are re-exported from there under this module's name —
//! a second copy would drift from the first and would be a second copy of them in the binary
//! that target links.
//!
//! They are here, ONCE, because a suite that writes its own drifts from the others: a reader
//! that stops at a different tag changes what the suite is actually asserting. What they read
//! is a machine-generated element tree this emulator itself produced, with no comments, no
//! CDATA and no same-name nesting — a reader, not an XML parser.

use std::collections::BTreeMap;

// The credential scope, the form encoder and the single-element readers this crate already
// holds: one copy, under both names.
pub(crate) use crate::recorder_pipeline_wire::{
    authorization, element, form_encode, opt_element,
};

/// The text of EVERY `<name>…</name>` element of an XML answer, in document order, with the
/// five entities this emulator's XML serializer escapes decoded back — so a value that is
/// itself a document (an attribute carrying JSON, a policy) compares as the service wrote it
/// rather than as its escaping.
pub(crate) fn elements(body: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        found.push(unescape(&after[..end]));
        rest = &after[end + close.len()..];
    }
    found
}

/// The five entities an XML serializer escapes, decoded back. `&amp;` LAST, so a value that
/// carried a literal `&lt;` is not turned into a `<`.
pub(crate) fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The inner text of the first `<name …>…</name>` element, whose own tag MAY carry
/// attributes — which is how the awsQuery serializer writes a structure member.
///
/// The tag matches only where the NAME ends, so `<MetadataEntry>` is not `<Metadata>`.
pub(crate) fn block_of<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    next_block(body, &open, &close).map(|(block, _)| block)
}

/// The first block `open` … `close` names, and the rest of the document after it.
fn next_block<'a>(body: &'a str, open: &str, close: &str) -> Option<(&'a str, &'a str)> {
    let mut rest = body;
    while let Some(at) = rest.find(open) {
        let after = &rest[at + open.len()..];
        match after.chars().next() {
            Some(next) if next == '>' || next == '/' || next.is_whitespace() => {
                let (_, inner) = after.split_once('>')?;
                return inner.split_once(close);
            }
            _ => rest = after,
        }
    }
    None
}

/// Each `<member>` block of an awsQuery answer's LIST, in document order.
///
/// The serializer writes the FIRST member of a list with the service's namespace attribute
/// (`<member xmlns="…">`) and the rest bare, so a block starts after its tag's own closing
/// bracket and ends at its closing tag. The lists read through this carry no member inside a
/// member.
pub(crate) fn members_of(xml: &str) -> Vec<&str> {
    xml.split("<member")
        .skip(1)
        .filter_map(|block| block.split_once('>'))
        .filter_map(|(_, body)| body.split("</member>").next())
        .collect()
}

/// One pair of elements per list member, as the map a client reads a keyed list as.
///
/// Each pair is read from the member that carries BOTH, rather than by zipping two
/// document-ordered lists: a member that ever omitted one of them would silently misalign the
/// two lists, so a suite would compare the wrong pair instead of failing. A member carrying
/// only one half contributes nothing.
pub(crate) fn pairs_of(xml: &str, key: &str, value: &str) -> BTreeMap<String, String> {
    members_of(xml)
        .into_iter()
        .filter_map(|member| {
            let key = elements(member, key).into_iter().next()?;
            let value = elements(member, value).into_iter().next()?;
            Some((key, value))
        })
        .collect()
}

/// A `DescribeStacks` answer's `Outputs`, as the key/value map a client reads it as.
pub(crate) fn outputs_of(xml: &str) -> BTreeMap<String, String> {
    pairs_of(xml, "OutputKey", "OutputValue")
}

/// A `DescribeStackResources` answer as the logical-id -> physical-id map a client reads it
/// as: each member carries one of each.
pub(crate) fn physical_ids_of(xml: &str) -> BTreeMap<String, String> {
    pairs_of(xml, "LogicalResourceId", "PhysicalResourceId")
}
