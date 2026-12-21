// SPDX-License-Identifier: CC0-1.0

//! The passkey ceremonies this service runs, and the one place both halves of
//! them are judged from.
//!
//! A passkey is a public key credential: the authenticator MINTS a key pair for
//! one relying party, a REGISTRATION hands the relying party the public half
//! (`CompleteWebAuthnRegistration`, which stores it on the credential), and an
//! ASSERTION proves possession of the private half by signing over the
//! authenticator data and the collected client data of ONE ceremony (W3C Web
//! Authentication Level 2 §6.3.3 and §7.2). So what separates a registered
//! passkey from any other key is the SIGNATURE, checked here against the key the
//! registration attested.
//!
//! Each ceremony is named by a CHALLENGE the relying party minted for it, which
//! the collected client data carries back:
//!
//! * `StartWebAuthnRegistration` mints one per registration
//!   ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::start_web_authn_registration`]);
//! * a choice-based (`USER_AUTH`) sign-in that offers the passkey factor mints
//!   one per sign-in ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::start_web_authn_authentication`])
//!   and publishes it in the credential request options the `WEB_AUTHN`
//!   challenge carries.
//!
//! EITHER challenge answers that ONE ceremony for the WINDOW it was minted for: the
//! registration half is answerable until the clock retires it —
//! `WebAuthnChallengeNotFoundException` is "thrown when the challenge from
//! StartWebAuthn registration has expired", which is the one ground it is refused on, so a
//! second response presenting the same registration challenge is served against the same
//! registration — while the SIGN-IN half is bound to the session it arrived on and that
//! session is spent by the response that answers it. Both stores are bounded and swept
//! against the clock, like every other store a caller can grow.
//!
//! One concern of [`super`]'s store, in its own file: the registration half and
//! the sign-in half reach these rules as `crate::state::…`, so a relying party,
//! an origin or a signature is read the same way whichever operation carries it.

use super::*;

/// The sentence a presented passkey assertion that proves no registered
/// credential is refused with. Entirely fixed text for the class: it names
/// neither the credential the response presented, the passkeys the user holds,
/// nor which step of the ceremony the assertion failed — a response that was
/// collected for another challenge, at another origin, for a credential this
/// user never registered, or that simply does not verify all earn the same
/// sentence.
pub const INVALID_CREDENTIAL_MESSAGE: &str = "Invalid credential";

/// The sentence a presented passkey assertion that was collected for another
/// ceremony than the one the session it answers was served is refused with.
///
/// Entirely fixed text: the defect is that the assertion answers a ceremony this
/// session is not waiting on, so the sentence interpolates neither the challenge
/// the assertion carries, the challenge the session serves, nor the credential
/// the response presents.
pub const CHALLENGE_DOES_NOT_MATCH_MESSAGE: &str = "Challenge does not match";

/// Why a presented `AuthenticationResponseJSON` does not answer the passkey
/// challenge it arrived on ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::answer_web_authn_challenge`]).
///
/// The two are different defects with different answers: an assertion collected
/// for ANOTHER ceremony is a well-formed credential answering the wrong
/// challenge, while everything else amounts to a credential that proves no
/// registered passkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentedPasskeyRefusal {
    /// The `challenge` of the presented collected client data is not the
    /// ceremony the answered session was served
    /// ([`CHALLENGE_DOES_NOT_MATCH_MESSAGE`]).
    ChallengeDoesNotMatch,
    /// The assertion proves no passkey registered to the session's own user
    /// ([`INVALID_CREDENTIAL_MESSAGE`]).
    NotProved,
}

/// The only `PublicKeyCredentialType` the Web Authentication API defines, which
/// every credential of these ceremonies reports as its `type` (W3C Web
/// Authentication Level 2 §5.10.3, `PublicKeyCredentialType`: "public-key").
pub const PUBLIC_KEY_CREDENTIAL_TYPE: &str = "public-key";

/// The `CollectedClientData.type` of an AUTHENTICATION ceremony: the string
/// `webauthn.get`, which client data carries "when getting an assertion from an
/// existing credential" (W3C Web Authentication Level 2 §5.8.1) and step 7 of
/// §7.2 verifies.
pub const CLIENT_DATA_GET_TYPE: &str = "webauthn.get";

/// The length of a SHA-256 digest, which is what a relying party id hashes to
/// (FIPS 180-4).
pub const SHA_256_DIGEST: usize = 32;

/// The SHA-256 of `relying_party_id`, which is what the authenticator data of
/// either ceremony carries as its `rpIdHash` (W3C Web Authentication Level 2
/// §6.1).
#[must_use]
pub fn relying_party_id_hash(relying_party_id: &str) -> [u8; SHA_256_DIGEST] {
    use ::sha2::Digest as _;
    ::sha2::Sha256::digest(relying_party_id.as_bytes()).into()
}

/// Whether a credential collected at `origin` belongs to the relying party
/// `relying_party_id`: its host is that id or a subdomain of it, as a relying
/// party id "must be a registrable domain suffix of, or be equal to, the
/// caller's origin's effective domain" (W3C Web Authentication Level 2 §5.1.3).
///
/// The scheme, the port and anything after the host are not part of the
/// comparison: an origin is serialized `scheme://host[:port]` (RFC 6454 §6.2),
/// and a relying party id is a DOMAIN (§5.1.3), so only the origin's host can be
/// compared with one. A host that is no domain at all — an address literal — is
/// a registrable domain suffix of nothing, so it matches no relying party.
#[must_use]
pub fn origin_matches_relying_party(origin: &str, relying_party_id: &str) -> bool {
    let host = origin_host(origin);
    host == relying_party_id || host.ends_with(&format!(".{relying_party_id}"))
}

/// The host of the serialized `origin`: what is left once its scheme, its port
/// and any path are dropped.
fn origin_host(origin: &str) -> &str {
    let without_scheme = origin
        .split_once("://")
        .map_or(origin, |(_, remainder)| remainder);
    let host = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme);
    // An IPv6 host is bracketed (`[::1]`, RFC 3986 §3.2.2), so the colons of the
    // address itself are inside the brackets: what is dropped here is a PORT,
    // which is a run of digits, and a colon followed by anything else is part of
    // the host.
    match host.rsplit_once(':') {
        Some((before_port, port))
            if !port.is_empty() && port.chars().all(|digit| digit.is_ascii_digit()) =>
        {
            before_port
        }
        _ => host,
    }
}

/// The flag an authenticator sets in its authenticator data when the data
/// carries ATTESTED CREDENTIAL DATA — the newly minted credential's id and
/// public key (W3C Web Authentication Level 2 §6.1, bit 6 of the flags byte).
const ATTESTED_CREDENTIAL_DATA_FLAG: u8 = 0b0100_0000;

/// Where the attested credential data starts inside authenticator data:
/// `rpIdHash` (32 bytes), the flags byte and the four-byte signature counter
/// come first (§6.1).
const ATTESTED_CREDENTIAL_DATA_AT: usize = SHA_256_DIGEST + 1 + 4;

/// How far into the attested credential data the credential id's length is
/// stated: the AAGUID of the authenticator (16 bytes) precedes it (§6.5.1).
const CREDENTIAL_ID_LENGTH_AT: usize = 16;

/// The COSE_Key of the credential `authenticator_data` ATTESTS, and whether this
/// service may register a passkey from it ([`AttestedPasskey`]).
///
/// "The credential public key encoded in COSE_Key format" follows the credential
/// id in the attested credential data (W3C Web Authentication Level 2 §6.5.1), so
/// authenticator data that reports no attested credential data — and data too
/// short to carry what it claims — attests no key and no algorithm at all.
#[must_use]
pub fn attested_passkey(authenticator_data: &[u8]) -> AttestedPasskey {
    let Some(key) = attested_credential_key(authenticator_data) else {
        return AttestedPasskey::NotAttested;
    };
    // Read, so a credential is stored with a key this service can really verify
    // an assertion against rather than with bytes nothing can be read from, and
    // so the ALGORITHM the key states is what decides whether the credential is
    // one these ceremonies asked for.
    match PasskeyPublicKey::read_stated(key) {
        Some((_, algorithm)) if PASSKEY_CREDENTIAL_ALGORITHMS.contains(&algorithm) => {
            AttestedPasskey::Registrable(key.to_vec())
        }
        Some((_, algorithm)) => AttestedPasskey::OtherAlgorithm(algorithm),
        None => AttestedPasskey::UnreadableKey,
    }
}

/// What a registration response's authenticator data ATTESTS about the passkey it
/// would register ([`attested_passkey`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttestedPasskey {
    /// No attested credential data at all, so the response states no key and no
    /// algorithm there is anything to contradict.
    NotAttested,
    /// A key of one of the algorithms the creation options asked for
    /// ([`PASSKEY_CREDENTIAL_ALGORITHMS`]), carrying its COSE_Key bytes — which
    /// is what an assertion presenting the credential is later verified against.
    Registrable(Vec<u8>),
    /// A key of some OTHER COSE algorithm, named by it: a credential the creation
    /// options never asked for.
    OtherAlgorithm(i64),
    /// Bytes this service cannot read as a public key at all, so nothing could
    /// verify an assertion the credential signs.
    UnreadableKey,
}

/// The COSE_Key bytes `authenticator_data` attests, or `None` for data that
/// attests no credential data or is too short to carry what it claims.
fn attested_credential_key(authenticator_data: &[u8]) -> Option<&[u8]> {
    let flags = *authenticator_data.get(SHA_256_DIGEST)?;
    if flags & ATTESTED_CREDENTIAL_DATA_FLAG == 0 {
        return None;
    }
    let attested = authenticator_data.get(ATTESTED_CREDENTIAL_DATA_AT..)?;
    let length = attested.get(CREDENTIAL_ID_LENGTH_AT..CREDENTIAL_ID_LENGTH_AT + 2)?;
    let credential_id_length = usize::from(u16::from_be_bytes([length[0], length[1]]));
    attested.get(
        CREDENTIAL_ID_LENGTH_AT
            .checked_add(2)?
            .checked_add(credential_id_length)?..,
    )
}

/// The COSE algorithm identifiers a passkey of these ceremonies may be minted
/// with, in the relying party's order of preference: `-7` is ES256 and `-257` is
/// RS256 (IANA "COSE Algorithms" registry), the two a passkey provider is
/// expected to implement.
///
/// The creation options ASK for exactly these (`pubKeyCredParams`, W3C Web
/// Authentication Level 2 §5.4) and the registration that completes them accepts
/// a credential of these and of no other, so both halves of the ceremony read
/// this one list.
pub const PASSKEY_CREDENTIAL_ALGORITHMS: [i64; 2] = [ES256_ALGORITHM, RS256_ALGORITHM];

/// ECDSA with SHA-256 on NIST P-256, COSE algorithm `-7` (IANA "COSE
/// Algorithms").
pub const ES256_ALGORITHM: i64 = -7;

/// RSASSA-PKCS1-v1_5 with SHA-256, COSE algorithm `-257` (IANA "COSE
/// Algorithms").
pub const RS256_ALGORITHM: i64 = -257;

/// The deepest nesting this service reads a COSE_Key at: the key is a map of
/// scalars (RFC 8152 §7), so a handful of levels reads every key an
/// authenticator mints, and a document nesting deeper than this is read as none
/// at all rather than descended into.
const MAX_COSE_KEY_NESTING: usize = 8;

/// The COSE_Key label of the key type, `kty` (RFC 8152 §7.1).
const COSE_KEY_TYPE_LABEL: i128 = 1;

/// The COSE_Key label of the algorithm the key is used with, `alg` (RFC 8152
/// §7.1).
const COSE_ALGORITHM_LABEL: i128 = 3;

/// The COSE_Key `kty` of an elliptic-curve key with x and y coordinates, `EC2`
/// (RFC 8152 §13).
const COSE_KEY_TYPE_EC2: i128 = 2;

/// The COSE_Key `kty` of an RSA key (RFC 8230 §4).
const COSE_KEY_TYPE_RSA: i128 = 3;

/// The COSE_Key label of the first key-type parameter: the curve of an `EC2`
/// key, and the modulus of an RSA key.
const COSE_FIRST_PARAMETER: i128 = -1;

/// The COSE_Key label of the second key-type parameter: the x coordinate of an
/// `EC2` key, and the public exponent of an RSA key.
const COSE_SECOND_PARAMETER: i128 = -2;

/// The COSE_Key label of the y coordinate of an `EC2` key.
const COSE_EC2_Y_COORDINATE: i128 = -3;

/// The COSE curve identifier of NIST P-256, `P-256` (RFC 8152 §13.1), the curve
/// of the ES256 algorithm these ceremonies ask for.
const COSE_CURVE_P256: i128 = 1;

/// How many bytes each coordinate of a P-256 point takes: the curve's field
/// element size (SEC 1 §2.3.5).
const P256_COORDINATE_BYTES: usize = 32;

/// The tag an UNCOMPRESSED elliptic-curve point carries (SEC 1 §2.3.3), which is
/// the form a verifier reads a P-256 public key in.
const UNCOMPRESSED_POINT_TAG: u8 = 0x04;

/// The public half of a passkey, as the COSE_Key the registration attested
/// states it — one of the algorithms the creation options ask for.
enum PasskeyPublicKey {
    /// An ECDSA key on NIST P-256, verified over SHA-256 (ES256, COSE algorithm
    /// `-7`): the point in its uncompressed form.
    EcdsaP256(Vec<u8>),
    /// An RSA key, verified RSASSA-PKCS1-v1_5 over SHA-256 (RS256, COSE
    /// algorithm `-257`): the modulus and the public exponent, as the COSE_Key
    /// carries them.
    RsaPkcs1Sha256 { modulus: Vec<u8>, exponent: Vec<u8> },
}

impl PasskeyPublicKey {
    /// The key the COSE_Key `bytes` encode, or `None` when they are no COSE_Key
    /// of an algorithm these ceremonies ask for.
    fn read(bytes: &[u8]) -> Option<Self> {
        Self::read_stated(bytes).map(|(key, _algorithm)| key)
    }

    /// The key the COSE_Key `bytes` encode together with the COSE ALGORITHM they
    /// state it for, or `None` when they are no COSE_Key of a key family this
    /// service can verify a signature with.
    ///
    /// The algorithm is the key's own `alg` (RFC 8152 §7.1) where it states one,
    /// and otherwise the algorithm its key family and parameters are used with —
    /// so a key is attributed the algorithm it can actually sign under rather
    /// than being read as stating none.
    fn read_stated(bytes: &[u8]) -> Option<(Self, i64)> {
        let decoded = ::ciborium::de::from_reader_with_recursion_limit::<
            ::ciborium::value::Value,
            _,
        >(bytes, MAX_COSE_KEY_NESTING)
        .ok()?;
        let ::ciborium::value::Value::Map(members) = decoded else {
            return None;
        };
        let integer = |label: i128| {
            members.iter().find_map(|(name, value)| match (name, value) {
                (::ciborium::value::Value::Integer(name), ::ciborium::value::Value::Integer(value))
                    if i128::from(*name) == label =>
                {
                    Some(i128::from(*value))
                }
                _ => None,
            })
        };
        let bytes_of = |label: i128| {
            members.iter().find_map(|(name, value)| match (name, value) {
                (::ciborium::value::Value::Integer(name), ::ciborium::value::Value::Bytes(value))
                    if i128::from(*name) == label =>
                {
                    Some(value.clone())
                }
                _ => None,
            })
        };
        let stated = integer(COSE_ALGORITHM_LABEL).and_then(|algorithm| i64::try_from(algorithm).ok());
        match integer(COSE_KEY_TYPE_LABEL)? {
            COSE_KEY_TYPE_EC2 => {
                if integer(COSE_FIRST_PARAMETER)? != COSE_CURVE_P256 {
                    return None;
                }
                let x = bytes_of(COSE_SECOND_PARAMETER)?;
                let y = bytes_of(COSE_EC2_Y_COORDINATE)?;
                if x.len() != P256_COORDINATE_BYTES || y.len() != P256_COORDINATE_BYTES {
                    return None;
                }
                let mut point = Vec::with_capacity(1 + x.len() + y.len());
                point.push(UNCOMPRESSED_POINT_TAG);
                point.extend_from_slice(&x);
                point.extend_from_slice(&y);
                Some((
                    Self::EcdsaP256(point),
                    stated.unwrap_or(ES256_ALGORITHM),
                ))
            }
            COSE_KEY_TYPE_RSA => Some((
                Self::RsaPkcs1Sha256 {
                    modulus: bytes_of(COSE_FIRST_PARAMETER)?,
                    exponent: bytes_of(COSE_SECOND_PARAMETER)?,
                },
                stated.unwrap_or(RS256_ALGORITHM),
            )),
            _ => None,
        }
    }

    /// Whether `signature` is this key's signature over `message`, checked with
    /// the cryptography this workspace already verifies signatures with.
    fn verifies(&self, message: &[u8], signature: &[u8]) -> bool {
        match self {
            // "The signature is a DER-encoded ECDSA signature" for the ES256
            // algorithm (RFC 8152 §8.1 states the plain form; WebAuthn
            // authenticators sign ASN.1 DER, W3C Web Authentication Level 2
            // §6.5.6).
            Self::EcdsaP256(point) => ::aws_lc_rs::signature::UnparsedPublicKey::new(
                &::aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1,
                point,
            )
            .verify(message, signature)
            .is_ok(),
            Self::RsaPkcs1Sha256 { modulus, exponent } => {
                ::aws_lc_rs::signature::RsaPublicKeyComponents {
                    n: modulus.as_slice(),
                    e: exponent.as_slice(),
                }
                .verify(
                    &::aws_lc_rs::signature::RSA_PKCS1_2048_8192_SHA256,
                    message,
                    signature,
                )
                .is_ok()
            }
        }
    }
}

/// How long a passkey AUTHENTICATION challenge stays answerable: the window the
/// credential request options advertise, which is the same window a
/// registration's creation options advertise
/// ([`WEB_AUTHN_REGISTRATION_TIMEOUT`]) — one ceremony of this API is held for
/// as long as the other.
pub const WEB_AUTHN_AUTHENTICATION_TIMEOUT: Duration = WEB_AUTHN_REGISTRATION_TIMEOUT;

/// The most passkey authentications this emulator holds in flight at once, so a
/// repeated sign-in cannot grow the process without limit. The ceiling of the
/// registrations in flight, for the same reason: one call starts one of either.
const MAX_WEB_AUTHN_AUTHENTICATIONS: usize = 10_000;

/// A passkey authentication in flight: what a choice-based sign-in handed out
/// credential request options for, and what the response presenting an assertion
/// resolves by the challenge that assertion was collected for.
#[derive(Debug, Clone)]
pub struct WebAuthnAuthentication {
    pub user_pool_id: String,
    /// The app client whose sign-in minted this challenge: a response answers
    /// the challenge of the sign-in it is part of, so the client is recorded
    /// with it.
    pub client_id: String,
    pub username: String,
    /// The relying party the presented credential has to belong to, as it was in
    /// force when the sign-in minted the challenge.
    pub relying_party_id: String,
    pub created_at: SystemTime,
    /// When the challenge stops being answerable, one
    /// [`WEB_AUTHN_AUTHENTICATION_TIMEOUT`] after it was handed out.
    pub expires_at: SystemTime,
}

/// What a presented assertion PROVED: the registered credential it was signed
/// with.
#[derive(Debug, Clone)]
pub struct ProvedPasskey {
    pub credential_id: String,
}

/// What the credential request options are rendered from: the values read from
/// the stored pool and user, so the document is built with no borrow of the
/// store still held.
#[derive(Debug, Clone)]
pub struct CredentialRequest {
    pub relying_party_id: String,
    /// The user-verification requirement the pool asks for
    /// ([`UserPool::web_authn_user_verification`]).
    pub user_verification: String,
    /// One entry per passkey the user has registered: its credential id and the
    /// transports that credential reported, in registration order.
    pub registered: Vec<(String, Vec<String>)>,
}

impl CredentialRequest {
    /// The `PublicKeyCredentialRequestOptions` (W3C Web Authentication Level 2
    /// §5.5) a passkey provider is given, carrying `challenge`: what the caller
    /// needs to produce the assertion this challenge is answered with.
    #[must_use]
    pub fn options(&self, challenge: &str) -> ::serde_json::Value {
        ::serde_json::json!({
            "challenge": challenge,
            // The window the caller is told about is the window the challenge is
            // held for ([`WEB_AUTHN_AUTHENTICATION_TIMEOUT`]).
            "timeout": WEB_AUTHN_AUTHENTICATION_TIMEOUT.as_millis(),
            "rpId": self.relying_party_id,
            // `allowCredentials` is the list of credentials "acceptable to the
            // Relying Party" (§5.5), which for a sign-in of ONE user is the
            // passkeys that user has registered.
            "allowCredentials": self
                .registered
                .iter()
                .map(|(credential_id, transports)| {
                    ::serde_json::json!({
                        "type": PUBLIC_KEY_CREDENTIAL_TYPE,
                        "id": credential_id,
                        "transports": transports,
                    })
                })
                .collect::<Vec<_>>(),
            "userVerification": self.user_verification,
        })
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Store a passkey authentication and return the CHALLENGE value its request
    /// options carry, which is also the key the answering response resolves it
    /// by.
    ///
    /// Authentications the clock has already expired are swept first — the
    /// expiry was owed at this instant whether or not anybody called — and the
    /// oldest are evicted if the store is still at
    /// [`MAX_WEB_AUTHN_AUTHENTICATIONS`], so repeating the sign-in cannot grow
    /// this map without limit.
    pub fn start_web_authn_authentication(
        &mut self,
        now: SystemTime,
        authentication: WebAuthnAuthentication,
    ) -> String {
        self.web_authn_authentications
            .retain(|_, stored| stored.expires_at > now);
        evict_oldest_until(
            &mut self.web_authn_authentications,
            MAX_WEB_AUTHN_AUTHENTICATIONS.saturating_sub(1),
            |stored| stored.expires_at,
        );
        let challenge = new_web_authn_challenge();
        self.web_authn_authentications
            .insert(challenge.clone(), authentication);
        challenge
    }

    /// The passkey authentication `challenge` resolves as of `now`, or `None`
    /// when this emulator handed out no such challenge, a response has already
    /// answered it, or the clock has taken it past its window.
    ///
    /// A PURE read: an expired authentication is refused where it stands rather
    /// than swept, so asking changes nothing a later caller sees.
    #[must_use]
    pub fn web_authn_authentication(
        &self,
        challenge: &str,
        now: SystemTime,
    ) -> Option<&WebAuthnAuthentication> {
        self.web_authn_authentications
            .get(challenge)
            .filter(|authentication| authentication.expires_at > now)
    }

    /// Answer the passkey challenge the sign-in of `session` is waiting on with
    /// the `AuthenticationResponseJSON` `presented`, as of `now`.
    ///
    /// The assertion has to be collected for the ceremony THIS session was
    /// served ([`AuthSession::web_authn_challenge`]): a WebAuthn assertion is
    /// signed over the collected client data of ONE ceremony (W3C Web
    /// Authentication Level 2 §7.2, step 11 verifies the challenge it carries
    /// against the one the relying party issued for this request), so an
    /// assertion naming any other challenge — another sign-in's, or one nothing
    /// issued — answers this session for nobody
    /// ([`PresentedPasskeyRefusal::ChallengeDoesNotMatch`]).
    ///
    /// The credential is then proved by its SIGNATURE and by nothing the response
    /// says about itself: the ceremony has to be one this sign-in minted and has
    /// not answered yet, at an origin of the pool's relying party, over
    /// authenticator data naming that relying party, and signed by the key a
    /// registration of the session's own user attested for the credential id it
    /// presents. A response that misses any of those proves no registered passkey
    /// and is refused as the credential it is.
    ///
    /// The challenge is CONSUMED by the response that proves it: one assertion
    /// answers one ceremony, so a replay of the same assertion resolves nothing.
    /// A refused response consumes nothing — the caller may present the
    /// credential the options asked for while the challenge lasts — and the
    /// session it arrived on is spent by its own operation
    /// ([`ChoiceRefusal::spends_the_session`]).
    pub fn answer_web_authn_challenge(
        &mut self,
        session: &AuthSession,
        presented: &str,
        now: SystemTime,
    ) -> Result<ProvedPasskey, PresentedPasskeyRefusal> {
        let assertion =
            PresentedAssertion::read(presented).ok_or(PresentedPasskeyRefusal::NotProved)?;
        // The ceremony the session was served is the one its response answers:
        // an assertion collected for another challenge is a credential of
        // another ceremony, whoever signed it.
        if session.web_authn_challenge.as_deref() != Some(assertion.challenge.as_str()) {
            return Err(PresentedPasskeyRefusal::ChallengeDoesNotMatch);
        }
        let authentication = self
            .web_authn_authentication(&assertion.challenge, now)
            .ok_or(PresentedPasskeyRefusal::NotProved)?;
        // The challenge names a ceremony of ONE sign-in: a response presenting
        // another sign-in's challenge answers this session's challenge for
        // nobody.
        if authentication.user_pool_id != session.user_pool_id
            || authentication.client_id != session.client_id
            || authentication.username != session.username
        {
            return Err(PresentedPasskeyRefusal::NotProved);
        }
        let relying_party_id = authentication.relying_party_id.clone();
        // "Verify that the value of C.origin is an origin expected by the
        // Relying Party" (W3C Web Authentication Level 2 §7.2, step 9).
        if !origin_matches_relying_party(&assertion.origin, &relying_party_id) {
            return Err(PresentedPasskeyRefusal::NotProved);
        }
        // "Verify that the rpIdHash in authData is the SHA-256 hash of the RP ID
        // expected by the Relying Party" (§7.2, step 13): the authenticator
        // signs over the relying party it minted the credential for.
        if assertion.authenticator_data.get(..SHA_256_DIGEST)
            != Some(&relying_party_id_hash(&relying_party_id)[..])
        {
            return Err(PresentedPasskeyRefusal::NotProved);
        }
        // The credential has to be one the SESSION's user registered under that
        // relying party, and the key it was registered with is what the
        // signature is checked against: a credential this service holds no key
        // for proves nothing, because nothing of its key is known.
        let public_key = self
            .pool(&session.user_pool_id)
            .and_then(|pool| pool.user(&session.username))
            .and_then(|user| {
                user.web_authn_credentials
                    .iter()
                    .find(|credential| credential.credential_id == assertion.credential_id)
            })
            .filter(|credential| credential.relying_party_id == relying_party_id)
            .and_then(|credential| credential.credential_public_key.clone())
            .ok_or(PresentedPasskeyRefusal::NotProved)?;
        if !web_authn_assertion_proves(&public_key, &assertion) {
            return Err(PresentedPasskeyRefusal::NotProved);
        }
        self.web_authn_authentications.remove(&assertion.challenge);
        Ok(ProvedPasskey {
            credential_id: assertion.credential_id,
        })
    }
}

/// Whether the COSE_Key `public_key` really signed `assertion`: the
/// authenticator signs over "the concatenation of authData and hash"
/// (W3C Web Authentication Level 2 §6.3.3), the hash being the SHA-256 of the
/// collected client data (§7.2, steps 19 and 20).
#[must_use]
fn web_authn_assertion_proves(public_key: &[u8], assertion: &PresentedAssertion) -> bool {
    let Some(key) = PasskeyPublicKey::read(public_key) else {
        return false;
    };
    use ::sha2::Digest as _;
    let client_data_hash = ::sha2::Sha256::digest(&assertion.client_data_json);
    let mut signed = Vec::with_capacity(assertion.authenticator_data.len() + client_data_hash.len());
    signed.extend_from_slice(&assertion.authenticator_data);
    signed.extend_from_slice(&client_data_hash);
    key.verifies(&signed, &assertion.signature)
}

/// What the presented `AuthenticationResponseJSON` reports (W3C Web
/// Authentication Level 2 §5.1), read out of the JSON text the `CREDENTIAL`
/// challenge response carries.
pub struct PresentedAssertion {
    /// `PublicKeyCredential.id`, the credential id the assertion presents,
    /// base64url as its JSON form carries it.
    credential_id: String,
    /// The `challenge` of the collected client data, which names the ceremony
    /// this assertion was collected for.
    challenge: String,
    /// The `origin` of the collected client data: "the fully qualified origin of
    /// the requester" (§5.8.1).
    origin: String,
    /// The collected client data BYTES, which are what the authenticator's
    /// signature covers the hash of.
    client_data_json: Vec<u8>,
    /// `AuthenticatorAssertionResponse.authenticatorData`, the bytes the
    /// authenticator signed over.
    authenticator_data: Vec<u8>,
    /// `AuthenticatorAssertionResponse.signature`, the assertion signature
    /// itself.
    signature: Vec<u8>,
}

impl PresentedAssertion {
    /// Read `presented` as an `AuthenticationResponseJSON`, or `None` for a
    /// value that is not one: the JSON form carries every binary member
    /// base64url (§5.1), so a member this service cannot decode carries nothing
    /// an assertion could be checked with.
    fn read(presented: &str) -> Option<Self> {
        let credential: ::serde_json::Value = ::serde_json::from_str(presented).ok()?;
        match credential.get("type").and_then(::serde_json::Value::as_str) {
            Some(PUBLIC_KEY_CREDENTIAL_TYPE) => {}
            // A credential of any other type is no passkey, whatever else it
            // carries.
            Some(_) | None => return None,
        }
        // `PublicKeyCredential.id` is "the base64url encoding of
        // PublicKeyCredential's rawId" (§5.1), so the two carry the same
        // credential id in the JSON form and either names it.
        let credential_id = credential
            .get("id")
            .or_else(|| credential.get("rawId"))
            .and_then(::serde_json::Value::as_str)
            .filter(|id| !id.is_empty())?
            .to_string();
        let response = credential.get("response")?;
        let client_data_json = base64_url_decode(
            response
                .get("clientDataJSON")
                .and_then(::serde_json::Value::as_str)?,
        )?;
        let client_data: ::serde_json::Value = ::serde_json::from_slice(&client_data_json).ok()?;
        match client_data.get("type").and_then(::serde_json::Value::as_str) {
            Some(CLIENT_DATA_GET_TYPE) => {}
            // Client data collected for another ceremony — a registration's, for
            // one — is no assertion of an existing credential.
            Some(_) | None => return None,
        }
        Some(Self {
            credential_id,
            challenge: client_data
                .get("challenge")
                .and_then(::serde_json::Value::as_str)
                .filter(|challenge| !challenge.is_empty())?
                .to_string(),
            origin: client_data
                .get("origin")
                .and_then(::serde_json::Value::as_str)
                .filter(|origin| !origin.is_empty())?
                .to_string(),
            client_data_json,
            authenticator_data: base64_url_decode(
                response
                    .get("authenticatorData")
                    .and_then(::serde_json::Value::as_str)?,
            )?,
            signature: base64_url_decode(
                response
                    .get("signature")
                    .and_then(::serde_json::Value::as_str)?,
            )?,
        })
    }
}
