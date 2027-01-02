// SPDX-License-Identifier: CC0-1.0

//! The access token of a DNS View, as this emulator holds it.
//!
//! An access token is what a DNS-over-HTTPS or DNS-over-TLS client presents to a Global
//! Resolver to be answered: it belongs to one DNS View, carries the value the client sends, and
//! stops authorizing queries at the instant it expires
//! (`smithy_query(query="shape",shape="AccessTokenItem")`). The record, the ids it is minted
//! under, the expiry a create resolves and the refusals that resolution settles live here, so
//! no operation of the resource can disagree about any of them.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{ResourceNotFoundException, ValidationException};

/// The ARN resource prefix of an access token.
pub const ACCESS_TOKEN_RESOURCE: &str = "access-token";

/// How this service's own refusal messages spell the access token resource kind — the API's
/// spelling, as [`super::GLOBAL_RESOLVER_KIND`] is for a resolver.
pub const ACCESS_TOKEN_KIND: &str = "AccessToken";

/// The leading characters of every access token id this service mints, and so of every
/// `ListAccessTokens` page token.
pub const ACCESS_TOKEN_ID_PREFIX: &str = "at-";

/// The most access tokens one DNS View holds at once.
///
/// The emulator's own ceiling, for the reason [`super::MAX_DNS_VIEWS_PER_RESOLVER`] states: a
/// create past it is the modelled `ServiceQuotaExceededException` (HTTP 402) rather than
/// unbounded growth of the store.
pub const MAX_ACCESS_TOKENS_PER_DNS_VIEW: usize = 100;

/// The member a refusal of a request's expiry attributes itself to.
pub const EXPIRES_AT_MEMBER: &str = "expiresAt";

/// The shortest life a token may be given, counted from its creation
/// (`CreateAccessTokenInput$expiresAt`: "Tokens can have a minimum expiration of 30 days and
/// maximum of 365 days from creation").
pub const MIN_ACCESS_TOKEN_LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The longest life a token may be given, from the same sentence.
pub const MAX_ACCESS_TOKEN_LIFETIME: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// How many characters a minted token value carries.
///
/// `AccessTokenValue` bounds the value at 100 characters and states no form for it, so the
/// length is this emulator's own: long enough not to be guessable, and well inside that bound.
const ACCESS_TOKEN_VALUE_CHARACTERS: usize = 64;

/// `TokenStatus` — the operational status of an access token
/// (`smithy_query(query="shape",shape="TokenStatus")`: CREATING | OPERATIONAL | DELETING).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenStatus {
    /// `CREATING` — the token is being provisioned and does not answer queries yet.
    Creating,
    /// `OPERATIONAL` — the token authorizes queries of its DNS View.
    Operational,
    /// `DELETING` — the token is being withdrawn.
    Deleting,
}

impl TokenStatus {
    /// The value this status serializes as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Creating => "CREATING",
            Self::Operational => "OPERATIONAL",
            Self::Deleting => "DELETING",
        }
    }
}

/// An access token under a DNS View, as this emulator holds it.
///
/// `Debug` is written rather than derived, for the reason [`AccessToken::value`] states.
#[derive(Clone)]
pub struct AccessToken {
    /// `id`.
    pub id: String,
    /// `arn`.
    pub arn: String,
    /// `dnsViewId` — the view this token answers queries of.
    pub dns_view_id: String,
    /// `globalResolverId` — the resolver that view belongs to, read off the view when the
    /// token is minted, so a read of the token needs no second lookup to report it.
    pub global_resolver_id: String,
    /// `name`.
    pub name: Option<String>,
    /// `clientToken` — the caller's, or the one this service minted for it.
    pub client_token: String,
    /// `value` — the secret a DoH or DoT client presents. `@sensitive` in the model, which is
    /// why this record's `Debug` leaves it out: a record that reached a log or a trace would
    /// otherwise carry the value with it.
    pub value: String,
    /// `status`.
    pub status: TokenStatus,
    /// `createdAt`.
    pub created_at: SystemTime,
    /// `updatedAt`.
    pub updated_at: SystemTime,
    /// `expiresAt` — the instant the token stops authorizing queries.
    pub expires_at: SystemTime,
    /// When the clock owes this token its terminal status.
    pub operational_at: SystemTime,
    /// The tags the create request carried.
    pub tags: BTreeMap<String, String>,
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessToken")
            .field("id", &self.id)
            .field("arn", &self.arn)
            .field("dns_view_id", &self.dns_view_id)
            .field("global_resolver_id", &self.global_resolver_id)
            .field("name", &self.name)
            .field("status", &self.status)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl AccessToken {
    /// The access token counterpart of [`super::GlobalResolver::settle`]: a token being
    /// provisioned reports `CREATING` until the instant stored on the record falls due.
    pub(super) fn settle(&mut self, now: SystemTime) {
        if self.status == TokenStatus::Creating && now >= self.operational_at {
            self.status = TokenStatus::Operational;
            self.updated_at = self.operational_at;
        }
    }

    /// Whether this record is the one `CreateAccessToken` would mint for a request naming
    /// `dns_view_id`, `name`, `expires_at` and `tags` — the comparison an idempotent replay
    /// makes before answering with it, so a `clientToken` reused with DIFFERENT parameters
    /// conflicts instead of quietly answering with the first call's token.
    ///
    /// A request naming no expiry asks for the default, so it matches a record carrying the
    /// expiry this service would have given it ([`access_token_expiry`]).
    pub fn matches_create(
        &self,
        dns_view_id: &str,
        name: Option<&str>,
        expires_at: Option<SystemTime>,
        tags: &BTreeMap<String, String>,
    ) -> bool {
        let asked = expires_at.unwrap_or(self.created_at + MIN_ACCESS_TOKEN_LIFETIME);
        self.dns_view_id == dns_view_id
            && self.name.as_deref() == name
            && self.expires_at == asked
            && &self.tags == tags
    }
}

/// An access token id for sequence number `sequence`, under the constraint
/// [`super::resolver_id`] states.
pub fn access_token_id(sequence: u64) -> String {
    format!("{ACCESS_TOKEN_ID_PREFIX}{sequence:012x}")
}

/// The modelled 404 for an access token id that names nothing in the store, in the wording
/// every path of this service that resolves a resource by its own id answers with
/// ([`super::not_found`]).
pub fn access_token_not_found(id: &str) -> ResourceNotFoundException {
    super::not_found(ACCESS_TOKEN_KIND, id)
}

/// The instant a token created at `created_at` expires at, or the modelled 400 for an expiry
/// outside the documented window.
///
/// "Tokens can have a minimum expiration of 30 days and maximum of 365 days from creation"
/// (`CreateAccessTokenInput$expiresAt`), so an instant outside that window is refused rather
/// than stored. `expiresAt` is optional on the input and REQUIRED on every output, so a request
/// naming none is given the shortest life the sentence admits — the floor is the documented
/// bound, the choice of it is this emulator's, and it is the safest default for a value that
/// authorizes queries.
///
/// The window is the documented one; the SENTENCE the refusal states is this service's own, no
/// recording of this refusal class having stated AWS's, so it names the member and the two
/// bounds and nothing of the request.
pub fn access_token_expiry(
    created_at: SystemTime,
    asked: Option<SystemTime>,
) -> Result<SystemTime, ValidationException> {
    let Some(asked) = asked else {
        return Ok(created_at + MIN_ACCESS_TOKEN_LIFETIME);
    };
    let window = (
        created_at + MIN_ACCESS_TOKEN_LIFETIME,
        created_at + MAX_ACCESS_TOKEN_LIFETIME,
    );
    if asked < window.0 || asked > window.1 {
        return Err(super::field_validation(
            EXPIRES_AT_MEMBER,
            format!(
                "must be between {} and {} days from creation",
                MIN_ACCESS_TOKEN_LIFETIME.as_secs() / (24 * 60 * 60),
                MAX_ACCESS_TOKEN_LIFETIME.as_secs() / (24 * 60 * 60)
            ),
        ));
    }
    Ok(asked)
}

/// A fresh token value for `CreateAccessToken`.
///
/// The value is a secret handed to a caller — a DoH or DoT client presents it to be answered —
/// but it is NOT a credential of this emulator and must never be accepted as one. Nothing in a
/// service may construct a secret itself, so the value is cut from one minted by the single
/// component that generates secrets, the emulator's credential store, which is then removed
/// from that store again: the caller gets the secret, the emulator keeps no credential it would
/// accept, and nothing accumulates per call. Only the alphanumeric characters of that secret
/// are kept, the store's alphabet also holding characters a DNS client would have to escape.
///
/// `None` when the store minted no secret with [`ACCESS_TOKEN_VALUE_CHARACTERS`] usable
/// characters, which leaves the operation to refuse rather than report a value it made up.
pub fn mint_access_token_value(store: &::emulator_server::CredentialStore) -> Option<String> {
    let minted = store.create(&::emulator_server::aws_credentials::AWS_SESSION);
    let value: String = minted
        .secret(::emulator_server::aws_credentials::SESSION_TOKEN)
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(ACCESS_TOKEN_VALUE_CHARACTERS)
        .collect();
    // The token value is not a credential of this emulator; see above.
    let _ = store.delete(&minted.id);
    (value.chars().count() == ACCESS_TOKEN_VALUE_CHARACTERS).then_some(value)
}
