// SPDX-License-Identifier: CC0-1.0

//! The header this service reports a response's correlation id in, and the id an
//! INVOCATION's answer reports there.
//!
//! Every answer AWS sends names the request it answered, in the `x-amzn-requestid` response
//! header — a success exactly as a failure — and that header is where an SDK reads the
//! `RequestId` of its response metadata from. A client that cannot read it has no
//! correlation handle on the call at all: an SDK's own error reporting and retry logging
//! both quote it, and a client that logs a failed call has nothing to log without it.
//!
//! For almost every operation that id is the RESPONSE's alone, minted per answer: nothing
//! else in the call holds one. An INVOCATION is the exception. The invocation Lambda
//! accepts has an id of its own ([`starting_invocation_named_by`]) which the run reports
//! as `context.aws_request_id`, writes into its `START`/`END`/`REPORT` log lines and the
//! log stream it writes them to, and carries in the error document a failed handler answers
//! with — and AWS reports THAT id on the invocation's response, so the client that invoked
//! a function can find the run it started in its logs, its report line or a support case.
//! Naming a second id there would break every correlation keyed on it.
//!
//! So the rule this service applies is: a response names the invocation the call it
//! answered started, and an answer that started none names a freshly minted id.
//! [`starting_invocation_named_by`] and [`serving_invocation`] are how the operation that
//! started one states which it is, and
//! [`naming_its_request`] is the one place both halves of the rule are applied — around
//! every modelled operation's whole run ([`super::StatedPerOperation`]), around the
//! response-streaming invocation's own entry, and around the answer to a request that named
//! no modelled operation. The id a run started off the response path (an asynchronous
//! delivery, a poller's batch) names nothing on this response, because the response it
//! would name was already sent.
//!
//! # The id the CALLER may name
//!
//! A client may name the invocation ITSELF, by sending that same header on the request
//! ([`CALLER_REQUEST_ID_HEADER`]): correlating its own call with the run is the whole point of
//! sending one, so the id it sent is the id the invocation runs under — what the handler reads
//! as `context.aws_request_id`, what the run's log lines are written under and what the answer
//! names. That only holds for a value that IS a request id: the invoking operations declare
//! `InvalidRequestContentException` for "the request body could not be parsed as JSON, or a
//! request header is invalid. For example, the 'x-amzn-RequestId' header is not a valid UUID
//! string"
//! (`smithy_query(query="shape",shape="InvalidRequestContentException")`), so a value that is
//! no UUID is refused with that ([`INVALID_CALLER_REQUEST_ID_MESSAGE`]) before anything is
//! invoked — whichever invocation type the request asked for, since nothing of the request has
//! been acted on at that point. [`caller_request_id`] reads and judges it, and
//! [`invocation_request_id`] is the one place the adoption is stated.
//!
//! The framework's restJson1 renderers write the document and no such header (`vendor/` is
//! read-only), so this service reports it — through the TREE's statement of that rule
//! ([`service_common::query_error_envelope`]), which already words it for a protocol with
//! no envelope element for the id: the header alone, one id per response, and a response
//! that already names its request keeps the id it has. Nothing of that is restated here;
//! this module says WHERE this service applies it and WHICH id it reports.

use std::cell::RefCell;

use aws_smithy_runtime_api::http::Response as RtResponse;
use service_common::query_error_envelope::with_stated_request_id_header;

pub use service_common::query_error_envelope::with_request_id_header;

tokio::task_local! {
    /// The invocation the request THIS task is serving started, recorded by the operation
    /// that started it ([`starting_invocation_named_by`]) and read back by
    /// [`naming_its_request`] when the answer is named.
    ///
    /// A task-local rather than a thread-local because an invoking operation awaits its run
    /// between minting the id and answering, so the answer may be named on another thread
    /// of the runtime than the one that recorded it. It is scoped around one request's whole
    /// run, so the slot an operation records into is always its own request's: a value
    /// cannot outlive the response it names, and work spawned off the response path holds no
    /// scope at all.
    static SERVED_INVOCATION: RefCell<Option<String>>;
}

/// State `request_id` as the invocation the request being served started, so this request's
/// answer names it.
///
/// For an operation that mints the id at the moment it decides to invoke,
/// [`starting_invocation_named_by`] does both in one call. This is the same statement for one
/// that already holds the id — it minted it while copying the run's inputs out of the store —
/// and states it once the invocation is really admitted, so a request that was refused instead
/// still names a response id of its own.
pub fn serving_invocation(request_id: &str) {
    let recorded = request_id.to_string();
    let _ = SERVED_INVOCATION.try_with(|slot| {
        *slot.borrow_mut() = Some(recorded);
    });
}

/// The id of an invocation the request being served STARTS: the id its CALLER named, or one
/// freshly minted ([`crate::state::mint_request_id`]) where it named none — stated at once as
/// the invocation this request's answer names.
///
/// This is the ONE call an invoking operation makes for it, so the id the run reports as
/// `context.aws_request_id`, the id its `START`/`END`/`REPORT` lines and its error document
/// carry, and the id its response names cannot drift apart. An operation that starts no
/// invocation — a dry run, every control-plane call — calls nothing, and its answer is named
/// by a freshly minted response id.
///
/// Outside a request's scope (a delivery made off the response path) the id is still minted
/// and nothing is stated: there is no response of that invocation's own to name.
#[must_use]
pub fn starting_invocation_named_by(caller: Option<&str>) -> String {
    let request_id = invocation_request_id(caller);
    serving_invocation(&request_id);
    request_id
}

/// The id one invocation RUNS under: the one its caller named, or a freshly minted one
/// ([`crate::state::mint_request_id`]) where it named none.
///
/// The value has already been judged a request id by [`caller_request_id`], which is what
/// refuses a request naming anything else.
#[must_use]
pub fn invocation_request_id(caller: Option<&str>) -> String {
    caller.map_or_else(crate::state::mint_request_id, str::to_string)
}

/// The header a CALLER names its own request in, which is the header this service names the
/// answer in too: one id, named by whichever side named it.
///
/// HTTP header names are case-insensitive and this is the lowercase spelling a header map is
/// keyed by; AWS writes it `x-amzn-RequestId`.
pub const CALLER_REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// What an invocation whose `x-amzn-RequestId` is no UUID is refused with, as the modelled
/// `InvalidRequestContentException` (see the module docs).
///
/// Fixed text with no variable part: what the caller is told is what the header has to be, and
/// nothing of the value it sent is echoed back.
pub const INVALID_CALLER_REQUEST_ID_MESSAGE: &str =
    "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format string.";

/// How long a UUID written the way every request id of this service is written is: the
/// canonical hyphenated form, eight hexadecimal digits then three groups of four then twelve,
/// separated by hyphens.
const UUID_TEXT_LENGTH: usize = 36;

/// Whether `value` is a UUID: the canonical hyphenated form above, which is the form every id
/// this service mints and reports is written in ([`crate::state::mint_request_id`]).
///
/// The groups and their separators are what a UUID parser reads, so the parser reads them; what
/// is stated here is the FORM, because the shorter and the bracketed spellings a parser also
/// takes are not how a request id is written.
#[must_use]
pub fn is_uuid(value: &str) -> bool {
    value.len() == UUID_TEXT_LENGTH && ::uuid::Uuid::try_parse(value).is_ok()
}

/// The request id the CALLER named this invocation by, or the refusal its value owes.
///
/// `Ok(Some(id))` is the id the caller named and the invocation therefore runs under,
/// `Ok(None)` a request that named none — the invocation is then named by a freshly minted id
/// ([`invocation_request_id`]) — and `Err(message)` the sentence the modelled
/// `InvalidRequestContentException` carries for a value that is no UUID
/// ([`INVALID_CALLER_REQUEST_ID_MESSAGE`]).
///
/// A header whose bytes are not text names no id either: nothing of it can be the id of
/// anything, so it is refused with the same sentence.
pub fn caller_request_id(
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> Result<Option<String>, &'static str> {
    let Some(named) = ctx.parts().headers.get(CALLER_REQUEST_ID_HEADER) else {
        return Ok(None);
    };
    match named.to_str() {
        Ok(named) if is_uuid(named) => Ok(Some(named.to_string())),
        _ => Err(INVALID_CALLER_REQUEST_ID_MESSAGE),
    }
}

/// Serve one request and name the request on the answer: the invocation the call started,
/// or a freshly minted id when it started none.
///
/// The whole run of the request is inside the scope — deserialize, validate, the handler and
/// the response — so an operation that starts an invocation can state it at the moment it
/// mints it rather than having to carry it back out through a modelled output no model
/// declares.
///
/// The run is taken ALREADY BOXED rather than as the future's own type: a body generic in that
/// type is one copy per operation of this service — of this body, of the task-local scope it
/// opens and of every adapter around them — and the one integration-test binary of this
/// workspace links every service crate at once, unoptimised. Boxing it costs one allocation
/// per request and leaves one copy of all three.
pub async fn naming_its_request(
    served: ::smithy_server_runtime::BoxFuture<'_, RtResponse>,
) -> RtResponse {
    SERVED_INVOCATION
        .scope(RefCell::new(None), async move {
            let answered = served.await;
            match SERVED_INVOCATION.with(|slot| slot.borrow().clone()) {
                Some(request_id) => with_stated_request_id_header(answered, &request_id),
                None => with_request_id_header(answered),
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the id a caller may name its invocation by is a UUID written the canonical way —
    /// 8-4-4-4-12 hexadecimal digits — and nothing else is one.
    ///
    /// The rows span what the rule generalises over: the case of the digits, the version and
    /// variant nibbles (a value is a UUID by its FORM, whichever version it states), each way a
    /// group can be the wrong width, a separator in the wrong place, the other spellings a UUID
    /// parser takes (the unhyphenated and the braced forms, which are not how a request id is
    /// written), a non-hexadecimal digit, and values that are plainly no id at all.
    #[test]
    fn a_caller_request_id_is_a_uuid_in_its_canonical_form() {
        let rows: &[(&str, &str, bool)] = &[
            ("a version 4 id, as every minted id is", "3f6b1d3e-2b0f-4c79-9a1e-2f7b5c8d4a61", true),
            ("the same id in upper case", "3F6B1D3E-2B0F-4C79-9A1E-2F7B5C8D4A61", true),
            ("the nil id", "00000000-0000-0000-0000-000000000000", true),
            ("an id stating another version", "3f6b1d3e-2b0f-1c79-0a1e-2f7b5c8d4a61", true),
            ("every digit a hexadecimal one", "abcdef01-2345-6789-abcd-ef0123456789", true),
            ("a first group one digit short", "3f6b1d3-2b0f-4c79-9a1e-2f7b5c8d4a61", false),
            ("a last group one digit long", "3f6b1d3e-2b0f-4c79-9a1e-2f7b5c8d4a612", false),
            ("the groups run together", "3f6b1d3e2b0f4c799a1e2f7b5c8d4a61", false),
            ("the braced spelling", "{3f6b1d3e-2b0f-4c79-9a1e-2f7b5c8d4a61}", false),
            ("a digit no hexadecimal alphabet holds", "3f6b1d3g-2b0f-4c79-9a1e-2f7b5c8d4a61", false),
            ("a separator that is no hyphen", "3f6b1d3e:2b0f:4c79:9a1e:2f7b5c8d4a61", false),
            ("the right length and no hyphens at all", &"a".repeat(36), false),
            ("text that is no id", "not-a-uuid", false),
            ("no value at all", "", false),
        ];
        for (case, value, expected) in rows {
            let read = is_uuid(value);
            assert_eq!(
                read, *expected,
                "case {case:?} on {value:?}: expected a UUID {expected}, got {read}"
            );
        }
    }

    /// RULE: the invocation runs under the id its caller named, and under a freshly minted one
    /// where it named none — and two invocations that name none are two different ids.
    #[test]
    fn an_invocation_runs_under_the_id_its_caller_named() {
        let named = "3f6b1d3e-2b0f-4c79-9a1e-2f7b5c8d4a61";
        let adopted = invocation_request_id(Some(named));
        assert_eq!(
            adopted, named,
            "case \"a caller-named id\": expected the invocation to run under it, got {adopted:?}"
        );
        let minted = invocation_request_id(None);
        assert!(
            is_uuid(&minted),
            "case \"no caller-named id\": expected a minted UUID, got {minted:?}"
        );
        let again = invocation_request_id(None);
        assert_ne!(
            minted, again,
            "case \"two invocations naming none\": expected two ids, got {minted:?} twice"
        );
    }

    /// The sentence a value that is no UUID is refused with states what the header has to be
    /// and echoes nothing of the value.
    #[test]
    fn the_refusal_states_what_the_header_must_be() {
        assert_eq!(
            INVALID_CALLER_REQUEST_ID_MESSAGE,
            "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format \
             string.",
            "expected the fixed sentence, got {INVALID_CALLER_REQUEST_ID_MESSAGE:?}"
        );
    }
}
