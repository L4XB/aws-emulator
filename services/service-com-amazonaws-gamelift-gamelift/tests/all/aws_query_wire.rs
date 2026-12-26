// SPDX-License-Identifier: CC0-1.0

//! The awsQuery/ec2Query WIRE this crate's suites drive a peer service over: the one request
//! writer and the readers that pull an element — or every member of a list — out of an XML
//! answer.
//!
//! GameLift itself speaks `awsJson1_1` (`hosting_loop.rs` drives it), but the services it
//! reaches in process do not: the Auto Scaling group a FleetIQ game server group is linked to
//! and the launch template that group launches from are read back over their own query wires,
//! and a suite that writes its own request builder or its own tag scanner drifts from the one
//! beside it — an encoder that leaves one more byte literal, or a reader that stops at a
//! different tag, changes what the suite is actually asserting. So they live here, once.
//!
//! The percent-encoding is the maintained `percent-encoding` crate's, a dev-dependency of this
//! crate, over RFC 3986's unreserved set; the readers are readers and not XML parsers, and only
//! for documents this emulator itself produced: machine-generated element trees with no
//! comments, no CDATA and no same-name nesting except where [`nested_members_of`] tracks it.

use std::collections::BTreeMap;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use smithy_server_runtime::MultiServiceRouter;

// The Region every request of this crate's suites is signed for, so a peer service answers
// about the same Region's estate as GameLift does.
use crate::hosting_loop::REGION;

/// RFC 3986's unreserved set (`ALPHA / DIGIT / "-" / "." / "_" / "~"`), the bytes an
/// `application/x-www-form-urlencoded` component leaves literal — `.` among them, because a
/// query parameter's NAME carries the dots that structure it (`Filter.1.Name`).
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request and what each handler reads its Region from. The signature is
/// never checked: these routers run with request authentication off.
pub(crate) fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one query-wire action of `service` — `action` at `version`, with `members` as its form
/// parameters — and answer the status and body it was served, a refusal included.
pub(crate) async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Percent-encode one form component, leaving RFC 3986's unreserved bytes literal
/// ([`UNRESERVED`]).
pub(crate) fn form_encode(value: &str) -> String {
    utf8_percent_encode(value, UNRESERVED).to_string()
}

/// EVERY `<name …>…</name>` block of an XML answer, in document order — the repeated-element
/// counterpart of [`block_of`].
///
/// For a document that repeats a CONTAINER (a stack event, a stack resource): a suite reading
/// one member out of each entry has to scope the read to that entry, or every read finds the
/// first entry's member. The tag matches only where the NAME ends, and the blocks read through
/// this carry no block of the same name inside one.
pub(crate) fn blocks_of<'a>(body: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = body;
    while let Some((block, tail)) = next_block(rest, &open, &close) {
        found.push(block);
        rest = tail;
    }
    found
}

/// The text of EVERY `<name>…</name>` element of an XML answer, in document order, with the
/// five entities this emulator's XML serializer escapes decoded back — so a value that is
/// itself a document (a reason carrying quoted text, a policy) compares as the service wrote it
/// rather than as its escaping.
///
/// The repeated-element and decoding counterpart of [`opt_element`], for a suite reading a LIST
/// of a tag (every `<OutputValue>`).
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

/// Decode the five entities an XML text node cannot carry literally, so a value is compared as
/// the service wrote it. `&amp;` is decoded LAST, so an escaped entity in the value itself
/// (`&amp;lt;`) comes back as the text it stood for rather than as a decoded tag.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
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

/// The text of the first `<name>…</name>` element of an XML answer, or `None` when the answer
/// carries no such element.
pub(crate) fn opt_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// [`opt_element`] where the element must be there; panics quoting the whole answer.
pub(crate) fn element(body: &str, name: &str) -> String {
    opt_element(body, name).unwrap_or_else(|| panic!("no <{name}> element in {body}"))
}

/// The inner text of the first `<name …>…</name>` element, whose own tag MAY carry attributes
/// — which is how the awsQuery serializer writes a structure member. The tag matches only
/// where the NAME ends, so `<MetadataEntry>` is not `<Metadata>`.
pub(crate) fn block_of<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    next_block(body, &open, &close).map(|(block, _)| block)
}

/// The next `<name …>…</name>` block of `body` and what follows it, or `None` when `body`
/// carries no further one.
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

/// Each OUTERMOST `<member>` block of an awsQuery answer's list, in document order — the
/// nesting-aware counterpart of [`members_of`], for a list whose members carry a list of their
/// own (a scaling policy carrying its metric's dimensions). The depth is tracked over the
/// `<member …>` and `</member>` tags, so an inner list contributes nothing of its own. An empty
/// `<member/>` carries nothing and is read as such.
pub(crate) fn nested_members_of(xml: &str) -> Vec<&str> {
    let (open, close) = ("<member", "</member>");
    let mut found: Vec<&str> = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut at = 0usize;
    while at < xml.len() {
        let rest = &xml[at..];
        let next_open = rest.find(open);
        let next_close = rest.find(close);
        // Whichever tag comes first decides; `</member>` also matches `<member`'s needle
        // nowhere, so the two offsets are never equal.
        let opens_first = match (next_open, next_close) {
            (Some(opened), Some(closed)) => opened < closed,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => break,
        };
        if opens_first {
            let opened = at + next_open.expect("an opening tag");
            let after = &xml[opened + open.len()..];
            // A tag is a member's only where the NAME ends, so `<memberCount>` is not one.
            let is_member = after
                .chars()
                .next()
                .is_some_and(|next| next == '>' || next == '/' || next.is_whitespace());
            let Some(tag_end) = after.find('>').map(|end| opened + open.len() + end) else {
                break;
            };
            if !is_member {
                at = opened + open.len();
                continue;
            }
            let empty = xml[..tag_end].ends_with('/');
            if !empty {
                if depth == 0 {
                    start = tag_end + 1;
                }
                depth += 1;
            } else if depth == 0 {
                found.push("");
            }
            at = tag_end + 1;
        } else {
            let closed = at + next_close.expect("a closing tag");
            if depth > 0 {
                depth -= 1;
                if depth == 0 {
                    found.push(&xml[start..closed]);
                }
            }
            at = closed + close.len();
        }
    }
    found
}
