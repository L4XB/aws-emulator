// SPDX-License-Identifier: CC0-1.0

//! Which call of this service handed a stored challenge session out, and which
//! sessions an operation that takes one resolves.
//!
//! A `Session` is not one interchangeable credential: the model says, per
//! operation, which call the session it takes comes from — "the session ID from
//! an `AssociateSoftwareToken` request" (`VerifySoftwareToken.Session`) against
//! "the session ID from a successful sign-in"
//! (`AssociateSoftwareToken.Session`) — so a stored session records the call
//! that issued it ([`SessionIssuer`]) and each operation resolves only the
//! sessions its own member names
//! ([`super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::software_token_caller`]).
//! A live session of a DIFFERENT exchange maintains state this call is not part
//! of, so it names no session of this request.

use super::{AuthSession, SessionLookup, SystemTime, VerificationCode};

/// Which call issued a stored session
/// ([`super::AuthSession::issued_by`]).
///
/// Every session in one exchange descends from the sign-in that started it:
/// the sign-in hands the first one out, and each call of a setup the sign-in is
/// waiting on hands the next one out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionIssuer {
    /// A sign-in, or a response to one of the challenges it is waiting on
    /// (`InitiateAuth`, `AdminInitiateAuth`, `RespondToAuthChallenge`,
    /// `AdminRespondToAuthChallenge`): the session that "maintains the state of
    /// authentication requests and challenge responses" (this service's model).
    SignIn,
    /// `AssociateSoftwareToken`: the session a started software-token setup
    /// hands out, which is the one "from an `AssociateSoftwareToken` request"
    /// that a verification of that setup takes
    /// (`VerifySoftwareToken.Session`).
    SoftwareTokenAssociation,
    /// `VerifySoftwareToken`: the session a completed software-token setup hands
    /// out, which "satisfies an `MFA_SETUP` challenge" and is supplied "in your
    /// challenge response" (`VerifySoftwareToken`'s output in this service's
    /// model) rather than to another verification.
    SoftwareTokenVerification,
    /// `SignUp`: the session a registration hands out, which is the one "from a
    /// `SignUp` API request" that a confirmation of that registration takes
    /// (`ConfirmSignUp.Session`). It descends from no sign-in: the exchange it
    /// carries is the registration's own confirmation, and only once that
    /// confirmation has been answered on it is the session one "you can use to
    /// immediately sign in the confirmed user" (`ConfirmSignUp`'s output, both in
    /// this service's model).
    SignUp,
}

/// Why the `Session` a call of the registration exchange presents is no session of
/// THIS request
/// ([`super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::sign_up_session`]).
///
/// The two facts a caller is told apart: a value that names no registration session
/// of the named user of the named app client at the stage the call continues — a
/// value this service never issued, one it issued for somebody else, one waiting on
/// another stage, and one whose validity window has closed — and the REPLAY of a
/// session of this very registration that has already been spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignUpSessionRefusal {
    /// The value names no outstanding registration session of this request's user
    /// and app client at the stage this call continues.
    NotForThisUser,
    /// It names this request's own registration session, already spent: a sign-in
    /// is completed on such a session once.
    AlreadyUsed,
}

/// The stage a session [`SessionIssuer::SignUp`] handed out is waiting on: the
/// registration's own confirmation.
///
/// A session of a SIGN-IN waits on one of the challenges that sign-in serves, which
/// is what a challenge response names and answers; this one waits on `ConfirmSignUp`
/// instead, so the stage is named rather than borrowed from `ChallengeNameType` —
/// no challenge response can name it, because the enumerated type declares no such
/// value.
pub const SIGN_UP_CONFIRMATION_STAGE: &str = "ConfirmSignUp";

/// The stage such a session moves to once the confirmation HAS been answered on it:
/// from then on it is the session an immediate sign-in of the confirmed user
/// continues on (`ConfirmSignUp`'s output, `InitiateAuth.Session`).
pub const SIGN_UP_CONFIRMED_STAGE: &str = "ConfirmSignUpAnswered";

/// The sessions a call whose `Session` is "the session ID from a successful
/// sign-in" (`AssociateSoftwareToken.Session` in this service's model)
/// resolves: every session of that sign-in's exchange, since each one is handed
/// out by a call of the sign-in the first one started and identifies the same
/// user.
pub const SESSIONS_OF_A_SIGN_IN: &[SessionIssuer] = &[
    SessionIssuer::SignIn,
    SessionIssuer::SoftwareTokenAssociation,
    SessionIssuer::SoftwareTokenVerification,
];

/// The sessions a call whose `Session` is "the session ID from an
/// `AssociateSoftwareToken` request" (`VerifySoftwareToken.Session` in this
/// service's model) resolves: only the session an association handed out, which
/// is what carries the private key the presented code is checked against.
pub const SESSIONS_OF_AN_ASSOCIATION: &[SessionIssuer] =
    &[SessionIssuer::SoftwareTokenAssociation];

/// Why the `Session` a challenge response presents answers no challenge of THIS
/// request
/// ([`super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::challenge_session`]).
///
/// The facts a caller is told apart here: a value this service never issued at
/// all, a session it DID issue that this request may not answer with (one bound
/// to another app client or another user, and one whose user may no longer sign
/// in), a session whose sign-in an earlier response already ended, one whose
/// validity window has closed, and one whose user the pool no longer holds at
/// all, which leaves the authentication state the answer would be checked
/// against resolving to nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChallengeSessionRefusal {
    /// This service never issued the presented value, so it resolves no
    /// challenge at all.
    NeverIssued,
    /// It was issued for another user than the response names, so the session is
    /// bound to a sign-in this request is not part of.
    BoundElsewhere,
    /// It was issued in ANOTHER pool, so the user it names is no user of the pool
    /// the app client this response was made through belongs to
    /// ([`super::USER_NOT_FOUND_MESSAGE`]).
    UserOfAnotherPool,
    /// It was issued for another app client of the SAME pool, and the challenge it
    /// is waiting on is answered against the authentication state of the sign-in
    /// that app client started — every challenge about the user's MFA factors
    /// ([`super::answered_against_the_starting_sign_in`]) — which this response is
    /// not part of, so the session is one this request may not answer with
    /// ([`super::SESSION_NOT_FOR_THIS_REQUEST_MESSAGE`]).
    AnotherClientsAuthState,
    /// It was issued for a user that may no longer sign in with it: one the pool
    /// has DEACTIVATED, and one it no longer holds whose challenge is answered by
    /// WRITING that user's own state ([`answered_by_writing_the_user`]), which
    /// such an answer has nothing left to write onto. Either way the challenge it
    /// maintains the state of is answerable by nobody.
    UserCannotSignIn,
    /// The pool no longer holds the user the session was started for and the
    /// challenge it is waiting on is answered against a credential or a code this
    /// service checks for that user, so the authentication state the response
    /// would be checked against resolves to nobody at all — neither the challenge
    /// nor the answer to it has anything left behind it.
    AuthStateUnresolvable,
    /// The sign-in the session maintained the state of is already over: it was
    /// completed on this session.
    AlreadyAnswered,
    /// The sign-in the session maintained the state of CONTINUED on a session of
    /// its own, so this value is a stale leg of a chain that has moved on
    /// ([`super::SESSION_SUPERSEDED_MESSAGE`]).
    Superseded,
    /// The session's validity window has closed.
    Expired,
}

impl super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Resolve the `Session` a challenge response for the app client `client_id`
    /// of the pool `user_pool_id` presents, as of `now`, where the response names
    /// `named_username` as the user it answers for.
    ///
    /// The ONE rule both challenge-response operations resolve a session by, so
    /// neither can word a refusal the other does not. Its steps are what the
    /// REQUEST and the stored session say, and nothing about the user behind it:
    /// the value has to resolve to a stored session at all
    /// ([`ChallengeSessionRefusal::NeverIssued`]), that session has to have been
    /// issued for the app client the request names and for the user the response
    /// names ([`resolve_challenge_session`] and
    /// [`ChallengeSessionRefusal::BoundElsewhere`]), and it has to be outstanding
    /// inside its validity window. What the STORED user leaves of the sign-in is
    /// asked afterwards, once the challenge the response names has been judged
    /// against the one the session is waiting on
    /// ([`Self::challenge_session_user`]).
    ///
    /// A REPORTING resolution: it moves nothing but the expiry sweep every read
    /// of the session store owes ([`Self::session`]), so no refusal spends the
    /// session it resolved.
    pub fn challenge_session(
        &mut self,
        token: &str,
        user_pool_id: &str,
        client_id: &str,
        named_username: Option<&str>,
        now: SystemTime,
    ) -> Result<AuthSession, ChallengeSessionRefusal> {
        let session = resolve_challenge_session(
            self.session(token, now),
            user_pool_id,
            client_id,
            self.superseded_sessions.contains(token),
        )?;
        if let Some(refusal) = self.named_user_refusal(&session, user_pool_id, named_username) {
            return Err(refusal);
        }
        Ok(session)
    }

    /// What the NAME a challenge response answers for leaves of the stored session
    /// `session` of the pool `user_pool_id`, where the response names
    /// `named_username` — `None` when that name is the session's own user, which is
    /// the only name that answers its challenge.
    ///
    /// A response names the user it answers for, and it answers only the challenge
    /// of the user ITS OWN session was started for, so a name that is not the
    /// session's own answers none. WHICH refusal that is follows the same split the
    /// session's own user is read by ([`Self::challenge_session_user`]), because it
    /// is the same question — what is left for this answer to be checked against
    /// once the user behind it is not the one the challenge is outstanding for:
    ///
    /// * a challenge answered by WRITING the user's own state
    ///   ([`answered_by_writing_the_user`]) has nothing to write onto for a user the
    ///   session was not started for, so what the response cannot use is the
    ///   SESSION ([`ChallengeSessionRefusal::BoundElsewhere`]) — the refusal a
    ///   session of another app client earns too;
    /// * every other challenge is answered against the AUTHENTICATION STATE of the
    ///   sign-in that started it — a credential, a delivered code, a chosen factor —
    ///   and that state belongs to the session's own user, so for another name there
    ///   is no state the answer could be checked against at all: the code/auth-state
    ///   mismatch ([`ChallengeSessionRefusal::AuthStateUnresolvable`], the refusal a
    ///   session whose own user the pool no longer holds earns for the same reason).
    ///
    /// Neither refusal states anything about the user: both name the code, the
    /// session or the auth state alone, so a caller learns nothing about whether the
    /// pool holds the name it presented. The two names are matched on the pool's own
    /// storage key, so a name that resolves to the same user resolves the same
    /// session.
    ///
    /// Read by the main path of both response operations once the challenge the
    /// response NAMES has been judged against the one the session is waiting on, and
    /// by [`Self::challenge_session`] for the legs that resolve a session and that
    /// challenge together.
    ///
    /// A PURE read: it moves nothing.
    #[must_use]
    pub fn named_user_refusal(
        &self,
        session: &AuthSession,
        user_pool_id: &str,
        named_username: Option<&str>,
    ) -> Option<ChallengeSessionRefusal> {
        let named = named_username?;
        let pool = self.pool(user_pool_id)?;
        if pool.user_storage_key(named) == pool.user_storage_key(&session.username) {
            return None;
        }
        Some(if answered_by_writing_the_user(&session.challenge_name) {
            ChallengeSessionRefusal::BoundElsewhere
        } else {
            ChallengeSessionRefusal::AuthStateUnresolvable
        })
    }

    /// What the STORED user the session `session` was started for leaves of the
    /// sign-in it maintains the state of, in the pool `user_pool_id`.
    ///
    /// Asked once the response's own halves have been judged — the session it
    /// presents ([`Self::challenge_session`]) and the challenge it names — because
    /// a response that answers no outstanding challenge of this sign-in is refused
    /// on what it CARRIES, before anything behind it is read: the user may have
    /// been deactivated or deleted while the challenge stood, and either leaves
    /// nothing of the sign-in for a response that does name the outstanding
    /// challenge.
    ///
    /// A user the pool still HOLDS and has deactivated leaves a challenge nobody
    /// can answer ([`ChallengeSessionRefusal::UserCannotSignIn`]). One the pool no
    /// longer holds leaves the authentication state the answer would be checked
    /// against resolving to nobody
    /// ([`ChallengeSessionRefusal::AuthStateUnresolvable`]) — except where the
    /// challenge is answered by WRITING that user's own state
    /// ([`answered_by_writing_the_user`]), which has nothing left to write onto
    /// and so is the session the request cannot use. Neither says anything about
    /// the user.
    ///
    /// A PURE read of the stored pool and user, which moves nothing.
    pub fn challenge_session_user(
        &self,
        session: &AuthSession,
        user_pool_id: &str,
    ) -> Result<(), ChallengeSessionRefusal> {
        let held = self
            .pool(user_pool_id)
            .and_then(|pool| pool.user(&session.username));
        match held {
            None if !answered_by_writing_the_user(&session.challenge_name) => {
                Err(ChallengeSessionRefusal::AuthStateUnresolvable)
            }
            Some(user) if user.enabled => Ok(()),
            _ => Err(ChallengeSessionRefusal::UserCannotSignIn),
        }
    }

    /// Resolve the `Session` a call of the registration exchange presents — "the
    /// optional session ID from a `SignUp` API request" (`ConfirmSignUp.Session`) and
    /// "the optional session ID from a `ConfirmSignUp` API request"
    /// (`InitiateAuth.Session`, both in this service's model) — for the app client
    /// `client_id` of the pool `user_pool_id` and the user `username`, where the stage
    /// the session has to be waiting on is `stage`, as of `now`.
    ///
    /// A registration session is an AUTHENTICATION ARTIFACT: it is minted for ONE user
    /// of ONE app client and carries the stage of that one registration
    /// ([`SIGN_UP_CONFIRMATION_STAGE`], then [`SIGN_UP_CONFIRMED_STAGE`]), so a value
    /// minted for anybody else — another user, another app client, another pool, another
    /// stage — is no session of THIS request, and neither is one this service never
    /// issued or one whose validity window has closed
    /// ([`SignUpSessionRefusal::NotForThisUser`]). A session that IS this request's own
    /// but has already been spent is a replay of it
    /// ([`SignUpSessionRefusal::AlreadyUsed`]): the two owe different refusals, so they
    /// are told apart here rather than in either caller.
    ///
    /// The user is matched the way every other session binding of this service matches
    /// one ([`Self::challenge_session`]): on the pool's own storage key for the name, so
    /// a name that resolves to the same user resolves the same session.
    ///
    /// A REPORTING resolution, like every other read of the session store: it moves
    /// nothing but the expiry sweep that store owes at this instant
    /// ([`Self::session`]), so no refusal spends the session it resolved.
    pub fn sign_up_session(
        &mut self,
        token: &str,
        user_pool_id: &str,
        client_id: &str,
        username: &str,
        stage: &str,
        now: SystemTime,
    ) -> Result<AuthSession, SignUpSessionRefusal> {
        let (session, spent) = match self.session(token, now) {
            SessionLookup::Found(session) => (session, false),
            SessionLookup::Spent(session) => (session, true),
            SessionLookup::Expired(_) | SessionLookup::Unknown => {
                return Err(SignUpSessionRefusal::NotForThisUser)
            }
        };
        let names_this_user = self.pool(user_pool_id).is_some_and(|pool| {
            pool.user_storage_key(username) == pool.user_storage_key(&session.username)
        });
        let of_this_registration = session.issued_by == SessionIssuer::SignUp
            && session.user_pool_id == user_pool_id
            && session.client_id == client_id
            && session.challenge_name == stage
            && names_this_user;
        if !of_this_registration {
            return Err(SignUpSessionRefusal::NotForThisUser);
        }
        if spent {
            return Err(SignUpSessionRefusal::AlreadyUsed);
        }
        Ok(session)
    }

    /// Advance the stored session `token` to the challenge `challenge_name` that
    /// follows the one it was just answered on — answered with `code` where that
    /// challenge DELIVERS one — and report the session as it now stands, or
    /// `None` when this service holds no session for the value.
    ///
    /// A sign-in that owes several challenges in a row is ONE exchange: the
    /// response that answers an intermediate leg and serves the next challenge
    /// WITHOUT handing out a session of its own leaves the sign-in waiting on the
    /// value it already minted, so the stored session keeps its token and its
    /// validity window and only the challenge it is waiting on moves. It stays
    /// OUTSTANDING: the one-use refusal
    /// ([`super::SESSION_ALREADY_USED_MESSAGE`]) is due to a session a sign-in
    /// has already been completed on, which is what [`Self::end_session`] marks,
    /// so a leg that leaves the next challenge answerable does not spend it.
    pub fn continue_session(
        &mut self,
        token: &str,
        challenge_name: &str,
        code: Option<VerificationCode>,
    ) -> Option<AuthSession> {
        // A session whose sign-in is already over advances to nothing: the
        // callers resolve the session before answering on it
        // ([`Self::challenge_session`]), and the invariant stays here so the one
        // place that owns advancement cannot revive a spent record.
        let stored = self
            .auth_sessions
            .get_mut(token)
            .filter(|stored| !stored.spent)?;
        stored.challenge_name = challenge_name.to_string();
        stored.code = code;
        Some(stored.clone())
    }
}

/// Whether the challenge `challenge_name` is answered by WRITING the stored
/// user's own state rather than by presenting a credential this service checks
/// for it: the new password a user must choose (`NEW_PASSWORD_REQUIRED`) and the
/// factor it must set up before it can sign in (`MFA_SETUP`, satisfied by the
/// registration session a `VerifySoftwareToken` handed out).
///
/// It is what tells the two refusals of a user that may no longer sign in apart
/// ([`super::ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::challenge_session_user`]):
/// such an answer has nothing to write once the pool no longer holds the user, so
/// what the response cannot use is the SESSION, while a challenge answered
/// against a credential or a code this service checks leaves the authentication
/// state behind that answer resolving to nobody at all.
///
/// Both challenge-response operations read the rule here, so neither can word
/// that refusal differently from the other.
#[must_use]
pub fn answered_by_writing_the_user(challenge_name: &str) -> bool {
    challenge_name == super::NEW_PASSWORD_REQUIRED_CHALLENGE
        || challenge_name == super::MFA_SETUP_CHALLENGE
}

/// Resolve the `Session` a challenge response for the app client `client_id` of
/// the pool `user_pool_id` presents, as `lookup` found it.
///
/// A challenge session identifies the USER and the POOL its sign-in was started
/// for — it "maintains the state of authentication requests and challenge
/// responses" (this service's model) for that sign-in — rather than one app
/// client, so resolving it has steps that owe different refusals. A value this
/// service never issued resolves no challenge at all
/// ([`ChallengeSessionRefusal::NeverIssued`]); one issued in ANOTHER pool names a
/// user the pool behind this app client does not hold
/// ([`ChallengeSessionRefusal::UserOfAnotherPool`]); one issued for another app
/// client of the SAME pool resolves, except for the challenges answered against
/// the starting sign-in's own authentication state
/// ([`ChallengeSessionRefusal::AnotherClientsAuthState`]); and a response naming
/// another user than the session was started for is bound elsewhere
/// ([`ChallengeSessionRefusal::BoundElsewhere`]), the refusal every operation of
/// the software-token flow gives a session another exchange handed out. Only once
/// the session is this request's do its own states decide: one an earlier response
/// answered, one its chain has moved past, and one past its validity window.
///
/// A PURE classification: it moves nothing, so no refusal spends the session it
/// resolved.
pub fn resolve_challenge_session(
    lookup: SessionLookup,
    user_pool_id: &str,
    client_id: &str,
    superseded: bool,
) -> Result<AuthSession, ChallengeSessionRefusal> {
    let spent_as = if superseded {
        ChallengeSessionRefusal::Superseded
    } else {
        ChallengeSessionRefusal::AlreadyAnswered
    };
    let (session, state) = match lookup {
        SessionLookup::Found(session) => (session, None),
        SessionLookup::Expired(session) => (session, Some(ChallengeSessionRefusal::Expired)),
        SessionLookup::Spent(session) => (session, Some(spent_as)),
        SessionLookup::Unknown => return Err(ChallengeSessionRefusal::NeverIssued),
    };
    // The session was issued in ONE pool, for ONE user of it. Presented through an
    // app client of ANOTHER pool it names a user that pool does not hold, which is
    // the user that cannot be found rather than anything about the session; an app
    // client of the SAME pool resolves it, because the session "maintains the state
    // of authentication requests and challenge responses" for a USER of a pool
    // rather than for one app client.
    if session.user_pool_id != user_pool_id {
        return Err(ChallengeSessionRefusal::UserOfAnotherPool);
    }
    // A sibling app client of the pool answers the challenges whose state the POOL
    // holds — a device exchange, a password the response sets — but not the ones
    // answered against the authentication state of the sign-in that started them:
    // every challenge about the user's MFA factors is checked against THAT sign-in's
    // own state ([`super::answered_against_the_starting_sign_in`] names them), which
    // this response is not part of.
    if session.client_id != client_id
        && super::answered_against_the_starting_sign_in(&session.challenge_name)
    {
        return Err(ChallengeSessionRefusal::AnotherClientsAuthState);
    }
    match state {
        Some(refusal) => Err(refusal),
        None => Ok(session),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A live session of `challenge_name`, issued in `POOL` for `ISSUING_CLIENT`.
    fn issued_for(challenge_name: &str) -> SessionLookup {
        SessionLookup::Found(AuthSession {
            user_pool_id: POOL.to_string(),
            client_id: ISSUING_CLIENT.to_string(),
            username: "alice".to_string(),
            challenge_name: challenge_name.to_string(),
            expires_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1),
            code: None,
            spent: false,
            issued_by: SessionIssuer::SignIn,
            web_authn_challenge: None,
        })
    }

    const POOL: &str = "us-east-1_sessionscope";
    const ISSUING_CLIENT: &str = "1exampleclientthatopened";
    const SIBLING_CLIENT: &str = "2exampleclientofthesamepool";

    /// RULE: a challenge answered against the AUTHENTICATION STATE of the sign-in
    /// that served it — every challenge about the user's MFA factors: the one-time
    /// code challenges, the factor SETUP challenge and the factor SELECTION
    /// challenge — is answerable only through the app client that started that
    /// sign-in, while a challenge answered against state the POOL holds for the user
    /// is answered through any app client of that pool.
    ///
    /// The rows are every value of the model's own `ChallengeNameType`
    /// (`smithy_query(query="shape",shape="ChallengeNameType")`), so the catalogue
    /// spans the whole class rather than the two challenges a recording happened to
    /// name, and each is driven twice: once through the app client that opened it and
    /// once through a sibling of the same pool.
    #[test]
    fn only_the_issuing_app_client_answers_a_challenge_of_its_own_sign_in() {
        // (the challenge, whether a SIBLING app client of the pool may answer it)
        let rows: &[(&str, bool)] = &[
            ("SMS_MFA", false),
            ("EMAIL_OTP", false),
            ("SOFTWARE_TOKEN_MFA", false),
            ("SMS_OTP", false),
            ("SELECT_MFA_TYPE", false),
            ("MFA_SETUP", false),
            ("PASSWORD_VERIFIER", true),
            ("CUSTOM_CHALLENGE", true),
            ("SELECT_CHALLENGE", true),
            ("DEVICE_SRP_AUTH", true),
            ("DEVICE_PASSWORD_VERIFIER", true),
            ("ADMIN_NO_SRP_AUTH", true),
            ("NEW_PASSWORD_REQUIRED", true),
            ("PASSWORD", true),
            ("WEB_AUTHN", true),
            ("PASSWORD_SRP", true),
        ];
        for (challenge, sibling_may_answer) in rows {
            let own = resolve_challenge_session(issued_for(challenge), POOL, ISSUING_CLIENT, false);
            assert!(
                own.is_ok(),
                "case {challenge:?}: the app client that opened the challenge answers it, got \
                 {own:?}"
            );
            let sibling =
                resolve_challenge_session(issued_for(challenge), POOL, SIBLING_CLIENT, false);
            let answered = sibling.is_ok();
            assert_eq!(
                answered, *sibling_may_answer,
                "case {challenge:?}: expected a sibling app client to answer it = \
                 {sibling_may_answer}, got {sibling:?}"
            );
            if !sibling_may_answer {
                assert_eq!(
                    sibling.as_ref().err(),
                    Some(&ChallengeSessionRefusal::AnotherClientsAuthState),
                    "case {challenge:?}: a challenge of the starting sign-in's own state is \
                     refused for that state, got {sibling:?}"
                );
            }
        }
    }

    /// RULE: the app client a session was issued for is weighed only INSIDE its own
    /// pool — a response made through an app client of another pool names a user that
    /// pool does not hold, whichever challenge the session is waiting on.
    #[test]
    fn an_app_client_of_another_pool_names_a_user_that_pool_does_not_hold() {
        for challenge in ["MFA_SETUP", "SELECT_MFA_TYPE", "NEW_PASSWORD_REQUIRED"] {
            let refused = resolve_challenge_session(
                issued_for(challenge),
                "us-east-1_anotherpool",
                SIBLING_CLIENT,
                false,
            );
            assert_eq!(
                refused.as_ref().err(),
                Some(&ChallengeSessionRefusal::UserOfAnotherPool),
                "case {challenge:?}: expected the user of another pool, got {refused:?}"
            );
        }
    }
}
