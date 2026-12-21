// SPDX-License-Identifier: CC0-1.0

//! The codes this service answers a request the emulator's authentication layer refused with.
//!
//! The emulator verifies every signature and a service never checks one itself, so what this
//! service is handed is ONE structural refusal carrying the layer's own generic code — an
//! AUTHORIZATION denial, which is not what AWS answers a credential failure with. The rule
//! that turns that verdict into a class, and the fixed sentences each class carries, are the
//! tree's one copy ([`::service_common::authentication_refusal`]); what belongs here is only
//! WHICH codes this service names those classes with, because the names differ by protocol
//! family and this service speaks `awsQuery`
//! (`smithy_query(query="service_info")`: protocols `["awsQuery"]`, authSchemes
//! `["aws.auth#sigv4"]`, sigv4Name `rds`).
//!
//! Three classes, three codes:
//!
//! * a request that presents NO SigV4 credential at all — neither of the two presentations
//!   SigV4 has — never named a credential to resolve, and is refused the missing-credential
//!   class an `awsQuery` endpoint names unqualified ([`MISSING_CREDENTIAL_CODE`]). It is the
//!   one answer that sends a client with an empty credential chain to credential DISCOVERY,
//!   rather than making it retry a request it can never sign;
//! * an access key id, or a security token, that resolves to no credential this emulator
//!   holds failed AUTHENTICATION: no principal was found, so nothing could be authorized, and
//!   the code is the one an SDK's credential-refresh path keys on
//!   ([`UNRESOLVED_CREDENTIAL_CODE`]);
//! * a key id that DOES resolve, under whose secret the request's signature does not verify,
//!   failed the SIGNATURE, and the code points at the secret half of the pair
//!   ([`SIGNATURE_MISMATCH_CODE`]).
//!
//! None of them is the authorization denial [`crate::service::authorization`] answers: that is
//! what a RESOLVED principal is told when the documents in force do not permit the action, and
//! a client that cannot tell the two apart debugs policy when its credentials are missing.
//!
//! The status (403) and the envelope stay with the protocol that owns them — the framework's
//! `awsQuery` pre-dispatch renderer, reached through the definition wrapper in
//! [`super::query_error_envelope`], which also adds the `<RequestId>` this service's error
//! envelope carries.

use ::service_common::authentication_refusal::StatedAuthenticationRefusal;

/// What this service calls a request that presented no SigV4 credential at all.
pub const MISSING_CREDENTIAL_CODE: &str = "MissingAuthenticationToken";

/// What it calls a credential that resolves to nothing here.
pub const UNRESOLVED_CREDENTIAL_CODE: &str = "InvalidClientTokenId";

/// What it calls a signature that does not verify under a credential that did resolve.
pub const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";

/// This service's vocabulary for the three authentication failures (see the [module
/// docs](self)).
pub const AUTHENTICATION_REFUSAL: StatedAuthenticationRefusal = StatedAuthenticationRefusal {
    unresolved_credential: UNRESOLVED_CREDENTIAL_CODE,
    signature_mismatch: SIGNATURE_MISMATCH_CODE,
    missing_credential: Some(MISSING_CREDENTIAL_CODE),
};
