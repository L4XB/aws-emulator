// SPDX-License-Identifier: CC0-1.0

//! The secret MATERIAL a session's references stand on: the certificates a start installs in
//! the session it is about to create, and the credentials a proxy of that session is reached
//! with.
//!
//! A session's `certificates` and the `basicAuth` of its `proxyConfiguration` carry no
//! material of their own — each is the ARN of a Secrets Manager secret the CALLER holds the
//! material in — so the material is READ out of the service that holds it ([`secret_value`],
//! `GetSecretValue` over the in-process callback into this same emulator, with the one client
//! and the one Region reading this crate makes of a secret ARN,
//! [`super::resource_api_keys`]), and checked BEFORE a session is created:
//!
//! * a certificate secret has to hold PEM-encoded X.509 certificates, and the clock has to lie
//!   inside the validity window of every certificate it holds — a certificate whose window has
//!   closed, one whose window has not opened yet and material that is no certificate at all
//!   are all unusable as the session's trust anchor
//!   ([`certificate_authorities_in`]);
//! * a proxy credential secret has to hold "a JSON object with `username` and `password`
//!   string fields that meet validation requirements", with the characters and the length each
//!   field is published with (source: smithy_query query="shape" shape="BasicAuth")
//!   ([`basic_auth_in`]).
//!
//! Material that fails one of those checks refuses the START: the session is never created, so
//! a client that mis-populated a secret is told so instead of being handed a healthy-looking
//! session that would run with no usable TLS material. The reading is what a session STANDS
//! ON, which is why it happens before any session state is allocated — and what one start may
//! spend on it is bounded here ([`MAX_SECRETS_READ_PER_START`]), because every reference costs
//! one read of the service holding it.
//!
//! What the reading YIELDS for a usable certificate secret is the certificate authorities the
//! session TRUSTS ([`InstalledAuthorities`]): the code interpreter plane installs them in the
//! session's own trust store ([`super::code_interpreter_trust_store`]), so code running in the
//! session verifies TLS against the authorities the caller provisioned.
//!
//! # A secret this emulator cannot read
//!
//! A reference the holding service ANSWERED about and would not serve — no such secret, or a read
//! the policies in force do not permit — carries no material at all, so it refuses the start
//! exactly as material that cannot be used does: the session would otherwise run claiming trust
//! material nothing could ever fetch. What the holding service said decides it
//! ([`SECRET_UNREADABLE_CODES`]), the same way the objects a session is configured from are
//! resolved on what the object store said ([`super::session_resource_objects`]).
//!
//! Nothing ANSWERED is a different fact: no Secrets Manager mounted beside this service, or a
//! call that could not be dispatched, establishes nothing about the reference and is nobody's
//! fault, so it refuses nothing — which is the rule every cross-service pre-condition of this
//! tree follows.
//!
//! # A secret THIS CALLER may not read
//!
//! The material is the CALLER's, kept in the caller's own secret, and the read is made as the
//! caller: a start naming a secret the identity-based policies in force on the caller do not let
//! it read is refused, whether or not this emulator could itself have fetched it
//! ([`super::authorization::secret_read_denial`], decided against
//! [`super::authorization::SECRET_READ_ACTION`] on the secret ARN the request carried). A session
//! granted a certificate its caller has no permission to read would be a session standing on
//! material its caller could never have supplied. What such a refusal QUOTES is Secrets Manager's
//! own denial, inside the frame this plane states around a failed fetch
//! ([`certificate_read_denied`]), so a caller reads the authorization failure as the holding
//! service worded it.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
use std::time::SystemTime;

use crate::ops::types::{
    Certificate, CertificateLocation, Proxy, ProxyConfiguration, ProxyCredentials,
};

/// The pre-encapsulation boundary a PEM certificate message opens with, and the
/// post-encapsulation boundary it closes with (RFC 7468 section 5.1).
const CERTIFICATE_PEM_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
/// See [`CERTIFICATE_PEM_BEGIN`].
const CERTIFICATE_PEM_END: &str = "-----END CERTIFICATE-----";

/// The characters `BasicAuth`'s `username` is published with, `^[a-zA-Z0-9@._+=\-]+$`, and the
/// ones its `password` is published with, `^[a-zA-Z0-9@._+=\-!#$%&*]+$` (source: smithy_query
/// query="shape" shape="BasicAuth").
const USERNAME_EXTRA_CHARACTERS: &str = "@._+=-";
/// See [`USERNAME_EXTRA_CHARACTERS`].
const PASSWORD_EXTRA_CHARACTERS: &str = "@._+=-!#$%&*";

/// The most characters either field may carry: "Both fields have a maximum length of 256
/// characters" (same source).
const MAX_BASIC_AUTH_FIELD_CHARACTERS: usize = 256;

/// The fixed text every refusal of certificate material opens with, before the clause that says
/// what the material is not: setting the session's certificate up is the step that failed, and
/// the certificate CONFIG is what the caller has to go back to.
const CERTIFICATE_SETUP_REFUSAL: &str =
    "Failed to set up certificate. Validate your certificate config: ";

/// Likewise for proxy credentials: the step that failed is setting the browser's proxy up —
/// `proxyConfiguration` is a member of the browser start alone (source: smithy_query
/// query="operation" operation="StartBrowserSession,StartCodeInterpreterSession"), so no other
/// session plane reaches this text.
const PROXY_SETUP_REFUSAL: &str = "Failed to set up browser proxy: ";

/// The certificate authorities a session installs, in the order its `certificates` referenced
/// them: the PEM message of each certificate the referenced secrets held.
pub type InstalledAuthorities = Vec<String>;

/// Why no session may be created for a request: the material one of its references holds
/// cannot be used for what the session needs it for.
///
/// Carries the member that referenced it and the whole sentence, so the two start operations
/// only decide which of their own modelled errors each travels in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusableSecretMaterial {
    /// The request member the unusable reference is, as a `fieldList` entry names one.
    pub member: String,
    pub message: String,
}

/// What a certificate secret's material is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificateMaterialFault {
    /// The value holds no PEM-encoded X.509 certificate at all, or holds PEM that does not
    /// decode as one.
    NotACertificate,
    /// The holding service served the secret and it carries NO STRING VALUE: a certificate is
    /// installed from the secret's string value, so a secret holding only binary bytes holds no
    /// certificate for this start to install — which is a secret carrying no certificate rather
    /// than certificate bytes that do not parse.
    NoCertificateValue,
    /// The holding service would not serve the secret at all: there is no such secret, or this
    /// caller may not read it.
    Unreadable,
    /// The certificate's validity window has not opened yet, at the instant carried.
    NotYetValid(SystemTime),
    /// The certificate's validity window has closed, at the instant carried.
    Expired(SystemTime),
}

/// What a proxy credential secret's material is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasicAuthMaterialFault {
    /// The value is no JSON object — a value held as BINARY bytes rather than as a string
    /// included, since the credentials are read out of the secret's string value.
    NotAJsonObject,
    /// The holding service would not serve the secret at all: there is no such secret, or this
    /// caller may not read it.
    Unreadable,
    /// The object states no `username` string, or states an empty one.
    NoUsername,
    /// The object states no `password` string, or states an empty one.
    NoPassword,
    /// The `username` carries a character or a length the member is not published with.
    UsernameRefused,
    /// Likewise for the `password`.
    PasswordRefused,
}

/// The most secrets ONE start reads the material of.
///
/// The published bounds put a start's references at 205 at most — `certificates` is 1..200
/// entries (source: smithy_query query="shape" shape="Certificates") and
/// `ProxyConfiguration$proxies` is 1..5 (source: smithy_query query="shape"
/// shape="ProxyConfiguration") — so this ceiling is above every start the model admits. It is
/// stated in HOST code all the same: each reference costs one read of the service holding it,
/// and what one request may spend is decided here rather than by the request.
pub const MAX_SECRETS_READ_PER_START: usize = 256;

/// The Secrets Manager error codes in which the holding service ANSWERS that a reference names
/// nothing this caller can read: there is no such secret, or the read is not permitted (source:
/// smithy_query query="operation" operation="GetSecretValue" on that service's model, whose
/// errors are `ResourceNotFoundException` | `InvalidParameterException` |
/// `InvalidRequestException` | `DecryptionFailure` | `InternalServiceError`, beside the
/// `AccessDeniedException` every call of that service is authorized against).
///
/// Every OTHER answer, and a failure naming no code at all, establishes nothing about the
/// reference: a deployment with no Secrets Manager mounted beside this service answers the
/// routing failure of the emulator itself, which is no statement about the caller's secret.
pub const SECRET_UNREADABLE_CODES: &[&str] = &[
    "ResourceNotFoundException",
    "AccessDeniedException",
    "InvalidParameterException",
    "InvalidRequestException",
    "DecryptionFailure",
];

/// What a read of ONE referenced secret established.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SecretRead {
    /// The holding service served the secret's STRING value, which is the material.
    Held(String),
    /// It served the secret and the secret carries no string value: the material is held as
    /// binary bytes, which is neither a certificate nor a credentials document.
    NoStringValue,
    /// It answered that the reference names nothing this caller can read
    /// ([`SECRET_UNREADABLE_CODES`]).
    Unreadable,
    /// Nothing was established about the reference at all.
    Unestablished,
}

/// Read and check every secret the start of a session references, and answer the certificate
/// authorities a usable certificate secret installs.
///
/// `certificates` and `proxy` are the request's own members; `request_region` is the Region the
/// request was signed for, which addresses the holding service for a secret ARN naming none.
/// What is answered is held to what one session's trust store may hold
/// ([`super::within_store_ceilings`]), because the material is the caller's, and how many
/// secrets are read at all is held to [`MAX_SECRETS_READ_PER_START`].
///
/// Call it with NO state guard held — it awaits.
pub async fn session_secret_material<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    certificates: Option<&[Certificate]>,
    proxy: Option<&ProxyConfiguration>,
) -> Result<InstalledAuthorities, UnusableSecretMaterial> {
    let now = SystemTime::now();
    let mut installed: InstalledAuthorities = Vec::new();
    let mut read = 0usize;
    for (position, certificate) in certificates.unwrap_or_default().iter().enumerate() {
        if read >= MAX_SECRETS_READ_PER_START {
            break;
        }
        let CertificateLocation::secretsManager(location) = &certificate.location;
        let secret_arn = location.secret_arn.as_str();
        read = read.saturating_add(1);
        // The read is made AS THE CALLER, so what the caller may read decides it before anything
        // is fetched: a secret the policies in force on this caller do not grant it is no
        // material this start may stand on, whatever the secret holds.
        if let Some(denial) = super::authorization::secret_read_denial(engine, ctx, secret_arn) {
            return Err(UnusableSecretMaterial {
                member: certificate_member_path(position),
                message: certificate_read_denied(secret_arn, &denial),
            });
        }
        let value = match secret_value(ctx, request_region, secret_arn).await {
            SecretRead::Held(value) => value,
            // The secret was served and holds no string value, so it holds no certificate; and
            // a secret the holding service would not serve at all carries no material this
            // session could stand on. Either way no session is created.
            SecretRead::NoStringValue => {
                return Err(UnusableSecretMaterial {
                    member: certificate_member_path(position),
                    message: certificate_refusal(
                        secret_arn,
                        CertificateMaterialFault::NoCertificateValue,
                    ),
                });
            }
            SecretRead::Unreadable => {
                return Err(UnusableSecretMaterial {
                    member: certificate_member_path(position),
                    message: certificate_refusal(secret_arn, CertificateMaterialFault::Unreadable),
                });
            }
            // Nothing was established about this reference, so nothing is the caller's fault.
            SecretRead::Unestablished => continue,
        };
        match certificate_authorities_in(&value, now) {
            Ok(authorities) => installed.extend(authorities),
            Err(fault) => {
                return Err(UnusableSecretMaterial {
                    member: certificate_member_path(position),
                    message: certificate_refusal(secret_arn, fault),
                });
            }
        }
    }
    for (position, secret_arn) in proxy_credential_secrets(proxy) {
        if read >= MAX_SECRETS_READ_PER_START {
            break;
        }
        read = read.saturating_add(1);
        // Read as the caller too: the credentials a proxy is reached with are the caller's own
        // secret, and the browser start's model states the permission that read requires. A
        // caller the policies do not grant it is told what a read it may not make is told
        // ([`BasicAuthMaterialFault::Unreadable`]) — nothing of the secret is established.
        if super::authorization::secret_read_denial(engine, ctx, &secret_arn).is_some() {
            return Err(UnusableSecretMaterial {
                member: basic_auth_member_path(position),
                message: basic_auth_refusal(BasicAuthMaterialFault::Unreadable),
            });
        }
        let value = match secret_value(ctx, request_region, &secret_arn).await {
            SecretRead::Held(value) => value,
            SecretRead::NoStringValue => {
                return Err(UnusableSecretMaterial {
                    member: basic_auth_member_path(position),
                    message: basic_auth_refusal(BasicAuthMaterialFault::NotAJsonObject),
                });
            }
            SecretRead::Unreadable => {
                return Err(UnusableSecretMaterial {
                    member: basic_auth_member_path(position),
                    message: basic_auth_refusal(BasicAuthMaterialFault::Unreadable),
                });
            }
            SecretRead::Unestablished => continue,
        };
        if let Err(fault) = basic_auth_in(&value) {
            return Err(UnusableSecretMaterial {
                member: basic_auth_member_path(position),
                message: basic_auth_refusal(fault),
            });
        }
    }
    Ok(super::within_store_ceilings(installed))
}

/// Every proxy of `proxy` that is reached with HTTP Basic credentials, as `(position of the
/// proxy, the secret holding them)`.
///
/// `Proxy` and `ProxyCredentials` are unions whose only member is the external proxy and basic
/// authentication, so a proxy with no `credentials` is reached "without authentication (useful
/// for IP-allowlisted proxies)" and references no secret at all.
fn proxy_credential_secrets(proxy: Option<&ProxyConfiguration>) -> Vec<(usize, String)> {
    let Some(configuration) = proxy else {
        return Vec::new();
    };
    let mut held = Vec::new();
    for (position, Proxy::externalProxy(external)) in configuration.proxies.iter().enumerate() {
        if let Some(ProxyCredentials::basicAuth(basic)) = external.credentials.as_ref() {
            held.push((position, basic.secret_arn.clone()));
        }
    }
    held
}

/// What the secret `secret_arn` holds, as the material a session stands on.
///
/// A secret carries either a string value or binary bytes, and both a certificate and a
/// credentials document are read out of the STRING value: a secret holding only bytes holds
/// neither, which is what the start is refused for rather than silently read as text.
async fn secret_value(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    secret_arn: &str,
) -> SecretRead {
    let region = super::resource_api_keys::holding_region(secret_arn, request_region);
    let answer = match super::resource_api_keys::secrets_manager_client(ctx.callback(), region)
        .get_secret_value()
        .secret_id(secret_arn)
        .send()
        .await
    {
        Ok(answer) => answer,
        Err(failure) => return answered_refusal(&failure),
    };
    match answer.secret_string() {
        Some(held) => SecretRead::Held(held.to_string()),
        None => SecretRead::NoStringValue,
    }
}

/// What the holding service's refusal `failure` established about the reference.
///
/// An answer naming one of [`SECRET_UNREADABLE_CODES`] is that service itself saying the
/// reference names nothing this caller can read. Any other answer, and a failure naming no code
/// at all, establishes nothing: there was no Secrets Manager to ask, or the call could not be
/// dispatched.
fn answered_refusal<E: ProvideErrorMetadata + ::std::fmt::Debug>(failure: &E) -> SecretRead {
    // Only this one read of the error's metadata is about its type; the classification below
    // names none, so one body of it is compiled for every caller rather than one per SDK error
    // type.
    refusal_naming(failure.code())
}

/// [`answered_refusal`] for a refusal already read as the error CODE it names.
fn refusal_naming(code: Option<&str>) -> SecretRead {
    match code {
        Some(code) if SECRET_UNREADABLE_CODES.contains(&code) => SecretRead::Unreadable,
        _ => SecretRead::Unestablished,
    }
}

/// The certificate authorities the material `value` holds, or why it holds none this session
/// can stand on.
///
/// The PEM framing and the DER inside it are decoded by the `x509-cert` parser rather than by
/// anything here, so the validity window read against `now` is the certificate's OWN. Every
/// certificate the material frames is checked: material framing one usable and one unusable
/// certificate is unusable, because the session would otherwise install an anchor that cannot
/// verify anything.
pub fn certificate_authorities_in(
    value: &str,
    now: SystemTime,
) -> Result<InstalledAuthorities, CertificateMaterialFault> {
    use ::x509_cert::der::DecodePem;

    let material = certificate_material_of(value);
    let messages = certificate_messages_in(&material);
    if messages.is_empty() {
        return Err(CertificateMaterialFault::NotACertificate);
    }
    for message in &messages {
        let read = ::x509_cert::Certificate::from_pem(message.as_bytes())
            .map_err(|_unreadable| CertificateMaterialFault::NotACertificate)?;
        let validity = &read.tbs_certificate.validity;
        let not_before = validity.not_before.to_system_time();
        let not_after = validity.not_after.to_system_time();
        if now < not_before {
            return Err(CertificateMaterialFault::NotYetValid(not_before));
        }
        if now > not_after {
            return Err(CertificateMaterialFault::Expired(not_after));
        }
    }
    Ok(messages)
}

/// Where the certificate material is in a secret's value: the first string a JSON document in
/// it states that frames a certificate, which is how a secret holding several fields carries
/// one, else the value ITSELF, which is how a secret holding only a certificate carries it.
///
/// The document is read first because the value of a secret that carries a certificate as one
/// of its fields frames that certificate only once the document has been decoded — its line
/// breaks are escaped until then.
///
/// Answers the value unchanged when neither applies, so what is reported is that the value
/// holds no certificate rather than that this reading looked in the wrong place.
fn certificate_material_of(value: &str) -> String {
    if let Ok(::serde_json::Value::Object(document)) = ::serde_json::from_str(value) {
        if let Some(held) = document
            .values()
            .filter_map(::serde_json::Value::as_str)
            .find(|held| held.contains(CERTIFICATE_PEM_BEGIN))
        {
            return held.to_string();
        }
    }
    value.to_string()
}

/// Each PEM CERTIFICATE message `material` frames, in the order it frames them.
///
/// The scan is the FRAMING only — it finds each message's begin and end boundary — so nothing
/// here looks inside a certificate: that is the parser's work. A begin boundary with no end
/// boundary after it frames no message.
fn certificate_messages_in(material: &str) -> Vec<String> {
    let mut held = Vec::new();
    let mut rest = material;
    while let Some(start) = rest.find(CERTIFICATE_PEM_BEGIN) {
        let after_start = &rest[start..];
        let Some(end) = after_start.find(CERTIFICATE_PEM_END) else {
            break;
        };
        let end = end + CERTIFICATE_PEM_END.len();
        held.push(after_start[..end].to_string());
        rest = &after_start[end..];
    }
    held
}

/// Check the proxy credentials the material `value` holds.
pub fn basic_auth_in(value: &str) -> Result<(), BasicAuthMaterialFault> {
    let Ok(::serde_json::Value::Object(document)) = ::serde_json::from_str(value) else {
        return Err(BasicAuthMaterialFault::NotAJsonObject);
    };
    let field = |name: &str| {
        document
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .filter(|held| !held.is_empty())
            .map(str::to_string)
    };
    let username = field("username").ok_or(BasicAuthMaterialFault::NoUsername)?;
    let password = field("password").ok_or(BasicAuthMaterialFault::NoPassword)?;
    if !published_field(&username, USERNAME_EXTRA_CHARACTERS) {
        return Err(BasicAuthMaterialFault::UsernameRefused);
    }
    if !published_field(&password, PASSWORD_EXTRA_CHARACTERS) {
        return Err(BasicAuthMaterialFault::PasswordRefused);
    }
    Ok(())
}

/// Whether `field` carries only characters the member publishes and no more characters than it
/// publishes ([`MAX_BASIC_AUTH_FIELD_CHARACTERS`]).
fn published_field(field: &str, extra: &str) -> bool {
    field.chars().count() <= MAX_BASIC_AUTH_FIELD_CHARACTERS
        && field
            .chars()
            .all(|held| held.is_ascii_alphanumeric() || extra.contains(held))
}

/// Which member of the request a certificate reference is, as the refusal names it.
fn certificate_member_path(position: usize) -> String {
    format!("certificates[{position}].location.secretsManager.secretArn")
}

/// Likewise for the credentials of one proxy.
fn basic_auth_member_path(position: usize) -> String {
    format!(
        "proxyConfiguration.proxies[{position}].externalProxy.credentials.basicAuth.secretArn"
    )
}

/// How a start refuses certificate material: the fixed text of the setup step that failed
/// ([`CERTIFICATE_SETUP_REFUSAL`]), then the clause for what the material is not, carrying the
/// request's own secret ARN and — where the fault IS a validity bound — the bound the stored
/// certificate holds. Nothing of the material itself, which is a secret's content.
///
/// A window fault quotes the bound the caller has to act on, because it is what says WHEN the
/// material becomes (or stopped being) usable: a closed window quotes its `notAfter` and asks
/// for a renewal, an unopened one quotes its `notBefore`. A fault that is not about the window
/// quotes no instant, since there is no certificate to read one off. Which request member
/// referenced the secret is the `fieldList` entry's business
/// ([`UnusableSecretMaterial::member`]), which is where a client reads it programmatically.
fn certificate_refusal(secret_arn: &str, fault: CertificateMaterialFault) -> String {
    let said = match fault {
        CertificateMaterialFault::NotACertificate => format!(
            "Certificate content is not valid PEM/X.509 format: {secret_arn}. Check your \
             certificate format in Secrets Manager."
        ),
        // The secret was served and holds no string value at all, so there is no certificate in
        // it to find — which is what the caller has to act on, rather than anything about a
        // format nothing was read in.
        CertificateMaterialFault::NoCertificateValue => {
            format!("Certificate secret not found in Secrets Manager: {secret_arn}")
        }
        // The material was never served, so nothing is said about what it IS: what the caller
        // has to act on is the reference and the read of it.
        CertificateMaterialFault::Unreadable => format!(
            "Unable to retrieve certificate from Secrets Manager: {secret_arn}. Verify that the \
             secret exists and that you have permission to read it."
        ),
        CertificateMaterialFault::NotYetValid(not_before) => format!(
            "Certificate is not yet valid. Valid from: {}. Certificate: {secret_arn}",
            certificate_instant(not_before)
        ),
        CertificateMaterialFault::Expired(not_after) => format!(
            "Certificate has expired on: {}. Renew your certificate and retry: {secret_arn}",
            certificate_instant(not_after)
        ),
    };
    format!("{CERTIFICATE_SETUP_REFUSAL}{said}")
}

/// How a start refuses a certificate secret THIS CALLER may not read: the same setup-step text
/// every certificate refusal opens with, the frame this plane states around a failed FETCH of the
/// material — the secret the request named, the class the holding service refused under and what
/// the caller has to go back to — and then `denial`, which is Secrets Manager's own sentence,
/// inside the envelope an SDK states around the call that came back refused
/// ([`::service_common::relayed_refusal`]).
///
/// The variable parts are the secret ARN the request carried and the denial the authorization
/// decision worded (which names the principal that signed, the action and the same ARN); the
/// envelope's request id belongs to the relayed call, so one is minted per call and nothing in it
/// is derived from the request.
fn certificate_read_denied(secret_arn: &str, denial: &str) -> String {
    format!(
        "{CERTIFICATE_SETUP_REFUSAL}Unexpected error fetching certificate: {secret_arn} \
         [{SECRET_READ_DENIED_CLASS}]. Check your certificate config in Secrets Manager and \
         provide a valid certificate. Reason: {denial}{}",
        ::service_common::relayed_refusal::relay_envelope(
            ::service_common::relayed_refusal::RelayedCall::once(
                SECRETS_MANAGER_SERVICE,
                SECRET_READ_DENIED_STATUS,
            )
        )
    )
}

/// The error class Secrets Manager refuses an unauthorized read under, as the frame above names
/// it: the class every call of that service is authorized against (source: smithy_query
/// query="operation" operation="GetSecretValue" on that service's model, beside
/// [`SECRET_UNREADABLE_CODES`]).
const SECRET_READ_DENIED_CLASS: &str = "AccessDeniedException";

/// The HTTP status that refusal carries, and the name the SDK layer that relayed the call reports
/// the holding service under — the two facts the relayed envelope states about the call.
const SECRET_READ_DENIED_STATUS: u16 = 400;
/// See [`SECRET_READ_DENIED_STATUS`].
const SECRETS_MANAGER_SERVICE: &str = "SecretsManager";

/// A validity bound as a refusal quotes it: the instant to the second, `YYYY-MM-DDThh:mm:ssZ`.
///
/// Rendered through the one timestamp rendering this workspace has (`aws_smithy_types`' calendar
/// arithmetic) rather than computed here, off WHOLE seconds, so no fraction is ever printed —
/// an X.509 validity bound carries none anyway.
fn certificate_instant(at: SystemTime) -> String {
    let seconds = match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        Err(before) => {
            i64::try_from(before.duration().as_secs()).map_or(i64::MIN, i64::wrapping_neg)
        }
    };
    ::aws_smithy_types::DateTime::from_secs(seconds)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// How a start refuses proxy credentials, the same way: the fixed text of the setup step that
/// failed ([`PROXY_SETUP_REFUSAL`]), then the clause for the FIELD of the credentials the
/// caller has to correct.
///
/// The whole sentence is fixed text but the field's name: the secret is not named at all,
/// because what a caller has to act on is which field of the credentials it must add or
/// respell, and the secret it keeps them in is the `fieldList` entry's business
/// ([`UnusableSecretMaterial::member`]). Material that is no JSON object at all states neither
/// published field, so it is reported as the first one missing — the same sentence, rather than
/// a second one for a caller to match.
fn basic_auth_refusal(fault: BasicAuthMaterialFault) -> String {
    let said = match fault {
        BasicAuthMaterialFault::NotAJsonObject | BasicAuthMaterialFault::NoUsername => {
            missing_basic_auth_field("username")
        }
        // Nothing was served to read a field out of, so the clause is about the read instead.
        BasicAuthMaterialFault::Unreadable => {
            "Unable to retrieve credentials from Secrets Manager. Verify that the secret exists \
             and that you have permission to read it."
                .to_string()
        }
        BasicAuthMaterialFault::NoPassword => missing_basic_auth_field("password"),
        // Present, but spelled outside what the member publishes: "a JSON object with username
        // and password string fields that meet validation requirements" (source: smithy_query
        // query="shape" shape="BasicAuth").
        BasicAuthMaterialFault::UsernameRefused => refused_basic_auth_field("username"),
        BasicAuthMaterialFault::PasswordRefused => refused_basic_auth_field("password"),
    };
    format!("{PROXY_SETUP_REFUSAL}{said}")
}

/// The clause for a published `BasicAuth` field the credentials do not state as a non-empty
/// string.
fn missing_basic_auth_field(field: &str) -> String {
    format!("Field '{field}' is missing or empty in secret")
}

/// The clause for one the credentials state outside the characters or the length the member
/// publishes.
fn refused_basic_auth_field(field: &str) -> String {
    format!("Field '{field}' in secret does not meet validation requirements")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// One certificate authority, minted for the window `(not_before, not_after)` so the
    /// window a reading reports is one no code here holds as a literal.
    fn authority(common_name: &str, not_before: SystemTime, not_after: SystemTime) -> String {
        let mut parameters = ::rcgen::CertificateParams::new(Vec::<String>::new())
            .expect("the certificate parameters are well-formed");
        parameters.distinguished_name = ::rcgen::DistinguishedName::new();
        parameters
            .distinguished_name
            .push(::rcgen::DnType::CommonName, common_name);
        parameters.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
        parameters.not_before = ::time::OffsetDateTime::from(not_before);
        parameters.not_after = ::time::OffsetDateTime::from(not_after);
        let key = ::rcgen::KeyPair::generate().expect("a key pair");
        parameters
            .self_signed(&key)
            .expect("a self-signed authority")
            .pem()
    }

    /// RULE: material holds a usable certificate exactly when it frames PEM X.509
    /// certificates and the clock lies inside the window of every one of them.
    #[test]
    fn certificate_material_is_usable_only_inside_every_window() {
        let now = SystemTime::now();
        let day = Duration::from_secs(86_400);
        let valid = authority("valid-ca", now - day, now + day);
        let expired = authority("expired-ca", now - day * 3, now - day);
        let not_yet = authority("future-ca", now + day, now + day * 3);

        let cases: Vec<(&str, String, Result<usize, CertificateMaterialFault>)> = vec![
            ("one certificate inside its window", valid.clone(), Ok(1)),
            (
                "two certificates, both inside their windows",
                format!("{valid}{valid}"),
                Ok(2),
            ),
            (
                "the certificate carried in a JSON field beside others",
                ::serde_json::json!({"note": "ca", "certificate": valid.clone()}).to_string(),
                Ok(1),
            ),
            (
                "a window that has closed",
                expired.clone(),
                Err(CertificateMaterialFault::Expired(
                    // Read back off the certificate itself, so the case states the window
                    // rather than restating this module.
                    window_of(&expired).1,
                )),
            ),
            (
                "a window that has not opened",
                not_yet.clone(),
                Err(CertificateMaterialFault::NotYetValid(
                    window_of(&not_yet).0,
                )),
            ),
            (
                "a usable certificate beside an expired one",
                format!("{valid}{expired}"),
                Err(CertificateMaterialFault::Expired(window_of(&expired).1)),
            ),
            (
                "material that is no PEM at all",
                "not-a-certificate".to_string(),
                Err(CertificateMaterialFault::NotACertificate),
            ),
            (
                "an empty value",
                String::new(),
                Err(CertificateMaterialFault::NotACertificate),
            ),
            (
                "a PEM message of another type",
                "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n".to_string(),
                Err(CertificateMaterialFault::NotACertificate),
            ),
            (
                "certificate framing whose body is not a certificate",
                format!("{CERTIFICATE_PEM_BEGIN}\nAAAA\n{CERTIFICATE_PEM_END}\n"),
                Err(CertificateMaterialFault::NotACertificate),
            ),
            (
                "a begin boundary with no end boundary",
                format!("{CERTIFICATE_PEM_BEGIN}\nAAAA\n"),
                Err(CertificateMaterialFault::NotACertificate),
            ),
        ];

        for (case, material, expected) in cases {
            let read = certificate_authorities_in(&material, now);
            match expected {
                Ok(count) => {
                    let authorities = read.unwrap_or_else(|fault| {
                        panic!("case {case:?}: expected {count} authorities, got {fault:?}")
                    });
                    assert_eq!(
                        authorities.len(),
                        count,
                        "case {case:?}: expected {count} authorities, got {authorities:?}"
                    );
                    for held in &authorities {
                        assert!(
                            held.starts_with(CERTIFICATE_PEM_BEGIN)
                                && held.ends_with(CERTIFICATE_PEM_END),
                            "case {case:?}: an installed authority is one PEM message, got \
                             {held:?}"
                        );
                    }
                }
                Err(fault) => assert_eq!(
                    read.as_ref().err(),
                    Some(&fault),
                    "case {case:?}: expected {fault:?}, got {read:?}"
                ),
            }
        }
    }

    /// The validity window `pem` carries, read by the parser rather than remembered.
    fn window_of(pem: &str) -> (SystemTime, SystemTime) {
        use ::x509_cert::der::DecodePem;

        let read = ::x509_cert::Certificate::from_pem(pem.as_bytes()).expect("a certificate");
        let validity = &read.tbs_certificate.validity;
        (
            validity.not_before.to_system_time(),
            validity.not_after.to_system_time(),
        )
    }

    /// RULE: proxy credentials are a JSON object with a `username` and a `password` string,
    /// each within the characters and the length the member publishes.
    #[test]
    fn proxy_credentials_need_both_published_fields() {
        let cases: Vec<(&str, String, Result<(), BasicAuthMaterialFault>)> = vec![
            (
                // The layout the member's own documentation shows.
                "both fields",
                ::serde_json::json!({"username": "proxy_user", "password": "secure_password"})
                    .to_string(),
                Ok(()),
            ),
            (
                "both fields, in the published characters",
                ::serde_json::json!({"username": "proxy.user@example", "password": "s3cure!pass"})
                    .to_string(),
                Ok(()),
            ),
            (
                "both fields beside another the service does not read",
                ::serde_json::json!({"username": "u", "password": "p", "note": "n"}).to_string(),
                Ok(()),
            ),
            (
                "every published character of each field",
                ::serde_json::json!({
                    "username": "aZ09@._+=-",
                    "password": "aZ09@._+=-!#$%&*",
                })
                .to_string(),
                Ok(()),
            ),
            (
                "both fields at the published length",
                ::serde_json::json!({
                    "username": "u".repeat(MAX_BASIC_AUTH_FIELD_CHARACTERS),
                    "password": "p".repeat(MAX_BASIC_AUTH_FIELD_CHARACTERS),
                })
                .to_string(),
                Ok(()),
            ),
            (
                "a username one character past the published length",
                ::serde_json::json!({
                    "username": "u".repeat(MAX_BASIC_AUTH_FIELD_CHARACTERS + 1),
                    "password": "p",
                })
                .to_string(),
                Err(BasicAuthMaterialFault::UsernameRefused),
            ),
            (
                "a password one character past the published length",
                ::serde_json::json!({
                    "username": "u",
                    "password": "p".repeat(MAX_BASIC_AUTH_FIELD_CHARACTERS + 1),
                })
                .to_string(),
                Err(BasicAuthMaterialFault::PasswordRefused),
            ),
            (
                "a username with no password",
                ::serde_json::json!({"username": "u"}).to_string(),
                Err(BasicAuthMaterialFault::NoPassword),
            ),
            (
                "an empty password",
                ::serde_json::json!({"username": "u", "password": ""}).to_string(),
                Err(BasicAuthMaterialFault::NoPassword),
            ),
            (
                "a password that is no string",
                ::serde_json::json!({"username": "u", "password": 1}).to_string(),
                Err(BasicAuthMaterialFault::NoPassword),
            ),
            (
                "a password with no username",
                ::serde_json::json!({"password": "p"}).to_string(),
                Err(BasicAuthMaterialFault::NoUsername),
            ),
            (
                "a value that is no JSON document",
                "proxy_user:secure_password".to_string(),
                Err(BasicAuthMaterialFault::NotAJsonObject),
            ),
            (
                "a JSON value that is no object",
                "[\"u\",\"p\"]".to_string(),
                Err(BasicAuthMaterialFault::NotAJsonObject),
            ),
            (
                "a password outside the published characters",
                ::serde_json::json!({"username": "u", "password": "p p"}).to_string(),
                Err(BasicAuthMaterialFault::PasswordRefused),
            ),
        ];

        for (case, material, expected) in cases {
            let read = basic_auth_in(&material);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// `at` as `YYYY-MM-DDThh:mm:ssZ`: rendered from the instant's OWN calendar components by
    /// the date-time library rather than by the module under test.
    fn rendered(at: SystemTime) -> String {
        let at = ::time::OffsetDateTime::from(at);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            at.year(),
            u8::from(at.month()),
            at.day(),
            at.hour(),
            at.minute(),
            at.second()
        )
    }

    /// RULE: a refusal is the fixed text of the SETUP STEP that failed, then the clause for what
    /// the material is not — naming the secret the request referenced where the step quotes it,
    /// and quoting the validity bound the stored certificate holds where the fault IS that bound
    /// — while the request member that referenced the secret is what the `fieldList` entry
    /// names; neither carries anything of the material itself, which is a secret's content.
    #[test]
    fn a_refusal_states_the_setup_step_that_failed() {
        let secret = "arn:aws:secretsmanager:us-east-1:000000000000:secret:ca-AbCdEf";
        let day = Duration::from_secs(86_400);
        // Whole seconds, which is the precision an X.509 validity bound carries. Two instants
        // either side of one another, so a quoted bound is this case's own and not the clock's.
        let closed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_000_000);
        let unopened = closed + day * 3;

        // (case, the refusal, the whole sentence it must be, whether it names the secret)
        for (case, said, expected, names_secret) in [
            (
                "material that is no certificate",
                certificate_refusal(secret, CertificateMaterialFault::NotACertificate),
                format!(
                    "Failed to set up certificate. Validate your certificate config: \
                     Certificate content is not valid PEM/X.509 format: {secret}. Check your \
                     certificate format in Secrets Manager."
                ),
                true,
            ),
            (
                "a secret served with no string value, which holds no certificate",
                certificate_refusal(secret, CertificateMaterialFault::NoCertificateValue),
                format!(
                    "Failed to set up certificate. Validate your certificate config: \
                     Certificate secret not found in Secrets Manager: {secret}"
                ),
                true,
            ),
            (
                "a reference the holding service would not serve",
                certificate_refusal(secret, CertificateMaterialFault::Unreadable),
                format!(
                    "Failed to set up certificate. Validate your certificate config: Unable to \
                     retrieve certificate from Secrets Manager: {secret}. Verify that the secret \
                     exists and that you have permission to read it."
                ),
                true,
            ),
            (
                "a window that has closed",
                certificate_refusal(secret, CertificateMaterialFault::Expired(closed)),
                format!(
                    "Failed to set up certificate. Validate your certificate config: \
                     Certificate has expired on: {}. Renew your certificate and retry: {secret}",
                    rendered(closed)
                ),
                true,
            ),
            (
                "a window that has not opened",
                certificate_refusal(secret, CertificateMaterialFault::NotYetValid(unopened)),
                format!(
                    "Failed to set up certificate. Validate your certificate config: \
                     Certificate is not yet valid. Valid from: {}. Certificate: {secret}",
                    rendered(unopened)
                ),
                true,
            ),
            (
                "credentials that are no JSON object",
                basic_auth_refusal(BasicAuthMaterialFault::NotAJsonObject),
                "Failed to set up browser proxy: Field 'username' is missing or empty in secret"
                    .to_string(),
                false,
            ),
            (
                "credentials stating no password",
                basic_auth_refusal(BasicAuthMaterialFault::NoPassword),
                "Failed to set up browser proxy: Field 'password' is missing or empty in secret"
                    .to_string(),
                false,
            ),
            (
                "credentials stating no username",
                basic_auth_refusal(BasicAuthMaterialFault::NoUsername),
                "Failed to set up browser proxy: Field 'username' is missing or empty in secret"
                    .to_string(),
                false,
            ),
            (
                "a username outside what the member publishes",
                basic_auth_refusal(BasicAuthMaterialFault::UsernameRefused),
                "Failed to set up browser proxy: Field 'username' in secret does not meet \
                 validation requirements"
                    .to_string(),
                false,
            ),
            (
                "a password outside what the member publishes",
                basic_auth_refusal(BasicAuthMaterialFault::PasswordRefused),
                "Failed to set up browser proxy: Field 'password' in secret does not meet \
                 validation requirements"
                    .to_string(),
                false,
            ),
        ] {
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
            assert_eq!(
                said.contains(secret),
                names_secret,
                "case {case:?}: expected naming the secret to be {names_secret}, got {said:?}"
            );
        }

        assert_eq!(
            certificate_member_path(3),
            "certificates[3].location.secretsManager.secretArn",
            "case \"a certificate reference\": the member a fieldList entry names"
        );
        assert_eq!(
            basic_auth_member_path(0),
            "proxyConfiguration.proxies[0].externalProxy.credentials.basicAuth.secretArn",
            "case \"a proxy credential reference\": the member a fieldList entry names"
        );
    }

    /// RULE: a certificate secret THIS CALLER may not read is refused in the setup-step text, the
    /// frame this plane states around a failed fetch — the secret, the class the holding service
    /// refused under, and what to go back to — and then the holding service's own denial, inside
    /// the envelope naming the relayed call.
    ///
    /// The rows span what the rule generalises over: the secret the request named and the denial
    /// the decision worded, both of which are variable parts; the frame around them is fixed.
    #[test]
    fn a_certificate_the_caller_may_not_read_quotes_the_holding_services_denial() {
        // (case, the secret the request named, the denial the decision worded)
        let rows: [(&str, &str, &str); 2] = [
            (
                "a role denied the read account-wide",
                "arn:aws:secretsmanager:us-east-1:000000000000:secret:ca-AbCdEf",
                "User: arn:aws:sts::000000000000:assumed-role/browser-start/session is not \
                 authorized to perform: secretsmanager:GetSecretValue on resource: \
                 arn:aws:secretsmanager:us-east-1:000000000000:secret:ca-AbCdEf because no \
                 identity-based policy allows the secretsmanager:GetSecretValue action",
            ),
            (
                "another secret, denied by an explicit deny",
                "arn:aws:secretsmanager:eu-west-1:000000000000:secret:other-GhIjKl",
                "User: arn:aws:iam::000000000000:user/operator is not authorized to perform: \
                 secretsmanager:GetSecretValue on resource: \
                 arn:aws:secretsmanager:eu-west-1:000000000000:secret:other-GhIjKl with an \
                 explicit deny in an identity-based policy",
            ),
        ];
        for (case, secret, denial) in rows {
            let said = certificate_read_denied(secret, denial);
            let expected_head = format!(
                "Failed to set up certificate. Validate your certificate config: Unexpected error \
                 fetching certificate: {secret} [AccessDeniedException]. Check your certificate \
                 config in Secrets Manager and provide a valid certificate. Reason: {denial}"
            );
            assert!(
                said.starts_with(&expected_head),
                "case {case:?}: expected {expected_head:?} at the head, got {said:?}"
            );
            // What follows is the relayed call alone: the holding service, the status it refused
            // with, and that call's own identifier — which is minted per call, so only its form
            // is asserted.
            let envelope = said
                .strip_prefix(&expected_head)
                .unwrap_or_else(|| panic!("case {case:?}: the head was just asserted"));
            assert!(
                envelope.starts_with(" (Service: SecretsManager, Status Code: 400, Request ID: ")
                    && envelope.ends_with(") (SDK Attempt Count: 1)"),
                "case {case:?}: expected the relayed call's own envelope, got {envelope:?}"
            );
        }
    }
}
