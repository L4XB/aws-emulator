// SPDX-License-Identifier: CC0-1.0

//! WHICH authorization provider the material a data-plane call presents in its own
//! `authorization` field could have issued, read from the FORM that material takes.
//!
//! Both of this service's data planes authorize a call against the providers the API set up —
//! an Event API's `authProviders` ([`super::event_api::refused`]) and a GraphQL API's
//! `authenticationType` with its `additionalAuthenticationProviders`
//! ([`super::graphql_api::refused`]) — and for everything but `API_KEY` the material
//! travels in ONE field whose value names no provider. The form that value takes is what says
//! which providers could have issued it, and material no provider the API set up could have
//! issued authorizes nothing: "You are not authorized to make this call."
//!
//! Two forms, because the field carries two kinds of material:
//!
//! * a SigV4-family credential — read through the tree's ONE reading of that presentation
//!   (`service_common::sigv4_presentation::presenting_authorization`) — is what a client SIGNS
//!   a call with, which is the `AWS_IAM` mode's material and nothing else's;
//! * anything else is a TOKEN, which is the material of the two modes that decide one — the
//!   `AMAZON_COGNITO_USER_POOLS` and `OPENID_CONNECT` modes — and of a Lambda authorizer,
//!   whose "authorization token" is whatever the client sent.
//!
//! So this refuses the pairing rather than the value: a signed call on an API that set up no
//! `AWS_IAM` mode, and a token on an API that set up no mode that takes one.
//!
//! For a SIGNED call it goes further, because the credential a signed call names is the one
//! piece of material this process can decide for itself ([`vended_credential`]): the key its
//! credential scope names has to be one this emulator VENDED — a session Security Token
//! Service minted that has not closed, an Identity and Access Management user's access key, or
//! the credential this process publishes for itself — and a session the clock has already
//! closed authorizes nothing. A key this emulator vended none of is admitted only while the
//! emulator is not authenticating requests at all (`emulator_server::authentication_enabled`,
//! the one switch its front door reads): a socket of this service never refuses a caller that
//! front door would serve, and never admits one it would refuse for its key.
//!
//! A TEMPORARY credential is both halves together: a request signed with a session's access
//! key id authenticates only while it also presents that session's token, which is the rule the
//! emulator's own front door holds every signed request of this process to
//! (`emulator_server::request_authentication`). So a call presenting the key id of a session
//! with no token beside it names no credential here either — the half of a credential a client
//! that dropped the token, or that holds only a leaked pair, presents.
//!
//! What a token CLAIMS stays each mode's own decision, and so does the sentence its refusal
//! states — the pool a Cognito token must come from ([`super::graphql_api::user_pool`]), the
//! issuer an OpenID Connect token must name ([`super::graphql_api::open_id_connect`]), the
//! function a Lambda authorizer's token is handed to ([`super::graphql_api::authorizer`]) —
//! and the SIGNATURE itself is computed over the whole request by the one verifier this
//! process has, at that front door. So this is the FLOOR both planes refuse on, below each of
//! those decisions.
//!
//! The two refusals it answers are refusals of different STAGES, and a client tells them apart
//! ([`Unauthorized`]): material no configured provider could have issued is the API's own
//! authorization refusal, while a signed call naming a credential this emulator will not act
//! on resolved NO principal at all and is answered the credential-resolution failure of AWS's
//! SigV4 stage — the class an SDK's credential-refresh path keys on.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::sigv4_presentation;

use super::graphql_api::authorizer::LAMBDA_AUTH_TYPE;
use super::graphql_api::caller::IAM_AUTH_TYPE;
use super::graphql_api::open_id_connect::OPEN_ID_CONNECT_AUTH_TYPE;
use super::graphql_api::user_pool::USER_POOL_AUTH_TYPE;

/// The `AuthenticationType` values the material `presented` could have been issued by, read
/// from its form.
///
/// Empty for a value that is no material at all, which authorizes nothing whatever the API
/// set up.
#[must_use]
pub fn provider_types_of(presented: &str) -> &'static [&'static str] {
    let presented = presented.trim();
    if presented.is_empty() {
        return &[];
    }
    if sigv4_presentation::presenting_authorization(Some(presented)).is_some() {
        return SIGNED_CALL_TYPES;
    }
    TOKEN_TYPES
}

/// Why material presented to one of this service's data planes authorizes nothing — the TWO
/// classes AWS answers such a call with, which are refusals of different stages:
///
/// * [`Self::Material`] — the API's own authorization refusal, for material no provider the
///   API set up could have issued, an API key of no live key of the API, and a call that
///   presented nothing at all. The caller's material was read and no provider claims it.
/// * [`Self::Credential`] — the CREDENTIAL-RESOLUTION refusal, for a signed call whose
///   access key id names a credential this emulator will not act on. Nothing was authorized
///   because no principal was resolved, so what AWS answers is the authentication failure of
///   its SigV4 stage rather than an authorization denial — the class an SDK's
///   credential-refresh path keys on, under that stage's own fixed sentence
///   (`service_common::authentication_refusal` states the rule for the whole tree).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unauthorized {
    /// Material no provider the API set up for this call could have issued.
    Material,
    /// A signed call naming a credential this emulator will not act on.
    Credential,
}

impl Unauthorized {
    /// The class this refusal is NAMED by, which is what a client branches on: the error type
    /// a data plane of this service reports it in.
    #[must_use]
    pub fn error_type(self) -> &'static str {
        match self {
            Self::Material => super::event_api::UNAUTHORIZED_ERROR_TYPE,
            Self::Credential => UNRESOLVED_CREDENTIAL_CLASS,
        }
    }

    /// The sentence it states: fixed text for the class, carrying nothing of the request, so a
    /// caller presenting a credential of another account learns nothing about this one.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Material => super::event_api::UNAUTHORIZED_MESSAGE,
            Self::Credential => {
                ::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE
            }
        }
    }

    /// The HTTP status it is answered with: the `401` this service's model declares for
    /// `UnauthorizedException` (`smithy_query(query="shape",shape="UnauthorizedException")`),
    /// and the `403` every AWS front door answers a credential it could not resolve with.
    #[must_use]
    pub fn status(self) -> u16 {
        match self {
            Self::Material => UNAUTHORIZED_STATUS,
            Self::Credential => UNRESOLVED_CREDENTIAL_STATUS,
        }
    }
}

/// The class a data plane of this service names a credential it could not resolve by, and the
/// status it answers one with. The sentence is the tree's one statement of that stage
/// (`service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`), which that
/// module states covers "a temporary credential presented with no token" as much as a key id
/// that was never issued.
pub const UNRESOLVED_CREDENTIAL_CLASS: &str = "UnrecognizedClientException";
const UNRESOLVED_CREDENTIAL_STATUS: u16 = 403;

/// The status a call material no configured provider could have issued is answered with.
const UNAUTHORIZED_STATUS: u16 = 401;

/// Why the material `presented` authorizes NO call on one of this service's data-plane
/// sockets, over the providers `configured` says the API set up for that call — `None` for
/// material that authorizes it.
///
/// `configured` is the plane's own reading of its API's configuration, so each plane keeps one
/// answer to "did this API set that provider up" while this file holds the one reading of what
/// the material is and of what a signed call's credential has to be.
#[must_use]
pub fn refusal(
    engine: &::engine::InMemoryEngine,
    presented: &str,
    presents_session_token: bool,
    configured: impl Fn(&str) -> bool,
) -> Option<Unauthorized> {
    let could_be = provider_types_of(presented);
    if !could_be.iter().any(|auth_type| configured(auth_type)) {
        return Some(Unauthorized::Material);
    }
    // A SIGNED call: the credential it names is decided here, because it is a credential this
    // emulator vends rather than a secret some issuer holds — and a credential it will not act
    // on is an AUTHENTICATION failure, which is a refusal of its own class.
    if could_be == SIGNED_CALL_TYPES
        && !vended_credential(engine, presented, presents_session_token)
    {
        return Some(Unauthorized::Credential);
    }
    None
}

/// Whether the credential the signed call `presented` names is one this emulator VENDED, and
/// one that still stands for a principal.
///
/// The key id is read out of the credential scope through the core's own reader of it
/// (`engine::extract_akid`), the reader its front door resolves a caller with, and then looked
/// up where this emulator holds the credentials it vends:
///
/// * a SESSION Security Token Service minted — admitted while the window it was minted for is
///   open, and refused once the clock has closed it, since such a credential stands for no
///   principal any longer;
/// * an Identity and Access Management user's access key;
/// * the credential this process publishes for itself
///   (`emulator_server::SigV4Authenticator`), which is what the emulator's own in-process
///   calls and an operator's client sign with.
///
/// A key none of those hold is admitted only while this emulator is not authenticating
/// requests at all: the switch is the front door's own
/// (`emulator_server::authentication_enabled`), so this socket takes the same decision about a
/// caller's credential that the door would — it neither refuses a caller the door serves nor
/// admits one the door refuses for its key.
///
/// A session's credential is the KEY ID AND ITS TOKEN: `presents_session_token` says whether
/// the call presented one beside its signature, and a call naming a session without presenting
/// one holds half a credential, which is no credential at all — the same reading the front door
/// takes of a request signed with a temporary credential. Only that fact is read here; no value
/// a caller presented in the token field reaches this decision.
fn vended_credential(
    engine: &::engine::InMemoryEngine,
    presented: &str,
    presents_session_token: bool,
) -> bool {
    match vended(engine, &scoped_access_key_id(presented)) {
        Vended::Session { live } => live && presents_session_token,
        Vended::LongTerm => true,
        Vended::Nothing => !::emulator_server::authentication_enabled(),
    }
}

/// Which credential of this emulator an access key id names.
///
/// The ONE reading of that question in this crate: the floor above decides a signed call's
/// credential by it, and the identity a resolver is handed for such a call is resolved by it
/// too ([`super::graphql_api::caller::presented_caller`]), so neither can take a key id for a
/// credential the other would not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vended {
    /// A SESSION the Security Token Service minted, `live` while the window it was minted for
    /// is still open — a credential of two halves, whose token travels beside the signature.
    Session { live: bool },
    /// A LONG-TERM credential, which is served with no token: an Identity and Access
    /// Management user's access key, or the credential this process publishes for itself.
    LongTerm,
    /// Nothing this emulator vended.
    Nothing,
}

/// What this emulator vended under `key_id` ([`Vended`]).
#[must_use]
pub fn vended(engine: &::engine::InMemoryEngine, key_id: &str) -> Vended {
    if let Some(sessions) = sts_store::service_state(engine) {
        let store = sessions.lock();
        if let Some(session) = store.session(key_id) {
            return Vended::Session {
                live: !session.is_expired(::std::time::SystemTime::now()),
            };
        }
    }
    if let Some(entities) = iam_store::service_state(engine) {
        if entities.lock().access_keys.contains_key(key_id) {
            return Vended::LongTerm;
        }
    }
    if ::emulator_server::SigV4Authenticator::minted_credentials()
        .is_some_and(|minted| minted.access_key_id == key_id)
    {
        return Vended::LongTerm;
    }
    Vended::Nothing
}

/// The access key id the signed call `presented` names in its credential scope, read through
/// the core's own reader of it — which answers its own fallback for a value naming no key, so
/// a scope with no credential in it resolves to nothing this emulator vended, exactly as an
/// unknown key does.
fn scoped_access_key_id(presented: &str) -> String {
    let mut headers = ::http::HeaderMap::new();
    let Ok(value) = ::http::HeaderValue::from_str(presented.trim()) else {
        return String::new();
    };
    headers.insert(::http::header::AUTHORIZATION, value);
    ::engine::extract_akid(&headers)
}

/// The mode a SIGNED call's credential could be of: the one mode whose material IS an AWS
/// signature.
const SIGNED_CALL_TYPES: &[&str] = &[IAM_AUTH_TYPE];

/// The modes a TOKEN could be of: the two that decide one themselves, and the authorizer that
/// is handed whatever the client sent.
const TOKEN_TYPES: &[&str] = &[
    USER_POOL_AUTH_TYPE,
    OPEN_ID_CONNECT_AUTH_TYPE,
    LAMBDA_AUTH_TYPE,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_of_the_material_says_which_providers_could_have_issued_it() {
        // The rows span the forms the one field carries: a signed call's credential in both
        // of the SigV4 family's spellings, an issuer's token bare and behind the `Bearer`
        // scheme, an opaque token, and the values that are no material at all.
        let signed = "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/us-east-1/appsync/\
                      aws4_request, SignedHeaders=host, Signature=0000";
        let signed_ecdsa = "AWS4-ECDSA-P256-SHA256 Credential=AKIAEMULATOR/20260101/appsync/\
                            aws4_request, SignedHeaders=host, Signature=0000";
        let cases: &[(&str, &str, &[&str])] = &[
            ("a signed call's credential", signed, SIGNED_CALL_TYPES),
            (
                "a signed call under the ECDSA scheme of the same family",
                signed_ecdsa,
                SIGNED_CALL_TYPES,
            ),
            (
                "an issuer's token",
                "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJodHRwczovL2lzc3Vlci5leGFtcGxlIn0.c2ln",
                TOKEN_TYPES,
            ),
            (
                "the same token behind the Bearer scheme",
                "Bearer eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJodHRwczovL2kifQ.c2ln",
                TOKEN_TYPES,
            ),
            (
                "an opaque token, which only an authorizer takes",
                "Bearer opaque-to-every-mode",
                TOKEN_TYPES,
            ),
            ("no material at all", "   ", &[]),
        ];
        for (case, presented, expected) in cases {
            let actual = provider_types_of(presented);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the providers {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn material_of_no_configured_provider_claims_nothing() {
        // The rows span the pairing the planes ask about: material of a provider the API set
        // up, material of one it did not, and an API that set up neither kind. The signed
        // rows present a credential this emulator vended none of, which is admitted only
        // while it is not authenticating requests — which is what these cases run under.
        let engine = ::engine::InMemoryEngine::new();
        let signed = "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/us-east-1/appsync/\
                      aws4_request, SignedHeaders=host, Signature=0000";
        let cases: &[(&str, &str, &[&str], Option<Unauthorized>)] = &[
            (
                "a signed call on an API that set up AWS_IAM",
                signed,
                &[IAM_AUTH_TYPE],
                None,
            ),
            (
                "a signed call on an API that set up only a token mode",
                signed,
                &[USER_POOL_AUTH_TYPE],
                Some(Unauthorized::Material),
            ),
            (
                "a token on an API that set up a user pool",
                "Bearer opaque",
                &[USER_POOL_AUTH_TYPE],
                None,
            ),
            (
                "a token on an API that set up an authorizer",
                "opaque",
                &[LAMBDA_AUTH_TYPE],
                None,
            ),
            (
                "a token on an API that set up only AWS_IAM",
                "Bearer opaque-to-every-mode",
                &[IAM_AUTH_TYPE],
                Some(Unauthorized::Material),
            ),
            (
                "any material on an API that set up nothing but the key provider",
                "opaque",
                &["API_KEY"],
                Some(Unauthorized::Material),
            ),
        ];
        for (case, presented, configured, expected) in cases {
            let actual = refusal(&engine, presented, false, |auth_type| {
                configured.contains(&auth_type)
            });
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the two refusals this floor answers are refusals of different stages, so a client
    /// tells a credential it must replace from material no provider of the API claims — the
    /// credential class is the authentication failure AWS's SigV4 stage answers, at its own
    /// status and under that stage's own fixed sentence.
    #[test]
    fn each_refusal_states_its_own_stage() {
        let rows = [
            (
                "material no configured provider could have issued",
                Unauthorized::Material,
                401,
                "UnauthorizedException",
                "You are not authorized to make this call.",
            ),
            (
                "a credential this emulator will not act on",
                Unauthorized::Credential,
                403,
                "UnrecognizedClientException",
                "The security token included in the request is invalid.",
            ),
        ];
        for (case, refused, status, error_type, message) in rows {
            assert_eq!(
                (refused.status(), refused.error_type(), refused.message()),
                (status, error_type, message),
                "case {case:?}: got {:?}",
                (refused.status(), refused.error_type(), refused.message())
            );
        }
    }

    /// RULE: WHAT an access key id names is read once — a session of the token service, a
    /// long-term credential, or nothing this emulator vended — so the floor that decides a
    /// signed call and the identity a resolver is handed for it cannot disagree about a
    /// credential.
    #[test]
    fn an_access_key_id_names_what_this_emulator_vended_under_it() {
        let engine = ::engine::InMemoryEngine::new();
        let minted = ::emulator_server::SigV4Authenticator::for_this_process();
        // The rows span the classes a key id can name: the credential this process publishes,
        // a key of the long-term form this emulator vended nothing under, a key of the
        // temporary form it vended nothing under either, and a scope naming no key at all.
        let rows: Vec<(&str, String, Vended)> = vec![
            (
                "the credential this process publishes",
                minted.access_key_id.clone(),
                Vended::LongTerm,
            ),
            (
                "a long-term key this emulator vended nothing under",
                "AKIAIOSFODNN7EXAMPLE".to_string(),
                Vended::Nothing,
            ),
            (
                "a temporary key this emulator vended nothing under",
                "ASIAIOSFODNN7EXAMPLE".to_string(),
                Vended::Nothing,
            ),
            ("no key id at all", String::new(), Vended::Nothing),
        ];
        for (case, key_id, expected) in rows {
            let actual = vended(&engine, &key_id);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn a_signed_call_is_admitted_only_for_a_credential_this_emulator_vended() {
        // The credential this emulator publishes for this process is one it VENDED, so a
        // signed call naming it authorizes however the front door's switch is set. (A key
        // this emulator vended nothing under is that switch's own case: the core's reader of
        // a credential scope answers its own fallback for a scope naming no key at all, so
        // the two are one case here, and the data-plane suites cover it with the switch off.)
        let engine = ::engine::InMemoryEngine::new();
        let minted = ::emulator_server::SigV4Authenticator::for_this_process();
        let presented = format!(
            "AWS4-HMAC-SHA256 Credential={}/20260101/us-east-1/appsync/aws4_request, \
             SignedHeaders=host, Signature=0000",
            minted.access_key_id
        );
        let actual = refusal(&engine, &presented, false, |auth_type| {
            auth_type == IAM_AUTH_TYPE
        });
        assert_eq!(
            actual, None,
            "case \"the credential this process publishes\": expected {presented:?} to \
             authorize a signed call, got {actual:?}"
        );
    }
}
