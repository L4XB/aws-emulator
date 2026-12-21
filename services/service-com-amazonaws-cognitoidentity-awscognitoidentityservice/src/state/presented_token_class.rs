// SPDX-License-Identifier: CC0-1.0

//! Which CLASS of token a `Logins` entry of this service presents — an identity token, or
//! another token of the same sign-in — and the one class a federation admits.
//!
//! An entry keyed by a provider whose logins are OpenID Connect identity tokens
//! ([`IdentityPool::presents_identity_token`]) carries that provider's IDENTITY TOKEN:
//! "Amazon Cognito user pool: `cognito-idp.<region>.amazonaws.com/<YOUR_USER_POOL_ID>`"
//! (`smithy_query(query="doc",shape="GetIdInput",member="Logins")`) names the issuer, and
//! what federates one of its users is the token stating who that user IS. One sign-in of
//! such a provider hands back more than one token — "your user's ID token" beside "your
//! user's access token" and the refresh token
//! (`smithy_query(query="shape",shape="AuthenticationResultType")`, the Amazon Cognito user
//! pools model) — and they are not interchangeable: the access token of a session is what
//! its holder calls an API with and names no federated user, so it is no identity token and
//! authorizes nothing here, however live the session behind it is.
//!
//! The token itself says which class it is. A token of this family states its class in the
//! `token_use` claim ([`TOKEN_CLASS_CLAIM`]) — the claim a user pool's minting writes
//! `access` into an access token and `id` into an identity token — so a value stating any
//! class other than the identity one ([`IDENTITY_TOKEN_CLASS`]) is refused for what it is,
//! and no identity is resolved, linked or minted from it. A value stating NO class is left
//! to the readings that judge its form, its issuer, its signature and the pool's trust:
//! which classes a provider's tokens come in, and what it calls them, is that provider's
//! own.
//!
//! WHAT such a refusal says is read off the value as well: a token of another class is a
//! well-formed JWT, and what makes it no identity token is the claim an identity token is
//! REQUIRED to carry that it lacks ([`REQUIRED_IDENTITY_TOKEN_CLAIMS`]) — an access token of
//! this family names its app client in `client_id` and carries no `aud` at all — so the
//! refusal names that claim ([`missing_required_claim_message`]). Only a value lacking none
//! of them carries the sentence for a value that is no OpenID Connect identity token
//! ([`super::INVALID_OPEN_ID_CONNECT_TOKEN_MESSAGE`]), which is what a value no claim set can
//! be read out of is.
//!
//! Read from the presented value through [`::service_common::jwt::read_unsecured`], the
//! claim-set reading that leaves the signature judgement out, as every other reading of a
//! presented token's claims here is — and only ever to REFUSE, so nothing is granted on an
//! unverified signature.

use std::collections::HashMap;

use super::{IdentityPool, LoginProviderRefusal};

/// The claim a token of the Amazon Cognito family states its CLASS in: the `token_use` the
/// user pools service's minting writes `access` into an access token and `id` into an
/// identity token.
const TOKEN_CLASS_CLAIM: &str = "token_use";

/// The one class that IS an identity token: the value `token_use` carries in the identity
/// token of a sign-in, the token a federation of that user is made with.
const IDENTITY_TOKEN_CLASS: &str = "id";

/// The claims an OpenID Connect IDENTITY TOKEN is REQUIRED to carry: the issuer, the subject,
/// the audience, the expiry and the instant of issue, each of which OpenID Connect Core 1.0
/// §2 ("ID Token") states REQUIRED of one — in the order that section lists them, which is the
/// order the refusal names the first one missing in, so a value lacking more than one of them
/// is refused the same way every time.
const REQUIRED_IDENTITY_TOKEN_CLAIMS: [&str; 5] = ["iss", "sub", "aud", "exp", "iat"];

/// How AWS words the refusal of a login whose value is a readable token that is not the
/// identity token its provider issues because it lacks one of the claims such a token has to
/// carry.
///
/// Its one variable part is the CLAIM — read from the value the request presented, which is
/// the caller's own input and the one thing it has to act on — and the rest is fixed text,
/// naming neither the identity pool, nor its providers, nor anything else the token carries:
/// the caller of this refusal holds no credential of this service.
pub fn missing_required_claim_message(claim: &str) -> String {
    format!("Invalid login token. Missing a required claim: {claim}")
}

/// The first claim an identity token is required to carry ([`REQUIRED_IDENTITY_TOKEN_CLAIMS`])
/// that `read` does not carry, and `None` for a claim set carrying every one of them.
///
/// A claim written as JSON `null` carries no value, so it is absent: what a required claim
/// states — who issued the token, whom it is about, whom it was issued for, and the window it
/// is good for — is stated by a value or not at all.
fn missing_identity_token_claim(read: &::service_common::jwt::CompactJws) -> Option<&'static str> {
    REQUIRED_IDENTITY_TOKEN_CLAIMS
        .into_iter()
        .find(|claim| {
            read.claims
                .get(*claim)
                .is_none_or(::serde_json::Value::is_null)
        })
}

impl IdentityPool {
    /// Why one `Logins` entry presents a token of the WRONG CLASS, if so: the entry is keyed
    /// by a provider whose logins are identity tokens, and the value states itself to be a
    /// token of another class — an access or a refresh token of the same sign-in.
    ///
    /// Such a value is a readable JWT, so WHAT it is missing to be an identity token is read
    /// off its own claim set: the refusal names the first claim an identity token is required
    /// to carry that it lacks ([`missing_identity_token_claim`]) — `aud` for an access token
    /// of this family, which names its app client in `client_id` instead — and falls back to
    /// the sentence for a value that is no identity token at all where it lacks none of them.
    pub(super) fn refuse_wrong_token_class(
        &self,
        provider_name: &str,
        token: &str,
    ) -> Option<LoginProviderRefusal> {
        if !self.presents_identity_token(provider_name) {
            return None;
        }
        let class = presented_token_class(token)?;
        if class == IDENTITY_TOKEN_CLASS {
            return None;
        }
        let missing = ::service_common::jwt::read_unsecured(token)
            .ok()
            .and_then(|read| missing_identity_token_claim(&read));
        Some(match missing {
            Some(claim) => LoginProviderRefusal::MissingRequiredClaim(claim),
            None => LoginProviderRefusal::NotAnIdentityToken,
        })
    }

    /// Why the `Logins` map presents a token of the wrong class, if any entry of it does —
    /// the entries decided in provider-name order, the stable order every reading of a
    /// presented map here is made in, so a map that breaks the rule in two places is refused
    /// the same way every time.
    pub(super) fn refuse_wrong_token_classes(
        &self,
        logins: &HashMap<String, String>,
    ) -> Option<LoginProviderRefusal> {
        let mut presented: Vec<(&String, &String)> = logins.iter().collect();
        presented.sort();
        presented
            .into_iter()
            .find_map(|(provider_name, token)| self.refuse_wrong_token_class(provider_name, token))
    }
}

/// The class `token` states, when it is a readable token stating one at all.
fn presented_token_class(token: &str) -> Option<String> {
    ::service_common::jwt::read_unsecured(token)
        .ok()
        .and_then(|read| read.claim_str(TOKEN_CLASS_CLAIM).map(ToString::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compact JWS of `claims`, unsigned-looking but of the compact form the reading takes:
    /// three dot-separated base64url segments, which is what a presented login is.
    fn token(claims: &::serde_json::Value) -> String {
        let segment = |value: &::serde_json::Value| {
            ::service_common::jwt::encode_base64url(
                &::serde_json::to_vec(value).expect("the segment serializes"),
            )
        };
        format!(
            "{}.{}.{}",
            segment(&::serde_json::json!({"alg": "RS256", "kid": "k1"})),
            segment(claims),
            "c2lnbmF0dXJl"
        )
    }

    /// WHICH class a presented value states, over the classes a token of this family carries
    /// and the values that state none.
    #[test]
    fn a_presented_token_states_its_class_in_its_claim_set() {
        // (case, the value presented, the class it states)
        let rows: &[(&str, String, Option<&str>)] = &[
            (
                "an identity token",
                token(&::serde_json::json!({"token_use": "id", "sub": "s"})),
                Some("id"),
            ),
            (
                "an access token",
                token(&::serde_json::json!({"token_use": "access", "sub": "s"})),
                Some("access"),
            ),
            (
                "a refresh token",
                token(&::serde_json::json!({"token_use": "refresh"})),
                Some("refresh"),
            ),
            (
                "a token stating no class",
                token(&::serde_json::json!({"sub": "s"})),
                None,
            ),
            (
                "a class that is not text",
                token(&::serde_json::json!({"token_use": 7})),
                None,
            ),
            ("a value that is no token at all", "opaque".to_string(), None),
        ];

        for (case, presented, expected) in rows {
            let actual = presented_token_class(presented);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// WHICH required claim a presented value is missing, over every claim the catalog holds
    /// ([`REQUIRED_IDENTITY_TOKEN_CLAIMS`], OpenID Connect Core 1.0 §2) — including ones no
    /// recorded access token of this family lacks — a claim set holding every one of them, and
    /// the forms a claim can be written in that state no value.
    #[test]
    fn the_first_required_claim_a_presented_token_lacks_is_the_one_named() {
        /// A claim set carrying every required claim, as an identity token does.
        fn complete() -> ::serde_json::Value {
            ::serde_json::json!({
                "iss": "https://idp.example",
                "sub": "the-user",
                "aud": "the-client",
                "exp": 4_102_444_800u64,
                "iat": 1_767_225_600u64,
                "token_use": "id",
            })
        }

        /// The same claim set with `claim` taken out.
        fn without(claim: &str) -> ::serde_json::Value {
            let mut claims = complete();
            if let Some(members) = claims.as_object_mut() {
                members.remove(claim);
            }
            claims
        }

        // (case, the claim set presented, the claim the reading names as missing)
        let rows: Vec<(String, ::serde_json::Value, Option<&str>)> = REQUIRED_IDENTITY_TOKEN_CLAIMS
            .into_iter()
            .map(|claim| (format!("a token with no {claim}"), without(claim), Some(claim)))
            .chain([
                ("a complete claim set".to_string(), complete(), None),
                (
                    "a required claim written as null".to_string(),
                    ::serde_json::json!({
                        "iss": "https://idp.example",
                        "sub": "the-user",
                        "aud": ::serde_json::Value::Null,
                        "exp": 4_102_444_800u64,
                        "iat": 1_767_225_600u64,
                    }),
                    Some("aud"),
                ),
                (
                    // The claim set an ACCESS token of this family carries: its app client is
                    // named in `client_id`, which is no `aud`.
                    "an access token's claim set".to_string(),
                    ::serde_json::json!({
                        "iss": "https://idp.example",
                        "sub": "the-user",
                        "client_id": "the-client",
                        "exp": 4_102_444_800u64,
                        "iat": 1_767_225_600u64,
                        "token_use": "access",
                    }),
                    Some("aud"),
                ),
                (
                    // Two missing at once: the catalog's order decides which is named, so the
                    // refusal is the same every time.
                    "a token missing more than one".to_string(),
                    ::serde_json::json!({"aud": "the-client", "exp": 4_102_444_800u64}),
                    Some("iss"),
                ),
            ])
            .collect();

        for (case, claims, expected) in rows {
            let read = ::service_common::jwt::read_unsecured(&token(&claims))
                .unwrap_or_else(|defect| panic!("case {case:?}: the fixture reads: {defect:?}"));
            let actual = missing_identity_token_claim(&read);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The sentence the refusal carries names the claim, and nothing else varies.
    #[test]
    fn the_missing_claim_refusal_names_the_claim() {
        for claim in REQUIRED_IDENTITY_TOKEN_CLAIMS {
            let message = missing_required_claim_message(claim);
            assert_eq!(
                message,
                format!("Invalid login token. Missing a required claim: {claim}"),
                "claim {claim:?}: the refusal names it, got {message:?}"
            );
        }
    }
}
