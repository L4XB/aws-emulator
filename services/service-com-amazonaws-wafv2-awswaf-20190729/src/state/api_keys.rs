// SPDX-License-Identifier: CC0-1.0

//! The form an `APIKey` VALUE takes and what it decrypts back to.
//!
//! The CAPTCHA application integration a key is copied INTO — the URL a client loads it
//! from, and the integration this emulator serves there — is
//! [`super::captcha_integration`]'s.
//!
//! An API key is "the generated, encrypted API key" a client "can copy for use in
//! its JavaScript CAPTCHA integration" (`APIKeySummary$APIKey`); the key "contains a
//! set of token domains" (`CreateAPIKey`'s own doc), and `GetDecryptedAPIKey`
//! "returns your API key in decrypted form" so a caller "can check the token domains
//! that you have defined for the key". So the value is an ENCODING OVER THE KEY'S
//! RECORD, sealed under a key only this service holds: the key's definition — the
//! scope it was minted in, the set of token domains it was minted over, the version
//! WAF manages it by and the instant it was minted at — is written as a record, the
//! record is encrypted, and the encrypted record IS the key value. Decrypting
//! a key therefore recovers the record from the value itself, which is what "in
//! decrypted form" names and what lets a caller check the token domains defined for a
//! key by holding the key. It is also why a key is DECRYPTED rather than read: the
//! value a client copies carries the record sealed, so nothing but this service reads
//! the record out of it.
//!
//! The value is also one a client COPIES VERBATIM — "you can copy this for use in your
//! JavaScript CAPTCHA integration" — and hands straight back to the service, so the
//! rendering is the one WAF publishes a key in and not a transport-specific recoding of it:
//! base64 over its standard alphabet (`A-Za-z0-9+/`), written out to the characters the
//! value's own bytes need and no further ([`api_key_coder`]), the encoding a generated,
//! encrypted token is published in. A key is
//! an opaque token a client passes on whole rather than a value spliced into a URI by this
//! service, and a reader that does splice one into a URI percent-encodes it the way it
//! percent-encodes any other opaque value; recoding the published alphabet into another one
//! would instead hand every holder of a key a value WAF never publishes, which no decoder
//! expecting a WAF key reads back.
//!
//! Four consequences this module keeps:
//!
//! * a key's WIDTH is a function of the definition it encodes and of nothing else. The
//!   record is sealed as the record's OWN BYTES ([`api_key_record`]), so a key is as wide
//!   as the token domains it carries plus two FIXED parts and no more: the sealing itself
//!   ([`API_KEY_ENVELOPE_OVERHEAD_LEN`]: the nonce in front of the ciphertext and the
//!   authentication tag behind it) and the record's own fixed fields
//!   ([`API_KEY_RECORD_OVERHEAD_LEN`]: the generation, the scope, the version, the
//!   creation instant and the key's identifier). A key minted over one short domain is
//!   narrower than one minted over five long ones by exactly the difference between the
//!   two definitions, nothing is padded out to the widest definition the model would
//!   allow, and none of this service's own bookkeeping — a document syntax, a member
//!   name, an identifier written as text rather than as the bytes it is — widens the
//!   value a client is handed, which is what keeps the published key's width the
//!   definition's and not this build's;
//! * a key is still UNPREDICTABLE and unforgeable: every record carries the key's
//!   own fresh identifier, so two mints over one definition are two different values,
//!   and the authentication tag over the whole record is what says a value handed
//!   back is one this service sealed rather than one a client wrote itself;
//! * a key carries only as much DATA as one key's sealing carries
//!   ([`MAX_API_KEY_DATA_BYTES`], the quota [`API_KEY_DATA_BYTES_QUOTA`] names), so a
//!   definition wider than that is not a key at all: the mint answers the modelled limits
//!   exception for it ([`api_key_data_bytes`] is what measures one), and the widths a key
//!   is rendered at follow from the same bound ([`MAX_API_KEY_ENVELOPE_LEN`]);
//! * the rendering is both the WRITER and the READER of a key, so the form a key is
//!   accepted in ([`is_api_key_shaped`], [`api_key_envelope`]) and the widths it is
//!   measured at ([`api_key_rendered_len`]) are the ones this coder renders — a key
//!   handed back to `DeleteAPIKey` or `GetDecryptedAPIKey` is read exactly as it was
//!   minted, a value of a width no key is rendered at is no envelope this service reads,
//!   and no key renders past `APIKey`'s own `@length` ceiling.
//!
//! The key's record beside it ([`ApiKeyEntry`]) holds the same definition as stored
//! state, which is what `ListAPIKeys` enumerates and what says which scope HOLDS a
//! key; the value is what carries the definition to whoever holds the key.

use super::*;

/// The nonce an API key's envelope carries, in bytes: the width AES-GCM is
/// specified at.
const API_KEY_NONCE_LEN: usize = 12;

/// The authentication tag AES-GCM appends to the ciphertext, in bytes.
const API_KEY_TAG_LEN: usize = 16;

/// Everything an envelope carries BESIDES the sealed document: the nonce in front of
/// the ciphertext and the authentication tag behind it.
///
/// The one fixed part of a key's width. Everything else a key carries is the document
/// of its own definition, so a key is this many bytes plus the definition it encodes.
pub const API_KEY_ENVELOPE_OVERHEAD_LEN: usize = API_KEY_NONCE_LEN + API_KEY_TAG_LEN;

/// The GENERATION of the sealed record this build writes and reads, so a value sealed
/// under a layout this build does not know is not read as though it were this one.
const API_KEY_RECORD_GENERATION: u8 = 6;

/// How many bytes of the record [`API_KEY_RECORD_GENERATION`] takes.
const API_KEY_GENERATION_LEN: usize = 1;

/// How many bytes of the record the `Scope` the key was minted in takes: one of the two
/// namespaces the model has (`smithy_query(query="shape",shape="Scope")` →
/// `CLOUDFRONT | REGIONAL`), written as the byte that names it
/// ([`api_key_scope_byte`]).
const API_KEY_SCOPE_LEN: usize = 1;

/// How many bytes of the record the version WAF manages the key by takes
/// (`APIKeySummary$Version`, an `APIKeyVersion`: "internal value used by WAF to manage
/// the key", `range(min 0)` over a 32-bit integer — [`MINTED_API_KEY_VERSION`]).
///
/// Part of the key's record, so it travels INSIDE the value like the rest of it: a
/// value whose version is not the one the record beside it carries is not that key,
/// which is what lets a read check the key it was handed against the key it holds
/// rather than only against its own store.
const API_KEY_VERSION_LEN: usize = (i32::BITS / u8::BITS) as usize;

/// How many bytes of the record the instant the key was minted at takes
/// (`APIKeySummary$CreationTimestamp`), in the milliseconds since the Unix epoch a
/// modelled timestamp is compared at (see [`date_time_millis`]).
const API_KEY_CREATION_TIMESTAMP_LEN: usize = (i64::BITS / u8::BITS) as usize;

/// How many bytes of [`fresh_entropy`] the key's own identifier is drawn from, carried
/// in the record as those bytes themselves.
///
/// The identifier is what makes a key UNPREDICTABLE: everything else the record
/// carries is the definition the request named, so without it a key would be a
/// function of the request and two mints over one definition would be one value.
const API_KEY_IDENTIFIER_BYTES: usize = 16;

/// The identifier is drawn from a digest that HAS that many bytes, so the slice
/// [`api_key_record`] carries is always there.
const _: () = assert!(API_KEY_IDENTIFIER_BYTES <= 32);

/// The byte the record writes BETWEEN the token domains it carries.
///
/// A token domain is text over `TokenDomain`'s own pattern
/// (`smithy_query(query="shape",shape="TokenDomain")` → `^[\w\.\-/]+$`), which admits no
/// control character, so this separates the domains of a set unambiguously and costs one
/// byte per FURTHER domain and nothing per key.
const API_KEY_DOMAIN_SEPARATOR: u8 = b'\n';

/// Everything the sealed record carries BESIDES the token domains themselves: the
/// generation it is written under, the scope, the version, the creation instant and the
/// key's own identifier.
///
/// The second of the two FIXED parts of a key's width (the sealing
/// [`API_KEY_ENVELOPE_OVERHEAD_LEN`] is the first), which is what makes the width of a
/// key a function of its definition alone: a key carries its domains' own bytes, one
/// separator between each pair of them, and these.
pub const API_KEY_RECORD_OVERHEAD_LEN: usize = API_KEY_GENERATION_LEN
    + API_KEY_SCOPE_LEN
    + API_KEY_VERSION_LEN
    + API_KEY_CREATION_TIMESTAMP_LEN
    + API_KEY_IDENTIFIER_BYTES;

/// The shortest a token domain can be
/// (`smithy_query(query="shape",shape="TokenDomain")` → `length 1..253`), which is the
/// least a definition can add to a key.
const MIN_TOKEN_DOMAIN_LENGTH: usize = 1;

/// The NARROWEST envelope a value can be and still be a key: the sealing's own
/// overhead, the record's own fixed fields and the shortest definition a key can carry —
/// one token domain of one character, since a key "contains a set of token domains" and
/// `CreateAPIKey`'s `TokenDomains` is `length(min 1)`.
///
/// A floor rather than a width: a key's width follows the definition it encodes, so
/// what can be checked of a value without opening it is that it carries at least a
/// sealed record of a definition, and no more than a key can be rendered in at all
/// ([`MAX_API_KEY_ENVELOPE_LEN`]).
pub const MIN_API_KEY_ENVELOPE_LEN: usize = API_KEY_ENVELOPE_OVERHEAD_LEN
    + API_KEY_RECORD_OVERHEAD_LEN
    + MIN_TOKEN_DOMAIN_LENGTH;

/// How many characters an envelope of `bytes` bytes renders as: base64 carries four
/// characters per three bytes, and an UNPADDED rendering ([`api_key_coder`]) writes only
/// the characters the last, partial group needs — two for one trailing byte and three for
/// two — rather than completing it with padding.
const fn api_key_rendered_len(bytes: usize) -> usize {
    (bytes * BASE64_GROUP_CHARACTERS).div_ceil(3)
}

/// The longest value `APIKey` allows
/// (`smithy_query(query="shape",shape="APIKey")` → `@length(1..2048)`).
const MAX_API_KEY_LENGTH: usize = 2048;

/// The most bytes of KEY DATA one API key carries: the record a key value seals
/// ([`api_key_record`]) — the record's own fixed fields, the token domains the key is
/// defined over, and one separator between each pair of them.
///
/// A key is its definition ENCRYPTED, so how much a single key can be defined over is
/// bounded by how much data its encryption carries, and WAF holds that bound as a quota
/// of its own ([`API_KEY_DATA_BYTES_QUOTA`]): a definition whose key data is wider is no
/// key WAF issues, so `CreateAPIKey` answers the modelled limits exception naming that
/// quota rather than a key ([`api_key_data_bytes`] measures a definition against it).
///
/// No published figure states the byte count, so the figure itself is this service's
/// own — like [`MAX_API_KEYS_PER_SCOPE`] — but what it has to be is bounded on both sides
/// by what IS known. The recorded refusal of this quota is for a definition WELL INSIDE
/// what the members' own constraints admit (`APIKeyTokenDomains` is `@length(min 1)` over
/// a `TokenDomain` of up to 253 characters, and one key may be used for
/// [`MAX_TOKEN_DOMAINS_PER_API_KEY`] of them), so the bound sits below that ceiling rather
/// than at it; and it is well above every definition a client application's CAPTCHA
/// integration is registered for — the documented five domains of an ordinary host name
/// each — so what the quota bounds is a definition no client writes. The round byte count
/// between the two is this one.
pub const MAX_API_KEY_DATA_BYTES: usize = 256;

/// The token WAF names [`MAX_API_KEY_DATA_BYTES`] by in its resource-limit sentence, as
/// the recorded refusal of that quota carries it.
///
/// WAF names the quota a request hit rather than describing it (see
/// [`NUM_TOKEN_DOMAINS_IN_API_KEY_QUOTA`]), so a client reads WHICH limit to split the
/// definition under from the message.
pub const API_KEY_DATA_BYTES_QUOTA: &str = "API_KEY_KMS_DATA_BYTES_LENGTH";

/// How many bytes of key data a definition over `token_domains` seals: the record
/// [`api_key_record`] writes for it — its fixed fields
/// ([`API_KEY_RECORD_OVERHEAD_LEN`]), the domains' own bytes, and one separator between
/// each pair of them.
///
/// Measured over the domain SET a key is minted with ([`normalized_token_domains`]),
/// because that set is what the record carries: a domain a request names twice is one
/// domain of the definition and costs the key's data once.
pub fn api_key_data_bytes(token_domains: &[String]) -> usize {
    let domains = normalized_token_domains(token_domains);
    let defined: usize = domains.iter().map(String::len).sum();
    API_KEY_RECORD_OVERHEAD_LEN + defined + domains.len().saturating_sub(1)
}

/// The WIDEST envelope a key can be: the most key data one key carries
/// ([`MAX_API_KEY_DATA_BYTES`]) plus the sealing's own overhead over it.
///
/// The bound is read off what a key is MINTED at rather than off `APIKey`'s own ceiling,
/// because this module is both the WRITER and the READER of a key: a value is measured
/// against the widths this coder renders a key at, so a value of a width no key is
/// rendered at is not an envelope this service reads at all. That is what tells a value
/// which is no key apart from an envelope whose sealed bytes were altered
/// ([`is_api_key_shaped`]), and the two are refused with different reasons
/// ([`invalid_api_key_exception`]).
///
/// Every key still renders well inside `APIKey`'s own `@length` ceiling, which the
/// assertion below states, and a definition that would not render inside this width is
/// no key this service can hand back, which is what [`new_api_key`] reports.
pub const MAX_API_KEY_ENVELOPE_LEN: usize =
    API_KEY_ENVELOPE_OVERHEAD_LEN + MAX_API_KEY_DATA_BYTES;

/// The widest envelope renders inside the model's ceiling, and a key has room for a
/// definition above the floor.
const _: () = assert!(
    api_key_rendered_len(MAX_API_KEY_ENVELOPE_LEN) <= MAX_API_KEY_LENGTH
        && MIN_API_KEY_ENVELOPE_LEN < MAX_API_KEY_ENVELOPE_LEN
);

/// The AEAD an API key's document is sealed with, keyed for the lifetime of the
/// process.
///
/// The 256-bit key is drawn once from [`fresh_entropy`] and never leaves this
/// module: it is not a caller's credential and is in no response, no log and no
/// file — it exists so that the token a client is handed is genuinely encrypted,
/// and so that a key handed back is a key this service minted rather than one the
/// client wrote itself. The AEAD is the maintained `aes-gcm` implementation;
/// nothing here hand-rolls one.
fn api_key_cipher() -> &'static ::aes_gcm::Aes256Gcm {
    use ::aes_gcm::KeyInit;

    static CIPHER: ::std::sync::OnceLock<::aes_gcm::Aes256Gcm> = ::std::sync::OnceLock::new();
    CIPHER.get_or_init(|| {
        let secret = fresh_entropy();
        ::aes_gcm::Aes256Gcm::new(::aes_gcm::Key::<::aes_gcm::Aes256Gcm>::from_slice(&secret))
    })
}

/// The coder an API key's envelope is written with: base64 over its STANDARD alphabet
/// (`A-Za-z0-9+/`), with no `=` padding — the encoding a generated, encrypted key is
/// published in.
///
/// Every character of it is non-whitespace, which is `APIKey`'s own `pattern(\S)`. The
/// alphabet is the published one rather than a recoding of it: a key is an OPAQUE token
/// that a client copies verbatim into its JavaScript CAPTCHA integration and hands back to
/// this service unchanged, so what a holder of a key sees has to be what WAF publishes a
/// key as — anything that carries such a value into a URI escapes it as it escapes any
/// other opaque value, and a reader that decodes a key before using it reads this alphabet.
/// Nothing is written past the characters the value's own bytes need, so a key carries no
/// padding either.
///
/// The one coder for both directions: a key is MINTED with it ([`new_api_key`]) and a key
/// handed back is READ with it ([`api_key_envelope`]), so the form this service accepts is
/// the form it hands out.
fn api_key_coder() -> &'static ::base64::engine::general_purpose::GeneralPurpose {
    &::base64::engine::general_purpose::STANDARD_NO_PAD
}

/// The byte the record names `scope` by, or `None` for a value that names no scope at
/// all — a key is minted in one of the two namespaces the model has, and a value
/// outside them names none.
fn api_key_scope_byte(scope: &str) -> Option<u8> {
    API_KEY_SCOPE_BYTES
        .iter()
        .find(|(word, _)| *word == scope)
        .map(|(_, byte)| *byte)
}

/// The `Scope` word `byte` names, the inverse of [`api_key_scope_byte`], or `None` for a
/// byte naming no namespace.
fn api_key_scope_word(byte: u8) -> Option<&'static str> {
    API_KEY_SCOPE_BYTES
        .iter()
        .find(|(_, named)| *named == byte)
        .map(|(word, _)| *word)
}

/// The byte each `Scope` word is written as inside a key's record, stated once so the
/// writer and the reader of a key cannot disagree on it.
const API_KEY_SCOPE_BYTES: &[(&str, u8)] = &[(SCOPE_CLOUDFRONT, 1), (SCOPE_REGIONAL, 2)];

/// The record an API key's envelope seals: the key's own RECORD — the scope it was
/// minted in, the token domains it "contains" as the set they are
/// ([`normalized_token_domains`]), the version WAF manages it by and the instant it was
/// minted — beside the generation it is written under and the key's own fresh
/// identifier.
///
/// `None` when there is no key to seal at all: a scope that names neither namespace, a
/// definition naming no token domain (`TokenDomains` is `length(min 1)`), or a domain
/// carrying the byte the record separates domains with, which no `TokenDomain` does.
///
/// The record is written as the record's OWN BYTES — its fixed fields
/// ([`API_KEY_RECORD_OVERHEAD_LEN`]) and then the domains themselves, one
/// [`API_KEY_DOMAIN_SEPARATOR`] between each pair — so it is as wide as the definition it
/// carries and no wider, and a key is an encoding OVER that definition rather than a
/// document of this service's own whose syntax a client would be handed the width of.
fn api_key_record(
    scope: &str,
    token_domains: &[String],
    created_at_millis: i64,
) -> Option<Vec<u8>> {
    let entropy = fresh_entropy();
    let identifier = entropy.get(..API_KEY_IDENTIFIER_BYTES)?;
    let domains = normalized_token_domains(token_domains);
    if domains.is_empty()
        || domains
            .iter()
            .any(|domain| domain.is_empty() || domain.as_bytes().contains(&API_KEY_DOMAIN_SEPARATOR))
    {
        return None;
    }
    let mut record: Vec<u8> = Vec::with_capacity(API_KEY_RECORD_OVERHEAD_LEN);
    record.push(API_KEY_RECORD_GENERATION);
    record.push(api_key_scope_byte(scope)?);
    // The version a key WAF minted carries, which is the version its record is written
    // with: nothing here re-versions a stored key, so the value and the record agree on
    // it for the key's whole life.
    record.extend_from_slice(&MINTED_API_KEY_VERSION.to_be_bytes());
    record.extend_from_slice(&created_at_millis.to_be_bytes());
    record.extend_from_slice(identifier);
    for (index, domain) in domains.iter().enumerate() {
        if index > 0 {
            record.push(API_KEY_DOMAIN_SEPARATOR);
        }
        record.extend_from_slice(domain.as_bytes());
    }
    Some(record)
}

/// A fresh API key value for a key defined in `scope` over `token_domains` at
/// `created_at_millis`, or `None` when there is no key to hand back: a scope that
/// names no namespace, or a definition wider than a key can be rendered in.
///
/// `CreateAPIKey` answers "the generated, encrypted API key", an `APIKey`
/// (`@length(1..2048)`, `@pattern(\S)` —
/// `smithy_query(query="shape",shape="APIKey")`), and the key "contains a set of token
/// domains" a caller can "check" by decrypting it. So the value is the key's own
/// definition, sealed: a fresh [`API_KEY_NONCE_LEN`]-byte nonce, the ciphertext of
/// [`api_key_record`] and its [`API_KEY_TAG_LEN`]-byte tag, rendered with
/// [`api_key_coder`].
///
/// A key is therefore as wide as what it encodes — the definition's own bytes plus the
/// two fixed parts of the scheme ([`API_KEY_ENVELOPE_OVERHEAD_LEN`] and
/// [`API_KEY_RECORD_OVERHEAD_LEN`]) — so a key minted over five long domains
/// is wider than one minted over a single short one, and every key stays inside
/// `APIKey`'s own ceiling, which is the width a key is rendered up to at all
/// ([`MAX_API_KEY_ENVELOPE_LEN`]).
///
/// Each key carries its own identifier ([`API_KEY_IDENTIFIER_BYTES`]), so two mints
/// over one definition are two different values and no key can be predicted from the
/// definition it was asked for. A key is nevertheless MINTED only for a definition
/// the scope does not already hold one for
/// ([`ComAmazonawsWafv2Awswaf20190729State::api_key_for_token_domains`]), so a scope
/// holds one key per token-domain set however often a mint is called for it.
pub fn new_api_key(
    scope: &str,
    token_domains: &[String],
    created_at_millis: i64,
) -> Option<String> {
    use ::aes_gcm::aead::Aead;
    use ::base64::Engine as _;

    let entropy = fresh_entropy();
    let nonce = entropy.get(..API_KEY_NONCE_LEN)?;
    let sealed = api_key_cipher()
        .encrypt(
            ::aes_gcm::Nonce::from_slice(nonce),
            api_key_record(scope, token_domains, created_at_millis)?.as_slice(),
        )
        .ok()?;
    let mut envelope: Vec<u8> = Vec::with_capacity(nonce.len() + sealed.len());
    envelope.extend_from_slice(nonce);
    envelope.extend_from_slice(&sealed);
    // A definition whose record does not seal inside the length the model allows a
    // key is no key to hand back: the mint reports that rather than answering a value
    // outside `APIKey`'s own bounds.
    if !(MIN_API_KEY_ENVELOPE_LEN..=MAX_API_KEY_ENVELOPE_LEN).contains(&envelope.len()) {
        return None;
    }
    Some(api_key_coder().encode(envelope))
}

/// What an API key's envelope carries: the RECORD the key was minted with, read
/// back out of the key value itself.
///
/// This is what `GetDecryptedAPIKey` reports — "your API key in decrypted form", so a
/// caller can "check the token domains that you have defined for the key" — and it
/// comes from the value, not from a record beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecryptedApiKey {
    /// The `Scope` the key was defined in.
    pub scope: String,
    /// `APIKeySummary$TokenDomains`: the token domains the key was defined over, as
    /// the set they are ([`normalized_token_domains`]).
    pub token_domains: Vec<String>,
    /// `APIKeySummary$CreationTimestamp` as milliseconds since the Unix epoch.
    pub created_at_millis: i64,
    /// `APIKeySummary$Version`: the version WAF manages the key by, as the value
    /// itself carries it (see [`MINTED_API_KEY_VERSION`]).
    pub version: i32,
}

/// The envelope `value` decodes to, or `None` when it is not one at all: not unpadded
/// base64 over the key alphabet ([`api_key_coder`]), or not inside the widths an envelope
/// can have ([`MIN_API_KEY_ENVELOPE_LEN`]..=[`MAX_API_KEY_ENVELOPE_LEN`]).
///
/// The rendered length is read first, so a value the model would not even allow as a
/// key, or one that could not be an envelope at any width, is answered without
/// decoding it, and so is a width an unpadded rendering never takes
/// ([`LAST_GROUP_WITH_ONE_CHARACTER`]).
fn api_key_envelope(value: &str) -> Option<Vec<u8>> {
    use ::base64::Engine as _;

    let rendered = value.len();
    if !(api_key_rendered_len(MIN_API_KEY_ENVELOPE_LEN)
        ..=api_key_rendered_len(MAX_API_KEY_ENVELOPE_LEN))
        .contains(&rendered)
        || rendered % BASE64_GROUP_CHARACTERS == LAST_GROUP_WITH_ONE_CHARACTER
    {
        return None;
    }
    let decoded = api_key_coder().decode(value).ok()?;
    (MIN_API_KEY_ENVELOPE_LEN..=MAX_API_KEY_ENVELOPE_LEN)
        .contains(&decoded.len())
        .then_some(decoded)
}

/// How many characters base64 writes one whole group of three bytes as.
const BASE64_GROUP_CHARACTERS: usize = 4;

/// The one remainder an unpadded base64 rendering never leaves over its whole groups: a
/// single character carries six bits, which is no byte, so a width this far past a whole
/// group is no rendering of any envelope.
const LAST_GROUP_WITH_ONE_CHARACTER: usize = 1;

/// `true` when `value` has the form this service mints an API key in: an unpadded
/// standard-base64 envelope of a width a sealed definition can take, as
/// [`new_api_key`] renders it.
///
/// The FORM only, which is the first thing a value must have to be an envelope at
/// all: whether the envelope is one this service actually sealed is
/// [`decrypt_api_key`]'s answer, and that is what an operation taking a key judges a
/// value by, because a well-rendered envelope nothing sealed is no key WAF holds
/// anything for either.
pub fn is_api_key_shaped(value: &str) -> bool {
    api_key_envelope(value).is_some()
}

/// What `value` decrypts to, or `None` when it is not a key this service sealed — a
/// value of another form, one sealed under another record generation, or one whose
/// authentication tag does not hold.
pub fn decrypt_api_key(value: &str) -> Option<DecryptedApiKey> {
    use ::aes_gcm::aead::Aead;

    let envelope = api_key_envelope(value)?;
    let (nonce, sealed) = envelope.split_at(API_KEY_NONCE_LEN);
    let record = api_key_cipher()
        .decrypt(::aes_gcm::Nonce::from_slice(nonce), sealed)
        .ok()?;
    decrypted_definition(&record)
}

/// The definition the sealed `record` spells, or `None` for a record this build does
/// not read as one: another generation, a scope naming no namespace, a record too
/// short to carry its fixed fields, or a definition naming no token domain.
///
/// The inverse of [`api_key_record`], field for field, so what a key is MINTED with is
/// what a key READS back.
fn decrypted_definition(record: &[u8]) -> Option<DecryptedApiKey> {
    if *record.first()? != API_KEY_RECORD_GENERATION {
        return None;
    }
    let scope = api_key_scope_word(*record.get(API_KEY_GENERATION_LEN)?)?.to_string();
    let version_at = API_KEY_GENERATION_LEN + API_KEY_SCOPE_LEN;
    let version = i32::from_be_bytes(
        record
            .get(version_at..version_at + API_KEY_VERSION_LEN)?
            .try_into()
            .ok()?,
    );
    let minted_at = version_at + API_KEY_VERSION_LEN;
    let created_at_millis = i64::from_be_bytes(
        record
            .get(minted_at..minted_at + API_KEY_CREATION_TIMESTAMP_LEN)?
            .try_into()
            .ok()?,
    );
    // The identifier is read even though no reader reports it: a record that does not
    // carry one whole is not a record this service sealed.
    record.get(minted_at + API_KEY_CREATION_TIMESTAMP_LEN..API_KEY_RECORD_OVERHEAD_LEN)?;
    let mut token_domains: Vec<String> = Vec::new();
    for domain in record
        .get(API_KEY_RECORD_OVERHEAD_LEN..)?
        .split(|byte| *byte == API_KEY_DOMAIN_SEPARATOR)
    {
        let domain = ::std::str::from_utf8(domain).ok()?;
        if domain.is_empty() {
            return None;
        }
        token_domains.push(domain.to_string());
    }
    Some(DecryptedApiKey {
        scope,
        token_domains,
        created_at_millis,
        version,
    })
}
