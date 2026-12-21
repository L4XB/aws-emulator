// SPDX-License-Identifier: CC0-1.0

//! Choice-based sign-in: which first authentication factor a `USER_AUTH` flow
//! presents, and what the response that answers the challenge presenting it
//! proves.
//!
//! "`USER_AUTH` — The entry point for choice-based authentication"
//! (`InitiateAuth.AuthFlow` in this service's model), whose `AuthParameters` are
//! "`USERNAME` (required)" and "`PREFERRED_CHALLENGE`. If you don't provide a
//! value for `PREFERRED_CHALLENGE`, Amazon Cognito responds with the
//! `AvailableChallenges` parameter that specifies the available sign-in methods"
//! (`InitiateAuth.AuthParameters`). So the sign-in either serves the challenge
//! the request ASKED for, or asks the caller to choose with `SELECT_CHALLENGE`
//! and lists what it may choose between.
//!
//! The flow is enabled by `ALLOW_USER_AUTH` alone: it "covers username-password,
//! secure remote password (SRP), passwordless, and passkey authentication. This
//! authentiation flow can do username-password and SRP authentication without
//! other `ExplicitAuthFlows` permitting them. For example users can complete an
//! SRP challenge through `USER_AUTH` without the flow `USER_SRP_AUTH` being
//! active for the app client" (`CreateUserPoolClient.ExplicitAuthFlows`), so a
//! challenge of this flow is served to an app client that enables no other one.
//!
//! Each challenge is answered with what the model documents for it
//! (`ChallengeResponses`): `PASSWORD` with the password itself, `PASSWORD_SRP`
//! with "the initial SRP secret as `SRP_A`" — which is answered with the
//! `PASSWORD_VERIFIER` challenge the user's own secure-remote-password exchange
//! serves ([`super::user_srp_auth`]) — and a one-time-password factor by
//! delivering the code and asking for it back. A response to `SELECT_CHALLENGE`
//! names the challenge it is answering in its `ANSWER` and carries that
//! challenge's own entries beside it.
//!
//! One concern of [`super`]'s store, in its own file: both sign-in operations and
//! both challenge-response operations reach the rules here as `crate::state::…`,
//! so no two of them can offer or judge a different set of factors.

use super::*;

/// `ChallengeNameType`'s entry point of choice-based authentication: the
/// challenge that asks the caller WHICH factor to present, listed in the
/// response's `AvailableChallenges`.
pub const SELECT_CHALLENGE: &str = "SELECT_CHALLENGE";

/// `ChallengeNameType`'s password challenge: `"ChallengeName": "PASSWORD",
/// "ChallengeResponses": {"USERNAME": "[username]", "PASSWORD": "[password]"}`
/// (`ChallengeResponses` in this service's model).
pub const PASSWORD_CHALLENGE: &str = "PASSWORD";

/// `ChallengeNameType`'s secure-remote-password challenge: `"ChallengeName":
/// "PASSWORD_SRP", "ChallengeResponses": {"USERNAME": "[username]", "SRP_A":
/// "[SRP_A]"}` (`ChallengeResponses` in this service's model).
pub const PASSWORD_SRP_CHALLENGE: &str = "PASSWORD_SRP";

/// `ChallengeNameType`'s SMS one-time-password challenge.
pub const SMS_OTP_CHALLENGE: &str = "SMS_OTP";

/// `ChallengeNameType`'s passkey challenge.
pub const WEB_AUTHN_CHALLENGE: &str = "WEB_AUTHN";

/// The `ChallengeResponses` entry the password challenge is answered with.
pub const PASSWORD_RESPONSE: &str = "PASSWORD";

/// The `ChallengeResponses` entry the passkey challenge is answered with:
/// `"ChallengeName": "WEB_AUTHN", "ChallengeResponses": {"USERNAME":
/// "[username]", "CREDENTIAL": "[AuthenticationResponseJSON]"}`
/// (`ChallengeResponses` in this service's model).
pub const CREDENTIAL_RESPONSE: &str = "CREDENTIAL";

/// The `ChallengeParameters` entry a served passkey challenge carries the
/// credential request options in, as the JSON text of a
/// `PublicKeyCredentialRequestOptions` ([`CredentialRequest::options`]): what
/// the caller hands its passkey provider to produce the assertion that answers
/// the challenge.
pub const CREDENTIAL_REQUEST_OPTIONS_PARAMETER: &str = "CREDENTIAL_REQUEST_OPTIONS";

/// The `AuthParameters` entry a `USER_AUTH` request names the challenge it wants
/// in: "`PREFERRED_CHALLENGE`. If you don't provide a value for
/// `PREFERRED_CHALLENGE`, Amazon Cognito responds with the `AvailableChallenges`
/// parameter" (`InitiateAuth.AuthParameters` in this service's model).
pub const PREFERRED_CHALLENGE_PARAMETER: &str = "PREFERRED_CHALLENGE";

/// `AuthFlowType`'s choice-based entry point: "USER_AUTH — The entry point for
/// choice-based authentication" (`InitiateAuth.AuthFlow` in this service's
/// model), which is also the flow a refusal of it names
/// ([`auth_flow_not_enabled_message`]).
pub const USER_AUTH_FLOW: &str = "USER_AUTH";

/// The sentence a challenge RESPONSE refuses an answer of the choice-based
/// sign-in with when the app client no longer enables the flow those challenges
/// belong to: the answer asks for a flow that client is not configured for, which
/// is the sentence the flow's own entry point carries
/// ([`auth_flow_not_enabled_message`]).
#[must_use]
pub fn choice_flow_not_enabled_message() -> String {
    auth_flow_not_enabled_message(USER_AUTH_FLOW)
}

/// The challenges that present the first authentication factor `factor`, in the
/// order a sign-in offers them.
///
/// `AuthFactorType` names the FACTOR a user is configured for, while
/// `ChallengeNameType` names the challenge that presents it, and the password
/// factor is presented by two of them: "available challenges are `PASSWORD`,
/// `PASSWORD_SRP`, `EMAIL_OTP`, `SMS_OTP`, and `WEB_AUTHN`"
/// (`ChallengeResponses` in this service's model) — the password sent in the
/// response, or the secure-remote-password exchange that sends no password at
/// all. The SRP form is offered first, since it is the one that carries no
/// password over the wire. A factor that presents no first-factor challenge —
/// the software token, which "can only be used as an MFA factor"
/// (`ConfiguredUserAuthFactors`) — offers none.
#[must_use]
pub fn first_auth_challenges_of(factor: &str) -> &'static [&'static str] {
    match factor {
        PASSWORD_AUTH_FACTOR => &[PASSWORD_SRP_CHALLENGE, PASSWORD_CHALLENGE],
        EMAIL_OTP_AUTH_FACTOR => &[EMAIL_OTP_CHALLENGE],
        SMS_OTP_AUTH_FACTOR => &[SMS_OTP_CHALLENGE],
        WEB_AUTHN_AUTH_FACTOR => &[WEB_AUTHN_CHALLENGE],
        _ => &[],
    }
}

/// The `ChallengeParameters` of a challenge whose one-time password was
/// DELIVERED: the medium it travelled over and the stored address it went to,
/// masked, which is how this API reports every code it sent.
///
/// Every challenge of this service that delivers a code reports it here — the
/// first-factor challenge a sign-in serves itself, the one a `SELECT_CHALLENGE`
/// response starts, and the MFA factors ([`mfa_challenge_parameters`]) — so one
/// delivered code is reported the same way whichever call delivered it.
#[must_use]
pub fn delivered_code_challenge_parameters(code: &VerificationCode) -> HashMap<String, String> {
    let mut challenge_parameters = HashMap::new();
    if let Some(delivery) = code.delivery_details() {
        if let Some(medium) = delivery.delivery_medium {
            challenge_parameters.insert(CODE_DELIVERY_DELIVERY_MEDIUM.to_string(), medium);
        }
        if let Some(destination) = delivery.destination {
            challenge_parameters.insert(CODE_DELIVERY_DESTINATION.to_string(), destination);
        }
    }
    challenge_parameters
}

impl UserPool {
    /// The challenges `user` may choose between in a choice-based sign-in of this
    /// pool, as the `AvailableChallenges` of a `SELECT_CHALLENGE` response lists
    /// them: "this response parameter lists the available authentication
    /// challenges that users can select from in choice-based authentication"
    /// (`InitiateAuth.AvailableChallenges` in this service's model).
    ///
    /// A challenge is offered when the USER is set up to present the factor
    /// behind it ([`User::configures_auth_factor`]) and the POOL admits that
    /// factor as a first one — `SignInPolicyType.AllowedFirstAuthFactors` being
    /// "the sign-in methods that a user pool supports as the first factor"
    /// ([`UserPool::allows_first_auth_factor`]) — so the list is what this user
    /// really can sign in with here, in the order the model declares the factors
    /// in ([`AUTH_FACTOR_ORDER`]).
    ///
    /// A PURE read of the stored pool and user.
    #[must_use]
    pub fn available_first_auth_challenges(&self, user: &User) -> Vec<String> {
        AUTH_FACTOR_ORDER
            .iter()
            .filter(|factor| {
                user.configures_auth_factor(factor) && self.allows_first_auth_factor(factor)
            })
            .flat_map(|factor| first_auth_challenges_of(factor))
            .map(|challenge| (*challenge).to_string())
            .collect()
    }
}

/// What a response to a challenge of the choice-based sign-in ANSWERED.
#[derive(Debug, Clone)]
pub enum AnsweredChoice {
    /// The first factor the challenge presented is PROVED — the user's password,
    /// or a passkey registered to it — and this is what the sign-in still owes
    /// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::sign_in_after_password`]
    /// and
    /// [`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::sign_in_after_passkey`]),
    /// exactly as a sign-in that sent the password directly owes it.
    FirstFactorProved(PasswordVerified),
    /// The secure-remote-password exchange is served: the
    /// `ChallengeParameters` of the `PASSWORD_VERIFIER` challenge that asks for
    /// the claim, whose continuation is already held
    /// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::start_user_srp_exchange`]).
    PasswordVerifier {
        challenge_parameters: HashMap<String, String>,
    },
    /// A one-time password was DELIVERED, so the challenge that asks for it back
    /// is outstanding: its name, what it reports about the delivery, and the code
    /// itself, which the calling operation hands to the pool's own sender.
    Delivered {
        challenge_name: String,
        challenge_parameters: HashMap<String, String>,
        code: VerificationCode,
    },
    /// The passkey challenge is SERVED: the selection named the passkey factor
    /// and presented no assertion, so what is outstanding is the `WEB_AUTHN`
    /// challenge itself — the ceremony this answer minted
    /// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::start_web_authn_challenge`]),
    /// and the `ChallengeParameters` carrying the credential request options the
    /// caller hands its passkey provider. The calling operation holds the
    /// ceremony against the session that challenge is answered on.
    WebAuthnChallenge {
        challenge: String,
        challenge_parameters: HashMap<String, String>,
    },
}

/// The sentence a choice-based sign-in is refused with when the factor it SELECTS
/// is none of the ones offered for it ([`ChoiceRefusal::NotAnAvailableChallenge`]).
///
/// Entirely fixed text: the defect is that the selection is outside the offered
/// set, which the caller was handed in the `AvailableChallenges` of the
/// `SELECT_CHALLENGE` it is answering, so the sentence names neither the factor
/// the request chose, the user, nor the pool.
pub const SELECTED_CHALLENGE_UNAVAILABLE_MESSAGE: &str = "The selected challenge is not available.";

/// Why a response to a challenge of the choice-based sign-in does not answer it.
/// The operation that carried the response maps each one to a modelled error IT
/// declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceRefusal {
    /// A `ChallengeResponses` entry the challenge requires and the response did
    /// not carry, named by that entry.
    MissingResponse(&'static str),
    /// The credential the response presented is not the one stored for the user
    /// the challenge was served for.
    IncorrectCredentials,
    /// The assertion the response presented proves no passkey registered to the
    /// user the challenge was served for
    /// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::answer_web_authn_challenge`]).
    CredentialNotProved,
    /// The assertion the response presented was collected for another ceremony
    /// than the one the session it answers was served
    /// ([`CHALLENGE_DOES_NOT_MATCH_MESSAGE`]).
    ChallengeDoesNotMatch,
    /// The response names a challenge that is none of the choice-based sign-in's
    /// own, or one this user and pool do not offer as a first factor
    /// ([`SELECTED_CHALLENGE_UNAVAILABLE_MESSAGE`]).
    NotAnAvailableChallenge,
    /// The app client the session belongs to no longer enables the choice-based
    /// flow these challenges belong to, so its answer asks for a flow that client
    /// is not configured for ([`choice_flow_not_enabled_message`]).
    FlowNotEnabled,
    /// Every password-based sign-in of the user this challenge was served for is
    /// refused for the window its spent password attempts earned it
    /// ([`PASSWORD_ATTEMPTS_EXCEEDED_MESSAGE`]).
    PasswordAttemptsExceeded,
    /// The `SRP_A` the response presented is no public value of the exchange's
    /// group ([`INVALID_SRP_A_MESSAGE`]).
    InvalidPublicValue,
    /// The factor is one this user cannot be sent a code for: a one-time
    /// password needs a VERIFIED address to be delivered to.
    NoVerifiedDestination(&'static str),
    /// The challenge is one this emulator does not serve yet, named by it.
    Unserved(String),
}

impl ChoiceRefusal {
    /// Whether this refusal ENDS the sign-in attempt the response arrived on, so
    /// the session it presented carries no further response.
    ///
    /// The sibling of [`ChallengeNameRefusal::spends_the_session`], and the same
    /// question: what the response PRESENTED decides it. A response that named the
    /// factor it answers for and did not satisfy it — its credential left out, one
    /// that does not check out, or a factor the pool and user do not offer, the
    /// user holds no verified address for, or this emulator does not serve —
    /// presented that factor and failed it, and the sign-in is then not continued
    /// by presenting another answer on the same session: it is started again, and a
    /// further response on that session earns the refusal a spent one does
    /// ([`SESSION_ALREADY_USED_MESSAGE`]).
    ///
    /// The one response that ends nothing is the one that named NO factor at all:
    /// the choice between them is answered by naming one in [`ANSWER_RESPONSE`], so
    /// a response carrying none made no choice and presented nothing, which leaves
    /// that choice outstanding for a response that does make one while the session
    /// lasts.
    ///
    /// A PURE classification: what it spends is done by the caller.
    #[must_use]
    pub fn spends_the_session(&self) -> bool {
        match self {
            Self::MissingResponse(entry) => *entry != ANSWER_RESPONSE,
            Self::IncorrectCredentials
            | Self::CredentialNotProved
            | Self::ChallengeDoesNotMatch
            | Self::NotAnAvailableChallenge
            | Self::FlowNotEnabled
            | Self::PasswordAttemptsExceeded
            | Self::InvalidPublicValue
            | Self::NoVerifiedDestination(_)
            | Self::Unserved(_) => true,
        }
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Answer the challenge of the choice-based sign-in that `session` is waiting
    /// on, with `responses`, as of `now`.
    ///
    /// Which challenge the response is answering is the one the SESSION is
    /// waiting on — except on the `SELECT_CHALLENGE` entry point, where the
    /// response names it: `"ChallengeName": "SELECT_CHALLENGE",
    /// "ChallengeResponses": {"USERNAME": "[username]", "ANSWER": "[Challenge
    /// name]"}` (`ChallengeResponses` in this service's model). The challenge it
    /// names has to be one this user really can present here
    /// ([`UserPool::available_first_auth_challenges`]), so a choice outside the
    /// offered set answers nothing.
    ///
    /// What each challenge writes is its own: the password challenge writes
    /// nothing at all (it CHECKS the stored password), the secure-remote-password
    /// challenge holds the exchange it served, and a one-time-password challenge
    /// mints the code it delivered — which the caller stores on the session that
    /// carries the challenge. A refused response writes nothing.
    pub fn answer_choice_challenge(
        &mut self,
        session: &AuthSession,
        responses: &HashMap<String, String>,
        now: SystemTime,
    ) -> Result<AnsweredChoice, ChoiceRefusal> {
        // On the entry point the response NAMES the challenge it answers; every
        // other challenge of this flow is the one its session is waiting on.
        let presented = if session.challenge_name == SELECT_CHALLENGE {
            presented_entry(responses, ANSWER_RESPONSE)?.to_string()
        } else {
            session.challenge_name.clone()
        };
        // Read everything the answer is judged against under this one borrow:
        // the factor the named challenge presents, whether this pool and this
        // user offer it at all, and whether the app client still serves the
        // choice-based flow these challenges belong to.
        let (device_key, session_validity) = {
            let pool = self
                .pool(&session.user_pool_id)
                .ok_or(ChoiceRefusal::IncorrectCredentials)?;
            let user = pool
                .user(&session.username)
                .ok_or(ChoiceRefusal::IncorrectCredentials)?;
            // `ExplicitAuthFlows` is "the authentication flows that you want your
            // user pool client to support" (this service's model), read HERE as
            // what the client supports NOW rather than only where the sign-in
            // started: every challenge of this flow is one `ALLOW_USER_AUTH`
            // enables — it "can do username-password and secure remote password
            // (SRP) authentication without other `ExplicitAuthFlows` permitting
            // them" (`CreateUserPoolClient.ExplicitAuthFlows`), so the choice-based
            // challenges are served under that setting and under no other — and an
            // app client that no longer holds it answers none of them, whichever
            // other flows it lists.
            if pool
                .clients
                .get(&session.client_id)
                .is_some_and(|client| !client.allows_user_auth())
            {
                return Err(ChoiceRefusal::FlowNotEnabled);
            }
            if !pool
                .available_first_auth_challenges(user)
                .contains(&presented)
            {
                return Err(ChoiceRefusal::NotAnAvailableChallenge);
            }
            (
                responses.get(DEVICE_KEY_ENTRY).cloned(),
                pool.clients
                    .get(&session.client_id)
                    .map(UserPoolClient::auth_session_validity),
            )
        };

        match presented.as_str() {
            // "`PASSWORD`: Respond with the user's password as `PASSWORD`"
            // (`ChallengeResponses`): the credential itself, checked against the
            // stored one, and a sign-in that proves it owes what every other
            // proved password owes.
            PASSWORD_CHALLENGE => {
                let password = presented_entry(responses, PASSWORD_RESPONSE)?.to_string();
                // The stored credential, checked against the one presented, and
                // the attempt COUNTED against this user: a user whose password
                // attempts are spent is locked out of every password-based
                // sign-in for that window, this answer included
                // ([`Self::judge_password`]).
                match self.judge_password(&session.user_pool_id, &session.username, &password, now)
                {
                    PasswordAttempt::Verified => {}
                    PasswordAttempt::Incorrect => return Err(ChoiceRefusal::IncorrectCredentials),
                    PasswordAttempt::LockedOut => {
                        return Err(ChoiceRefusal::PasswordAttemptsExceeded)
                    }
                }
                let owed = self
                    .sign_in_after_password(
                        &session.user_pool_id,
                        &session.username,
                        device_key.as_deref(),
                        now,
                    )
                    .ok_or(ChoiceRefusal::IncorrectCredentials)?;
                Ok(AnsweredChoice::FirstFactorProved(owed))
            }
            // "`WEB_AUTHN`: Respond to the challenge with the results of a
            // successful authentication with a passkey" — `"ChallengeResponses":
            // {"USERNAME": "[username]", "CREDENTIAL":
            // "[AuthenticationResponseJSON]"}` (`ChallengeResponses` in this
            // service's model): the assertion the user's passkey provider
            // produced, checked against the key the passkey was REGISTERED with
            // ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::answer_web_authn_challenge`]),
            // so what completes this leg is a signature by a registered passkey
            // and nothing else.
            //
            // An assertion is collected FOR a ceremony the relying party minted,
            // so a caller holds none before this service serves the credential
            // request options of one. Completing the sign-in in the response that
            // SELECTS this factor — `"ANSWER": "WEB_AUTHN", "CREDENTIAL":
            // "[AuthenticationResponseJSON]"` — is therefore one option of that
            // response and not its required form: a selection carrying no
            // assertion is served the `WEB_AUTHN` challenge itself, whose own
            // response is `{"USERNAME", "CREDENTIAL"}` (`ChallengeResponses`
            // declares the two as separate challenges). A response to that served
            // challenge has been handed the options already, so one carrying no
            // assertion there is the missing entry it is.
            WEB_AUTHN_CHALLENGE => {
                let carried = responses
                    .get(CREDENTIAL_RESPONSE)
                    .filter(|presented| !presented.is_empty())
                    .cloned();
                let Some(presented) = carried else {
                    if session.challenge_name != SELECT_CHALLENGE {
                        return Err(ChoiceRefusal::MissingResponse(CREDENTIAL_RESPONSE));
                    }
                    let served = self
                        .start_web_authn_challenge(
                            &session.user_pool_id,
                            &session.client_id,
                            &session.username,
                            now,
                        )
                        // A pool that names no relying party has no passkey of
                        // this user registered under one, so there is no passkey
                        // challenge of this sign-in to serve.
                        .ok_or(ChoiceRefusal::NotAnAvailableChallenge)?;
                    return Ok(AnsweredChoice::WebAuthnChallenge {
                        challenge: served.challenge,
                        challenge_parameters: served.challenge_parameters,
                    });
                };
                self.answer_web_authn_challenge(session, &presented, now)
                    .map_err(|refusal| match refusal {
                        PresentedPasskeyRefusal::ChallengeDoesNotMatch => {
                            ChoiceRefusal::ChallengeDoesNotMatch
                        }
                        PresentedPasskeyRefusal::NotProved => ChoiceRefusal::CredentialNotProved,
                    })?;
                let owed = self
                    .sign_in_after_passkey(&session.user_pool_id, &session.username, now)
                    .ok_or(ChoiceRefusal::CredentialNotProved)?;
                Ok(AnsweredChoice::FirstFactorProved(owed))
            }
            // "`PASSWORD_SRP`: Respond with the initial SRP secret as `SRP_A`"
            // (`ChallengeResponses`): the exchange this service serves for the
            // user's own password is what that secret starts, and the
            // `PASSWORD_VERIFIER` challenge it answers with is the leg that
            // carries the claim.
            PASSWORD_SRP_CHALLENGE => {
                let client_public = presented_entry(responses, SRP_A_RESPONSE)?.to_string();
                let client_id = session.client_id.clone();
                // A locked-out user signs in through NO password flow while its
                // window holds, so the exchange that would prove its password is
                // not served either: the claim it leads to could never be
                // accepted.
                if self.password_attempts_exceeded(&session.user_pool_id, &session.username, now) {
                    return Err(ChoiceRefusal::PasswordAttemptsExceeded);
                }
                // Checked: the window comes from the app client's own
                // `AuthSessionValidity`, so an instant this clock cannot
                // represent leaves the exchange on the window the session it
                // continues already carries rather than unwinding the handler.
                let expires_at = session_validity
                    .and_then(|validity| now.checked_add(validity))
                    .unwrap_or(session.expires_at);
                let served = {
                    let pool = self
                        .pool(&session.user_pool_id)
                        .ok_or(ChoiceRefusal::IncorrectCredentials)?;
                    let user = pool
                        .user(&session.username)
                        .ok_or(ChoiceRefusal::IncorrectCredentials)?;
                    serve_user_srp(pool, user, &client_id, &client_public, expires_at)
                        .ok_or(ChoiceRefusal::InvalidPublicValue)?
                };
                // The claim is checked against the values THIS exchange served,
                // and the block it served is what the response names it by.
                self.start_user_srp_exchange(now, served.exchange);
                Ok(AnsweredChoice::PasswordVerifier {
                    challenge_parameters: served.challenge_parameters,
                })
            }
            // "For `SMS_OTP` and `EMAIL_OTP`, respond with the username and
            // answer. Your user pool will send a code for the user to submit in
            // the next challenge response" (`ChallengeResponses`): answering the
            // choice is what SENDS the code, so the challenge that asks for it
            // back is what this answer is served.
            EMAIL_OTP_CHALLENGE => {
                let destination = self
                    .pool(&session.user_pool_id)
                    .and_then(|pool| pool.user(&session.username))
                    .and_then(|user| user.verified_destination_of(EMAIL_ATTRIBUTE))
                    .ok_or(ChoiceRefusal::NoVerifiedDestination(EMAIL_ATTRIBUTE))?;
                let code = VerificationCode::issued_email_otp(EMAIL_ATTRIBUTE, &destination, now);
                Ok(AnsweredChoice::Delivered {
                    challenge_name: EMAIL_OTP_CHALLENGE.to_string(),
                    challenge_parameters: delivered_code_challenge_parameters(&code),
                    code,
                })
            }
            // Every other offered challenge needs something this emulator does
            // not perform yet, so it says so rather than answering a sign-in
            // nothing checked.
            other => Err(ChoiceRefusal::Unserved(other.to_string())),
        }
    }

    /// What the sign-in of `username` in the pool `user_pool_id` still owes now
    /// that a registered PASSKEY is proved, as of `now`.
    ///
    /// A passkey "with user verification satisfies MFA requirements" on a pool
    /// whose `WebAuthnConfigurationType.FactorConfiguration` is
    /// `MULTI_FACTOR_WITH_USER_VERIFICATION`, and is "a single authentication
    /// factor" on one that sets `SINGLE_FACTOR` or sets none (this service's
    /// model, [`UserPool::passkeys_satisfy_mfa`]). So on a pool where the
    /// passkey counts for two factors nothing stands between this sign-in and
    /// its tokens, and on every other pool the sign-in owes exactly what a
    /// proved PASSWORD leaves outstanding there
    /// ([`Self::sign_in_after_password`]) — the second factor that pool and this
    /// user's own activated factors decide.
    ///
    /// `None` when the names given are of a pool or user this service no longer
    /// holds.
    pub fn sign_in_after_passkey(
        &self,
        user_pool_id: &str,
        username: &str,
        now: SystemTime,
    ) -> Option<PasswordVerified> {
        if self.pool(user_pool_id)?.passkeys_satisfy_mfa() {
            return Some(PasswordVerified::Complete);
        }
        // A passkey is presented by the user rather than by a remembered device,
        // so this leg presents no device key.
        self.sign_in_after_password(user_pool_id, username, None, now)
    }

    /// Mint the passkey challenge of a choice-based sign-in of `username` in
    /// `user_pool_id`, started through the app client `client_id`, and answer the
    /// ceremony it minted together with the `ChallengeParameters` the `WEB_AUTHN`
    /// challenge carrying it is served with: the credential request options a
    /// passkey provider is given ([`CredentialRequest::options`]).
    ///
    /// The challenge is the sign-in's own, held for the window those options
    /// advertise ([`WEB_AUTHN_AUTHENTICATION_TIMEOUT`]) and answered by the
    /// assertion collected for it alone
    /// ([`Self::answer_web_authn_challenge`]), so two sign-ins of one user never
    /// share one — which is why the caller holds the ceremony against the session
    /// the challenge is answered on ([`AuthSession::web_authn_challenge`]).
    ///
    /// `None` for a pool or user this service does not hold, and for a pool that
    /// names no relying party a passkey could belong to
    /// ([`UserPool::relying_party_id`]) — a user of such a pool holds no
    /// registered passkey either, so no sign-in of it presents one.
    pub fn start_web_authn_challenge(
        &mut self,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        now: SystemTime,
    ) -> Option<ServedWebAuthnChallenge> {
        let (authentication, request) = {
            let pool = self.pool(user_pool_id)?;
            let user = pool.user(username)?;
            let relying_party_id = pool.relying_party_id()?;
            let request = CredentialRequest {
                relying_party_id: relying_party_id.clone(),
                user_verification: pool.web_authn_user_verification(),
                // `allowCredentials` lists the credentials "acceptable to the
                // Relying Party" (W3C Web Authentication Level 2 §5.5), which is
                // the passkeys this user has registered, read from the store in
                // registration order.
                registered: user
                    .web_authn_credentials
                    .iter()
                    .map(|credential| {
                        (
                            credential.credential_id.clone(),
                            credential.authenticator_transports.clone(),
                        )
                    })
                    .collect(),
            };
            let authentication = WebAuthnAuthentication {
                user_pool_id: pool.id.clone(),
                client_id: client_id.to_string(),
                username: user.username.clone(),
                relying_party_id,
                created_at: now,
                expires_at: now.checked_add(WEB_AUTHN_AUTHENTICATION_TIMEOUT)?,
            };
            (authentication, request)
        };
        let challenge = self.start_web_authn_authentication(now, authentication);
        let mut challenge_parameters = HashMap::new();
        challenge_parameters.insert(
            CREDENTIAL_REQUEST_OPTIONS_PARAMETER.to_string(),
            request.options(&challenge).to_string(),
        );
        Some(ServedWebAuthnChallenge {
            challenge,
            challenge_parameters,
        })
    }
}

/// A passkey challenge a sign-in just SERVED: the ceremony it minted, and the
/// `ChallengeParameters` the challenge carrying it travels in.
///
/// The ceremony is answered by the assertion collected for it alone, so the
/// caller holds it against the session the challenge is answered on
/// ([`AuthSession::web_authn_challenge`]) rather than publishing it and
/// forgetting which sign-in it belongs to.
#[derive(Debug, Clone)]
pub struct ServedWebAuthnChallenge {
    pub challenge: String,
    pub challenge_parameters: HashMap<String, String>,
}

/// The value of the `ChallengeResponses` entry `entry`, or the refusal naming it
/// as missing — an entry carrying no text carries no value, so it is the same
/// missing entry as one that is not there.
fn presented_entry<'r>(
    responses: &'r HashMap<String, String>,
    entry: &'static str,
) -> Result<&'r str, ChoiceRefusal> {
    responses
        .get(entry)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or(ChoiceRefusal::MissingResponse(entry))
}
