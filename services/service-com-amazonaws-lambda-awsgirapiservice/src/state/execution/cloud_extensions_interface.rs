// SPDX-License-Identifier: CC0-1.0

//! The EXTENSION INTERFACE the AWS Cloud Extensions Runtime serves INSIDE the execution
//! environment of a function that mounts its layer.
//!
//! # Why an environment serves it
//!
//! The runtime is delivered to a function as a LAYER — the version published under
//! `/aws/service/aws-cloudextensions/lambda-layer-<architecture>`
//! ([`crate::state::published_layers`]) — and it runs an HTTP server inside the execution
//! environment: code in the sandbox reaches an extension by addressing that server on a
//! loopback port ([`INTERFACE_PORT`]), under the path prefix the control plane assigns the
//! extension's interface. So the interface is part of the ENVIRONMENT a function with that
//! layer runs in, exactly as the runtime API ([`super::runtime_api`]), the environment's own
//! metadata service ([`super::instance_metadata`]) and the other extension surface
//! ([`super::parameters_secrets_extension`]) are — and like them it is answered by the HOST, by
//! text comparison of the address, with no name resolved and no socket opened.
//!
//! # What it serves, and from what
//!
//! Nothing here decides what an extension does: the runtime LOADS THE PROFILE the environment
//! names in [`PROFILE_VARIABLE`] and serves what that profile's entries bind. The profile is
//! read from the Cloud Extensions control plane itself, through the same in-process transport
//! the handler's own calls travel ([`super::aws_api`]) and as the invocation's own identity, so
//! four things come from the control plane rather than from here://!
//! * WHICH path serves WHICH extension — the `basePath` the service assigns that extension's
//!   interface;
//! * WHICH calls the interface serves — the AWS service operations the entry's APPROVED
//!   capabilities name ("A map of AWS service names to the list of API operations the extension
//!   is allowed to invoke"), so a target naming any other operation matches nothing;
//! * HOW a client authenticates — the `authentication` in force for that interface, which is
//!   the entry's own option for it, else the profile's `interfaceDefaults`, else the runtime's
//!   own credentials;
//! * WHO the call is made AS — the entry's `executionRole`, "The IAM role an extension assumes
//!   when calling AWS services", which the runtime ASSUMES ([`assumed_session`]) and makes the
//!   call under. So what a call of the extension may read is what THAT role's policies allow,
//!   and not what the calling function's own role allows: a function needs no grant of its own
//!   on what the extension reads, and a grant it does hold widens nothing the entry's role
//!   withholds. An entry naming no role is served as the invocation's own identity, which is
//!   what the runtime has where the deployer named nothing for it to assume.
//!
//! A read the interface serves is then PERFORMED by calling the service that holds the value,
//! through the very seam the handler's own SDK calls go through, and that service's answer is
//! what the caller reads: the request is held to the called operation's own modelled shape — a
//! batch over more names than its `Names` list admits is refused by Parameter Store itself,
//! with no parameter served — and nothing of the answer is rewritten here, the refusal of a read
//! the entry's role is not allowed to make included.
//!
//! An extension this emulator emulates with a SERVICE of its own is not served from here at
//! all: the runtime carries a request addressed at that extension's base path to that service
//! ([`super::cloud_extensions_runtime`]), whose own API answers it. What this module serves is
//! an extension whose approved AWS calls the runtime performs itself.
//!
//! # What it refuses
//!
//! Four refusals, each the one the runtime words for that failure, and none carrying a value of
//! the request or of this emulator's state beyond what its own class names:
//!
//! * a profile the runtime cannot resolve at all ([`PROFILE_NOT_FOUND_MESSAGE`]);
//! * a request no bound entry serves, whether its path prefixes no interface or its target
//!   names no approved call ([`UNKNOWN_OPERATION_MESSAGE`]);
//! * an UNSIGNED request where the authentication in force requires SigV4
//!   ([`MISSING_AUTHENTICATION_MESSAGE`]);
//! * a signed request whose signature is not the one its own signed headers and body produce
//!   ([`INVALID_SIGNATURE_MESSAGE`]) — the check that makes a request altered after signing
//!   distinguishable from the request that was signed, whether the client computed the signature
//!   itself or asked the runtime's own signer for one over the payload it then replaced.

use ::std::collections::{BTreeMap, BTreeSet};
use ::std::time::{Duration, SystemTime};

use ::serde_json::{json, Value};
use ::service_common::data_plane_addressing::{addressed_port, names_the_loopback_interface};
use ::service_common::sigv4_sent_bytes;

use super::aws_api::{AwsAccess, CallerIdentity};
use super::guest_http::{Answered, SIGNED_PAYLOAD_HEADER, SIGN_AS_HEADER};
use super::runtime_api::{header, FunctionFacts, Reached, Requested};

/// The PORT the Cloud Extensions Runtime publishes its extension interfaces on inside the
/// execution environment, which is the port code in the sandbox addresses them at.
pub const INTERFACE_PORT: i32 = 5333;

/// The SCHEME those interfaces are reached over: the runtime serves plaintext HTTP on a
/// loopback port of the sandbox, so a URL naming any other scheme addresses something else.
const INTERFACE_SCHEME: &str = "http";

/// The environment variable naming the PROFILE the runtime loads, which is what says which
/// extensions this environment's runtime serves at all.
pub const PROFILE_VARIABLE: &str = "AWS_CLOUDEXTENSIONS_PROFILE";

/// The endpoint prefix and signing name of the Cloud Extensions control plane, which is where
/// the runtime reads its profile from (the service's own `endpointPrefix`/`sigv4Name`).
const CONTROL_PLANE: &str = "cloudextensions";

/// The TOKEN SERVICE the runtime assumes an entry's execution role through, and the operation it
/// assumes it with.
///
/// The session is vended by that service itself, over the same seam every other call of this
/// interface travels and signed as the identity the invocation was given, so the assume is
/// decided by the role's own trust policy and by the calling identity's own policies exactly as
/// any other caller's assume of that role is — and a role that admits neither vends no session
/// here either.
const TOKEN_SERVICE: &str = "sts";
/// See [`TOKEN_SERVICE`].
const ASSUME_ROLE: &str = "AssumeRole";

/// The NAME a session of an entry's execution role is opened under where the entry's own name is
/// no name a session can be opened under ([`session_name`]): the runtime's own.
const RUNTIME_SESSION_NAME: &str = "aws-cloudextensions-runtime";

/// The length a role session name may have, as `AssumeRole`'s own `RoleSessionName` bounds one
/// (len 2..64).
const SESSION_NAME_LENGTH: ::std::ops::RangeInclusive<usize> = 2..=64;

/// The characters a role session name may carry beside the alphanumeric ones, as that same
/// member's pattern admits them (`^[\w+=,.@-]*$`).
const SESSION_NAME_CHARACTERS: &str = "_+=,.@-";

/// The header an AWS JSON request names the operation it is addressed to in.
const TARGET_HEADER: &str = "X-Amz-Target";

/// The header a SigV4-signing client presents its credential and signature in.
const AUTHORIZATION_HEADER: &str = "authorization";

/// The header a signing client states the instant it signed at in, which is part of every
/// signature.
const AMZ_DATE_HEADER: &str = "x-amz-date";

/// The header a client declares the digest of its payload — or the marker standing in for one —
/// in.
const CONTENT_SHA256_HEADER: &str = "x-amz-content-sha256";

/// The scheme SigV4 presents a credential under in an `Authorization` header.
const SIGV4_ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// The header naming the authority a request was addressed to, which a signature covers as the
/// authority the URL stated when the client sent no such header of its own.
const HOST_HEADER: &str = "host";

/// The media type the interface answers under: it serves an AWS JSON 1.1 protocol, which is
/// what the Parameter Store reads it serves are bound by.
const JSON_MEDIA_TYPE: &str = "application/x-amz-json-1.1";

/// The header the CLASS of a refusal is named in, beside the `__type` of its document.
const ERROR_TYPE_HEADER: &str = "X-Amzn-Errortype";

/// The provider name the signing identity a verification is computed with carries; it names
/// the emulator rather than any AWS credential source and never travels on the wire.
const PROVIDER_NAME: &str = "aws-emulator";

/// The status and the document the runtime answers a profile it cannot resolve with: the
/// environment names a profile, and the control plane holds none under that name, so the
/// runtime is configured against something that does not exist. Fixed text with no variable
/// part: an operator reads WHICH profile the runtime was configured with from the environment,
/// not from the refusal.
const PROFILE_NOT_FOUND_STATUS: u16 = 502;
/// See [`PROFILE_NOT_FOUND_STATUS`].
const PROFILE_NOT_FOUND_TYPE: &str = "BadGatewayException";
/// See [`PROFILE_NOT_FOUND_STATUS`].
const PROFILE_NOT_FOUND_MESSAGE: &str =
    "The runtime's profile doesn't exist. Check the profile the runtime is configured with.";
/// See [`PROFILE_NOT_FOUND_STATUS`].
const PROFILE_NOT_FOUND_REASON: &str = "PROFILE_NOT_FOUND";

/// The status and the document a request NO BOUND ENTRY serves is answered with: the loaded
/// profile binds no extension serving that path, or the extension it binds there was approved
/// for no such call, so nothing the runtime serves matches the request.
const UNKNOWN_OPERATION_STATUS: u16 = 400;
/// See [`UNKNOWN_OPERATION_STATUS`].
const UNKNOWN_OPERATION_TYPE: &str = "ValidationException";
/// See [`UNKNOWN_OPERATION_STATUS`].
const UNKNOWN_OPERATION_MESSAGE: &str = "No operation matches the request";
/// See [`UNKNOWN_OPERATION_STATUS`].
const UNKNOWN_OPERATION_REASON: &str = "UNKNOWN_OPERATION";

/// The status and the document an UNSIGNED request is answered with where the authentication in
/// force requires SigV4: it tells the caller to sign rather than to rewrite the request. Fixed
/// text — nothing of the request reaches it.
const MISSING_AUTHENTICATION_STATUS: u16 = 400;
/// See [`MISSING_AUTHENTICATION_STATUS`].
const MISSING_AUTHENTICATION_TYPE: &str = "MissingAuthenticationTokenException";
/// See [`MISSING_AUTHENTICATION_STATUS`].
const MISSING_AUTHENTICATION_MESSAGE: &str =
    "The request isn't signed. Sign it with the extension's access key id and secret key.";

/// The status and the document a request whose SIGNATURE does not verify is answered with: the
/// signature the interface computed over the request it received is not the one the request
/// presented, which is what a request altered after signing produces. Fixed text — no part of
/// it is taken from the request, and none of the value the request asked for is served.
const INVALID_SIGNATURE_STATUS: u16 = 400;
/// See [`INVALID_SIGNATURE_STATUS`].
const INVALID_SIGNATURE_TYPE: &str = "InvalidSignatureException";
/// See [`INVALID_SIGNATURE_STATUS`].
const INVALID_SIGNATURE_MESSAGE: &str = "The request signature we calculated does not match the \
                                         signature you provided. Check your AWS Secret Access \
                                         Key and signing method.";

/// The status and the document a read the runtime could not CARRY OUT at all is answered with:
/// no service was reached, so the failure is the environment's rather than the caller's.
///
/// A read the runtime could not obtain its CREDENTIALS for is in that same position: the entry
/// names an execution role the token service vends the runtime no session of — "The role must be
/// assumable by the Cloud Extensions Runtime's principal" — so the extension has nothing to call
/// the service with, and the call is not made at all rather than made as somebody else.
const NOT_CARRIED_STATUS: u16 = 500;
/// See [`NOT_CARRIED_STATUS`].
const NOT_CARRIED_TYPE: &str = "InternalServerException";
/// See [`NOT_CARRIED_STATUS`].
const NOT_CARRIED_MESSAGE: &str =
    "The request processing has failed because of an unknown error, exception or failure.";

/// The most entries ONE load of the profile reads.
///
/// A bound rather than a fidelity choice: a profile holds at most one entry per published
/// extension, so this is far past what any profile of this emulator has, and it keeps the work
/// one request of this interface costs fixed however many entries a listing reports.
const MAX_LOADED_ENTRIES: usize = 20;

/// ONE request addressed at this interface, and what it is served through.
#[derive(Debug)]
pub struct Serving<'a> {
    /// The seam the profile is LOADED and the read is PERFORMED through: the runtime calls the
    /// control plane and the service holding the value as the invocation's own identity,
    /// exactly as the handler's SDK calls them.
    pub access: &'a AwsAccess,
    /// The request as the host was handed it.
    pub request: &'a Requested<'a>,
    /// What the run has left of its deadline, which bounds every call this interface makes: a
    /// call made for a request of this interface cannot outlast the invocation that made it.
    pub within: Duration,
}

/// What this interface answers `serving`'s request, and [`Reached::Elsewhere`] for a request
/// addressed anywhere else — or made in an environment that runs no Cloud Extensions Runtime,
/// where the address is one nothing inside the sandbox answers.
pub async fn answered(serving: &Serving<'_>) -> Reached {
    let request = serving.request;
    let Some(addressed) = addressed(request.url) else {
        return Reached::Elsewhere;
    };
    // The interface is the RUNTIME's, so it exists exactly where the runtime RUNS: in an
    // environment that mounted its layer. A run given no sandbox of this emulator, and one
    // whose environment mounts that layer nowhere, addresses nothing here.
    let Some(facts) = request.sandbox.map(super::runtime_api::Sandbox::facts) else {
        return Reached::Elsewhere;
    };
    if !runs_the_runtime(facts) {
        return Reached::Elsewhere;
    }
    // An extension this emulator SERVES WITH A SERVICE OF ITS OWN is answered by that service:
    // the runtime carries the request to it over this same seam
    // ([`super::cloud_extensions_runtime`], which says which base path names which service), so
    // the interface's own API — not a call this module performs — is what a handler reaches
    // there. What is left here is an extension no service of this emulator answers, whose
    // APPROVED AWS calls the runtime makes itself.
    if super::cloud_extensions_runtime::addressed(request.url, request.sandbox).is_some() {
        return Reached::Elsewhere;
    }
    // WHAT this runtime serves is what its profile binds, so the profile is resolved first: a
    // runtime that cannot resolve one serves no interface at all, and the authentication a
    // client is admitted under is the profile's own to state.
    let configured = facts
        .variables
        .get(PROFILE_VARIABLE)
        .map_or("", String::as_str);
    let Some(entries) = loaded_profile(serving, configured).await else {
        return Reached::Answered(refused(
            PROFILE_NOT_FOUND_STATUS,
            PROFILE_NOT_FOUND_TYPE,
            PROFILE_NOT_FOUND_MESSAGE,
            Some(PROFILE_NOT_FOUND_REASON),
        ));
    };
    let Some(served) = served_interface(&entries, &addressed.path) else {
        return Reached::Answered(unknown_operation());
    };
    match admitted(request, &served.authentication, serving.access.identity()) {
        Admission::Admitted => {}
        Admission::Unsigned => {
            return Reached::Answered(refused(
                MISSING_AUTHENTICATION_STATUS,
                MISSING_AUTHENTICATION_TYPE,
                MISSING_AUTHENTICATION_MESSAGE,
                None,
            ))
        }
        Admission::NotItsOwnSignature => {
            return Reached::Answered(refused(
                INVALID_SIGNATURE_STATUS,
                INVALID_SIGNATURE_TYPE,
                INVALID_SIGNATURE_MESSAGE,
                None,
            ))
        }
    }
    let Some((service, operation)) = served.call(named_operation(request.headers)) else {
        return Reached::Answered(unknown_operation());
    };
    // WHO the call is made as: the entry's own execution role, assumed for it, and the
    // invocation's own identity for an entry naming no role. A role the runtime is vended no
    // session of leaves the extension with nothing to call the service with, so no call is made.
    let under = match &served.execution_role {
        Some(role) => match assumed_session(serving, role, &served.session_name).await {
            Some(assumed) => Some(assumed),
            None => {
                return Reached::Answered(refused(
                    NOT_CARRIED_STATUS,
                    NOT_CARRIED_TYPE,
                    NOT_CARRIED_MESSAGE,
                    None,
                ))
            }
        },
        None => None,
    };
    read(serving, &service, &operation, under).await
}

/// WHERE one URL addresses on this interface: the path it names.
#[derive(Debug, PartialEq, Eq)]
struct Addressed {
    /// The path, with a trailing separator trimmed off as the other interfaces of an execution
    /// environment trim one ([`super::instance_metadata`]).
    path: String,
}

/// Read `url` as an address of this interface, or `None` for a URL that addresses something
/// else.
///
/// The address is the SANDBOX's own loopback interface and the port the runtime publishes
/// ([`INTERFACE_PORT`]), reached over the scheme it serves ([`INTERFACE_SCHEME`]), read with the
/// `http` crate's URI type — the maintained parser this workspace already reads a request line
/// with — so a value that is no URL addresses nothing and every spelling of the loopback
/// interface names the one interface
/// (`::service_common::data_plane_addressing::names_the_loopback_interface`), which is what code
/// writing `localhost` rather than an address literal wrote.
fn addressed(url: &str) -> Option<Addressed> {
    let parsed = ::http::Uri::try_from(url).ok()?;
    if !parsed
        .scheme_str()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(INTERFACE_SCHEME))
    {
        return None;
    }
    let authority = parsed.authority().map(::http::uri::Authority::as_str)?;
    if !serves(authority) {
        return None;
    }
    Some(Addressed {
        path: parsed.path().trim_end_matches('/').to_string(),
    })
}

/// Whether `authority` is this interface's OWN address: the sandbox's loopback interface, however
/// that interface is spelled, on the port the runtime publishes its interfaces on.
///
/// The question an SDK CLIENT built with an endpoint asks, where the scheme is no part of what
/// travels ([`super::aws_api::ClientEndpoint`]): such a client addressed this interface when its
/// endpoint names this address, and the service's own endpoint otherwise.
pub fn serves(authority: &str) -> bool {
    names_the_loopback_interface(authority)
        && addressed_port(Some(authority)) == Some(INTERFACE_PORT)
}

/// Whether the execution environment `facts` describes RUNS the Cloud Extensions Runtime:
/// whether a version Lambda publishes that runtime as is among the layers the environment
/// mounted ([`crate::state::published_layers::names_the_cloud_extensions_runtime`]).
fn runs_the_runtime(facts: &FunctionFacts) -> bool {
    facts
        .layers
        .iter()
        .any(|arn| crate::state::published_layers::names_the_cloud_extensions_runtime(arn))
}

/// ONE interface of ONE entry of the loaded profile, as the control plane reports it.
#[derive(Debug, PartialEq, Eq)]
struct Served {
    /// The path prefix the service assigns it ("The path prefix under which this interface is
    /// served. Set by the service"), which is the path a client addresses it at.
    base_path: String,
    /// The authentication in FORCE for it: the entry's own option for this interface, else the
    /// profile's `interfaceDefaults`, else the runtime's own credentials — the union document
    /// the control plane reports, read as the mode it names ([`admitted`]).
    authentication: Value,
    /// The AWS calls the entry's APPROVED capabilities name, as service name to operation
    /// names: what the extension is allowed to invoke, and so what this interface serves.
    calls: BTreeMap<String, BTreeSet<String>>,
    /// The IAM role the extension ASSUMES when calling AWS services — the entry's
    /// `executionRole`, which the control plane reports with the profile's own
    /// `extensionDefaults` already applied to it — and `None` for an entry naming none.
    execution_role: Option<String>,
    /// The NAME a session of that role is opened under ([`session_name`]).
    session_name: String,
}

impl Served {
    /// The service and operation one request is served by: the approved call whose operation
    /// `named` names, and `None` for a request naming no operation this interface serves.
    fn call(&self, named: Option<&str>) -> Option<(String, String)> {
        let named = named?;
        self.calls.iter().find_map(|(service, operations)| {
            operations
                .get(named)
                .map(|operation| (service.clone(), operation.clone()))
        })
    }
}

/// The ENTRIES the profile `identifier` names holds, as the control plane reports each of them,
/// or `None` when the runtime's profile does not resolve at all.
///
/// Read over the wire rather than out of a store, because the profile is the CONTROL PLANE's
/// resource and what the runtime serves is what that service reports for it: the entries it
/// holds now ([`ListProfileEntries`]), and for each of them the interfaces it serves, the
/// capabilities approved on it and the defaults it inherits (`GetProfileEntry`). A profile that
/// resolves to nothing — no such name, a name that is no identifier at all, or a control plane
/// that answers no entry listing — is a profile the runtime has not loaded.
async fn loaded_profile(serving: &Serving<'_>, identifier: &str) -> Option<Vec<Value>> {
    let profile = path_segment(identifier);
    let (status, listed) = control_plane(serving, &format!("/profiles/{profile}/entries")).await?;
    if status != 200 {
        return None;
    }
    let listed: Vec<String> = listed
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(|item| item.get("id")?.as_str().map(str::to_string))
        .take(MAX_LOADED_ENTRIES)
        .collect();
    let mut entries = Vec::new();
    for entry in listed {
        let read = control_plane(
            serving,
            &format!("/profiles/{profile}/entries/{}", path_segment(&entry)),
        )
        .await;
        match read {
            Some((200, document)) => entries.push(document),
            // An entry the listing named and the read no longer answers for is an entry the
            // profile no longer holds, which is simply not among what this runtime serves.
            _ => continue,
        }
    }
    Some(entries)
}

/// `value` as ONE segment of a request path: percent-encoded, so nothing a caller put in the
/// environment can address a path of the control plane other than the one named here.
fn path_segment(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// Make ONE read of the Cloud Extensions control plane, and answer its status and its document.
///
/// Carried over the in-process transport every call of this emulator travels and signed as the
/// identity the invocation was given ([`super::aws_api::signed`]) — the credentials the Cloud
/// Extensions Runtime gets from its environment — so the profile the runtime loads is the one
/// that service holds and the read is decided by it like any other.
async fn control_plane(serving: &Serving<'_>, path: &str) -> Option<(u16, Value)> {
    let access = serving.access;
    let region = access.region();
    let host = format!("{CONTROL_PLANE}.{region}.amazonaws.com");
    let mut request = ::http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{path}"))
        .header(HOST_HEADER, host.clone())
        .body(Vec::new())
        .ok()?;
    super::aws_api::signed(
        &mut request,
        CONTROL_PLANE,
        region,
        access.callback(),
        access.identity(),
    )
    .await
    .ok()?;
    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    );
    let request = ::aws_smithy_runtime_api::http::Request::try_from(request).ok()?;
    let answered = ::tokio::time::timeout(
        serving.within,
        ::aws_smithy_runtime_api::client::http::HttpConnector::call(
            &access.callback().http_connector(),
            request,
        ),
    )
    .await
    .ok()?
    .ok()?;
    let status = answered.status().as_u16();
    let payload = answered.body().bytes()?;
    Some((
        status,
        ::serde_json::from_slice(payload).unwrap_or(Value::Null),
    ))
}

/// The interface of the loaded profile that `path` addresses, or `None` for a path no entry of
/// it serves anything under.
///
/// The prefix is matched against the FIRST SEGMENT of the path, because that is what a base
/// path is ("The path prefix under which this interface is served"): a request addressed below
/// one is addressed at that interface, and which operation of it the request names is the
/// target's own to say.
fn served_interface(entries: &[Value], path: &str) -> Option<Served> {
    let addressed = path.trim_start_matches('/').split('/').next()?;
    if addressed.is_empty() {
        return None;
    }
    entries
        .iter()
        .flat_map(served_interfaces)
        .find(|served| served.base_path == addressed)
}

/// Every interface ONE entry of the loaded profile serves, as the control plane reports the
/// entry.
fn served_interfaces(entry: &Value) -> Vec<Served> {
    let calls = approved_calls(entry);
    let inherited = entry.pointer("/inherited/interfaceDefaults/http/authentication");
    // The role the extension's calls are made under, as the control plane reports it for the
    // entry: the entry's own, else the profile's `extensionDefaults` ("Defaults applied to every
    // entry"), which that service has already resolved into the value it reports here.
    let execution_role = entry
        .get("executionRole")
        .and_then(Value::as_str)
        .filter(|role| !role.is_empty())
        .map(str::to_string);
    let session_name = session_name(entry);
    entry
        .get("interfaces")
        .and_then(Value::as_object)
        .map(|interfaces| {
            interfaces
                .values()
                .filter_map(|options| {
                    let http = options.get("http")?;
                    let base_path = http.get("basePath")?.as_str()?;
                    Some(Served {
                        base_path: base_path.to_string(),
                        // The entry's own option for this interface overrides the profile's
                        // default ("Overrides the authentication in the profile's
                        // interfaceDefaults"), and where neither states one the runtime
                        // verifies clients against its own credentials.
                        authentication: http
                            .get("authentication")
                            .or(inherited)
                            .cloned()
                            .unwrap_or_else(runtime_credentials),
                        calls: calls.clone(),
                        execution_role: execution_role.clone(),
                        session_name: session_name.clone(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The NAME a session of one entry's execution role is opened under.
///
/// A session is named for what it was opened FOR, and this one is opened to serve ONE profile
/// entry's extension, so it carries that entry's own name: a refusal of a call the extension
/// made then says which entry's role was refused. A value no session can be opened under — one
/// outside the length `RoleSessionName` admits, or carrying a character its pattern does not —
/// names no session, and the runtime opens it under its own name instead.
fn session_name(entry: &Value) -> String {
    let named = entry.get("name").and_then(Value::as_str).unwrap_or_default();
    let admitted = SESSION_NAME_LENGTH.contains(&named.chars().count())
        && named.chars().all(|character| {
            character.is_ascii_alphanumeric() || SESSION_NAME_CHARACTERS.contains(character)
        });
    if admitted {
        named.to_string()
    } else {
        RUNTIME_SESSION_NAME.to_string()
    }
}

/// The authentication a profile that states none resolves to: the Cloud Extensions Runtime's
/// own credentials, which is the default the control plane itself reports for such a profile.
fn runtime_credentials() -> Value {
    json!({ "runtimeCredentials": {} })
}

/// The AWS calls one entry's APPROVED capabilities name, as service name to operation names.
///
/// "A map of AWS service names to the list of API operations the extension is allowed to
/// invoke" — so what an interface serves is exactly what the deployer approved on the entry, and
/// a capability of any other kind (a filesystem, a command) names no call of an AWS service.
fn approved_calls(entry: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Some(approved) = entry.get("approvedCapabilities").and_then(Value::as_object) else {
        return calls;
    };
    for definition in approved.values() {
        let Some(services) = definition.pointer("/aws/services").and_then(Value::as_object) else {
            continue;
        };
        for (service, operations) in services {
            let named = operations.as_array().map(Vec::as_slice).unwrap_or_default();
            calls
                .entry(service.clone())
                .or_default()
                .extend(named.iter().filter_map(Value::as_str).map(str::to_string));
        }
    }
    calls
}

/// The OPERATION a request names, read off the target header an AWS JSON request addresses one
/// in (`<target prefix>.<operation>`), and `None` for a request naming none.
fn named_operation(headers: &[(String, String)]) -> Option<&str> {
    let target = header(headers, TARGET_HEADER)?.trim();
    let named = target.rsplit('.').next().unwrap_or(target);
    (!named.is_empty()).then_some(named)
}

/// Whether one request is ADMITTED by the authentication in force.
#[derive(Debug, PartialEq, Eq)]
enum Admission {
    /// It is served: the mode admits an unauthenticated client, or the request presented a
    /// signature that verifies.
    Admitted,
    /// The mode requires SigV4 and the request presented no signature at all.
    Unsigned,
    /// It presented a signature that is not the one its own signed headers and body produce.
    NotItsOwnSignature,
}

/// Whether `request` is admitted by `authentication` — the union the control plane reports for
/// the interface it addressed.
///
/// * `none` — "Whether clients may interact with the extension interface without
///   authenticating": an unsigned request is served, and nothing about a credential is read.
/// * `runtimeCredentials` — "Clients sign requests with SigV4 using the AWS credentials the
///   Cloud Extensions Runtime gets from its environment": the request has to present a
///   signature, and the signature has to be the one that credential produces over the request
///   as it ARRIVED, which is what distinguishes the request that was signed from one altered
///   afterwards.
/// * `extensionKey` — "Clients sign requests with SigV4 using a key the service issues": the
///   same, against the key the profile names rather than the environment's credential.
///
/// What this check does NOT establish: a caller inside the sandbox already HOLDS the
/// environment's credential — a managed runtime exports it to the code it runs
/// ([`super::credential_variables`]) — so nothing here keeps a credential out of the hands of
/// code that could sign with it anyway. What it decides is whether THIS request was signed, and
/// whether what the signature covers is the request that arrived.
fn admitted(
    request: &Requested<'_>,
    authentication: &Value,
    identity: Option<&CallerIdentity>,
) -> Admission {
    if authentication
        .get("none")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Admission::Admitted;
    }
    match presented(request.headers) {
        // A handler that signs through the SDK's own signer holds no secret to sign WITH: the
        // RUNTIME computes the signature, out of the credential the invocation was given
        // ([`SIGN_AS_HEADER`]), and what that signature covers is the payload the signer was
        // asked over ([`SIGNED_PAYLOAD_HEADER`]). So such a statement satisfies only a mode that
        // names THAT credential, and only while the body is still the one it committed to: a
        // body replaced after the signer ran is not the body that was signed, exactly as it is
        // not for a client that computed the signature itself.
        Presented::RuntimeSigned(Some(digest))
            if verifies_against_the_environments_credential(authentication) =>
        {
            if digest == sigv4_sent_bytes::sha256_hex(request.body) {
                Admission::Admitted
            } else {
                Admission::NotItsOwnSignature
            }
        }
        // A statement committing to no payload covers no request, and one made where the mode
        // names a key the SERVICE issues is no signature under that key: neither presents a
        // signature this interface can verify, which is the position a request presenting none
        // at all is in.
        Presented::RuntimeSigned(_) | Presented::Nothing => Admission::Unsigned,
        Presented::Signature(signature) => {
            let verified = verifying_secret(authentication, identity, &signature)
                .and_then(|secret| computed_signature(request, &signature, &secret))
                .is_some_and(|computed| {
                    sigv4_sent_bytes::same_signature(&computed, &signature.signature)
                });
            if verified {
                Admission::Admitted
            } else {
                Admission::NotItsOwnSignature
            }
        }
    }
}

/// Whether the mode in force verifies a client against the credential the ENVIRONMENT holds —
/// `runtimeCredentials`, "the AWS credentials the Cloud Extensions Runtime gets from its
/// environment", and the service default a profile that states nothing resolves to — rather than
/// against a key the service issues.
///
/// The counterpart of [`verifying_secret`]'s own reading of the same question, so what admits a
/// statement the runtime's signer left and what a presented signature is verified against cannot
/// disagree about which credential a mode names.
fn verifies_against_the_environments_credential(authentication: &Value) -> bool {
    authentication.get("extensionKey").is_none()
}

/// HOW one request presented itself to this interface.
#[derive(Debug, PartialEq, Eq)]
enum Presented<'a> {
    /// With no credential of any kind.
    Nothing,
    /// With a statement that the RUNTIME is to sign it, which is what the SDK's own signer
    /// leaves on a request a handler signs through it ([`SIGN_AS_HEADER`]) — carrying the digest
    /// of the payload that signer was asked to cover ([`SIGNED_PAYLOAD_HEADER`]), and `None`
    /// where the statement commits to no payload at all, which covers no request and is
    /// therefore no signature of one ([`admitted`]).
    RuntimeSigned(Option<&'a str>),
    /// With a SigV4 signature the client computed itself.
    Signature(Signature),
}

/// The SigV4 fields a request's own `Authorization` header carries.
#[derive(Debug, PartialEq, Eq)]
struct Signature {
    /// The access key id its credential scope names.
    access_key_id: String,
    /// The Region of that scope.
    region: String,
    /// The signing name of that scope.
    signing_name: String,
    /// The headers it states its signature covers, lower-cased.
    signed_headers: Vec<String>,
    /// The signature itself.
    signature: String,
    /// The instant it states it was signed at, as `X-Amz-Date` carries it.
    amz_date: String,
}

/// How `headers` presented their request ([`Presented`]).
fn presented(headers: &[(String, String)]) -> Presented<'_> {
    let authorization = header(headers, AUTHORIZATION_HEADER)
        .map(str::trim)
        .filter(|presented| {
            presented
                .get(..SIGV4_ALGORITHM.len())
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case(SIGV4_ALGORITHM))
        });
    match authorization {
        Some(presented) => match signature_of(presented, headers) {
            Some(signature) => Presented::Signature(signature),
            // A presentation naming the scheme and carrying no readable signature of it cannot
            // be the signature of any request, so it is read as one that does not verify
            // rather than as no credential at all.
            None => Presented::Signature(Signature {
                access_key_id: String::new(),
                region: String::new(),
                signing_name: String::new(),
                signed_headers: Vec::new(),
                signature: String::new(),
                amz_date: String::new(),
            }),
        },
        None if header(headers, SIGN_AS_HEADER).is_some_and(|asked| !asked.trim().is_empty()) => {
            Presented::RuntimeSigned(
                header(headers, SIGNED_PAYLOAD_HEADER)
                    .map(str::trim)
                    .filter(|digest| !digest.is_empty()),
            )
        }
        None => Presented::Nothing,
    }
}

/// The fields `presented` carries, read through the ONE reader of an `Authorization` header's
/// fields this workspace keeps
/// (`::service_common::sigv4_sent_bytes::authorization_field`), and `None` for a header that
/// does not carry all of them.
fn signature_of(presented: &str, headers: &[(String, String)]) -> Option<Signature> {
    use ::service_common::sigv4_sent_bytes::authorization_field;

    let scope: Vec<String> = authorization_field(presented, "Credential")?
        .split('/')
        .map(str::to_string)
        .collect();
    let [access_key_id, _date, region, signing_name, _terminator] = &scope[..] else {
        return None;
    };
    Some(Signature {
        access_key_id: access_key_id.clone(),
        region: region.clone(),
        signing_name: signing_name.clone(),
        signed_headers: authorization_field(presented, "SignedHeaders")?
            .split(';')
            .map(|name| name.trim().to_ascii_lowercase())
            .filter(|name| !name.is_empty())
            .collect(),
        signature: authorization_field(presented, "Signature")?,
        amz_date: header(headers, AMZ_DATE_HEADER)?.to_string(),
    })
}

/// The SECRET the signature of a request admitted under `authentication` is verified against,
/// or `None` where this environment can read none — in which case no presented signature is
/// established to be the client's and the request is refused.
///
/// For `runtimeCredentials` it is the credential the ENVIRONMENT holds, which is the one the
/// mode names, and only for the key id that credential carries: a signature made with any other
/// key is not one this runtime can reproduce. For `extensionKey` it is the literal secret of
/// the key the profile names, under that key's own id.
fn verifying_secret(
    authentication: &Value,
    identity: Option<&CallerIdentity>,
    signature: &Signature,
) -> Option<String> {
    if let Some(key) = authentication.get("extensionKey") {
        let named = key.get("accessKeyId")?.as_str()?;
        let secret = key.pointer("/secretKey/literal")?.as_str()?;
        return (named == signature.access_key_id).then(|| secret.to_string());
    }
    let identity = identity?;
    (identity.access_key_id == signature.access_key_id)
        .then(|| identity.secret_access_key.clone())
}

/// The signature `request` HAS under `secret`, for the scope its own presentation names, or
/// `None` for a presentation no signature can be computed for.
///
/// Computed by the SDK's own signer (`aws-sigv4`) over the request as it ARRIVED — the values
/// of exactly the headers the presentation names as signed, and the body that came with it —
/// so what is compared is the signature the client's signer computed rather than a second
/// derivation of SigV4 written out here. The settings are the ones every verifier of this
/// workspace re-signs with: no payload-checksum header added, and no header set excluded.
/// `x-amz-date` is left out of the headers handed over because the signer writes it itself,
/// from the instant the presentation states.
fn computed_signature(
    request: &Requested<'_>,
    signature: &Signature,
    secret: &str,
) -> Option<String> {
    use ::aws_sigv4::http_request::{
        sign, PayloadChecksumKind, SignableBody, SignableRequest, SigningSettings,
    };

    let identity: ::aws_smithy_runtime_api::client::identity::Identity =
        ::aws_credential_types::Credentials::builder()
            .provider_name(PROVIDER_NAME)
            .access_key_id(&signature.access_key_id)
            .secret_access_key(secret)
            .build()
            .into();
    let mut settings = SigningSettings::default();
    settings.payload_checksum_kind = PayloadChecksumKind::NoHeader;
    settings.excluded_headers = None;
    let params = ::aws_sigv4::sign::v4::SigningParams::builder()
        .identity(&identity)
        .region(&signature.region)
        .name(&signature.signing_name)
        .settings(settings)
        .time(signed_at(&signature.amz_date)?)
        .build()
        .ok()?;
    let signed: Vec<(&str, &str)> = signature
        .signed_headers
        .iter()
        .filter(|name| *name != AMZ_DATE_HEADER)
        .filter_map(|name| Some((name.as_str(), header(request.headers, name)?)))
        .collect();
    // The AUTHORITY the request was addressed to is signed as its `host` header. A client that
    // sent one carries it here; one that signed the host without sending the header — which is
    // what a signer that reads the authority off the URL does — leaves the signer to read it
    // off the URL, exactly as that client's own signer did.
    let addressed = ::http::Uri::try_from(request.url).ok()?;
    let target = addressed
        .path_and_query()
        .map_or_else(|| "/".to_string(), ToString::to_string);
    let uri = if signed.iter().any(|(name, _)| *name == HOST_HEADER) {
        target
    } else {
        request.url.to_string()
    };
    // A request that declares a MARKER standing in for a digest signs the marker as written;
    // every other request signs the hash of the body that arrived.
    let payload = match header(request.headers, CONTENT_SHA256_HEADER) {
        Some(declared) if declared.contains('-') => SignableBody::Precomputed(declared.to_string()),
        _ => SignableBody::Bytes(request.body),
    };
    let signable = SignableRequest::new(request.method, uri, signed.into_iter(), payload).ok()?;
    Some(sign(signable, &params.into()).ok()?.signature().to_string())
}

/// The instant `amz_date` states, in the `YYYYMMDDTHHMMSSZ` form SigV4 writes one, read by the
/// maintained date reader this crate already reads an instant with (`chrono`). `None` for text
/// that is no such instant, for which no signature can be computed.
fn signed_at(amz_date: &str) -> Option<SystemTime> {
    let parsed = ::chrono::NaiveDateTime::parse_from_str(amz_date, "%Y%m%dT%H%M%SZ").ok()?;
    let seconds = u64::try_from(parsed.and_utc().timestamp()).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// The SESSION of `role_arn` the runtime makes an extension's calls under, opened under
/// `session_name`, and `None` where the token service vends none.
///
/// "The IAM role an extension assumes when calling AWS services. The role must be assumable by
/// the Cloud Extensions Runtime's principal" (`CreateProfileEntryInput$executionRole`) — so the
/// credentials the call is made with are vended by the TOKEN SERVICE's own `AssumeRole`, asked
/// over the seam every other call of this interface travels and signed as the identity the
/// invocation was given. Whether the role may be assumed at all is therefore that service's
/// decision on the role's own trust policy and on the calling identity's policies, not this
/// module's, and a session it does not vend is a session the extension does not get: the read is
/// then not made, rather than made as the identity that asked for it.
///
/// Nothing of the vended credential reaches an answer of this interface or a log: it is handed
/// to the call and dropped with it.
async fn assumed_session(
    serving: &Serving<'_>,
    role_arn: &str,
    session_name: &str,
) -> Option<CallerIdentity> {
    let access = serving.access;
    let asked = json!({ "RoleArn": role_arn, "RoleSessionName": session_name }).to_string();
    let answered = access
        .clone()
        .addressed_by_client(None)
        .call_within(
            TOKEN_SERVICE,
            ASSUME_ROLE,
            access.region(),
            &asked,
            serving.within,
        )
        .await
        .ok()?;
    if !(200..300).contains(&answered.status) {
        return None;
    }
    let document: Value = ::serde_json::from_str(&answered.body).ok()?;
    let vended = document.get("Credentials")?;
    let member = |name: &str| -> Option<String> {
        vended
            .get(name)?
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    Some(CallerIdentity {
        access_key_id: member("AccessKeyId")?,
        secret_access_key: member("SecretAccessKey")?,
        session_token: member("SessionToken").unwrap_or_default(),
    })
}

/// Perform ONE call of the interface: `operation` of `service`, carrying the body the request
/// arrived with as its input document, and answer what that service answered.
///
/// The call is made through the seam the handler's OWN calls go through
/// ([`super::aws_api::AwsAccess::call_within`]) and in the Region the invocation was addressed
/// to, AS `under` — the session of the entry's execution role, and the invocation's own identity
/// where the entry names no role. It is addressed at the called service's own endpoint whatever
/// endpoint the client that reached this interface was built with, because it is the RUNTIME's
/// call to that service and not the client's to this interface.
///
/// Nothing of the answer is rewritten: a served call carries that operation's own output
/// document, and a refusal carries the status, the class and the document that service worded —
/// so the request is held to the called operation's own modelled shape, and a batch naming more
/// than its input list admits is refused by that service with no value served.
async fn read(
    serving: &Serving<'_>,
    service: &str,
    operation: &str,
    under: Option<CallerIdentity>,
) -> Reached {
    let made_as = match under {
        Some(assumed) => serving.access.clone().signing_as(Some(assumed)),
        None => serving.access.clone(),
    };
    let access = made_as.addressed_by_client(None);
    let document = ::std::str::from_utf8(serving.request.body).unwrap_or_default();
    let answered = access
        .call_within(
            service,
            operation,
            access.region(),
            document,
            serving.within,
        )
        .await;
    Reached::Answered(match answered {
        Ok(answer) => {
            // The CLASS a refusal named, in the header a client of an AWS endpoint reads one
            // from; a served answer names no class, so none is reported for one.
            let class = (!(200..300).contains(&answer.status))
                .then(|| {
                    super::aws_api::refusal_class(answer.error_type.as_deref(), &answer.body)
                })
                .flatten();
            Answered {
                status: answer.status,
                headers: answer_headers(class.as_deref()),
                body: answer.body.into_bytes(),
            }
        }
        // A call this interface could not carry out at all reached no service, so there is no
        // answer of one to report.
        Err(_not_made) => refused(
            NOT_CARRIED_STATUS,
            NOT_CARRIED_TYPE,
            NOT_CARRIED_MESSAGE,
            None,
        ),
    })
}

/// The answer a request NO BOUND ENTRY serves carries.
fn unknown_operation() -> Answered {
    refused(
        UNKNOWN_OPERATION_STATUS,
        UNKNOWN_OPERATION_TYPE,
        UNKNOWN_OPERATION_MESSAGE,
        Some(UNKNOWN_OPERATION_REASON),
    )
}

/// ONE refusal of this interface: its status, and the document the runtime words that class of
/// failure in — the `__type` a client of an AWS JSON endpoint reads the class from, the one
/// sentence of that class, and the `reason` where the class carries one.
fn refused(status: u16, error_type: &str, message: &str, reason: Option<&str>) -> Answered {
    let mut document = ::serde_json::Map::new();
    document.insert("__type".to_string(), json!(error_type));
    document.insert("message".to_string(), json!(message));
    if let Some(reason) = reason {
        document.insert("reason".to_string(), json!(reason));
    }
    Answered {
        status,
        headers: answer_headers(Some(error_type)),
        body: Value::Object(document).to_string().into_bytes(),
    }
}

/// The headers every answer of this interface carries: the media type its protocol serves, and
/// the class a refusal names, in the header a client of an AWS endpoint reads one from.
fn answer_headers(class: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![("Content-Type".to_string(), JSON_MEDIA_TYPE.to_string())];
    if let Some(class) = class {
        headers.push((ERROR_TYPE_HEADER.to_string(), class.to_string()));
    }
    headers
}

#[cfg(test)]
mod tests;
