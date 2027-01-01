// SPDX-License-Identifier: CC0-1.0

//! The condition context of a call Amazon Data Firehose itself makes under a configured role.
//!
//! A destination write, a source retrieval and a catalog read are made by Firehose under the
//! role the configuration names ("the Amazon Resource Name (ARN) of the Amazon Web Services
//! credentials" — `S3DestinationConfiguration$RoleARN`), so each of them is an ordinary request
//! of that principal and is decided against the same documents any other request of it is. A
//! document may condition what it states on the REQUEST's own values, and a clause over a key
//! the request states no value for cannot be decided at all: this evaluator reads such a clause
//! fail-closed in both directions ([`::service_common::iam_authorization`]), so a grant
//! conditioned on one grants nothing and a deny conditioned on one refuses everything.
//!
//! What the call really carries is therefore part of the question, not a guess: the values
//! below are the ones this emulator KNOWS about a call it makes itself, and no key it does not
//! know a value for is named, so every other clause keeps that fail-closed reading.
//!
//! The one value there is to state is the transport. Every call this emulator makes on a
//! client's behalf is made over TLS, which is what `aws:SecureTransport` — "whether the request
//! was sent using SSL" (the AWS General Reference's global condition keys) — reports, so a
//! statement conditioned on a request arriving UNENCRYPTED is not about one of these calls and
//! one conditioned on it arriving encrypted is. That is the one clause a destination bucket's
//! own policy routinely carries: a bucket that refuses plaintext access denies `s3:*` whenever
//! `aws:SecureTransport` is `false`, and such a bucket still takes a delivery.

/// "`aws:SecureTransport` — whether the request was sent using SSL" (the AWS General
/// Reference's global condition keys).
const SECURE_TRANSPORT_KEY: &str = "aws:SecureTransport";

/// The value [`SECURE_TRANSPORT_KEY`] carries for a call made over TLS, in the spelling a
/// `Bool` clause's own value is compared against.
const OVER_TLS: &str = "true";

/// The condition keys a call this service makes under a configured role carries a value for,
/// as the `(key, value)` pairs every decision in this crate is handed.
///
/// One list, so the destination write, the source retrieval and the catalog read all put their
/// question about the same request rather than three differently informed ones.
pub(crate) fn service_call_context() -> Vec<(String, String)> {
    vec![(SECURE_TRANSPORT_KEY.to_string(), OVER_TLS.to_string())]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the context states the transport of a call this service makes — encrypted — and
    /// states no other key, so every clause over a key this emulator knows no value for keeps
    /// its fail-closed reading.
    #[test]
    fn the_context_states_the_calls_transport_and_nothing_else() {
        let context = service_call_context();
        assert_eq!(
            context,
            vec![(SECURE_TRANSPORT_KEY.to_string(), OVER_TLS.to_string())],
            "expected the transport alone, got {context:?}"
        );
    }
}
