// SPDX-License-Identifier: CC0-1.0

//! The ONE identity provider configuration an app signs its users in with: what
//! `PutIdentityProviderConfig` stores, what `GetIdentityProviderConfig` reports, and where
//! the OpenID Connect endpoints a request leaves out come from.
//!
//! The configuration is addressed by the APP alone
//! (`smithy_query query="operation" operation="PutIdentityProviderConfig"` ->
//! `PUT /apps/{AppName}/identity-provider-config`), so an app holds at most one and the
//! write is a REPLACEMENT of whatever it held.
//!
//! ## Endpoints a request does not state
//!
//! `OidcConfig` makes only `IssuerUrl`, `ClientId` and `ClientSecret` required, while
//! `AuthorizationEndpoint` and `TokenEndpoint` are optional — and the read's
//! `OidcConfigOutput` reports both (`smithy_query shape=OidcConfig,OidcConfigOutput`). An
//! endpoint the request leaves out is therefore the PROVIDER's to state, and a provider
//! states its endpoints in the OpenID Connect discovery document published under its issuer
//! (RFC 8414 §3): the configured issuer is read for them, and the stored configuration
//! carries what that document announced, so the authorization and token endpoints a client
//! is handed are the ones the issuer itself publishes.
//!
//! Those values NAME THE PROVIDER: a read of this configuration tells its caller which party
//! an app signs its users in through, and a provider announces ONE authorization endpoint and
//! ONE token endpoint. What this service stores is therefore byte for byte what a client
//! reading that provider's own discovery document is handed, so a caller that bootstraps from
//! discovery and a caller that reads this configuration drive the same authorization server.
//!
//! An issuer that publishes no such document to this emulator announces no endpoints, so a
//! request that leaves one out and names such an issuer cannot be completed and is refused
//! ([`issuer_not_discoverable_message`]) rather than stored with an endpoint nothing
//! answers. A request that states both endpoints itself needs no document and is stored as
//! it stands.
//!
//! ## Where a reported endpoint LEADS
//!
//! Both endpoints are locators a CLIENT DRIVES: it sends a browser to the authorization
//! endpoint and exchanges the code at the token endpoint. A locator this service hands a
//! caller to follow later has to lead back to the emulator that caller reached — a host
//! outside this process resolves nowhere near it, or at genuine infrastructure, so a client
//! that followed one would leave the emulated environment carrying the credentials it holds.
//! So the endpoints a READ reports are rooted at the address this emulator announces
//! ([`announced_endpoint_base`]), with the provider's own path, query and fragment kept —
//! EVERY one of them, whatever host it was configured with, because the address this process
//! answers on is not a property of the configuration ([`reported_endpoint`]).
//!
//! What is STORED is the configuration as it was RESOLVED, the caller's own endpoints
//! included; where the locator LEADS is read off the request being answered, because the
//! address this process answers on is a property of the deployment rather than of the write
//! that configured the provider.
//!
//! LOCK ORDER: resolving an issuer takes the publishing service's store lock under this
//! service's own guard, the order [`super::access_log_delivery`] states for every store
//! this service reaches.

use std::time::{Duration, SystemTime};

use crate::ops::types::{
    IamIdentityCenterConfig, IdentityProviderConfig, OidcConfig, OidcConfigOutput,
};

/// `IdentityProviderStatus`'s value for a configuration that is in force
/// (`smithy_query shape=IdentityProviderStatus`, whose values are `ACTIVE`, `UPDATING` and
/// `ROLLED_BACK`).
pub const IDENTITY_PROVIDER_STATUS_ACTIVE: &str = "ACTIVE";

/// The member of an OpenID Connect discovery document naming the provider's authorization
/// endpoint (RFC 8414 §2, "authorization_endpoint"), which is the one a relying party sends
/// a browser to.
const AUTHORIZATION_ENDPOINT_MEMBER: &str = "authorization_endpoint";

/// The member of that document naming the provider's token endpoint (RFC 8414 §2,
/// "token_endpoint"), which is the one a relying party exchanges a code at.
const TOKEN_ENDPOINT_MEMBER: &str = "token_endpoint";

/// The path, relative to the issuer, an OpenID Connect provider publishes its discovery
/// document at: the well-known URI OpenID Connect Discovery reserves for it (RFC 8414 §3,
/// `/.well-known/openid-configuration`). The refusal for an issuer that serves no document
/// names this path, because it is the address the issuer has to answer at.
const DISCOVERY_DOCUMENT_PATH: &str = ".well-known/openid-configuration";

/// How long an issuer has to answer the read of its discovery document before this service
/// treats the issuer as serving none. Stated in the refusal for an unresolvable issuer, so a
/// caller is told the bound its issuer has to meet rather than a bound it has to guess.
const ISSUER_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);

/// Which token of the provider's an app reads its user's identity out of when the request
/// states no `TokenType`: the ID token, the one OpenID Connect defines for exactly that
/// (`AccessControlTokenType`'s values are `ID` and `ACCESS`,
/// `smithy_query shape=AccessControlTokenType`).
///
/// Recorded behavior: no member of the request has to state a token type, and a
/// configuration written without one reads back carrying this value.
pub const DEFAULT_ACCESS_CONTROL_TOKEN_TYPE: &str = "ID";

/// The authorization-code flow an app drives when the request states no `GrantType`: the
/// code flow with PKCE (`AccessControlGrantType`'s values are `CODE` and `CODE_WITH_PKCE`,
/// `smithy_query shape=AccessControlGrantType`), the one a public client is required to use.
///
/// Recorded behavior, as [`DEFAULT_ACCESS_CONTROL_TOKEN_TYPE`].
pub const DEFAULT_ACCESS_CONTROL_GRANT_TYPE: &str = "CODE_WITH_PKCE";

/// How an app asks for refresh tokens when the request states no `RefreshTokenStrategy`: it
/// does not ask for the `offline_access` scope (`RefreshTokenStrategy`'s values are
/// `OFFLINE_ACCESS_SCOPE` and `NO_SCOPE`, `smithy_query shape=RefreshTokenStrategy`).
///
/// Recorded behavior, as [`DEFAULT_ACCESS_CONTROL_TOKEN_TYPE`].
pub const DEFAULT_REFRESH_TOKEN_STRATEGY: &str = "NO_SCOPE";

/// One app's identity provider configuration, as the operations that read it report it.
#[derive(Debug, Clone)]
pub struct IdentityProvider {
    /// The name the configuration was written under, which a read reports.
    pub identity_provider_name: String,
    /// The provider this app signs its users in with.
    pub config: StoredIdentityProviderConfig,
    /// The `ClientToken` of the write that last stored this configuration, when that write
    /// carried one: a repeat of the same token is a RETRY of that one request, not a
    /// second request, so it leaves the configuration exactly as it is.
    pub client_token: Option<String>,
    /// When the app's identity provider configuration was first set. A later write
    /// replaces the configuration, which is an update of this one resource rather than a
    /// new one, so it keeps this instant.
    pub created_at: SystemTime,
    /// When the configuration was last written.
    pub updated_at: SystemTime,
}

impl IdentityProvider {
    /// The status a read reports: `ACTIVE`, the value `IdentityProviderStatus` carries for a
    /// configuration that is in force.
    ///
    /// A write APPLIES the configuration it states before it answers — the next read of the
    /// app serves it, and the app signs its users in through it from then on — so a
    /// configuration this service holds is one in force. The other two values of the enum
    /// describe states nothing here produces: `UPDATING` a rollout that has not finished, and
    /// `ROLLED_BACK` a configuration that was withdrawn again.
    pub fn reported_status(&self) -> String {
        IDENTITY_PROVIDER_STATUS_ACTIVE.to_string()
    }

    /// The configuration as a read reports it: the stored provider projected onto the
    /// union the read answers, which carries no client secret.
    ///
    /// `announced_base` is the address this emulator announces an endpoint of its own at
    /// ([`announced_endpoint_base`]), which every locator the OpenID Connect arm reports is
    /// rooted at ([`reported_endpoint`]).
    pub fn reported_config(&self, announced_base: Option<&str>) -> IdentityProviderConfig {
        match &self.config {
            StoredIdentityProviderConfig::Oidc(oidc) => {
                IdentityProviderConfig::Oidc(oidc.reported(announced_base))
            }
            StoredIdentityProviderConfig::IamIdentityCenter(config) => {
                IdentityProviderConfig::IamIdentityCenter(config.clone())
            }
        }
    }
}

/// The provider an app's identity provider configuration names: the two arms of
/// `IdentityProviderConfigRequest`, reduced to what this service persists.
#[derive(Debug, Clone)]
pub enum StoredIdentityProviderConfig {
    /// An OpenID Connect provider, with every endpoint already resolved
    /// ([`StoredOidcConfig`]). Behind a box: it is much the larger of the two arms, and
    /// every app holds this configuration inline.
    Oidc(Box<StoredOidcConfig>),
    /// An IAM Identity Center instance, stored exactly as the request stated it: both its
    /// members are opaque identifiers this service reports back.
    IamIdentityCenter(IamIdentityCenterConfig),
}

/// An OpenID Connect provider as this service stores it.
///
/// The endpoints are RESOLVED values rather than the request's: an endpoint the request
/// stated, else the one the issuer's discovery document announced
/// ([`discovered_oidc_endpoints`]). The token type, grant type and refresh-token strategy
/// are resolved the same way, to the value the request stated or this service's own default
/// for it ([`DEFAULT_ACCESS_CONTROL_TOKEN_TYPE`] and its siblings), so every setting a read
/// reports is one the provider is actually driven under. The client secret is stored
/// because the service authenticates at the token endpoint with it, and it is reported by
/// nothing: `OidcConfigOutput` carries no member for it, and `OidcConfig$ClientSecret` is
/// `@sensitive` (`smithy_query shape=OidcConfig`) — which is also why this record's `Debug`
/// is written out below rather than derived.
#[derive(Clone)]
pub struct StoredOidcConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub token_type: String,
    pub token_validations: Option<Vec<String>>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub grant_type: String,
    pub refresh_token_strategy: String,
    pub authorize_request_params: Option<std::collections::HashMap<String, String>>,
    pub token_request_params: Option<std::collections::HashMap<String, String>>,
}

impl StoredOidcConfig {
    /// What stands in for the client secret wherever this record is formatted: the secret
    /// is the one value here nothing may reproduce, so a formatted record carries this in
    /// its place and no path that formats stored state can put it anywhere.
    const WITHHELD_CLIENT_SECRET: &'static str = "<withheld>";

    /// This provider as a read reports it, with every locator it carries rooted at an
    /// address this emulator answers on ([`reported_endpoint`]).
    fn reported(&self, announced_base: Option<&str>) -> OidcConfigOutput {
        OidcConfigOutput {
            issuer_url: Some(self.issuer_url.clone()),
            client_id: Some(self.client_id.clone()),
            token_type: Some(self.token_type.clone()),
            token_validations: self.token_validations.clone(),
            authorization_endpoint: Some(reported_endpoint(
                &self.authorization_endpoint,
                announced_base,
            )),
            token_endpoint: Some(reported_endpoint(&self.token_endpoint, announced_base)),
            grant_type: Some(self.grant_type.clone()),
            refresh_token_strategy: Some(self.refresh_token_strategy.clone()),
            authorize_request_params: self.authorize_request_params.clone(),
            token_request_params: self.token_request_params.clone(),
        }
    }
}

/// How this record is FORMATTED: every stored value except the client secret, which is
/// withheld ([`StoredOidcConfig::WITHHELD_CLIENT_SECRET`]) — the state struct holding this
/// one derives `Debug`, so a formatted app would otherwise carry the secret.
impl ::std::fmt::Debug for StoredOidcConfig {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("StoredOidcConfig")
            .field("issuer_url", &self.issuer_url)
            .field("client_id", &self.client_id)
            .field("client_secret", &Self::WITHHELD_CLIENT_SECRET)
            .field("token_type", &self.token_type)
            .field("token_validations", &self.token_validations)
            .field("authorization_endpoint", &self.authorization_endpoint)
            .field("token_endpoint", &self.token_endpoint)
            .field("grant_type", &self.grant_type)
            .field("refresh_token_strategy", &self.refresh_token_strategy)
            .field("authorize_request_params", &self.authorize_request_params)
            .field("token_request_params", &self.token_request_params)
            .finish()
    }
}

/// The OpenID Connect endpoints a provider is driven at, once every one of them is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OidcEndpoints {
    /// Where a relying party sends a browser to authorize.
    pub authorization_endpoint: String,
    /// Where it exchanges the authorization code for tokens.
    pub token_endpoint: String,
}

/// The base URL — `scheme://host[:port]`, no path — this emulator ANNOUNCES an address of its
/// own at, for the request `parts` on a process served at `served_base`
/// ([`::smithy_server_runtime::OperationContext::endpoint`]).
///
/// The whole of the workspace's shared reading of that question
/// ([`::service_common::data_plane_addressing::announced_bound_emulator_authority`]), so this
/// service writes no rule of its own about where it is reached: everything a forwarding front
/// end states about the address the client dialled it at, then the endpoint the request states
/// about itself where this process answers on that host, then the address this process is
/// served at. The narrower reading is the one this takes because the locator is composed out
/// of a configuration that OUTLIVES the request that wrote it: a host a caller merely claimed
/// would otherwise decide where a later reader of that configuration is sent.
///
/// `None` for an emulator served on no port at all
/// ([`::service_common::data_plane_addressing::served_endpoint_authority`], whose reading of
/// that deployment this follows): there is then no address of this process to root a locator
/// at, and the endpoint as resolved stands instead.
#[must_use]
pub fn announced_endpoint_base(
    parts: &::http::request::Parts,
    served_base: &str,
) -> Option<String> {
    use ::service_common::data_plane_addressing as addressing;

    addressing::served_endpoint_authority(served_base)?;
    Some(format!(
        "{}://{}",
        addressing::ANNOUNCED_SCHEME,
        addressing::announced_bound_emulator_authority(parts, served_base)
    ))
}

/// `endpoint` as a read REPORTS it, for an emulator announcing addresses of its own at
/// `announced_base`: the endpoint's own path, query and fragment rooted at that base, so the
/// locator leads back to the emulator its reader is talking to while the provider's own path
/// — the `/oauth2/authorize` and `/oauth2/token` of an authorization server, or whatever path
/// the configured provider states — is kept character for character.
///
/// EVERY locator is rooted there, whatever host it was configured with, and a locator already
/// rooted at that very address is unchanged by it: the address this process answers on is not
/// a property of the configuration, so a value is not left standing on the strength of its own
/// host reading like an address of somebody's. A value NAMES an authority when it carries one
/// after its scheme or after the scheme-relative marker alone (`//host/path`, which a client
/// resolves against the scheme it is already using), and both are rooted here. A value that
/// names no authority at all has none to replace, and one on an emulator that answers at no
/// address of its own has nothing to be rooted at, so both stand as they are.
///
/// The `IssuerUrl` beside them is not rooted here: it is the provider's IDENTITY — the value a
/// token of that provider carries as its `iss` and the key this configuration's endpoints were
/// resolved under — rather than a locator this read hands a client to drive.
fn reported_endpoint(endpoint: &str, announced_base: Option<&str>) -> String {
    let Some(base) = announced_base else {
        return endpoint.to_string();
    };
    let rest = match endpoint.split_once("://") {
        Some((_scheme, rest)) => rest,
        None => match endpoint.strip_prefix("//") {
            Some(rest) => rest,
            None => return endpoint.to_string(),
        },
    };
    let target = match rest.find(['/', '?', '#']) {
        Some(index) => &rest[index..],
        None => "",
    };
    format!("{}{target}", base.trim_end_matches('/'))
}

/// `request` as this service stores it, with `endpoints` as its resolved endpoints.
pub fn stored_oidc_config(request: &OidcConfig, endpoints: OidcEndpoints) -> Box<StoredOidcConfig> {
    Box::new(StoredOidcConfig {
        issuer_url: request.issuer_url.clone(),
        client_id: request.client_id.clone(),
        client_secret: request.client_secret.clone(),
        token_type: request
            .token_type
            .clone()
            .unwrap_or_else(|| DEFAULT_ACCESS_CONTROL_TOKEN_TYPE.to_string()),
        token_validations: request.token_validations.clone(),
        authorization_endpoint: endpoints.authorization_endpoint,
        token_endpoint: endpoints.token_endpoint,
        grant_type: request
            .grant_type
            .clone()
            .unwrap_or_else(|| DEFAULT_ACCESS_CONTROL_GRANT_TYPE.to_string()),
        refresh_token_strategy: request
            .refresh_token_strategy
            .clone()
            .unwrap_or_else(|| DEFAULT_REFRESH_TOKEN_STRATEGY.to_string()),
        authorize_request_params: request.authorize_request_params.clone(),
        token_request_params: request.token_request_params.clone(),
    })
}

/// The endpoints `request` resolves to, or `None` when one it leaves out cannot be
/// resolved.
///
/// An endpoint the request STATES is the one stored — the provider's own document is not
/// consulted for a value the caller supplied. For an endpoint the request leaves out, the
/// OpenID Connect discovery document published under the configured issuer is read and the
/// member naming that endpoint is taken from it (RFC 8414 §2). `None` when the issuer
/// publishes no document this emulator can read, or publishes one naming no such endpoint:
/// there is then no value to store, and the write is refused.
///
/// LOCK ORDER: as the module doc says — this takes the publishing service's store lock,
/// which a caller holding this service's own guard may do.
pub fn discovered_oidc_endpoints<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request: &OidcConfig,
) -> Option<OidcEndpoints> {
    let stated_authorization = stated(request.authorization_endpoint.as_deref());
    let stated_token = stated(request.token_endpoint.as_deref());
    if let (Some(authorization_endpoint), Some(token_endpoint)) =
        (stated_authorization.clone(), stated_token.clone())
    {
        // Both endpoints are the caller's, so nothing has to be discovered and an issuer
        // this emulator does not serve is still a provider the caller can drive.
        return Some(OidcEndpoints {
            authorization_endpoint,
            token_endpoint,
        });
    }

    let document = issuer_discovery_document(engine, &request.issuer_url)?;
    Some(OidcEndpoints {
        authorization_endpoint: stated_authorization
            .or_else(|| announced(&document, AUTHORIZATION_ENDPOINT_MEMBER))?,
        token_endpoint: stated_token.or_else(|| announced(&document, TOKEN_ENDPOINT_MEMBER))?,
    })
}

/// The OpenID Connect discovery document `issuer_url` publishes, or `None` for an issuer
/// this emulator serves no provider at.
///
/// A provider's document is fetched from the provider, so it is read from the service that
/// SERVES that issuer rather than composed here: an Amazon Cognito user pool publishes one
/// under its own issuer
/// ([`::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::published_pool_openid_configuration`]),
/// and that is the SAME document a client fetches at the issuer's well-known path, so an
/// endpoint this service stores is the endpoint that document announces, character for
/// character. An issuer
/// outside this emulator is one nothing can be fetched from — no request leaves this process
/// — and publishes nothing here.
fn issuer_discovery_document<Eng: Send + Sync + 'static>(
    engine: &Eng,
    issuer_url: &str,
) -> Option<::serde_json::Value> {
    ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::published_pool_openid_configuration(
        engine, issuer_url,
    )
}

/// The endpoint `document` announces under `member`, or `None` when it announces none
/// there or announces it as something other than a locator.
fn announced(document: &::serde_json::Value, member: &str) -> Option<String> {
    stated(document.get(member)?.as_str())
}

/// `value` when it states something, and `None` for a value that is absent or carries
/// nothing but whitespace: an endpoint stated as blank states no endpoint.
fn stated(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// The `ResourceNotFoundException` message for an app that holds no identity provider
/// configuration — never set, or deleted since.
///
/// The sentence states that the app has no configuration and names the write that would
/// give it one; the app name, quoted, is the only variable part and is the one the
/// request's `AppName` label carried.
pub fn identity_provider_not_found_message(app_name: &str) -> String {
    format!(
        "No identity provider configured for app '{app_name}'. Call \
         PutIdentityProviderConfig first."
    )
}

/// The `ValidationException` message for an issuer whose OpenID Connect discovery document
/// could not be read, so an endpoint the request left out has nothing to come from.
///
/// The sentence states that discovery failed and names what a usable issuer has to do: serve
/// its document at the well-known path ([`DISCOVERY_DOCUMENT_PATH`]) within the time this
/// service waits for it ([`ISSUER_DISCOVERY_TIMEOUT`]). Both are the rule the service states
/// rather than anything one request carried; the issuer, quoted, is the one variable part and
/// is the `IssuerUrl` the request stated, verbatim.
pub fn issuer_not_discoverable_message(issuer_url: &str) -> String {
    let seconds = ISSUER_DISCOVERY_TIMEOUT.as_secs();
    format!(
        "OIDC discovery failed for issuer '{issuer_url}'. Ensure the issuer URL responds to \
         {DISCOVERY_DOCUMENT_PATH} within {seconds} seconds."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `OidcConfig` as a request states it, with `stated` as its client secret.
    fn request(stated_secret: &str) -> OidcConfig {
        OidcConfig {
            issuer_url: "https://login.example.test/oidc".to_string(),
            client_id: "a-client".to_string(),
            client_secret: stated_secret.to_string(),
            authorization_endpoint: Some("https://login.example.test/oidc/authorize".to_string()),
            token_endpoint: Some("https://login.example.test/oidc/token".to_string()),
            ..OidcConfig::default()
        }
    }

    /// RULE: the client secret a configuration is written with is reported by nothing —
    /// neither by the read's projection nor by the formatting of the record the state
    /// struct holding it derives.
    ///
    /// The rows differ along the one thing the rule generalises over: the secret itself,
    /// including values that would be easy to miss in a formatted record.
    #[test]
    fn a_stored_client_secret_is_reported_and_formatted_by_nothing() {
        for (case, secret) in [
            ("an ordinary secret", "s3cr3t-value"),
            ("one that looks like a locator", "https://secret.example.test/sekrit"),
            ("a short secret", "Qz9"),
            ("one carrying quotes and braces", "\"{Qz9-secret}\""),
        ] {
            let stored = stored_oidc_config(
                &request(secret),
                OidcEndpoints {
                    authorization_endpoint: "https://login.example.test/oidc/authorize".to_string(),
                    token_endpoint: "https://login.example.test/oidc/token".to_string(),
                },
            );
            assert_eq!(
                stored.client_secret, secret,
                "case {case:?}: the secret must be stored as stated, got {:?}",
                stored.client_secret
            );

            let reported = format!("{:?}", stored.reported(Some("https://127.0.0.1:9297")));
            assert!(
                !reported.contains(secret),
                "case {case:?}: a read must not report the client secret, got {reported}"
            );
            let formatted = format!("{stored:?}");
            assert!(
                !formatted.contains(secret),
                "case {case:?}: a formatted record must withhold the client secret, got \
                 {formatted}"
            );
            assert!(
                formatted.contains(StoredOidcConfig::WITHHELD_CLIENT_SECRET),
                "case {case:?}: a formatted record must say the secret is withheld, got \
                 {formatted}"
            );
        }
    }

    /// RULE: an endpoint is taken from the discovery document only where the request states
    /// none, and a document announcing no such endpoint resolves nothing.
    #[test]
    fn an_endpoint_is_announced_only_where_the_document_names_one() {
        let document = ::serde_json::json!({
            "authorization_endpoint": "https://login.example.test/oidc/authorize",
            "token_endpoint": "   ",
        });
        for (case, member, expected) in [
            (
                "a member the document names",
                AUTHORIZATION_ENDPOINT_MEMBER,
                Some("https://login.example.test/oidc/authorize".to_string()),
            ),
            (
                "a member the document names blank",
                TOKEN_ENDPOINT_MEMBER,
                None,
            ),
            ("a member the document omits", "userinfo_endpoint", None),
        ] {
            let actual = announced(&document, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?} for {member}, got {actual:?}"
            );
        }
    }

    /// RULE: a locator a read reports leads back to the emulator its reader reached — the
    /// endpoint's own path, query and fragment rooted at the address this emulator announces —
    /// and an endpoint already rooted at an address of this process is reported as it stands.
    ///
    /// The rows differ along what the rule generalises over: the HOST the configured endpoint
    /// names (one of AWS's own, a third party's, one carrying a port, an address of this
    /// process) and the PATH it carries (the authorization server's own, a deep one, a bare
    /// authority, one carrying a query).
    #[test]
    fn a_reported_endpoint_is_rooted_at_the_address_this_emulator_announces() {
        let base = "https://127.0.0.1:9297";
        let rows: &[(&str, &str, &str)] = &[
            (
                "a hosted authorization server on a host of AWS's own",
                "https://sign-in.auth.us-west-2.amazoncognito.com/oauth2/authorize",
                "https://127.0.0.1:9297/oauth2/authorize",
            ),
            (
                "its token endpoint",
                "https://sign-in.auth.us-west-2.amazoncognito.com/oauth2/token",
                "https://127.0.0.1:9297/oauth2/token",
            ),
            (
                "a third-party provider",
                "https://login.example.test/oidc/authorize",
                "https://127.0.0.1:9297/oidc/authorize",
            ),
            (
                "one whose host carries a port and whose path is deep",
                "https://idp.example.net:8443/auth/realms/main/protocol/openid-connect/auth",
                "https://127.0.0.1:9297/auth/realms/main/protocol/openid-connect/auth",
            ),
            (
                "one carrying a query",
                "https://login.example.test/authorize?tenant=one",
                "https://127.0.0.1:9297/authorize?tenant=one",
            ),
            (
                "one whose host reads like no service at all, under a zone AWS serves",
                "https://1234567890.auth.us-west-2.amazoncognito.com/oauth2/authorize",
                "https://127.0.0.1:9297/oauth2/authorize",
            ),
            (
                "one that is a bare authority",
                "https://login.example.test",
                "https://127.0.0.1:9297",
            ),
            (
                "one already rooted at an address of this process, under another spelling of \
                 its host",
                "https://localhost:9297/oauth2/authorize",
                "https://127.0.0.1:9297/oauth2/authorize",
            ),
            (
                "one rooted at the very address announced",
                "https://127.0.0.1:9297/oauth2/authorize",
                "https://127.0.0.1:9297/oauth2/authorize",
            ),
            (
                "one naming its authority after the scheme-relative marker alone",
                "//login.example.test/oidc/authorize",
                "https://127.0.0.1:9297/oidc/authorize",
            ),
            (
                "one that names no authority at all",
                "/oauth2/authorize",
                "/oauth2/authorize",
            ),
        ];
        for (case, configured, expected) in rows {
            let actual = reported_endpoint(configured, Some(base));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // An emulator served at no address of its own has none to root a locator at, so
            // the endpoint as resolved stands.
            let unrooted = reported_endpoint(configured, None);
            assert_eq!(
                unrooted, *configured,
                "case {case:?}: expected {configured:?} where this process answers at no \
                 address of its own, got {unrooted:?}"
            );
        }
    }

    /// RULE: the base a locator is rooted at is an address THIS PROCESS answers on — the
    /// endpoint the request reached where this process answers on that host, else the address
    /// it is served at — and there is none for an emulator served on no port at all.
    ///
    /// The rows differ along what decides it: the host the request addressed (one of AWS's
    /// own, the loopback interface this emulator's listeners are bound on, a host it does not
    /// answer on) and whether this process is served at an address at all.
    #[test]
    fn the_announced_base_is_an_address_this_process_answers_on() {
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "a request addressed at one of AWS's own hosts",
                "amplifygen3.us-west-2.amazonaws.com",
                "https://127.0.0.1:9297",
                Some("https://127.0.0.1:9297"),
            ),
            (
                "a request addressed at the endpoint this process is served at",
                "127.0.0.1:34177",
                "https://127.0.0.1:34177",
                Some("https://127.0.0.1:34177"),
            ),
            (
                "a request claiming a host this process does not answer on",
                "idp.example.net:8443",
                "https://127.0.0.1:9297",
                Some("https://127.0.0.1:9297"),
            ),
            (
                "an emulator served on no port at all",
                "amplifygen3.us-west-2.amazonaws.com",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                None,
            ),
        ];
        for (case, host, served_base, expected) in rows {
            let request = ::http::Request::builder()
                .method("GET")
                .uri("/apps/an-app/identity-provider-config")
                .header("host", *host)
                .body(())
                .expect("the request builds");
            let (parts, ()) = request.into_parts();
            let actual = announced_endpoint_base(&parts, served_base);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
