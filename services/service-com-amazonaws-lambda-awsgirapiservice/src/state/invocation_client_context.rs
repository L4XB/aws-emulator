// SPDX-License-Identifier: CC0-1.0

//! What an invocation's `ClientContext` carries, WHY a value that carries no client context
//! at all is refused, and which invocations it is delivered to.
//!
//! Every operation that takes one — `Invoke`, `InvokeWithResponseStream` — documents the
//! member as "up to 3,583 bytes of base64-encoded data about the invoking client to pass to
//! the function in the context object". What the service does with it is DECODE it and PASS
//! IT ON: the document the base64 spells is what travels to the execution environment, and
//! the object the handler reads (`context.client_context`) is the one its own runtime builds
//! out of that document. So the service holds the value to being DECODABLE — base64 whose
//! bytes are text — and to the quota; what JSON the document holds, and whether a context
//! object can be built out of it at all, belongs to the RUNTIME that reads it, and a runtime
//! that cannot read it fails the invocation the way a handler fails, with the run's own error
//! document rather than with a refusal of the request.
//!
//! A value the service cannot decode carries no document to pass on, so such an invocation is
//! refused before the handler runs, with the modelled `InvalidRequestContentException` and one
//! message ([`INVALID_CLIENT_CONTEXT_MESSAGE`]): what the caller is told is what the member has
//! to be, and nothing of the value itself is echoed back.
//!
//! # The quota, and who is given the context
//!
//! "Up to 3,583 bytes" is a QUOTA on the DATA the value carries
//! ([`MAX_CLIENT_CONTEXT_BYTES`]), and it is the SYNCHRONOUS invocation's quota: the context
//! travels to the execution environment with the invocation the caller is waiting on, so a
//! document past it is refused rather than truncated ([`client_context_too_large_message`] is
//! what it is refused with).
//!
//! An ASYNCHRONOUS invocation carries none of it to the function. "Event – Invoke the
//! function asynchronously […] The API response only includes a status code"
//! (`InvocationType`): the event is queued and the invoking request ends there, so the
//! context of that request is not part of what is queued — the handler of the delivery sees
//! no client context at all. One rule gives both halves ([`invocation_client_context`]): the
//! value is held to everything it is held to where it is DELIVERED, so an asynchronous
//! invocation accepts whatever the request carried and hands on none of it.

/// What an invocation whose `ClientContext` this service cannot decode is refused with.
///
/// Fixed text with no variable part: it states what the member must be, so a value that is
/// not base64 and one whose base64 is no text at all are told the same thing — and nothing of
/// the value itself is echoed back.
pub const INVALID_CLIENT_CONTEXT_MESSAGE: &str =
    "Client context must be a valid Base64-encoded JSON object.";

/// The client context DOCUMENT `encoded` carries, as the text the runtime builds
/// `context.client_context` from — and `None` when it carries none, which is what
/// [`INVALID_CLIENT_CONTEXT_MESSAGE`] is answered for.
///
/// A document is carried when the value is base64 and its bytes are text: that text is what
/// travels to the execution environment, whatever it spells. A document that is no JSON object
/// — an array, a bare literal, a number, a string, text that is no JSON at all — is still the
/// document the caller sent, and what the runtime reading it makes of it is the RUNTIME's to
/// report (see the module docs).
///
/// The base64 is read with its PADDING indifferent: the quota the member publishes is 3,583
/// bytes ([`MAX_CLIENT_CONTEXT_BYTES`]), which is not a multiple of four, so a caller sizing
/// its context to that figure sends a value no padded alphabet can spell — and a value AWS
/// takes. What a value has to decode to is unchanged, so one whose bytes are no text carries
/// no client context however it is padded.
#[must_use]
pub fn client_context_document(encoded: &str) -> Option<String> {
    let engine = ::base64::engine::GeneralPurpose::new(
        &::base64::alphabet::STANDARD,
        ::base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(::base64::engine::DecodePaddingMode::Indifferent),
    );
    let bytes = ::base64::Engine::decode(&engine, encoded).ok()?;
    String::from_utf8(bytes).ok()
}

/// The largest `ClientContext` an invocation that DELIVERS one accepts: "up to 3,583 bytes
/// of base64-encoded data" (the member's own documentation on every operation that binds
/// it), measured on the DATA that value encodes — the document the runtime builds
/// `context.client_context` out of — because that is what is carried into the execution
/// environment. The base64 around it is the transport, which is a third longer than the data
/// it spells (four characters per three bytes, RFC 4648 §4).
pub const MAX_CLIENT_CONTEXT_BYTES: usize = CLIENT_CONTEXT_SIZE_LIMIT - 1;

/// The figure AWS's own refusal names as the maximum client context size, which is the first
/// size PAST the documented cap: a context of [`MAX_CLIENT_CONTEXT_BYTES`] is served and one
/// of this size is the first refused, which is why the sentence states this number rather
/// than the documented one.
pub const CLIENT_CONTEXT_SIZE_LIMIT: usize = 3_584;

/// What an invocation whose `ClientContext` reaches the limit is refused with: the size the
/// request carried, and the limit it reached.
///
/// Both are variables of one sentence — the size comes from the request, the limit is the
/// published figure ([`CLIENT_CONTEXT_SIZE_LIMIT`]) — and nothing of the context's content is
/// echoed back.
#[must_use]
pub fn client_context_too_large_message(size: usize) -> String {
    format!(
        "Size of client context ({size}) exceeds maximum client context size of \
         {CLIENT_CONTEXT_SIZE_LIMIT}"
    )
}

/// The client context an invocation hands to the function, or the refusal it owes.
///
/// `encoded` is the `ClientContext` the request carried and `delivered` says whether this
/// invocation's own context reaches the execution environment at all — true for every
/// synchronous invocation, false for an asynchronous one, whose answer "only includes a
/// status code" and whose queued event carries no context of the invoking request.
///
/// `Ok(Some(document))` is the decoded document the runtime builds `context.client_context`
/// from, `Ok(None)` an invocation the handler reads no client context on, and `Err(message)`
/// the sentence the modelled `InvalidRequestContentException` carries.
///
/// Everything the member is held to is held to it where it is DELIVERED: the quota
/// ([`MAX_CLIENT_CONTEXT_BYTES`]) and the decoding the document has to come out of
/// ([`INVALID_CLIENT_CONTEXT_MESSAGE`]) are both requirements of handing the value to a
/// handler. An invocation that delivers none hands on nothing and reads nothing, so it accepts
/// whatever the request carried.
pub fn invocation_client_context(
    encoded: Option<&str>,
    delivered: bool,
) -> Result<Option<String>, String> {
    let Some(encoded) = encoded else {
        return Ok(None);
    };
    if !delivered {
        return Ok(None);
    }
    let Some(document) = client_context_document(encoded) else {
        return Err(INVALID_CLIENT_CONTEXT_MESSAGE.to_string());
    };
    if document.len() >= CLIENT_CONTEXT_SIZE_LIMIT {
        return Err(client_context_too_large_message(document.len()));
    }
    Ok(Some(document))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base64 of `text`, as a caller encodes a client context document.
    fn encoded(text: &str) -> String {
        ::base64::Engine::encode(&::base64::engine::general_purpose::STANDARD, text)
    }

    /// RULE: the value carries the document its base64 DECODES to, whatever that document
    /// spells; only a value that does not decode to text carries none.
    ///
    /// The rows span what the rule generalises over: which JSON type the document is (an
    /// object with every member, an object with none, an array, a string, a number, a
    /// literal), text that is no JSON at all, text outside the basic plane, and — on the
    /// other side — each way the base64 itself fails to decode: characters no alphabet holds,
    /// a length no base64 spells, and bytes that are no text.
    #[test]
    fn a_client_context_is_whatever_its_base64_decodes_to() {
        let documents: &[(&str, &str)] = &[
            ("an empty object", "{}"),
            ("the documented members", r#"{"custom":{"k":"v"},"env":{},"client":{}}"#),
            ("an object with whitespace around it", " \n{\"custom\":{}}\n "),
            ("an object carrying text outside the basic plane", r#"{"env":{"k":"✓"}}"#),
            // The runtime reads these, and what it makes of each is its own to report: the
            // service passes the document on as the caller sent it.
            ("a JSON array", r#"[{"custom":{}}]"#),
            ("a JSON string", r#""client""#),
            ("a JSON number", "12"),
            ("a JSON literal", "null"),
            ("text that is no JSON", "not json"),
            ("an object left open", r#"{"custom":"#),
        ];
        for (case, document) in documents {
            let carried = client_context_document(&encoded(document));
            assert_eq!(
                carried.as_deref(),
                Some(*document),
                "case {case:?}: expected the decoded document back, got {carried:?}"
            );
        }

        let refused: &[(&str, String)] = &[
            ("characters no base64 alphabet holds", "not base64!!".to_string()),
            ("a value of a length no base64 spells", "QQQQQ".to_string()),
            ("a value one character long", "Q".to_string()),
            (
                "base64 of bytes that are no text",
                ::base64::Engine::encode(
                    &::base64::engine::general_purpose::STANDARD,
                    [0xff_u8, 0xfe, 0x00],
                ),
            ),
        ];
        for (case, value) in refused {
            let carried = client_context_document(value);
            assert!(
                carried.is_none(),
                "case {case:?}: expected no client context, got {carried:?}"
            );
        }
    }

    /// A client context DOCUMENT of exactly `bytes` bytes, so a case can sit at the quota and
    /// either side of it.
    fn context_of_document_length(bytes: usize) -> String {
        let overhead = r#"{"custom":{"k":""}}"#.len();
        let document = format!(
            r#"{{"custom":{{"k":"{}"}}}}"#,
            "x".repeat(bytes.saturating_sub(overhead))
        );
        assert_eq!(
            document.len(),
            bytes,
            "the case builder produced a {}-byte document, expected {bytes}",
            document.len()
        );
        encoded(&document)
    }

    /// RULE: a client context is held to the published quota exactly where it is delivered —
    /// a delivering invocation refuses a document past it, and one that delivers none accepts
    /// whatever was sent and hands the handler nothing.
    ///
    /// The rows span what the rule generalises over: the size of the document (far under the
    /// quota, one byte under it, exactly it, one byte over it, far over it) against both
    /// deliveries. The bound is the published one (`MAX_CLIENT_CONTEXT_BYTES`, from the
    /// member's "up to 3,583 bytes"), exercised at each of its own edges.
    #[test]
    fn a_delivered_client_context_is_capped_and_an_undelivered_one_is_dropped() {
        // (case, the size of the document, delivered, refused)
        let rows: &[(&str, usize, bool, bool)] = &[
            ("a short context, delivered", 64, true, false),
            (
                "one byte under the quota, delivered",
                MAX_CLIENT_CONTEXT_BYTES - 1,
                true,
                false,
            ),
            (
                "exactly the quota, delivered",
                MAX_CLIENT_CONTEXT_BYTES,
                true,
                false,
            ),
            (
                "one byte over the quota, delivered",
                MAX_CLIENT_CONTEXT_BYTES + 1,
                true,
                true,
            ),
            (
                "far over the quota, delivered",
                MAX_CLIENT_CONTEXT_BYTES * 4,
                true,
                true,
            ),
            ("a short context, not delivered", 64, false, false),
            (
                "far over the quota, not delivered",
                MAX_CLIENT_CONTEXT_BYTES * 4,
                false,
                false,
            ),
        ];
        for (case, length, delivered, refused) in rows {
            let value = context_of_document_length(*length);
            let carried = invocation_client_context(Some(&value), *delivered);
            assert_eq!(
                carried.is_err(),
                *refused,
                "case {case:?} at a {length}-byte document: expected refused {refused}, got \
                 {carried:?}"
            );
            if !refused {
                let delivered_document = carried.expect("an accepted client context");
                assert_eq!(
                    delivered_document.is_some(),
                    *delivered,
                    "case {case:?}: expected delivered {delivered}, got \
                     {delivered_document:?}"
                );
            }
        }
        let absent = invocation_client_context(None, true);
        assert_eq!(
            absent,
            Ok(None),
            "case \"no client context at all\": expected none carried, got {absent:?}"
        );

        // The base64 AROUND a document inside the quota is a third longer than the document
        // itself, and that transport length is not what the quota holds: a document at the
        // quota travels as some 4,780 characters, which is accepted.
        let at_the_quota = context_of_document_length(MAX_CLIENT_CONTEXT_BYTES);
        assert!(
            at_the_quota.len() > MAX_CLIENT_CONTEXT_BYTES,
            "the base64 of a document at the quota must be longer than the quota, got {}",
            at_the_quota.len()
        );
        let carried = invocation_client_context(Some(&at_the_quota), true);
        assert!(
            matches!(carried, Ok(Some(_))),
            "case \"a document at the quota, base64 longer than it\": expected the document \
             carried, got {carried:?}"
        );
    }

    /// RULE: a value that carries no client-context document is refused where it is
    /// DELIVERED, with the sentence that states what the member has to be, and accepted where
    /// it is not — an invocation that hands the handler no context reads nothing off it.
    #[test]
    fn a_value_that_is_no_client_context_document_is_refused_where_it_is_delivered() {
        let refused = invocation_client_context(Some("not base64!!"), true);
        assert_eq!(
            refused,
            Err(INVALID_CLIENT_CONTEXT_MESSAGE.to_string()),
            "case \"delivered\": expected the invalid-context sentence, got {refused:?}"
        );
        let accepted = invocation_client_context(Some("not base64!!"), false);
        assert_eq!(
            accepted,
            Ok(None),
            "case \"not delivered\": expected the value accepted and dropped, got {accepted:?}"
        );

        // A document that DOES decode is handed on whatever it spells: reading it is the
        // runtime's, so none of these is a refusal of the request.
        for (case, document) in [
            ("a JSON array", r#"[{"custom":{}}]"#),
            ("a JSON number", "12"),
            ("text that is no JSON", "not json"),
        ] {
            let carried = invocation_client_context(Some(&encoded(document)), true);
            assert_eq!(
                carried,
                Ok(Some(document.to_string())),
                "case {case:?}: expected the document handed on, got {carried:?}"
            );
        }
    }

    /// The quota sentence names the size the request carried and the limit it reached.
    #[test]
    fn the_quota_refusal_names_the_size_and_the_limit() {
        assert_eq!(
            client_context_too_large_message(CLIENT_CONTEXT_SIZE_LIMIT),
            "Size of client context (3584) exceeds maximum client context size of 3584",
            "expected the size and the limit in the sentence, got {}",
            client_context_too_large_message(CLIENT_CONTEXT_SIZE_LIMIT)
        );
        assert_eq!(
            client_context_too_large_message(9_000),
            "Size of client context (9000) exceeds maximum client context size of 3584",
            "expected the submitted size in the sentence, got {}",
            client_context_too_large_message(9_000)
        );
    }
}
