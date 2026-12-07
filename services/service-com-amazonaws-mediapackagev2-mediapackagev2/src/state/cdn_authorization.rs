// SPDX-License-Identifier: CC0-1.0

//! What the CDN authorization an origin endpoint's policy carries DOES: the gate the
//! endpoint's egress plane is held to.
//!
//! One concern, split out of [`super`] so each part of this service's state module groups
//! the rules that belong together: [`super::cdn_auth_rejection`] holds the settings a
//! caller submits to the forms this service could act on, and this module is the acting —
//! the decision an egress request is judged by once an endpoint carries them.
//!
//! # The rule this module implements
//!
//! `CdnAuthConfiguration` is "the settings to enable CDN authorization headers in
//! MediaPackage" (`smithy_query(query="shape", shape="CdnAuthConfiguration")`), whose
//! `CdnIdentifierSecretArns` name "the secret in Secrets Manager that your CDN uses for
//! authorization to access the endpoint" — so the settings are an ACCESS GATE over the
//! endpoint's published URLs, not a label on them. MediaPackage's CDN authorization (AWS
//! Elemental MediaPackage User Guide, "Using CDN authorization") has the content delivery
//! network add the authorization header [`CDN_IDENTIFIER_HEADER`] to every request it makes
//! for the endpoint, carrying the authorization code the named secret stores under the
//! field [`CDN_IDENTIFIER_SECRET_FIELD`]; MediaPackage serves the request only when the
//! value presented is one of those codes, so a request that presents none, or presents one
//! no named secret holds, gets the endpoint's access-denied answer. The list carries more
//! than one secret for exactly that reason — a rotation names the outgoing and the incoming
//! code together, and either authorizes while both are named.
//!
//! Whether a secret exists, is still live, and holds that code is SECRETS MANAGER's fact
//! about its own resource, so it is asked of that service's OWN store accessor
//! ([`::service_com_amazonaws_secretsmanager_secretsmanager::state::Secret::states_field_value`],
//! which answers the comparison and never the value) rather than of a copy kept here: no
//! secret material is stored in, logged by, or reported from this service.
//!
//! Nothing is authorized on evidence that is not there. A code this service cannot match
//! against a secret it can read does not authorize the request: a secret this account no
//! longer holds, one scheduled for deletion ("if a secret is scheduled for deletion, then
//! its details, including the encrypted secret value, is not accessible"), one whose value
//! is sealed under a customer managed key that only a KMS call opens, and a Secrets Manager
//! store this emulator cannot read at all each leave the presented code unverified — and an
//! unverified code is not one the CDN was given. That is also the answer the model states
//! for a read of those secrets that does not come back: `AccessDeniedException` is "if
//! you're using CDN authorization, you will receive this exception if MediaPackage receives
//! a throttling error from Secrets Manager".
//!
//! LOCK ORDER: the gate takes the Secrets Manager store's lock, so it is called with NO
//! guard of this service's store held — the contract every other reader of another
//! service's store in this tree keeps.

use super::*;

/// The header a content delivery network presents an endpoint's authorization code in.
///
/// MediaPackage's CDN authorization has the CDN add this header to the requests it makes
/// for the endpoint (AWS Elemental MediaPackage User Guide, "Using CDN authorization"); it
/// is the only thing a fetch of a published URL carries that the endpoint's CDN
/// authorization can be judged on, since such a fetch presents no identity.
pub const CDN_IDENTIFIER_HEADER: &str = "X-MediaPackage-CDNIdentifier";

/// The field of the named secret that holds the authorization code.
///
/// A CDN authorization secret is written as a key/value document whose key is this name and
/// whose value is the code the CDN presents (AWS Elemental MediaPackage User Guide, "Using
/// CDN authorization"): the secret holds the code the header is compared with, so a secret
/// stating no such field holds no code this gate can match.
pub const CDN_IDENTIFIER_SECRET_FIELD: &str = "MediaPackageCDNIdentifier";

/// Whether `configuration` WITHHOLDS the egress request that presented `presented` as its
/// CDN identifier (`None` for a request carrying no such header).
///
/// `true` refuses the fetch, which is the endpoint's access-denied answer: the presented
/// code is absent, or no secret the settings name holds it (see the module docs). `false`
/// is a request the CDN was given a code for, which the endpoint's resource policy then
/// decides as it decides every other fetch.
///
/// Call it with NO guard of this service's store held (see the module docs).
pub fn cdn_authorization_withholds<Eng: Send + Sync + 'static>(
    engine: &Eng,
    configuration: &CdnAuthConfiguration,
    presented: Option<&str>,
) -> bool {
    let Some(presented) = presented.filter(|code| !code.is_empty()) else {
        return true;
    };
    !configuration
        .cdn_identifier_secret_arns
        .iter()
        .any(|secret_arn| secret_holds_identifier(engine, secret_arn, presented))
}

/// Whether the secret `secret_arn` names holds `presented` as its authorization code.
///
/// The secret is looked up in the Region its own ARN names, because that is the namespace a
/// secret is identified in: the same name in another Region is another secret. `false` for
/// every secret whose code this service cannot read and compare (see the module docs).
fn secret_holds_identifier<Eng: Send + Sync + 'static>(
    engine: &Eng,
    secret_arn: &str,
    presented: &str,
) -> bool {
    let Some(region) = ::service_common::arn::parse(secret_arn).map(|arn| arn.region.to_string())
    else {
        return false;
    };
    let Some(state) =
        ::service_com_amazonaws_secretsmanager_secretsmanager::state::service_state(engine)
    else {
        return false;
    };
    let store = state.lock();
    let Some(view) = store.view(&region, secret_arn) else {
        return false;
    };
    if view.secret.scheduled_for_deletion() {
        return false;
    }
    view.content
        .states_field_value(CDN_IDENTIFIER_SECRET_FIELD, presented)
        .unwrap_or(false)
}
