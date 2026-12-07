// SPDX-License-Identifier: CC0-1.0

//! The HOSTED sign-in of a user pool's domain: the browser session its sign-in
//! pages establish, the single-use authorization code they hand a client, and the
//! proof-key check that code's redemption is bound by.
//!
//! A user pool domain "hosts managed login, an authorization server and web server
//! for authentication in your application" (`CreateUserPoolDomain` in this service's
//! model), so a pool that holds a domain serves the browser-facing half of OAuth 2.0
//! beside the OAuth2 endpoints of [`crate::service::oauth2`]: the authorization
//! endpoint hands out a grant, the sign-in pages authenticate the user that
//! authorizes it, and the token endpoint exchanges it. What is STORED for that is
//! here, in one place, so the pages and the token endpoint cannot disagree about
//! what a code authorizes:
//!
//! * an [`AuthorizationCode`] — "the authorization code ... can be exchanged for
//!   user pool tokens by your app" (RFC 6749 §4.1, Amazon Cognito Developer Guide,
//!   "Authorize endpoint") — recorded against the app client, the user, the
//!   redirect it was issued for, the scopes it grants and the proof key the
//!   exchange has to present. It is redeemable ONCE: "the authorization code grant
//!   ... code can only be used one time" (RFC 6749 §4.1.2: "the client MUST NOT use
//!   the authorization code more than once"), which [`redeem_authorization_code`]
//!   enforces by removing it.
//! * a [`HostedSession`] — the browser session a completed hosted sign-in
//!   establishes, which is what makes a second visit to the authorization endpoint
//!   single sign-on and what `/logout` ends.
//!
//! Both stores are BOUNDED and swept against the clock, like every other store a
//! caller can grow here: an expired entry is gone whether or not anything has swept
//! it, and the oldest are evicted at the ceiling.
//!
//! A child module of [`super`] rather than more of `state.rs`: the hosted sign-in is
//! one concern, read by the pages that serve it and by the grant that redeems it.

use super::*;

/// How long an authorization code a hosted sign-in hands out stays redeemable.
///
/// "Authorization codes are valid for five minutes" (Amazon Cognito Developer
/// Guide, "Authorize endpoint"), after which the code authorizes nothing and the
/// exchange is refused as the invalid grant it is.
pub const AUTHORIZATION_CODE_LIFETIME: Duration = Duration::from_secs(5 * 60);

/// How long the browser session a hosted sign-in establishes lasts.
///
/// "Your user's session cookie ... is valid for one hour" (Amazon Cognito Developer
/// Guide, "Using the hosted UI and federation endpoints"), so a visit to the
/// authorization endpoint inside that hour is signed in already and one after it
/// signs in again.
pub const HOSTED_SESSION_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// The most unredeemed authorization codes this emulator holds; the ones expiring
/// soonest are evicted past it. One is recorded per hosted sign-in, and each is
/// removed when it is redeemed.
const MAX_AUTHORIZATION_CODES: usize = 10_000;

/// The most live hosted sessions this emulator holds, bounded for the same reason
/// and evicted the same way.
const MAX_HOSTED_SESSIONS: usize = 10_000;

/// How many characters the opaque values of this plane carry: an authorization code
/// and a hosted session id are both credentials a browser carries, so each is a
/// random value of this length drawn from the store's own generator
/// ([`random_token`]).
const OPAQUE_VALUE_LENGTH: usize = 32;

/// The `code_challenge_method` values an authorization request may state, which is
/// what the exchange's `code_verifier` is checked under (RFC 7636 §4.2): the SHA-256
/// transform, and the plain one.
pub const PKCE_METHOD_S256: &str = "S256";
/// See [`PKCE_METHOD_S256`]. The default when a request states a challenge and no
/// method: "plain" is the default transformation (RFC 7636 §4.3).
pub const PKCE_METHOD_PLAIN: &str = "plain";

/// One authorization code a pool's hosted sign-in pages handed out, and everything
/// its redemption at the token endpoint is judged against.
#[derive(Debug, Clone)]
pub struct AuthorizationCode {
    /// The pool whose authorization server issued it.
    pub user_pool_id: String,
    /// The app client it was issued to: "the client MUST NOT use the authorization
    /// code more than once" and the token endpoint "ensure[s] that the authorization
    /// code was issued to the authenticated confidential client" (RFC 6749 §4.1.3),
    /// so a code presented by another app client of the same pool authorizes nothing.
    pub client_id: String,
    /// The stored user that authorized it.
    pub username: String,
    /// The `redirect_uri` the authorization request stated, which the exchange has to
    /// state identically (RFC 6749 §4.1.3).
    pub redirect_uri: String,
    /// Whether the authorization request STATED that address, rather than being answered
    /// at the app client's own default: "`redirect_uri` REQUIRED, if the `redirect_uri`
    /// parameter was included in the authorization request" (RFC 6749 §4.1.3), so what the
    /// exchange owes is read from what the authorization request said.
    pub redirect_uri_stated: bool,
    /// The scopes this grant authorizes, in the order the request asked for them.
    pub scopes: Vec<String>,
    /// The `code_challenge` the authorization request stated, where it stated one
    /// (RFC 7636 §4.3), and `None` for a request that made no proof-key exchange.
    pub code_challenge: Option<String>,
    /// The transformation that challenge was computed under
    /// ([`PKCE_METHOD_S256`], [`PKCE_METHOD_PLAIN`]).
    pub code_challenge_method: String,
    /// When the code was issued, and the instant the clock expires it at.
    pub issued_at: SystemTime,
    pub expires_at: SystemTime,
}

/// The browser session a completed hosted sign-in established.
#[derive(Debug, Clone)]
pub struct HostedSession {
    /// The pool the user signed in to: a session of one pool's hosted pages signs
    /// nobody in to another's.
    pub user_pool_id: String,
    /// The stored user that signed in.
    pub username: String,
    /// When the session was established, and the instant the clock ends it at.
    pub started_at: SystemTime,
    pub expires_at: SystemTime,
}

/// What a password presented to a pool's hosted sign-in page proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostedSignIn {
    /// The credential is this user's and nothing further is owed: the stored
    /// username that signed in.
    Complete(String),
    /// The name and the password together name no user that may sign in: a name no
    /// user of the pool holds, and a password that is not the stored one.
    IncorrectCredentials,
    /// The credential is proved and the sign-in still owes a challenge — a new
    /// password, or a second factor — which these pages do not serve, so no grant is
    /// issued.
    FurtherChallenge,
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// What the password `password` presented for `username` to the hosted sign-in
    /// pages of `user_pool_id` proves, as of `now`.
    ///
    /// The STORED credential is compared FIRST, and a name no user of the pool holds and
    /// a password that is not the stored one are the one answer, so nothing here says
    /// whether the name exists. A user whose credential IS proved and whose own state
    /// owes a challenge these pages do not serve — a registration it never confirmed, a
    /// password reset Amazon Cognito is waiting on, a new password it owes, or the second
    /// factor its pool and its activated factors decide ([`UserPool::second_factor`],
    /// through
    /// [`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::sign_in_after_password`])
    /// — completes no sign-in here; a DEACTIVATED user completes none either, since it
    /// authorizes nothing while it stays deactivated, whatever credential it presents.
    ///
    /// Only the ORDER differs from the API's own password sign-in, which reads the user's
    /// state before the credential so that its error CODE cannot tell a caller whether
    /// the password was right (`crate::ops::initiate_auth`): these pages answer one page
    /// either way, so nothing is disclosed by comparing the credential first.
    ///
    /// A pure READ: the stored credential is compared and nothing is written.
    #[must_use]
    pub fn hosted_password_sign_in(
        &self,
        user_pool_id: &str,
        username: &str,
        password: &str,
        now: SystemTime,
    ) -> HostedSignIn {
        let Some(pool) = self.pool(user_pool_id) else {
            return HostedSignIn::IncorrectCredentials;
        };
        let Some(user) = pool.user(username) else {
            return HostedSignIn::IncorrectCredentials;
        };
        if user.password.as_deref() != Some(password) || !user.enabled {
            return HostedSignIn::IncorrectCredentials;
        }
        if user.status == UserStatus::Unconfirmed || user.status == UserStatus::ResetRequired {
            return HostedSignIn::FurtherChallenge;
        }
        let stored_username = user.username.clone();
        match self.sign_in_after_password(user_pool_id, &stored_username, None, now) {
            Some(PasswordVerified::Complete) => HostedSignIn::Complete(stored_username),
            _ => HostedSignIn::FurtherChallenge,
        }
    }

    /// Record `code` and answer the opaque value the client redeems it by.
    ///
    /// The value is minted by the store's own generator, so nothing about the grant
    /// can be read out of it; the codes the clock has expired are swept first and the
    /// ones expiring soonest are evicted at [`MAX_AUTHORIZATION_CODES`], so repeated
    /// sign-ins cannot grow this store without limit.
    pub fn issue_authorization_code(&mut self, code: AuthorizationCode) -> String {
        let now = code.issued_at;
        self.authorization_codes
            .retain(|_, held| held.expires_at > now);
        evict_oldest_until(
            &mut self.authorization_codes,
            MAX_AUTHORIZATION_CODES.saturating_sub(1),
            |held| held.expires_at,
        );
        let value = random_token(OPAQUE_VALUE_LENGTH);
        self.authorization_codes.insert(value.clone(), code);
        value
    }

    /// Take the grant `code` authorizes as of `now`, REMOVING it: a code is
    /// redeemable once, so a second exchange of the same value — and one of a value
    /// this authorization server never issued — resolves nothing.
    ///
    /// A code the clock has expired resolves nothing either, and is taken out of the
    /// store with the same write, since the clock had already ended it.
    pub fn redeem_authorization_code(
        &mut self,
        code: &str,
        now: SystemTime,
    ) -> Option<AuthorizationCode> {
        let held = self.authorization_codes.remove(code)?;
        (held.expires_at > now).then_some(held)
    }

    /// Start `session` and answer the opaque id the browser carries it by, bounded and
    /// swept exactly as the codes are.
    pub fn start_hosted_session(&mut self, session: HostedSession) -> String {
        let now = session.started_at;
        self.hosted_sessions
            .retain(|_, held| held.expires_at > now);
        evict_oldest_until(
            &mut self.hosted_sessions,
            MAX_HOSTED_SESSIONS.saturating_sub(1),
            |held| held.expires_at,
        );
        let id = random_token(OPAQUE_VALUE_LENGTH);
        self.hosted_sessions.insert(id.clone(), session);
        id
    }

    /// The live hosted session `id` names as of `now`, or `None` when this emulator
    /// holds none under that id or the clock has ended the one it holds.
    ///
    /// A pure READ: an expired session is computed as gone rather than swept, so
    /// asking changes nothing a later caller sees.
    #[must_use]
    pub fn hosted_session(&self, id: &str, now: SystemTime) -> Option<&HostedSession> {
        self.hosted_sessions
            .get(id)
            .filter(|held| held.expires_at > now)
    }

    /// The pool and the user an access token identifies at the pool's USER-INFO endpoint, as
    /// of `now`, or `None` for a token that identifies none there.
    ///
    /// The user-info endpoint is the OpenID Connect one: "the UserInfo Endpoint is an OAuth
    /// 2.0 Protected Resource ... that returns Claims about the authenticated End-User" and
    /// the access token presented to it is one issued for the `openid` scope (OpenID Connect
    /// Core §5.3), so an access token of a HOSTED grant reads the claims with the scopes that
    /// grant authorized — it was never issued the self-service scope the API's own operations
    /// require ([`TokenRecord::authorizes_user_self_service`], which is the reading those
    /// operations share). A token of a sign-in made through this API carries that scope and
    /// reads them too.
    ///
    /// Everything else about the token is read exactly as the self-service reading reads it,
    /// in the same order: the pool, the app client, the stored user and its own state, and
    /// last the token's own revocation and lifetime. A token issued to an APP CLIENT rather
    /// than to a user identifies no user at all.
    ///
    /// A pure READ: an expired token is refused where it stands rather than swept.
    #[must_use]
    pub fn openid_claims_user(
        &self,
        access_token: &str,
        now: SystemTime,
    ) -> Option<(&UserPool, &User)> {
        let record = self.issued_tokens.get(access_token)?;
        if record.kind != TokenKind::Access {
            return None;
        }
        let authorized = record
            .scopes
            .iter()
            .any(|scope| scope == OPENID_SCOPE || scope == USER_ADMIN_SCOPE);
        if !authorized {
            return None;
        }
        if record.revoked || record.expires_at <= now {
            return None;
        }
        let pool = self.pool(&record.user_pool_id)?;
        if !pool.clients.contains_key(&record.client_id) {
            return None;
        }
        let user = pool.user(&record.username)?;
        if user.sub != record.sub || !user.enabled || user.status == UserStatus::Unconfirmed {
            return None;
        }
        Some((pool, user))
    }

    /// End the hosted session `id`, answering the session that was ended where one
    /// was held: what `/logout` does to the browser's session.
    pub fn end_hosted_session(&mut self, id: &str) -> Option<HostedSession> {
        self.hosted_sessions.remove(id)
    }

    /// Issue the token triple the authorization code `code` is exchanged for: the
    /// access and identity tokens of the sign-in that authorized it, authorized for
    /// the scopes that grant carries, and the refresh token the client refreshes
    /// them with.
    ///
    /// Identical to the triple a password sign-in of the same user and app client
    /// mints ([`Self::issue_tokens`], whose claim building it shares) but for those
    /// scopes: "the authorization code grant ... can be exchanged for user pool
    /// tokens" (Amazon Cognito Developer Guide, "Token endpoint"), and the tokens it
    /// is exchanged for are the pool's own.
    ///
    /// No pre-token-generation function runs for it: this exchange is answered
    /// outside the operation walk, so the tokens carry the claims the pool's stored
    /// configuration states and nothing a function would have overridden \u2014 the same
    /// reading the refresh grant of the same endpoint applies.
    ///
    /// `None` when the pool, the app client or the user is gone, or when no token
    /// could be signed \u2014 never a token nothing signed.
    pub fn issue_authorized_code_tokens(
        &mut self,
        code: &AuthorizationCode,
        now: SystemTime,
        credentials: &::emulator_server::CredentialStore,
    ) -> Option<AuthenticationResultType> {
        let refresh_token = mint_refresh_token(credentials, self.refresh_token_key())?;
        let overrides = lambda_triggers::TokenOverrides::default();
        self.mint_tokens(
            &code.user_pool_id,
            &code.client_id,
            &code.username,
            now,
            Some(refresh_token),
            None,
            &overrides,
            None,
            Some(&code.scopes),
        )
    }

    /// Issue the access and identity tokens an IMPLICIT grant hands a browser
    /// directly: "`implicit` \u2014 Issue the access token (and, optionally, ID token,
    /// based on scopes) directly to your user" (`CreateUserPoolClient.
    /// AllowedOAuthFlows` in this service's model).
    ///
    /// The same tokens the code exchange mints, authorized for the same scopes, and
    /// NO refresh token: that flow "does not return a refresh token" (RFC 6749
    /// §4.2.2 defines no such parameter for it), so none is minted and none is
    /// recorded.
    pub fn issue_implicit_grant_tokens(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        scopes: &[String],
        now: SystemTime,
    ) -> Option<AuthenticationResultType> {
        let overrides = lambda_triggers::TokenOverrides::default();
        self.mint_tokens(
            user_pool_id,
            client_id,
            username,
            now,
            None,
            None,
            &overrides,
            None,
            Some(scopes),
        )
    }
}

/// Whether the `code_verifier` an exchange presents satisfies the `code_challenge`
/// the authorization request stated (RFC 7636 §4.6).
///
/// A grant that stated no challenge made no proof-key exchange, so nothing is owed
/// and a verifier presented beside it proves nothing either way. A grant that stated
/// one is redeemable only by the verifier it was derived from: under `S256` the
/// challenge is `BASE64URL(SHA256(ASCII(code_verifier)))` with no padding, and under
/// `plain` the challenge IS the verifier. A method this server does not know
/// satisfies nothing — it was never issued ([`PKCE_METHOD_S256`],
/// [`PKCE_METHOD_PLAIN`] are the two it issues).
#[must_use]
pub fn proof_key_satisfied(code: &AuthorizationCode, verifier: Option<&str>) -> bool {
    let Some(challenge) = code.code_challenge.as_deref() else {
        return true;
    };
    let Some(verifier) = verifier else {
        return false;
    };
    let computed = match code.code_challenge_method.as_str() {
        PKCE_METHOD_S256 => proof_key_digest(verifier),
        PKCE_METHOD_PLAIN => verifier.to_string(),
        _ => return false,
    };
    // Compared in constant time, as every other presented credential of this crate
    // is, so a rejected verifier says nothing about how much of it matched.
    computed.len() == challenge.len()
        && bool::from(::subtle::ConstantTimeEq::ct_eq(
            computed.as_bytes(),
            challenge.as_bytes(),
        ))
}

/// `BASE64URL(SHA256(ASCII(verifier)))`, unpadded: the `S256` transformation of
/// RFC 7636 §4.2.
fn proof_key_digest(verifier: &str) -> String {
    use ::sha2::Digest as _;
    let digest = ::sha2::Sha256::digest(verifier.as_bytes());
    base64_url_unpadded(&digest)
}

/// `digest` in the base64url alphabet with the padding RFC 7515 §2 strips, which is
/// the encoding both the proof key and the JOSE segments of this crate are spelled
/// in.
fn base64_url_unpadded(bytes: &[u8]) -> String {
    use ::base64::Engine as _;
    ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}
