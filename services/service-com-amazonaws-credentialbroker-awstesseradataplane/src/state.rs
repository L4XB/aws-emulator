// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-credentialbroker-awstesseradataplane service.
//!
//! The broker's data plane models no operation that CREATES a credential provider — a
//! provider is made on the control plane — so this store holds NO provider of its own: every
//! `credentialProviderArn` is resolved against the component that owns the provider, the
//! control plane's store in this same engine ([`provider_registry::resolved_provider`]), and
//! an ARN it holds no `READY` provider under is the modelled `ResourceNotFoundException`.
//! [`CredentialProvider`] is what one of those records looks like to an operation of this
//! plane.
//!
//! Two things are held here, and every handler of this crate reads and writes only these:
//!
//! * the consent sessions ([`OAuthSession`]) — written by `StartOAuthSession`, transitioned
//!   by `CompleteOAuthSessionBinding`, read by `GetOAuthToken`, and keyed by exactly the
//!   `sessionUri` the start call handed back;
//! * the token cache ([`CachedToken`]) — which backs the documented caching rule ("A call
//!   made while a cached token is still valid returns that token instead of requesting a new
//!   one; set `forceAuthentication` to bypass the cache") for the tokens whose identity a
//!   request names: a token an end user's consent granted is held on that user's session
//!   ([`HeldToken`]) instead, since nothing but the session names the user it belongs to.
//!
//! The wording of every refusal the operations share lives here too, so two handlers cannot
//! word one failure differently.

pub mod provider_registry;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Region the bootstrap providers are seeded in, and the one an ARN this module composes
/// carries when no request named another. `us-east-1` is the Region an emulator defaults to.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The `arnNamespace` of this service, which is the service segment of every ARN it reads or
/// composes (`smithy_query(query="service_info")`).
pub const ARN_SERVICE: &str = "credentialbroker";

/// The `iamResource` name of the `CredentialProvider` resource, which is what a failure about
/// one reports in `resourceType`.
pub const PROVIDER_RESOURCE_TYPE: &str = "credentialprovider";

/// The longest a token stays in the cache: `GetOAuthToken` documents that the broker "caches
/// the access token it obtains until that token expires, or for up to one hour when the
/// token's own lifetime is longer than an hour".
pub const MAX_CACHED_TOKEN_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// How long a token lasts for a provider seeded without a lifetime of its own. The lifetime
/// is the authorization server's, which this emulator does not call, so the window is CHOSEN:
/// one hour, the cap above, so a seeded provider's token lives exactly as long as the broker
/// is documented to hold one.
pub const DEFAULT_TOKEN_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// How long a consent session waits to be bound before it is no longer bindable, which is the
/// "has expired" case of the `SESSION_STATE_CONFLICT` the model documents.
///
/// CHOSEN, not documented: the API publishes no lifetime for a consent session. Ten minutes
/// is long enough for a person to answer a consent prompt and short enough that an abandoned
/// session does not stay bindable for the life of the process.
pub const CONSENT_SESSION_LIFETIME: Duration = Duration::from_secs(10 * 60);

/// The most consent sessions this store holds at once, and the most cached tokens.
///
/// The emulator's OWN bounds: a caller can start a session or ask for a token as often as it
/// likes, and neither record is removed by anything a caller does, so without a cap one
/// store would grow in the number of requests served. The oldest records give way first (see
/// [`ComAmazonawsCredentialbrokerAwstesseradataplaneState::insert_session`]).
pub const MAX_SESSIONS: usize = 256;
/// The most cached tokens this store holds at once; see [`MAX_SESSIONS`].
pub const MAX_CACHED_TOKENS: usize = 256;

/// The `SessionUri` prefix the model's pattern fixes:
/// `^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$` — the OAuth pushed-authorization
/// request URI of RFC 9126.
pub const SESSION_URI_PREFIX: &str = "urn:ietf:params:oauth:request_uri:";

/// The ARN of the credential provider `provider_id` of the pool `pool_id` in `region`, in the
/// one spelling `CredentialProviderArn` admits:
/// `credentialproviderpool/{credentialProviderPoolId}/credentialprovider/{credentialProviderId}`
/// (the `CredentialProvider` resource's own ARN template).
pub fn credential_provider_arn(region: &str, pool_id: &str, provider_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("credentialproviderpool/{pool_id}/credentialprovider/{provider_id}"),
    )
}

/// The `sessionUri` of the consent session whose handle is `handle`.
pub fn session_uri(handle: &str) -> String {
    format!("{SESSION_URI_PREFIX}{handle}")
}

/// The signing Region of the request being served, which is the Region the resources it
/// addresses belong to and the one another service is reached in for it.
///
/// The Region travels in the SigV4 credential scope; a request carrying no usable
/// `Authorization` header is served in [`DEFAULT_REGION`].
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// What a record of this state renders in place of a value the model marks `@sensitive`: that
/// the record holds one, never what it holds.
pub const REDACTED: &str = "<redacted>";

/// How a record of this state renders a member that holds a sensitive value: [`REDACTED`]
/// when `held`, nothing when the member holds none — so presence stays readable and the value
/// never is.
///
/// THE one seam every hand-written `Debug` of this module renders a sensitive value through —
/// the state-record counterpart of [`crate::service::withholds_submitted_value`], so no second
/// record can render one member of a kind the first redacts and print another. It takes the
/// PRESENCE rather than the value, so one copy of it serves every member whatever that member
/// holds.
fn redacted(held: bool) -> Option<&'static str> {
    held.then_some(REDACTED)
}

/// `parameters` as a record of this state renders them: every key, and [`REDACTED`] for every
/// value. `CustomParameterValue` is `@sensitive` while `CustomParameterKey` is not
/// (`smithy_query(query="shape", shape="CustomParameters")`), so WHICH parameters a session
/// carries stays readable and what each one carries never is.
fn redacted_values(parameters: &BTreeMap<String, String>) -> BTreeMap<&str, &'static str> {
    parameters
        .keys()
        .map(|key| (key.as_str(), REDACTED))
        .collect()
}

/// What a credential provider holds, which decides which operations resolve it: an OAuth
/// provider vends tokens, an API key provider holds a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    /// Vends OAuth access tokens for the grants it allows.
    OAuth2,
    /// Holds the API key `GetApiKey` retrieves ("the API key held by an API key credential
    /// provider").
    ApiKey,
}

/// Where the API key a provider holds lives, as the provider's own configuration records
/// it: "the broker reads the key from the AWS Secrets Manager secret the provider was
/// configured with and returns it", so what this plane holds is the ADDRESS of that key and
/// never the key itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeySecret {
    /// The ARN of the Secrets Manager secret holding the key.
    pub secret_arn: String,
    /// The JSON key the value sits under, for a secret the CALLER owns — a reference names
    /// one. A secret the service manages has a layout the caller never named, so it reports
    /// none and the key is read under that layout's own member.
    pub json_key: Option<String>,
}

impl ApiKeySecret {
    /// The JSON key this secret's document carries the API key under: the one the provider
    /// reports, else the member a secret the control plane manages is written with.
    #[must_use]
    pub fn effective_json_key(&self) -> &str {
        self.json_key.as_deref().unwrap_or(
            ::service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::state::managed_secrets::MANAGED_API_KEY_JSON_KEY,
        )
    }
}

/// One credential provider as an operation of this plane reads it: what the control plane's
/// record for a `credentialProviderArn` means to a call that obtains a key or a token from
/// it ([`provider_registry::resolved_provider`]).
#[derive(Clone)]
pub struct CredentialProvider {
    /// The ARN this provider is held under, and the one a request names it by.
    pub arn: String,
    pub kind: ProviderKind,
    /// The grants this provider allows, from `GrantType`'s own value list. `GetOAuthToken`
    /// documents that "the grant type you name must be one the provider allows" and that
    /// "requesting a grant the provider does not allow is rejected".
    pub allowed_grant_types: BTreeSet<String>,
    /// Where the API key this provider holds lives, for a provider of kind
    /// [`ProviderKind::ApiKey`].
    pub api_key: Option<ApiKeySecret>,
    /// The OAuth client this provider authenticates to its authorization server as, as its
    /// vendor configuration records it: the client a token obtained from it was issued TO.
    pub client_id: Option<String>,
    /// The issuer identifier of the authorization server this provider obtains tokens from,
    /// when its configuration names one: what a token that server issued names as its issuer.
    pub issuer: Option<String>,
    /// How long a token this provider vends lasts.
    pub token_lifetime: Duration,
    /// The session-binding URLs allowed on this provider: `sessionBindingUrl` "must match one
    /// of the session-binding URLs allowed on the provider". A provider stored with none
    /// constrains nothing.
    pub allowed_session_binding_urls: Vec<String>,
}

/// Redacts the API key rather than deriving `Debug`: `ApiKey` is `@sensitive`, so a record of
/// this state cannot carry one into a log.
impl std::fmt::Debug for CredentialProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CredentialProvider")
            .field("arn", &self.arn)
            .field("kind", &self.kind)
            .field("allowed_grant_types", &self.allowed_grant_types)
            .field("api_key", &redacted(self.api_key.is_some()))
            .field("client_id", &self.client_id)
            .field("issuer", &self.issuer)
            .field("token_lifetime", &self.token_lifetime)
            .field(
                "allowed_session_binding_urls",
                &self.allowed_session_binding_urls,
            )
            .finish()
    }
}

impl CredentialProvider {
    /// Whether this provider allows `grant_type`.
    pub fn allows_grant(&self, grant_type: &str) -> bool {
        self.allowed_grant_types.contains(grant_type)
    }

    /// Whether `url` is a session-binding URL this provider allows. A provider with none
    /// configured constrains nothing; one with a list admits exactly that list.
    pub fn allows_session_binding_url(&self, url: &str) -> bool {
        self.allowed_session_binding_urls.is_empty()
            || self
                .allowed_session_binding_urls
                .iter()
                .any(|allowed| allowed == url)
    }

    /// How long a token this provider vends stays in the cache: its own lifetime, never
    /// longer than the hour the API documents the broker holds one for.
    pub fn cached_token_lifetime(&self) -> Duration {
        self.token_lifetime.min(MAX_CACHED_TOKEN_LIFETIME)
    }
}

/// The status of a consent session, as `SessionStatus` names it on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// Consent is required and the session is waiting to be bound.
    InProgress,
    /// The session was bound and the broker holds the token it obtained.
    Completed,
    /// The session can no longer be bound — it waited past
    /// [`CONSENT_SESSION_LIFETIME`] without being bound.
    Failed,
}

impl SessionState {
    /// The `SessionStatus` value this state is reported as.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "IN_PROGRESS",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
        }
    }

    /// Whether a session in this state is still waiting to be bound, which is the one state
    /// `CompleteOAuthSessionBinding` accepts.
    pub fn is_bindable(self) -> bool {
        matches!(self, Self::InProgress)
    }
}

/// One consent session, as stored: what `StartOAuthSession` minted, the status it is in now,
/// and the token the binding obtained for it.
#[derive(Clone)]
pub struct OAuthSession {
    /// The `sessionUri` this session is keyed by — the one the start call handed back and the
    /// one the binding call must present.
    pub session_uri: String,
    pub credential_provider_arn: String,
    /// The identity that STARTED this consent flow, as the request that started it presented
    /// itself: the caller's access-key id. `CompleteOAuthSessionBinding` is documented to be
    /// called "over a session carrying the same end-user identity that started the flow", so
    /// the flow's identity is recorded when it starts and every later step of the same flow is
    /// compared against it.
    pub started_by: String,
    pub session_binding_url: String,
    /// The address the end user's browser is sent to, composed once by the start call so
    /// every later read reports the same bytes.
    pub authorization_url: String,
    pub scopes: Vec<String>,
    pub resources: Vec<String>,
    pub audiences: Vec<String>,
    pub custom_parameters: BTreeMap<String, String>,
    pub custom_state: Option<String>,
    pub state: SessionState,
    /// The token the binding obtained, held "for later retrieval".
    pub access_token: Option<String>,
    /// Expiry of [`Self::access_token`] when there is one.
    pub expires_at: Option<SystemTime>,
    pub created_at: SystemTime,
    /// The instant an unbound session stops being bindable.
    pub bindable_until: SystemTime,
}

/// Redacts every `@sensitive` value this session holds rather than deriving `Debug`: the token
/// it obtained (`AccessToken`), the state the caller round-trips through the consent flow
/// (`CustomState`) and the value of every custom parameter it carries (`CustomParameterValue`)
/// are each marked `@sensitive`, so a record of this state carries none of them.
impl std::fmt::Debug for OAuthSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthSession")
            .field("session_uri", &self.session_uri)
            .field("credential_provider_arn", &self.credential_provider_arn)
            .field("started_by", &self.started_by)
            .field("session_binding_url", &self.session_binding_url)
            .field("authorization_url", &self.authorization_url)
            .field("scopes", &self.scopes)
            .field("resources", &self.resources)
            .field("audiences", &self.audiences)
            .field("custom_parameters", &redacted_values(&self.custom_parameters))
            .field("custom_state", &redacted(self.custom_state.is_some()))
            .field("state", &self.state)
            .field("access_token", &redacted(self.access_token.is_some()))
            .field("expires_at", &self.expires_at)
            .field("created_at", &self.created_at)
            .field("bindable_until", &self.bindable_until)
            .finish()
    }
}

impl OAuthSession {
    /// A session waiting for consent, started at `created_at` by the identity `started_by`,
    /// bindable until [`CONSENT_SESSION_LIFETIME`] later.
    ///
    /// The identity is not optional: a consent flow is a flow OF one identity, and the step
    /// that completes it is documented to be refused unless it is made by the identity that
    /// started it, so a session with nobody recorded as its starter could not be bound by
    /// anybody.
    pub fn starting(
        session_uri: impl Into<String>,
        credential_provider_arn: impl Into<String>,
        started_by: impl Into<String>,
        session_binding_url: impl Into<String>,
        authorization_url: impl Into<String>,
        created_at: SystemTime,
    ) -> Self {
        Self {
            session_uri: session_uri.into(),
            credential_provider_arn: credential_provider_arn.into(),
            started_by: started_by.into(),
            session_binding_url: session_binding_url.into(),
            authorization_url: authorization_url.into(),
            scopes: Vec::new(),
            resources: Vec::new(),
            audiences: Vec::new(),
            custom_parameters: BTreeMap::new(),
            custom_state: None,
            state: SessionState::InProgress,
            access_token: None,
            expires_at: None,
            created_at,
            bindable_until: instant_after(created_at, CONSENT_SESSION_LIFETIME),
        }
    }

    /// The same session, carrying what the start request asked the authorization server for.
    #[must_use]
    pub fn requesting(
        mut self,
        scopes: Vec<String>,
        resources: Vec<String>,
        audiences: Vec<String>,
        custom_parameters: BTreeMap<String, String>,
        custom_state: Option<String>,
    ) -> Self {
        self.scopes = scopes;
        self.resources = resources;
        self.audiences = audiences;
        self.custom_parameters = custom_parameters;
        self.custom_state = custom_state;
        self
    }

    /// Whether `identity` is the identity that started this consent flow — the one comparison
    /// that decides whether a later step of the flow is this flow's own caller.
    ///
    /// Compared byte for byte: an access-key id is a case-sensitive opaque value, so two
    /// identities are the same identity only when they are the same value.
    pub fn was_started_by(&self, identity: &str) -> bool {
        self.started_by == identity
    }

    /// The token this session holds while it is still inside its own expiry at `now`.
    pub fn valid_token_at(&self, now: SystemTime) -> Option<(&str, SystemTime)> {
        let token = self.access_token.as_deref()?;
        let expires_at = self.expires_at?;
        (expires_at > now).then_some((token, expires_at))
    }
}

/// What a cached token is held under: the provider whose authorization server issued it, the
/// grant it was obtained with, and what it was obtained for.
///
/// The scopes, audiences and resource indicators are all part of the key because a token
/// issued for one of them does not stand in for another: a cached token is returned "instead
/// of requesting a new one" only for the same request. A token an end user's consent granted
/// is held on that session rather than here, so no two consents of one provider can resolve to
/// one token, and the identity a held token represents is part of the entry
/// ([`CachedToken::subject`]) rather than of the key, so a token is never handed to a request
/// for somebody else.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TokenCacheKey {
    pub credential_provider_arn: String,
    pub grant_type: String,
    /// The requested scopes, sorted and deduplicated, so the order a request happens to list
    /// them in does not make a second cache entry.
    pub scopes: Vec<String>,
    /// The requested audiences, in the same canonical order as the scopes.
    pub audiences: Vec<String>,
    /// The requested resource indicators, in the same canonical order as the scopes.
    pub resources: Vec<String>,
}

impl TokenCacheKey {
    /// The key a request for `grant_type` on `credential_provider_arn` scoped to `scopes`,
    /// `audiences` and `resources` reads and writes.
    pub fn new(
        credential_provider_arn: &str,
        grant_type: &str,
        scopes: &[String],
        audiences: &[String],
        resources: &[String],
    ) -> Self {
        Self {
            credential_provider_arn: credential_provider_arn.to_string(),
            grant_type: grant_type.to_string(),
            scopes: canonical(scopes),
            audiences: canonical(audiences),
            resources: canonical(resources),
        }
    }
}

/// `values` sorted and deduplicated: the one canonical reading of a requested value list, so
/// the order a request happens to list them in cannot make a second cache entry.
fn canonical(values: &[String]) -> Vec<String> {
    let mut canonical: Vec<String> = values.to_vec();
    canonical.sort();
    canonical.dedup();
    canonical
}

/// A token the broker obtained and holds until it expires.
#[derive(Clone)]
pub struct CachedToken {
    pub access_token: String,
    pub expires_at: SystemTime,
    /// Whom the held token represents — its own `sub` claim. A token is held together with
    /// the identity it was obtained for, so a held token is handed to a request for that
    /// identity and never to one for another.
    pub subject: String,
}

/// Redacts the token rather than deriving `Debug`: `AccessToken` is `@sensitive`.
impl std::fmt::Debug for CachedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CachedToken")
            .field("access_token", &REDACTED)
            .field("expires_at", &self.expires_at)
            .field("subject", &self.subject)
            .finish()
    }
}

impl CachedToken {
    /// Whether this entry is still inside the window it was cached for at `now`.
    pub fn is_valid_at(&self, now: SystemTime) -> bool {
        self.expires_at > now
    }
}

/// Where a token the broker just obtained is held, which is where the next request for it is
/// answered from ([`ComAmazonawsCredentialbrokerAwstesseradataplaneState::obtain_token`]).
///
/// A token an end user's consent granted represents THAT end user, and the consent session is
/// the only thing this API names one by, so such a token is held on its session and in no
/// entry shared with another request. Every other token represents an identity the request
/// itself names — the workload the broker authenticates as, or the identity a delegated grant
/// preserves — so it is held in the cache under what it was obtained for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeldToken {
    /// Held on the consent session whose `sessionUri` this is, and nowhere else.
    OnSession(String),
    /// Held in the token cache under this entry, for the identity it represents.
    InCache(TokenCacheKey),
}


/// Per-service state for com-amazonaws-credentialbroker-awstesseradataplane. A handler reaches it through [`service_state`].
///
/// No credential provider is held here: a provider belongs to the control plane, and an ARN
/// is resolved against that plane's store ([`provider_registry::resolved_provider`]), so a
/// booted emulator resolves exactly the providers the control plane holds and nothing else.
#[derive(Debug, Default)]
pub struct ComAmazonawsCredentialbrokerAwstesseradataplaneState {
    /// The consent sessions, by the `sessionUri` each was minted under.
    sessions: BTreeMap<String, OAuthSession>,
    /// The tokens the broker holds, by what they were obtained for.
    token_cache: BTreeMap<TokenCacheKey, CachedToken>,
    /// Mints the handle of every session and the identifier of every token, so two of either
    /// are never the same value.
    next_id: u64,
}

impl ComAmazonawsCredentialbrokerAwstesseradataplaneState {
    /// The next value of this store's own sequence. Every handle and token identifier is
    /// drawn from it, so two sessions are never confusable and two tokens are never equal.
    pub fn next_sequence(&mut self) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        self.next_id
    }

    /// Record a consent session, under its own `sessionUri`.
    ///
    /// The store is bounded ([`MAX_SESSIONS`]): at the cap the sessions that can no longer be
    /// bound give way first, oldest first, and only then the oldest session overall, so a
    /// long-running emulator holds the sessions a caller can still act on.
    pub fn insert_session(&mut self, session: OAuthSession) {
        while self.sessions.len() >= MAX_SESSIONS {
            let Some(evicted) = self.evictable_session() else {
                break;
            };
            self.sessions.remove(&evicted);
        }
        self.sessions.insert(session.session_uri.clone(), session);
    }

    /// The `sessionUri` of the session to drop when the store is full: the oldest one that is
    /// no longer bindable, or else the oldest one held.
    fn evictable_session(&self) -> Option<String> {
        let oldest = |held: &dyn Fn(&OAuthSession) -> bool| {
            self.sessions
                .values()
                .filter(|session| held(session))
                .min_by_key(|session| session.created_at)
                .map(|session| session.session_uri.clone())
        };
        oldest(&|session: &OAuthSession| !session.state.is_bindable())
            .or_else(|| oldest(&|_: &OAuthSession| true))
    }

    /// The session `session_uri` names.
    pub fn session(&self, session_uri: &str) -> Option<&OAuthSession> {
        self.sessions.get(session_uri)
    }

    /// The session `session_uri` names, to transition.
    pub fn session_mut(&mut self, session_uri: &str) -> Option<&mut OAuthSession> {
        self.sessions.get_mut(session_uri)
    }

    /// How many sessions this store holds — what a test reads to show a call recorded nothing.
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// The cached token for `key`, while it is still valid at `now` and while it represents
    /// `obtained_for`.
    ///
    /// `obtained_for` names the identity the asking request wants a token for, and is not
    /// optional: a held token stands in for a new one only when it represents that same
    /// identity, because a token obtained for one identity is no token for another. A request
    /// that names no identity to ask for therefore reads nothing here.
    pub fn cached_token(
        &self,
        key: &TokenCacheKey,
        now: SystemTime,
        obtained_for: &str,
    ) -> Option<&CachedToken> {
        self.token_cache
            .get(key)
            .filter(|cached| cached.is_valid_at(now))
            .filter(|cached| cached.subject == obtained_for)
    }

    /// The stored user token of the credential provider `credential_provider_arn` at `now`:
    /// the consent session of THAT provider whose flow an end user completed and whose token
    /// has not expired.
    ///
    /// This is the subject token a delegated grant exchanges, and the condition the model
    /// states for its absence — "no stored user token is available to exchange for the
    /// requested target. The end user must complete the consent flow for this provider before
    /// a token can be issued on their behalf".
    ///
    /// Where several sessions of one provider hold a valid token, the one obtained most
    /// recently answers — the token with the most life left, since a provider's tokens all
    /// last as long as each other — and two holding tokens that expire at the same instant are
    /// ordered by their own `sessionUri`, so which one answers never depends on iteration
    /// order.
    pub fn stored_user_token(
        &self,
        credential_provider_arn: &str,
        now: SystemTime,
    ) -> Option<&OAuthSession> {
        self.sessions
            .values()
            .filter(|session| {
                session.credential_provider_arn == credential_provider_arn
                    && session.state == SessionState::Completed
                    && session.valid_token_at(now).is_some()
            })
            .max_by_key(|session| (session.expires_at, &session.session_uri))
    }

    /// Hold `token` for `key`, replacing whatever was held for it.
    ///
    /// Bounded ([`MAX_CACHED_TOKENS`]): at the cap the entry that expires soonest gives way,
    /// so the cache holds the tokens with the most life left in them.
    pub fn cache_token(&mut self, key: TokenCacheKey, token: CachedToken) {
        while self.token_cache.len() >= MAX_CACHED_TOKENS && !self.token_cache.contains_key(&key) {
            let Some(evicted) = self
                .token_cache
                .iter()
                .min_by_key(|(_, cached)| cached.expires_at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.token_cache.remove(&evicted);
        }
        self.token_cache.insert(key, token);
    }

    /// The broker obtained a token for `grant` from `provider`: mint it and hold it until it
    /// expires, on the consent session that granted it or else under what it was obtained for.
    ///
    /// The ONE place everything that makes up "the broker obtained a token" is decided, so
    /// every operation that obtains one stamps the same expiry and mints the same claims: the
    /// token is unique by this store's own sequence, it expires
    /// [`CredentialProvider::cached_token_lifetime`] after `now`, and its claims are `grant`'s.
    ///
    /// `held_on` names the consent session the token belongs to, for the grant an end user's
    /// consent grants: that session holds the token — and nothing else does — and is
    /// [`SessionState::Completed`], since a session whose consent produced a token has completed
    /// its flow. `None` is a token no consent session granted, which is held in the cache under
    /// what it was obtained for ([`TokenCacheKey`]) together with the identity it represents. A
    /// `held_on` naming a session this store does not hold writes NOTHING and answers `None` — a
    /// token the next call naming that session could not be answered with is no token obtained
    /// for it.
    ///
    /// Answers WHERE the token is held, which is what a caller reads it back from
    /// ([`Self::session`], [`Self::cached_token`]), so what the caller reports is what this store
    /// holds rather than a local copy of it.
    pub fn obtain_token(
        &mut self,
        provider: &CredentialProvider,
        grant: &TokenGrant<'_>,
        now: SystemTime,
        held_on: Option<&str>,
    ) -> Option<HeldToken> {
        if held_on.is_some_and(|session_uri| !self.sessions.contains_key(session_uri)) {
            return None;
        }
        let sequence = self.next_sequence();
        let expires_at = instant_after(now, provider.cached_token_lifetime());
        let access_token = mint_access_token(provider, grant, now, expires_at, sequence);
        if let Some(session_uri) = held_on {
            let session = self.sessions.get_mut(session_uri)?;
            session.state = SessionState::Completed;
            session.access_token = Some(access_token);
            session.expires_at = Some(expires_at);
            return Some(HeldToken::OnSession(session_uri.to_string()));
        }
        let cache_key = TokenCacheKey::new(
            &provider.arn,
            grant.grant_type,
            grant.scopes,
            grant.audiences,
            grant.resources,
        );
        self.cache_token(
            cache_key.clone(),
            CachedToken {
                access_token,
                expires_at,
                subject: grant.subject.to_string(),
            },
        );
        Some(HeldToken::InCache(cache_key))
    }

    /// How many tokens the broker holds — what a test reads to show a read cached nothing.
    pub fn cached_token_count(&self) -> usize {
        self.token_cache.len()
    }

    /// Materialise everything the CLOCK has made due at `now`: a session that waited past its
    /// own `bindable_until` without being bound can no longer be bound, which is the modelled
    /// `FAILED` status, and a cached token past its own expiry is no longer held.
    ///
    /// Owed at those instants whether or not anybody calls, so every handler runs it before
    /// it serves and nothing it reports depends on having run it.
    pub fn settle(&mut self, now: SystemTime) {
        for session in self.sessions.values_mut() {
            if session.state.is_bindable() && session.bindable_until <= now {
                session.state = SessionState::Failed;
            }
        }
        self.token_cache.retain(|_, cached| cached.is_valid_at(now));
    }
}

/// How many hexadecimal characters a minted session handle carries: 32 bytes of entropy.
///
/// The `sessionUri` is the handle to a pending consent session, and the OAuth profile the
/// model's own pattern names it after requires such a handle to be unguessable — RFC 9126 §2.2
/// bounds an attacker's chance of guessing a `request_uri` at 2^-128 or better — so the handle
/// is drawn from the operating system's entropy rather than derived from anything a caller
/// knows or from how many sessions have been started.
pub const SESSION_HANDLE_LENGTH: usize = 64;

/// The handle of the consent session a start call mints: [`SESSION_HANDLE_LENGTH`]
/// hexadecimal characters drawn from the operating system's own entropy, so it cannot be
/// guessed or derived from the provider, the binding URL or how many sessions have been
/// started.
///
/// Every character is one `SessionUri`'s pattern admits. `sequence` is the store's own
/// counter, and is used ONLY where the OS hands over no entropy at all: the handle still has
/// to be unique, and the counter mixed with the clock is what this process can still tell two
/// sessions apart by.
pub fn fresh_session_handle(sequence: u64) -> String {
    let mut bytes = [0_u8; SESSION_HANDLE_LENGTH / 2];
    if ::getrandom::fill(&mut bytes).is_err() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_nanos())
            .unwrap_or_default();
        return format!("{nanos:032x}{sequence:032x}");
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a token was obtained FOR: the parameters of the token request the broker made to the
/// provider's authorization server, which are the claims the token carries.
#[derive(Debug, Clone, Copy)]
pub struct TokenGrant<'a> {
    /// The `GrantType` the token was obtained with.
    pub grant_type: &'a str,
    /// Whom the token represents: the consent session for a token an end user granted, the
    /// identity the exchanged subject token names for a token obtained on an end user's
    /// behalf, and the provider itself for a token that represents the workload.
    pub subject: &'a str,
    pub scopes: &'a [String],
    pub audiences: &'a [String],
    /// The resource indicators (RFC 8707) naming the APIs the token is for.
    pub resources: &'a [String],
}

/// Mint the access token the broker obtained for `grant` on `provider`, valid from `issued_at`
/// until `expires_at`, with `sequence` making it unique.
///
/// The token is an UNSECURED JWS in compact serialization (RFC 7515 §6, "Using the Algorithm
/// `none`"): `base64url(header) '.' base64url(claims) '.'`, with an empty signature segment.
/// A real broker returns the token its provider's authorization server issued, signed with
/// that server's key; this emulator calls no authorization server and holds no such key, so
/// it mints the form RFC 7515 defines for a JWS carrying no signature rather than filling the
/// third segment with bytes that would only look like one.
///
/// Every claim comes from the request and from stored state: the provider the token was
/// obtained from, the grant it was obtained with, the scopes and audiences it was obtained
/// for, the subject the grant represents, the window it was issued for, and a `jti` from the
/// store's own sequence so two tokens minted in one second are never the same token.
pub fn mint_access_token(
    provider: &CredentialProvider,
    grant: &TokenGrant<'_>,
    issued_at: SystemTime,
    expires_at: SystemTime,
    sequence: u64,
) -> String {
    let mut claims = ::serde_json::Map::new();
    // "iss" is the authorization server that issued the token (RFC 9068 §2.2): the issuer the
    // provider's own configuration names, and the provider itself where that configuration
    // names no issuer at all — there is then no server to name but the one the broker obtained
    // it from.
    claims.insert(
        "iss".to_string(),
        provider
            .issuer
            .clone()
            .unwrap_or_else(|| provider.arn.clone())
            .into(),
    );
    claims.insert(SUBJECT_CLAIM.to_string(), grant.subject.to_string().into());
    claims.insert(
        "aud".to_string(),
        if grant.audiences.is_empty() {
            provider.arn.clone().into()
        } else {
            ::serde_json::Value::from(grant.audiences.to_vec())
        },
    );
    claims.insert("grant_type".to_string(), grant.grant_type.to_string().into());
    // What the token IS, as an AWS-issued token states it: an ACCESS token, presented to the
    // third-party API as a bearer credential, rather than a token about the end user's
    // identity. One value, because `GetOAuthToken` vends nothing else.
    claims.insert("token_use".to_string(), ACCESS_TOKEN_USE.to_string().into());
    // "client_id: REQUIRED — as defined in Section 4.3 of RFC 8693" (RFC 9068 §2.2): a token
    // the broker obtained was issued TO the OAuth client the provider authenticates as, which
    // is the client its own configuration names. A provider whose configuration names none
    // has no client for the token to be issued to, so the claim is absent rather than empty.
    if let Some(client_id) = provider.client_id.as_deref() {
        claims.insert("client_id".to_string(), client_id.to_string().into());
    }
    if !grant.scopes.is_empty() {
        claims.insert("scope".to_string(), grant.scopes.join(" ").into());
    }
    if !grant.resources.is_empty() {
        // The resource indicators the token is for, under the claim name RFC 8707 §2 gives
        // them on the token request.
        claims.insert(
            "resource".to_string(),
            ::serde_json::Value::from(grant.resources.to_vec()),
        );
    }
    claims.insert("iat".to_string(), unix_seconds(issued_at).into());
    claims.insert("exp".to_string(), unix_seconds(expires_at).into());
    claims.insert("jti".to_string(), format!("{sequence:016x}").into());
    let header = ::serde_json::json!({ "alg": UNSECURED_TOKEN_ALGORITHM, "typ": "JWT" });
    // The segment coding is the workspace's one base64url encoder, so the form this service
    // mints cannot drift from the form every reader of a JOSE value accepts.
    format!(
        "{}.{}.",
        ::service_common::jwt::encode_base64url(header.to_string().as_bytes()),
        ::service_common::jwt::encode_base64url(
            ::serde_json::Value::Object(claims).to_string().as_bytes()
        )
    )
}

/// The claim naming whom a token represents — "the principal that is the subject of the JWT"
/// (RFC 7519 §4.1.2). It is what a token states about the identity it was obtained for, so it
/// is both what [`mint_access_token`] writes and what [`token_subject`] reads back.
pub const SUBJECT_CLAIM: &str = "sub";

/// Whom the token `access_token` represents: the subject its own claim set names.
///
/// A token the broker HOLDS was minted by [`mint_access_token`], so it is read back through
/// the workspace's one reader of a token of a service's own minting — the unsecured form this
/// service mints is exactly what that reader admits. `None` where the value is no token of
/// this emulator's, or states no subject: there is then no identity in it to preserve.
pub fn token_subject(access_token: &str) -> Option<String> {
    let token = ::service_common::jwt::read_unsecured(access_token).ok()?;
    token.claim_str(SUBJECT_CLAIM).map(str::to_string)
}

/// The `alg` of an unsecured JWS, which carries no signature (RFC 7515 §6).
const UNSECURED_TOKEN_ALGORITHM: &str = "none";

/// What a token the broker vends is for: an access token, which is the only kind
/// `GetOAuthToken` hands back ("the access token. Present it to the third-party API as a
/// bearer credential").
const ACCESS_TOKEN_USE: &str = "access";

/// `at` as whole seconds since the epoch, which is how a token claim carries an instant
/// (RFC 7519 §2's NumericDate).
fn unix_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// Where an unrepresentable instant saturates: far enough out that nothing sees it as past,
/// and inside the range every platform's clock type can hold.
const CENTURY: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

/// `at` advanced by `duration` — the ONE way this service stamps an expiry or a deadline.
///
/// `SystemTime + Duration` PANICS on a sum the platform's clock type cannot represent, so
/// every one is computed here instead. An unrepresentable sum saturates at the furthest
/// instant the clock can hold, which is "not yet due" for every request anyway, and never
/// earlier than `at` itself.
pub fn instant_after(at: SystemTime, duration: Duration) -> SystemTime {
    at.checked_add(duration).unwrap_or_else(|| {
        UNIX_EPOCH
            .checked_add(CENTURY)
            .unwrap_or(UNIX_EPOCH)
            .max(at)
    })
}

/// How a provider no request can resolve is reported: the `ResourceNotFoundException` the
/// three operations that take a `credentialProviderArn` declare.
///
/// Fixed text followed by the `credentialProviderArn` the request carried, verbatim — so the
/// sentence ends with the provider's own id, which is how a client that matches AWS's refusal
/// recognises it.
pub fn provider_not_found_message(credential_provider_arn: &str) -> String {
    format!("Credential provider not found: {credential_provider_arn}")
}

/// How a provider of ANOTHER KIND is reported to `GetApiKey`, which retrieves "the API key
/// held by an API key credential provider": a provider that vends tokens holds no such key,
/// and what the caller has to change is the provider it named.
///
/// Said only of a provider whose stored record really is of another kind, because the
/// sentence is an assertion about that record: a provider the owning plane holds as an API
/// key provider is reported about its absent KEY instead
/// ([`api_key_not_configured_message`]).
pub fn not_an_api_key_provider_message(credential_provider_arn: &str) -> String {
    format!(
        "Credential provider {credential_provider_arn} is not an API key credential provider."
    )
}

/// How an API key provider holding no key is reported to `GetApiKey`: the provider IS an API
/// key provider, and what is absent is the key — "the broker reads the key from the AWS
/// Secrets Manager secret the provider was configured with", and this provider's
/// configuration names no secret at all.
///
/// So the sentence is about the key the call wanted rather than about the provider's kind,
/// which points the caller at the fix that exists (configure the provider with the secret
/// holding its key) instead of at one that would not help.
pub fn api_key_not_configured_message(credential_provider_arn: &str) -> String {
    format!(
        "Credential provider {credential_provider_arn} holds no API key: its configuration \
         names no AWS Secrets Manager secret to read a key from."
    )
}

/// How a consent session this store does not hold is reported to the caller that STARTED one:
/// the token request names a session of its own, so what it is told is that the session it
/// named is not there.
pub fn session_not_found_message(session_uri: &str) -> String {
    format!("OAuth session {session_uri} does not exist.")
}

/// How a session handle this store holds no consent session for is refused when the handle is
/// presented to be BOUND: fixed text, with no part of it taken from the request.
///
/// The binding call is made by the handler at the session-binding URL, over a handle relayed
/// from the end user's browser, so the handle is a bearer-grade value carried by a party this
/// service cannot identify. A handle it holds no session for is therefore refused as a handle
/// that cannot be used — neither reporting whether a session under it exists nor repeating the
/// submitted handle into an error body or a log.
pub const MALFORMED_SESSION_HANDLE: &str = "Malformed session handle";

/// How a session that cannot be bound again is reported: the `SESSION_STATE_CONFLICT` the
/// model documents — "the user consent session is already bound, has expired, or is not
/// waiting to be bound, so it cannot be bound again. Start a new consent session."
pub fn session_state_conflict_message(session_uri: &str, state: SessionState) -> String {
    match state {
        SessionState::Completed => format!(
            "OAuth session {session_uri} is already bound. Start a new consent session."
        ),
        _ => format!("OAuth session {session_uri} has expired. Start a new consent session."),
    }
}

/// The `reason` of a conflict about a consent session.
pub const SESSION_STATE_CONFLICT: &str = "SESSION_STATE_CONFLICT";

/// The `AccessDeniedException` `reason` for a session-binding call made by an identity other
/// than the one that started the consent flow, as `AccessDeniedReason` names it.
pub const SESSION_BINDING_IDENTITY_MISMATCH: &str = "SESSION_BINDING_IDENTITY_MISMATCH";

/// How a session-binding call by another identity is refused, in the wording the model states
/// for exactly that condition: the identity that completed the call is not the one that started
/// the flow, and the same identity must do both.
///
/// Fixed text taking NOTHING from the request or from the record: the refusal neither repeats
/// the bearer-grade handle the call presented ([`MALFORMED_SESSION_HANDLE`] says why) nor names
/// the identity the session is held for, which is not the asking caller's to learn. The `reason`
/// beside it ([`SESSION_BINDING_IDENTITY_MISMATCH`]) is what a client branches on.
pub const SESSION_BINDING_IDENTITY_MISMATCH_MESSAGE: &str =
    "The identity that completed the session-binding call is not the identity that started the \
     consent flow. The same identity must do both.";

/// The `AccessDeniedException` `reason` for a delegated grant with no stored user token to
/// exchange, as `AccessDeniedReason` names it.
pub const SUBJECT_TOKEN_MISSING: &str = "SUBJECT_TOKEN_MISSING";

/// How a delegated grant with nothing to exchange is refused, in the wording the model states
/// for that condition: no stored user token is available, and the end user has to complete the
/// provider's consent flow before a token can be issued on their behalf.
///
/// The provider the request named is what the sentence is about, so its ARN is the variable
/// part; the `reason` beside it ([`SUBJECT_TOKEN_MISSING`]) is what a client branches on.
pub fn subject_token_missing_message(credential_provider_arn: &str) -> String {
    format!(
        "No stored user token is available to exchange for credential provider \
         {credential_provider_arn}. The end user must complete the consent flow for this \
         provider before a token can be issued on their behalf."
    )
}

/// The `ValidationException` `reason` for a grant the provider does not allow.
pub const GRANT_TYPE_NOT_ALLOWED: &str = "GRANT_TYPE_NOT_ALLOWED";
/// The `ValidationException` `reason` for a session-binding URL the provider does not allow.
pub const SESSION_BINDING_URL_NOT_ALLOWED: &str = "SESSION_BINDING_URL_NOT_ALLOWED";
/// The `ValidationException` `reason` for a member the request had to carry and did not.
pub const MISSING_REQUIRED_FIELD: &str = "MISSING_REQUIRED_FIELD";
/// The `ValidationException` `reason` for a provider's secret reference that leads to no
/// readable credential — the value the model documents for exactly that condition.
pub const INVALID_SECRET_REFERENCE: &str = "INVALID_SECRET_REFERENCE";

/// How a provider's secret reference that leads to no readable credential is refused: the
/// provider whose configuration carries the reference, the secret it names, and `stated` — the
/// condition that reference failed on, as [`provider_registry::ApiKeyUnreadable`] states it.
///
/// Every variable part is read from the provider's own record and from the answer the service
/// holding the secret gave, so the sentence tells the caller which reference to correct.
pub fn invalid_secret_reference_message(
    credential_provider_arn: &str,
    secret_arn: &str,
    stated: &str,
) -> String {
    format!(
        "The API key of credential provider {credential_provider_arn} cannot be read from the \
         AWS Secrets Manager secret {secret_arn}: {stated}."
    )
}

/// How a grant the provider does not allow is refused: `GetOAuthToken` documents that "the
/// grant type you name must be one the provider allows" and that requesting another "is
/// rejected".
///
/// The sentence names BOTH halves of the condition — the grant that was refused, quoted, and
/// the grants the provider does allow, as a bracketed list — so a client reading the refusal
/// can tell which grant to retry with without reading the provider back through the control
/// plane. `grant_type` is the value from the request; `allowed_grant_types` is the set the
/// provider was created with, rendered in the store's own (sorted) order so one provider's
/// refusal always reads the same. The `reason` beside it ([`GRANT_TYPE_NOT_ALLOWED`]) is what
/// a client branches on.
pub fn grant_type_not_allowed_message(
    grant_type: &str,
    allowed_grant_types: &BTreeSet<String>,
) -> String {
    format!(
        "Grant type '{grant_type}' is not allowed for this credential provider. Allowed: [{}]",
        render_grant_list(allowed_grant_types)
    )
}

/// The grants a provider allows as one refusal renders them: the values separated by a comma
/// and a space, which is how a list of values reads inside the brackets of such a sentence.
fn render_grant_list(allowed_grant_types: &BTreeSet<String>) -> String {
    let mut rendered = String::new();
    for grant in allowed_grant_types {
        if !rendered.is_empty() {
            rendered.push_str(", ");
        }
        rendered.push_str(grant);
    }
    rendered
}

/// How a session-binding URL the provider does not allow is refused: `sessionBindingUrl`
/// "must match one of the session-binding URLs allowed on the provider".
pub fn session_binding_url_not_allowed_message(
    credential_provider_arn: &str,
    session_binding_url: &str,
) -> String {
    format!(
        "The session binding URL {session_binding_url} is not one of the session binding URLs \
         allowed on the credential provider {credential_provider_arn}."
    )
}

/// How an absent member another member's value makes required is refused, in the wording a
/// validation failure carries: the member, and what makes it required.
///
/// A requirement the model cannot express is the only part authored here. Everything else is
/// the framework's own rendering of an absent member — the envelope, the member path, the
/// `Member must not be null` requirement and the punctuation between them — so a requirement
/// one member's value puts on another is refused in the words every other absent member is
/// refused in, with the condition stated after the requirement.
///
/// The VALUE half is written exactly as this crate's framework-rendered refusals write it,
/// through the one seam that decides it ([`crate::service::withholds_submitted_value`]), and
/// dropped through the shared drop of that half
/// ([`::service_common::validation_message::valueless_clause`]): a member whose value is
/// credential material states none at all (`Value at '<member>' …`, neither the bytes a
/// request carried nor the `null` an absent member is written with), and every other member
/// keeps the `Value null` the framework writes for an absent one. So one member, absent,
/// reads the same whether the framework refused it or a handler did.
pub fn missing_member_message(member: &str, required_by: &str) -> String {
    let absent = ::aws_smithy_schema_server::Violation {
        path: member.to_string(),
        kind: ::aws_smithy_schema_server::ViolationKind::MissingRequiredMember,
        // The member was not there at all, so there is no value to state even for a member
        // whose value a clause would state.
        value: None,
        sensitive: false,
    };
    let stated = absent.message();
    let withheld = crate::service::withholds_submitted_value(member)
        .then(|| ::service_common::validation_message::valueless_clause(&absent))
        .flatten();
    let clause = format!("{} when {required_by}", withheld.unwrap_or(stated));
    ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause))
        .unwrap_or(clause)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCredentialbrokerAwstesseradataplaneState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCredentialbrokerAwstesseradataplaneState>)
}

#[cfg(test)]
mod refusal_wording_tests {
    use super::*;

    /// Every value `GrantType` declares, from the model
    /// (`smithy_query(query="shape",shape="GrantType")`): the refusal is worded the same way
    /// for whichever of them a request names.
    const EVERY_GRANT: [&str; 4] = [
        "AUTHORIZATION_CODE",
        "CLIENT_CREDENTIALS",
        "JWT_AUTHORIZATION_GRANT",
        "TOKEN_EXCHANGE",
    ];

    fn grant_set(grants: &[&str]) -> BTreeSet<String> {
        grants.iter().map(|grant| (*grant).to_string()).collect()
    }

    /// RULE: the refusal of a grant the provider does not allow quotes the grant from the
    /// request and lists, in brackets, the grants that provider does allow.
    #[test]
    fn the_refusal_names_the_refused_grant_and_the_allowed_set() {
        // Rows span how many grants the provider allows (none, one, two, every modelled one)
        // and which grant the request named.
        let rows: &[(&[&str], &str)] = &[
            (&[], ""),
            (&["CLIENT_CREDENTIALS"], "CLIENT_CREDENTIALS"),
            (
                &["TOKEN_EXCHANGE", "AUTHORIZATION_CODE"],
                "AUTHORIZATION_CODE, TOKEN_EXCHANGE",
            ),
            (
                &EVERY_GRANT,
                "AUTHORIZATION_CODE, CLIENT_CREDENTIALS, JWT_AUTHORIZATION_GRANT, TOKEN_EXCHANGE",
            ),
        ];
        for (allowed, rendered) in rows {
            let set = grant_set(allowed);
            for refused in EVERY_GRANT {
                let message = grant_type_not_allowed_message(refused, &set);
                let expected = format!(
                    "Grant type '{refused}' is not allowed for this credential provider. \
                     Allowed: [{rendered}]"
                );
                assert_eq!(
                    message, expected,
                    "case allowed={allowed:?} refused={refused:?}: expected {expected:?}, \
                     got {message:?}"
                );
            }
        }
    }

    /// RULE: a handler-authored refusal about an absent member states the value half exactly
    /// as the framework's own refusal of that member does — no value at all for a member whose
    /// value this crate withholds, the framework's `Value null` for every other member.
    #[test]
    fn an_absent_member_is_refused_with_the_value_half_its_member_earns() {
        // The conditions a handler states, spanning what makes one member required: the value
        // of an enumerated member, the presence of another member, and a condition naming two.
        const CONDITIONS: [&str; 3] = [
            "grantType is AUTHORIZATION_CODE",
            "grantType is TOKEN_EXCHANGE",
            "sessionBindingUrl is present",
        ];
        // Rows span both sides of the withholding rule: the two members it names
        // (src/service.rs), one of them inside the structure that holds it, and members it does
        // not name — including one whose name merely ENDS in a withheld one.
        let rows: &[(&str, bool)] = &[
            ("sessionUri", true),
            ("customState", true),
            ("session.sessionUri", true),
            ("credentialProviderArn", false),
            ("grantType", false),
            ("sessionBindingUrl", false),
            ("forceAuthentication", false),
            ("callerSessionUri", false),
        ];

        for (member, withheld) in rows {
            for condition in CONDITIONS {
                let message = missing_member_message(member, condition);
                let requirement =
                    format!("failed to satisfy constraint: Member must not be null when {condition}");
                let expected = if *withheld {
                    format!(
                        "1 validation error detected: Value at '{member}' {requirement}"
                    )
                } else {
                    format!(
                        "1 validation error detected: Value null at '{member}' {requirement}"
                    )
                };
                assert_eq!(
                    message, expected,
                    "case member={member:?} condition={condition:?}: expected {expected:?}, \
                     got {message:?}"
                );
                assert_eq!(
                    message.contains("Value null"),
                    !*withheld,
                    "case member={member:?} condition={condition:?}: a withheld member states \
                     no value half, got {message:?}"
                );
            }
        }
    }

    /// RULE: the allowed set is rendered in the store's own order, so one provider's refusal
    /// reads the same however its grants were supplied.
    #[test]
    fn the_allowed_set_renders_in_one_order() {
        let forwards = grant_set(&["CLIENT_CREDENTIALS", "TOKEN_EXCHANGE"]);
        let backwards = grant_set(&["TOKEN_EXCHANGE", "CLIENT_CREDENTIALS"]);
        let one = grant_type_not_allowed_message("AUTHORIZATION_CODE", &forwards);
        let other = grant_type_not_allowed_message("AUTHORIZATION_CODE", &backwards);
        assert_eq!(
            one, other,
            "case reordered allowed set: expected {one:?}, got {other:?}"
        );
    }
}

#[cfg(test)]
mod sensitive_record_tests {
    use super::*;

    /// The sensitive member a case holds a value in: every member of a stored record whose
    /// value the model marks `@sensitive` — `CustomState`, `CustomParameters`' own value
    /// shape and `AccessToken`
    /// (`smithy_query(query="shape", shape="CustomState,CustomParameters,AccessToken")`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Held {
        CustomState,
        CustomParameterValue,
        AccessToken,
    }

    /// Every one of them, so a record is driven once per member rather than for the one the
    /// report cited.
    const EVERY_HELD: [Held; 3] = [
        Held::CustomState,
        Held::CustomParameterValue,
        Held::AccessToken,
    ];

    /// The key a custom parameter is carried under. `CustomParameterKey` is NOT `@sensitive`,
    /// so which parameters a session carries stays readable.
    const PARAMETER_KEY: &str = "vendorFlow";

    /// A session carrying `value` in `held` and nothing in the other sensitive members, so one
    /// case's rendering shows exactly which member leaked it.
    fn session_holding(held: Held, value: &str) -> OAuthSession {
        let created_at = UNIX_EPOCH + Duration::from_secs(1_767_000_000);
        let mut session = OAuthSession::starting(
            session_uri("0123abcd"),
            credential_provider_arn(DEFAULT_REGION, "pool1", "consent"),
            "AKIDEXAMPLESTARTER",
            "https://handler.example.com/oauth/return",
            "https://emulator.invalid/consent?request_uri=0123abcd",
            created_at,
        )
        .requesting(
            vec!["read".to_string()],
            Vec::new(),
            Vec::new(),
            match held {
                Held::CustomParameterValue => {
                    BTreeMap::from([(PARAMETER_KEY.to_string(), value.to_string())])
                }
                _ => BTreeMap::new(),
            },
            match held {
                Held::CustomState => Some(value.to_string()),
                _ => None,
            },
        );
        if held == Held::AccessToken {
            session.state = SessionState::Completed;
            session.access_token = Some(value.to_string());
            session.expires_at = Some(created_at + MAX_CACHED_TOKEN_LIFETIME);
        }
        session
    }

    /// RULE: a record of this store reports THAT it holds a value the model marks
    /// `@sensitive` and never the value itself, so no `{:?}` of a session, of a held token or
    /// of the whole store carries one in cleartext.
    #[test]
    fn no_record_of_the_store_renders_a_sensitive_value() {
        // Rows span the shapes such a value takes: an opaque handle, a value carrying the
        // punctuation a record is rendered with, one as long as the longest `CustomState` the
        // model admits (len 1..2048), and one that reads like a field of the record itself.
        // Each is long enough to be found by name in a record; the shortest value the model
        // admits is covered by the invariant below, which no substring can satisfy by accident.
        let longest = "s".repeat(2048);
        let rows: [(&str, &str); 4] = [
            ("an opaque handle", "tie-me-to-request-42"),
            ("a value carrying a quote and a brace", "{\"nonce\":\"a\"b\"}"),
            ("the longest value the model admits", longest.as_str()),
            ("a value that reads like a field", "custom_state: Some(1)"),
        ];

        for (case, value) in rows {
            for held in EVERY_HELD {
                let session = session_holding(held, value);
                let mut store = ComAmazonawsCredentialbrokerAwstesseradataplaneState::default();
                store.insert_session(session.clone());
                store.cache_token(
                    TokenCacheKey::new(
                        &session.credential_provider_arn,
                        "AUTHORIZATION_CODE",
                        &session.scopes,
                        &[],
                        &[],
                    ),
                    CachedToken {
                        access_token: value.to_string(),
                        expires_at: session.created_at + MAX_CACHED_TOKEN_LIFETIME,
                        subject: session.session_uri.clone(),
                    },
                );

                for (record, rendered) in [
                    ("the session", format!("{session:?}")),
                    ("the whole store", format!("{store:?}")),
                ] {
                    assert!(
                        !rendered.contains(value),
                        "case {case:?} held={held:?} record={record:?}: a record must not carry \
                         a sensitive value, got {rendered:?}"
                    );
                    assert!(
                        rendered.contains(REDACTED),
                        "case {case:?} held={held:?} record={record:?}: a record states that it \
                         holds one, got {rendered:?}"
                    );
                }
            }
        }
    }

    /// RULE: a record of a session reads the SAME whatever sensitive value the session holds,
    /// so no part of that value reaches the record — including a value of the shortest length
    /// the model admits, which no substring search could tell from a field name.
    #[test]
    fn a_record_reads_the_same_whatever_sensitive_value_it_holds() {
        // Pairs span the bound and the bulk: the shortest value `CustomState` admits (len 1),
        // two ordinary values, and the shortest against the longest the model admits.
        let longest = "L".repeat(2048);
        let pairs: [(&str, &str, &str); 3] = [
            ("the shortest value the model admits", "z", "q"),
            ("two ordinary values", "state-alpha", "state-beta-longer"),
            ("the shortest against the longest", "z", longest.as_str()),
        ];
        for (case, one, other) in pairs {
            for held in EVERY_HELD {
                let holding_one = format!("{:?}", session_holding(held, one));
                let holding_other = format!("{:?}", session_holding(held, other));
                assert_eq!(
                    holding_one, holding_other,
                    "case {case:?} held={held:?}: a record must read the same for {one:?} and \
                     {other:?}, got {holding_one:?} and {holding_other:?}"
                );
            }
        }
    }

    /// RULE: only the sensitive HALF is dropped — a record still names the session, the
    /// provider, the addresses and which custom parameters it carries, so it stays a usable
    /// record of the state.
    #[test]
    fn a_record_keeps_every_value_the_model_does_not_mark_sensitive() {
        let session = session_holding(Held::CustomParameterValue, "secret-parameter-value");
        let rendered = format!("{session:?}");
        for kept in [
            session.session_uri.as_str(),
            session.credential_provider_arn.as_str(),
            session.session_binding_url.as_str(),
            session.authorization_url.as_str(),
            PARAMETER_KEY,
            "read",
        ] {
            assert!(
                rendered.contains(kept),
                "case kept={kept:?}: a record keeps the values the model does not mark \
                 sensitive, got {rendered:?}"
            );
        }
    }

    /// RULE: a record states the ABSENCE of a sensitive value as an absence, so a session
    /// holding no token is told apart from one that holds one.
    #[test]
    fn a_record_tells_a_held_value_from_an_absent_one() {
        let holding = session_holding(Held::AccessToken, "an-issued-token");
        let absent = session_holding(Held::CustomState, "an-opaque-state");
        let holding_rendered = format!("{holding:?}");
        let absent_rendered = format!("{absent:?}");
        for (case, rendered, member, expected) in [
            (
                "a session holding a token",
                &holding_rendered,
                "access_token",
                format!("Some(\"{REDACTED}\")"),
            ),
            (
                "a session holding none",
                &absent_rendered,
                "access_token",
                "None".to_string(),
            ),
            (
                "a session holding custom state",
                &absent_rendered,
                "custom_state",
                format!("Some(\"{REDACTED}\")"),
            ),
            (
                "a session holding no custom state",
                &holding_rendered,
                "custom_state",
                "None".to_string(),
            ),
        ] {
            let field = format!("{member}: {expected}");
            assert!(
                rendered.contains(&field),
                "case {case:?}: expected the record to carry {field:?}, got {rendered:?}"
            );
        }
    }

    /// RULE: a held token and a provider's key reference are rendered by the same seam, so no
    /// record of this store renders a credential a record beside it redacts.
    #[test]
    fn a_held_token_and_a_key_reference_are_redacted_too() {
        let token = CachedToken {
            access_token: "an-issued-token".to_string(),
            expires_at: UNIX_EPOCH + Duration::from_secs(1_767_003_600),
            subject: "subject-1".to_string(),
        };
        let rendered = format!("{token:?}");
        assert!(
            !rendered.contains(token.access_token.as_str())
                && rendered.contains(REDACTED)
                && rendered.contains(token.subject.as_str()),
            "case a held token: expected the token redacted and the identity kept, got \
             {rendered:?}"
        );

        let provider = CredentialProvider {
            arn: credential_provider_arn(DEFAULT_REGION, "pool1", "apikey"),
            kind: ProviderKind::ApiKey,
            allowed_grant_types: BTreeSet::new(),
            api_key: Some(ApiKeySecret {
                secret_arn: "arn:aws:secretsmanager:us-east-1:000000000000:secret:fixture"
                    .to_string(),
                json_key: Some("fixtureKey".to_string()),
            }),
            client_id: None,
            issuer: None,
            token_lifetime: DEFAULT_TOKEN_LIFETIME,
            allowed_session_binding_urls: Vec::new(),
        };
        let rendered = format!("{provider:?}");
        assert!(
            rendered.contains(&format!("api_key: Some(\"{REDACTED}\")"))
                && rendered.contains(provider.arn.as_str()),
            "case an API key provider: expected the key reference redacted and the provider \
             named, got {rendered:?}"
        );
    }
}
