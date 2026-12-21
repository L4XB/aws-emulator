// SPDX-License-Identifier: CC0-1.0

//! The identity an OIDC ID TOKEN presents at a cluster whose control plane associated
//! the identity provider that issued it.
//!
//! `AssociateIdentityProviderConfig` is what makes a cluster trust an OpenID Connect
//! provider: "if you want to authenticate identities using an identity provider, you can
//! create an identity provider configuration and associate it to your cluster. After
//! configuring authentication to your cluster you can create Kubernetes Role and
//! ClusterRole objects, assign permissions to them, and then bind them to the identities
//! using Kubernetes RoleBinding and ClusterRoleBinding objects." So an ID token of that
//! provider is a credential this API server authenticates, beside the `k8s-aws-v1.` token
//! an IAM principal presents ([`super::kubernetes_authentication`]) and the service
//! account token the cluster issues itself
//! ([`super::kubernetes_service_account_tokens`]) — and what the identity it names may
//! then do is decided by the cluster's own RBAC objects over that username and those
//! groups ([`super::kubernetes_rbac`]), never by the association itself, which grants
//! nothing.
//!
//! # Which token names an identity here
//!
//! The configuration states who it trusts, and every part of it is read:
//!
//! * `issuerUrl` "should correspond to the `iss` claim in the provider's OIDC ID tokens",
//!   so a token is placed against the configuration whose issuer its own `iss` names, and
//!   one naming an issuer no configuration of this cluster carries names nobody;
//! * `clientId` "is also known as audience", so the token has to be issued FOR that
//!   client — a token issued for another audience authenticates at that audience's
//!   consumer and not here;
//! * `requiredClaims`: "if set, each claim is verified to be present in the token with a
//!   matching value", so a token missing one of them, or carrying another value for it,
//!   names nobody either;
//! * a token outside its own validity window authenticates nobody, the way every other
//!   presented token of this data plane is held to its window.
//!
//! A configuration is only in force once the association it was made by has completed:
//! one still `CREATING` is a provider this cluster does not trust yet, and one `DELETING`
//! is one it no longer trusts.
//!
//! The SIGNATURE is what makes such a value a credential rather than a claim set the
//! caller wrote, so it is CHECKED: the key set the issuer publishes is read at the address
//! the issuer itself announces it at ([`::service_common::openid_discovery::jwks_uri`]) and
//! the token is verified against it ([`::service_common::jwt::verify`], which reads `alg`
//! and `kid`, finds THAT key and checks the signature over the token's own bytes). The
//! fetch goes over this emulator's own in-process seam — no socket is opened and no name
//! resolved — so the issuers whose tokens authenticate here are the ones this emulator
//! itself serves (an Amazon Cognito user pool publishes its pool's key set, and so does
//! every other issuer of this tree). An issuer that publishes no key set this process can
//! read, and a token whose signature is not that issuer's, authenticate NOBODY: a claim set
//! alone is not a credential.
//!
//! So an issuer the control plane never associated, one whose association has not
//! completed, a signature the issuer did not produce, an audience the configuration does
//! not name, a window that has passed and a claim that does not match are each answered
//! `401 Unauthorized`. Authenticating grants nothing by itself either: what the identity
//! may do is decided by the cluster's own RBAC objects over the username and groups the
//! configuration's claims name.
//!
//! # The identity it names
//!
//! The username is the claim the configuration names, "the default is `sub`", prefixed as
//! the configuration says: `usernamePrefix` where it states one, the value `-` disabling
//! all prefixing, and otherwise "if you do not provide this field, and `username` is a
//! value other than `email`, the prefix defaults to `issuerurl#`" — which is what keeps
//! an OIDC username from clashing with the names the cluster's other authenticators
//! produce. The groups are the ones the `groupsClaim` carries, each prefixed by
//! `groupsPrefix` where the configuration states one ("for example, the value `oidc:`
//! will create group names like `oidc:engineering`"), beside `system:authenticated`,
//! which every authenticated request carries.

use ::std::time::SystemTime;

use super::kubernetes_rbac::SubjectIdentity;
use super::{ClusterRecord, IdentityProviderConfigRecord, CONFIG_STATUS_ACTIVE};

/// The claim an OIDC configuration that names none takes its username from: "the JSON Web
/// Token (JWT) claim to use as the username. The default is `sub`"
/// (`OidcIdentityProviderConfigRequest$usernameClaim`).
const DEFAULT_USERNAME_CLAIM: &str = "sub";

/// The username claim that is NOT prefixed with the issuer URL by default: "if you do not
/// provide this field, and `username` is a value other than `email`, the prefix defaults
/// to `issuerurl#`" (`OidcIdentityProviderConfigRequest$usernamePrefix`).
const EMAIL_USERNAME_CLAIM: &str = "email";

/// The `usernamePrefix` that disables prefixing altogether: "you can use the value `-` to
/// disable all prefixing" (`OidcIdentityProviderConfigRequest$usernamePrefix`).
const NO_PREFIX: &str = "-";

/// What separates the issuer URL from the username claim in the prefix a configuration
/// that states none defaults to (`issuerurl#`).
const ISSUER_PREFIX_SEPARATOR: &str = "#";

/// How many groups ONE token's groups claim names an identity by.
///
/// EMULATOR ceiling, under the rule every bound of this data plane follows: the claim is a
/// caller's own and the groups are held as a set for one request, so how many of them one
/// token can put in that set is bounded here. It is the number of subjects one RBAC
/// binding may carry ([`super::kubernetes_rbac::MAX_SUBJECTS_PER_BINDING`]), since a group
/// past the ones any binding of this cluster names decides nothing.
pub const MAX_TOKEN_GROUPS: usize = super::kubernetes_rbac::MAX_SUBJECTS_PER_BINDING;

/// The algorithms a token of an identity provider may name: the ones a signature of a
/// compact JWS is verifiable under ([`::service_common::jwt::VERIFIABLE_SIGNATURE_ALGORITHMS`]).
///
/// A provider signs its ID tokens with one of them, so a value naming anything else is no
/// ID token of a provider this cluster trusts — and no signature of it could be checked
/// either, which is what [`::service_common::jwt::verify`] answers for such a value.
const SIGNED_ALGORITHMS: &[&str] = ::service_common::jwt::VERIFIABLE_SIGNATURE_ALGORITHMS;

/// How many bytes of the key set an issuer publishes are read.
///
/// EMULATOR ceiling, under the rule every bound of this data plane follows: the document is
/// another service's answer, so what one read of it can make this process hold is stated
/// here. It is far above the handful of keys a pool of this emulator publishes.
const MAX_KEY_SET_BYTES: usize = 64 * 1024;

/// The ISSUER URL of the configuration this cluster trusts for the presented value `token`,
/// and `None` when it trusts none for it — a value that is no signed token of a shape an
/// identity provider issues, and one naming an issuer no ACTIVE configuration of this
/// cluster carries.
///
/// It is the reading that says whether the key set below is worth asking for at all, and it
/// is taken under this service's store; the ASKING is done with no store held.
#[must_use]
pub fn trusted_issuer(cluster: &ClusterRecord, token: &str) -> Option<String> {
    let read = ::service_common::jwt::read(token).ok()?;
    if !SIGNED_ALGORITHMS.contains(&read.algorithm.as_str()) {
        return None;
    }
    let claimed = read.claim_str(::service_common::jwt::ISSUER_CLAIM)?.trim();
    cluster
        .identity_provider_configs
        .values()
        .filter(|config| config.status == CONFIG_STATUS_ACTIVE)
        .find(|config| config.issuer_url.trim() == claimed)
        .map(|config| config.issuer_url.trim().to_string())
}

/// The KEY SET `issuer` publishes, as this emulator reads it: the document the issuer's own
/// DISCOVERY document announces it at, both fetched over this emulator's own in-process
/// transport — which routes each to the emulated service that serves that address.
///
/// Two reads, the ones every verifier of such a token makes: `<issuer>/.well-known/
/// openid-configuration` for where the keys are published, and then the `jwks_uri` it
/// announces. The address is the ISSUER's own rather than a convention assumed here, since
/// issuers of this tree publish their keys at different paths under their issuer URL.
///
/// NOTHING HERE LEAVES THIS PROCESS: no socket is opened and no name resolved, whichever
/// host the issuer URL names ([`EmbeddedEmulator::http_connector`], the seam every
/// cross-service call of this crate goes over). So the issuers whose tokens can be verified
/// are the ones this emulator itself serves; `None` for every other issuer — a document
/// nothing answered for, an answer that is not the document, and one past
/// [`MAX_KEY_SET_BYTES`].
///
/// Call it with no store of this service held: it reaches another service.
pub async fn published_key_set(
    issuer: &str,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) -> Option<::serde_json::Value> {
    let configuration = format!(
        "{}/{}",
        issuer.trim_end_matches('/'),
        ::service_common::openid_discovery::OPENID_CONFIGURATION_DOCUMENT_PATH
    );
    let announced = fetched_document(&configuration, callback).await?;
    let key_set_uri = announced
        .get(KEY_SET_URI_MEMBER)
        .and_then(::serde_json::Value::as_str)?;
    fetched_document(key_set_uri, callback).await
}

/// The member an OpenID Connect discovery document announces its key set's address under:
/// "`jwks_uri`: URL of the OP's JSON Web Key Set document", which is what a verifier of a
/// token that issuer signed reads the keys from.
const KEY_SET_URI_MEMBER: &str = "jwks_uri";

/// The JSON document `uri` answers with, read over this emulator's own in-process transport
/// (see [`published_key_set`]) — `None` when nothing in this process serves it, when the
/// answer is not a success, when it is the front door's own refusal of a call that reached
/// no service, and when it is past [`MAX_KEY_SET_BYTES`] or is not JSON.
async fn fetched_document(
    uri: &str,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) -> Option<::serde_json::Value> {
    let request = ::http::Request::get(uri)
        .body(::aws_smithy_types::body::SdkBody::empty())
        .ok()?;
    let request = ::aws_smithy_runtime_api::http::Request::try_from(request).ok()?;
    let answered = {
        use ::aws_smithy_runtime_api::client::http::HttpConnector as _;
        callback.http_connector().call(request).await.ok()?
    };
    if !answered.status().is_success() {
        return None;
    }
    let body = answered.body().bytes()?;
    if body.len() > MAX_KEY_SET_BYTES
        || ::service_common::in_process_refusal::is_transport_refusal(body)
    {
        return None;
    }
    ::serde_json::from_slice(body).ok()
}

/// Whether `token` is one the issuer that published `key_set` SIGNED: the check RFC 7515
/// §5.2 defines, made by the one verifier of this workspace
/// ([`::service_common::jwt::verify`]) — the key the token's own header names, out of the
/// set its issuer published, over the token's own bytes.
#[must_use]
pub fn signed_by_the_issuer(token: &str, key_set: &::serde_json::Value) -> bool {
    ::service_common::jwt::verify(token, key_set).is_ok()
}

/// The identity the OIDC providers `cluster` trusts give the bearer token `token` at
/// `now`, and `None` for a value none of them names an identity by.
///
/// Call it only for a token whose SIGNATURE the issuer's own key set verified
/// ([`signed_by_the_issuer`]): what is left to read here is what the verified claims say,
/// and a claim set nothing signed names nobody.
///
/// Reading only: a presented token is not spent, and nothing of the cluster is written
/// here. Call it with this service's store held, exactly as the cluster's other
/// authenticator is called ([`super::kubernetes_authentication::authenticate`]).
#[must_use]
pub fn oidc_identity(
    cluster: &ClusterRecord,
    token: &str,
    now: SystemTime,
) -> Option<SubjectIdentity> {
    let read = ::service_common::jwt::read(token).ok()?;
    if !SIGNED_ALGORITHMS.contains(&read.algorithm.as_str()) {
        return None;
    }
    let claimed_issuer = read.claim_str(::service_common::jwt::ISSUER_CLAIM)?;
    // The configuration whose own issuer the token names: a provider this cluster was
    // never associated with trusts nothing here, and one whose association has not
    // completed is not in force yet.
    let config = cluster
        .identity_provider_configs
        .values()
        .filter(|config| config.status == CONFIG_STATUS_ACTIVE)
        .find(|config| config.issuer_url.trim() == claimed_issuer.trim())?;
    // "This is also known as audience": the token has to be issued FOR the client the
    // configuration names.
    if !read
        .audiences()
        .iter()
        .any(|audience| *audience == config.client_id)
    {
        return None;
    }
    // A token presented outside the window it states authenticates nobody. A token that
    // states no expiry at all is one no consumer can tell from an eternal credential, so
    // it is refused with the rest ([`::service_common::jwt::CompactJws::outside_window`]
    // reports that as a defect of its own).
    if read.outside_window(now).is_some() {
        return None;
    }
    // "If set, each claim is verified to be present in the token with a matching value."
    for (claim, required) in &config.required_claims {
        if read.claim_str(claim) != Some(required.as_str()) {
            return None;
        }
    }
    let username = token_username(config, &read)?;
    Some(SubjectIdentity {
        username,
        groups: SubjectIdentity::authenticated_groups(&token_groups(config, &read)),
        // An OIDC identity is the provider's: no IAM principal spoke for the request and
        // no access entry was consulted, so there is no access policy to carry and no
        // principal to name — what it may do is the cluster's own RBAC objects' decision.
        ..SubjectIdentity::default()
    })
}

/// The username `read` names under `config`: the claim the configuration takes the
/// username from, with the prefix that configuration states, and `None` for a token
/// carrying no such claim — which names no identity at all.
#[must_use]
fn token_username(
    config: &IdentityProviderConfigRecord,
    read: &::service_common::jwt::CompactJws,
) -> Option<String> {
    let claim = config
        .username_claim
        .as_deref()
        .map(str::trim)
        .filter(|claim| !claim.is_empty())
        .unwrap_or(DEFAULT_USERNAME_CLAIM);
    let value = read.claim_str(claim).map(str::trim).filter(|value| !value.is_empty())?;
    Some(format!("{}{value}", username_prefix(config, claim)))
}

/// The prefix a username read from `claim` carries under `config`.
#[must_use]
fn username_prefix(config: &IdentityProviderConfigRecord, claim: &str) -> String {
    match config.username_prefix.as_deref() {
        // "You can use the value `-` to disable all prefixing."
        Some(NO_PREFIX) => String::new(),
        Some(prefix) if !prefix.is_empty() => prefix.to_string(),
        // "If you do not provide this field, and `username` is a value other than
        // `email`, the prefix defaults to `issuerurl#`."
        _ if claim == EMAIL_USERNAME_CLAIM => String::new(),
        _ => format!("{}{ISSUER_PREFIX_SEPARATOR}", config.issuer_url.trim()),
    }
}

/// The groups `read` names under `config`: the values of the claim the configuration takes
/// groups from, each with the prefix it states, and none at all for a configuration that
/// names no groups claim or a token that carries none.
///
/// The claim is "the JWT claim that the provider uses to return your groups", which an
/// issuer writes either as one name or as a list of them, so both forms are read — at most
/// [`MAX_TOKEN_GROUPS`] of them.
#[must_use]
fn token_groups(
    config: &IdentityProviderConfigRecord,
    read: &::service_common::jwt::CompactJws,
) -> Vec<String> {
    let Some(claim) = config
        .groups_claim
        .as_deref()
        .map(str::trim)
        .filter(|claim| !claim.is_empty())
    else {
        return Vec::new();
    };
    let prefix = config
        .groups_prefix
        .as_deref()
        .filter(|prefix| *prefix != NO_PREFIX)
        .unwrap_or_default();
    let named: Vec<&str> = match read.claims.get(claim) {
        Some(::serde_json::Value::String(single)) => vec![single.as_str()],
        Some(::serde_json::Value::Array(entries)) => entries
            .iter()
            .filter_map(::serde_json::Value::as_str)
            .collect(),
        _ => Vec::new(),
    };
    named
        .into_iter()
        .map(str::trim)
        .filter(|group| !group.is_empty())
        .take(MAX_TOKEN_GROUPS)
        .map(|group| format!("{prefix}{group}"))
        .collect()
}
