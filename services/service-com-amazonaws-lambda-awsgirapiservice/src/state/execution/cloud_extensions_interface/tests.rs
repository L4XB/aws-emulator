// SPDX-License-Identifier: CC0-1.0

//! What this module decides on its own: WHICH address is this interface's, WHERE it is served,
//! WHICH interface and call a request addresses of the loaded profile, and WHETHER a client is
//! admitted by the authentication in force.
//!
//! The reads themselves are performed by the services that hold the values, so what they answer
//! is asserted end to end in the crate's own suite
//! (`tests/all/cloud_extensions_runtime_interface.rs`), which runs a handler against a real
//! profile, a real Parameter Store and a real execution environment.

use super::*;

/// The ARN of the published Cloud Extensions runtime layer in a Region, as this emulator
/// advertises it: the 64-bit x86 build.
fn runtime_layer(region: &str) -> String {
    crate::state::published_layers::PUBLISHED_LAYERS
        .iter()
        .find(|layer| {
            layer.parameter_path == crate::state::published_layers::CLOUD_EXTENSIONS_RUNTIME_PATH
        })
        .expect("the catalog must publish the Cloud Extensions runtime")
        .version_arn(region)
}

/// The facts of an execution environment mounting `layers` and naming `profile` in its own
/// variables.
fn facts(layers: Vec<String>, profile: Option<&str>) -> FunctionFacts {
    FunctionFacts {
        function_name: "probe".to_string(),
        function_version: "$LATEST".to_string(),
        handler: "lambda_function.lambda_handler".to_string(),
        account_id: "000000000000".to_string(),
        region: "us-east-1".to_string(),
        architecture: "x86_64".to_string(),
        restored_from_a_snapshot: false,
        layers,
        variables: profile
            .map(|profile| {
                BTreeMap::from([(PROFILE_VARIABLE.to_string(), profile.to_string())])
            })
            .unwrap_or_default(),
    }
}

/// RULE: the interface is addressed at the sandbox's own loopback interface and the port the
/// runtime publishes, however the caller spelled that interface, and at nothing else.
///
/// The rows differ along what the rule generalises over: how the loopback interface is spelled,
/// which port is addressed, which scheme is named, and whether the value is a URL at all.
#[test]
fn the_interface_is_addressed_on_the_sandboxs_loopback_port() {
    // (case, the URL a caller wrote, the path it addresses on this interface)
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "the documented address",
            "http://localhost:5333/parameterstore",
            Some("/parameterstore"),
        ),
        (
            "the loopback address literal",
            "http://127.0.0.1:5333/parameterstore",
            Some("/parameterstore"),
        ),
        (
            "the IPv6 loopback literal",
            "http://[::1]:5333/appconfig",
            Some("/appconfig"),
        ),
        (
            "a trailing separator",
            "http://localhost:5333/parameterstore/",
            Some("/parameterstore"),
        ),
        (
            "a path below the prefix",
            "http://localhost:5333/parameterstore/get",
            Some("/parameterstore/get"),
        ),
        ("another port", "http://localhost:2773/parameterstore", None),
        ("no port at all", "http://localhost/parameterstore", None),
        (
            "another scheme",
            "https://localhost:5333/parameterstore",
            None,
        ),
        (
            "a service endpoint on that port",
            "http://ssm.us-east-1.amazonaws.com:5333/parameterstore",
            None,
        ),
        ("not a URL at all", "localhost:5333/parameterstore", None),
    ];
    for (case, url, expected) in rows {
        let actual = addressed(url);
        assert_eq!(
            actual.as_ref().map(|addressed| addressed.path.as_str()),
            *expected,
            "case {case:?}: expected {expected:?} for {url:?}, got {actual:?}"
        );
    }
}

/// RULE: the interface belongs to the RUNTIME, so it is served exactly where that runtime runs:
/// in an environment whose mounted layers include a version Lambda publishes it as.
///
/// The rows differ along what the rule generalises over: which published layer is mounted, in
/// which Region, and how many layers the environment mounts.
#[test]
fn only_an_environment_that_mounts_the_runtime_layer_runs_it() {
    let other = "arn:aws:lambda:us-east-1:000000000000:layer:some-other-layer:3".to_string();
    let parameters_and_secrets = crate::state::published_layers::PUBLISHED_LAYERS
        .iter()
        .find(|layer| {
            layer.parameter_path
                == crate::state::published_layers::PARAMETERS_AND_SECRETS_EXTENSION_PATH
        })
        .expect("the catalog must publish the parameters and secrets extension")
        .version_arn("us-east-1");
    // (case, the layers the environment mounts, whether it runs the Cloud Extensions runtime)
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        ("an environment that mounts none", Vec::new(), false),
        (
            "an environment that mounts another layer",
            vec![other.clone()],
            false,
        ),
        (
            "an environment that mounts the other published extension",
            vec![parameters_and_secrets],
            false,
        ),
        (
            "an environment that mounts the runtime",
            vec![runtime_layer("us-east-1")],
            true,
        ),
        (
            "an environment that mounts its Arm build",
            vec![crate::state::published_layers::PUBLISHED_LAYERS
                .iter()
                .find(|layer| {
                    layer.name == crate::state::published_layers::CLOUD_EXTENSIONS_RUNTIME_ARM_LAYER
                })
                .expect("the catalog must publish the Arm build")
                .version_arn("eu-west-1")],
            true,
        ),
        (
            "an environment that mounts it beside another layer",
            vec![other, runtime_layer("ap-southeast-2")],
            true,
        ),
    ];
    for (case, layers, expected) in rows {
        let actual = runs_the_runtime(&facts(layers.clone(), Some("probe-profile")));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the runtime to be run={expected}, got {actual} for \
             {layers:?}"
        );
    }
}

/// One entry of a loaded profile, as the control plane reports it: the extension's interface
/// served under `base_path`, the authentication the entry states for it (`None` for an entry
/// that states none), the profile's inherited default (`None` for a profile that states none),
/// and the AWS calls its approved capability names.
fn entry(
    base_path: &str,
    authentication: Option<Value>,
    inherited: Option<Value>,
    calls: &[(&str, &[&str])],
) -> Value {
    let mut http = ::serde_json::Map::new();
    http.insert("basePath".to_string(), json!(base_path));
    if let Some(authentication) = authentication {
        http.insert("authentication".to_string(), authentication);
    }
    let mut defaults = ::serde_json::Map::new();
    if let Some(inherited) = inherited {
        defaults.insert(
            "interfaceDefaults".to_string(),
            json!({ "http": { "authentication": inherited } }),
        );
    }
    let services: ::serde_json::Map<String, Value> = calls
        .iter()
        .map(|(service, operations)| ((*service).to_string(), json!(operations)))
        .collect();
    json!({
        "id": "entry0000000000",
        "extensionId": format!("aws:{base_path}"),
        "interfaces": { "serviceSdk": { "http": http } },
        "inherited": Value::Object(defaults),
        "approvedCapabilities": {
            "someRead": { "aws": { "services": Value::Object(services) } },
            "someFiles": { "filesystem": { "accessMode": "READ_ONLY" } },
        },
    })
}

/// RULE: a request is served by the entry whose interface the path it addressed is the base path
/// of, and by the approved call its target names — so a path no bound entry serves anything
/// under, and a target no approved capability names, match nothing.
///
/// The rows differ along what the rule generalises over: which prefix is addressed, whether an
/// entry binds it, how deep the path goes, and which operation the target names.
#[test]
fn a_request_is_served_by_the_entry_whose_base_path_it_addresses() {
    let entries = vec![
        entry(
            "parameterstore",
            None,
            None,
            &[("ssm", &["GetParameter", "GetParameters"])],
        ),
        entry("appconfig", None, None, &[("appconfigdata", &["GetLatestConfiguration"])]),
    ];
    /// One row: the case, the path addressed, the target named, and the call it is served by.
    type Routing<'a> = (&'a str, &'a str, Option<&'a str>, Option<(&'a str, &'a str)>);
    let rows: &[Routing<'_>] = &[
        (
            "the single-name read of the bound extension",
            "/parameterstore",
            Some("AmazonSSM.GetParameter"),
            Some(("ssm", "GetParameter")),
        ),
        (
            "the batch read of the bound extension",
            "/parameterstore",
            Some("AmazonSSM.GetParameters"),
            Some(("ssm", "GetParameters")),
        ),
        (
            "a second bound extension's own interface",
            "/appconfig",
            Some("AppConfigData.GetLatestConfiguration"),
            Some(("appconfigdata", "GetLatestConfiguration")),
        ),
        (
            "a path below the base path",
            "/parameterstore/read",
            Some("AmazonSSM.GetParameter"),
            Some(("ssm", "GetParameter")),
        ),
        (
            "an operation the approved capability does not name",
            "/parameterstore",
            Some("AmazonSSM.PutParameter"),
            None,
        ),
        (
            "a request naming no target at all",
            "/parameterstore",
            None,
            None,
        ),
        (
            "a prefix no entry binds",
            "/secretsmanager",
            Some("AmazonSSM.GetParameter"),
            None,
        ),
        ("the root of the interface", "", Some("AmazonSSM.GetParameter"), None),
    ];
    for (case, path, target, expected) in rows {
        let headers: Vec<(String, String)> = target
            .iter()
            .map(|named| (TARGET_HEADER.to_string(), (*named).to_string()))
            .collect();
        let served = served_interface(&entries, path);
        let actual = served
            .as_ref()
            .and_then(|served| served.call(named_operation(&headers)));
        let expected =
            expected.map(|(service, operation)| (service.to_string(), operation.to_string()));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?} for {path:?} naming {target:?}, got {actual:?}"
        );
    }
}

/// RULE: the authentication in FORCE for an interface is the entry's own option for it, else
/// the profile's `interfaceDefaults`, else the runtime's own credentials — the default a
/// profile that states nothing resolves to.
#[test]
fn the_authentication_in_force_is_the_entrys_option_over_the_profiles_default() {
    // (case, the entry's option, the profile's default, the mode in force)
    let rows: &[(&str, Option<Value>, Option<Value>, Value)] = &[
        (
            "a profile that states nothing",
            None,
            None,
            json!({ "runtimeCredentials": {} }),
        ),
        (
            "a profile whose default admits unauthenticated clients",
            None,
            Some(json!({ "none": true })),
            json!({ "none": true }),
        ),
        (
            "a profile that states the runtime's credentials",
            None,
            Some(json!({ "runtimeCredentials": {} })),
            json!({ "runtimeCredentials": {} }),
        ),
        (
            "an entry that overrides the profile's default",
            Some(json!({ "none": true })),
            Some(json!({ "runtimeCredentials": {} })),
            json!({ "none": true }),
        ),
        (
            "an entry that requires signing over a default that does not",
            Some(json!({ "runtimeCredentials": {} })),
            Some(json!({ "none": true })),
            json!({ "runtimeCredentials": {} }),
        ),
    ];
    for (case, option, default, expected) in rows {
        let entries = vec![entry(
            "parameterstore",
            option.clone(),
            default.clone(),
            &[("ssm", &["GetParameter"])],
        )];
        let served = served_interface(&entries, "/parameterstore")
            .unwrap_or_else(|| panic!("case {case:?}: the entry must serve its own base path"));
        assert_eq!(
            served.authentication, *expected,
            "case {case:?}: expected {expected} in force, got {}",
            served.authentication
        );
    }
}

/// The credential the environment holds, which is what `runtimeCredentials` verifies a client
/// against.
fn environment_credential() -> CallerIdentity {
    CallerIdentity {
        access_key_id: "ASIARUNTIMEEXAMPLE00".to_string(),
        secret_access_key: "the-runtime-environments-own-secret".to_string(),
        session_token: "the-runtime-environments-session-token".to_string(),
    }
}

/// ONE request a client signs for itself: what it sends, and the credential and scope it signs
/// with.
#[derive(Debug)]
struct Signing<'a> {
    /// The method it sends.
    method: &'a str,
    /// The URL it addresses.
    url: &'a str,
    /// The headers it signs beside the signing fields.
    headers: &'a [(&'a str, &'a str)],
    /// The body the signature is taken over.
    body: &'a [u8],
    /// The access key id its credential scope names, and the secret it signs with.
    key_id: &'a str,
    /// See [`Signing::key_id`].
    secret: &'a str,
    /// The Region and the signing name of that scope.
    region: &'a str,
    /// See [`Signing::region`].
    service: &'a str,
}

/// The headers a client that SIGNS the request itself sends: the signature the SDK's own signer
/// computes over the request `signing` states, with the fields that signer writes onto it.
fn client_signed(signing: &Signing<'_>) -> Vec<(String, String)> {
    use ::aws_sigv4::http_request::{
        sign, PayloadChecksumKind, SignableBody, SignableRequest, SigningSettings,
    };

    let &Signing {
        method,
        url,
        headers,
        body,
        key_id,
        secret,
        region,
        service,
    } = signing;
    let identity: ::aws_smithy_runtime_api::client::identity::Identity =
        ::aws_credential_types::Credentials::builder()
            .provider_name("the-client")
            .access_key_id(key_id)
            .secret_access_key(secret)
            .build()
            .into();
    let mut settings = SigningSettings::default();
    settings.payload_checksum_kind = PayloadChecksumKind::NoHeader;
    settings.excluded_headers = None;
    let params = ::aws_sigv4::sign::v4::SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name(service)
        .settings(settings)
        .time(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600))
        .build()
        .expect("the signing parameters must build");
    let signable = SignableRequest::new(
        method,
        url,
        headers.iter().map(|(name, value)| (*name, *value)),
        SignableBody::Bytes(body),
    )
    .expect("the request must be signable");
    let (instructions, _signature) = sign(signable, &params.into())
        .expect("the request must sign")
        .into_parts();
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(url)
        .body(Vec::<u8>::new())
        .expect("the request must build");
    for (name, value) in headers {
        request.headers_mut().insert(
            ::http::HeaderName::try_from(*name).expect("the row must name a header"),
            ::http::HeaderValue::try_from(*value).expect("the row must state a header value"),
        );
    }
    instructions.apply_to_request_http1x(&mut request);
    request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The URL every admission row addresses, and the headers every signed one signs beside the
/// signing fields.
const PROBE_URL: &str = "http://localhost:5333/parameterstore";

/// A request of this interface carrying `headers` and `body`.
fn asking<'a>(headers: &'a [(String, String)], body: &'a [u8]) -> Requested<'a> {
    Requested {
        method: "POST",
        url: PROBE_URL,
        headers,
        body,
        sandbox: None,
    }
}

/// RULE: a client is admitted exactly as the authentication in force says — `none` serves an
/// unsigned request, and every mode naming SigV4 refuses an unsigned one and admits a signed one
/// only when the signature is the one that request's own signed headers and body produce under
/// the credential the mode names.
///
/// The rows differ along what the rule generalises over: which mode is in force, how the client
/// presented itself (nothing, the runtime's own signer, a signature of its own), whether the
/// signature was computed with the credential the mode names, and whether the request still
/// carries the body it was signed over.
#[test]
fn a_client_is_admitted_as_the_authentication_in_force_says() {
    let identity = environment_credential();
    let signed_body = br#"{"Name":"/probe/one"}"#;
    let other_body = br#"{"Name":"/probe/two"}"#;
    let plain: Vec<(String, String)> = vec![
        ("content-type".to_string(), JSON_MEDIA_TYPE.to_string()),
        (
            TARGET_HEADER.to_ascii_lowercase(),
            "AmazonSSM.GetParameter".to_string(),
        ),
    ];
    let runtime_asked: Vec<(String, String)> = plain
        .iter()
        .cloned()
        .chain([
            (SIGN_AS_HEADER.to_string(), "ssm us-east-1".to_string()),
            (
                SIGNED_PAYLOAD_HEADER.to_string(),
                sigv4_sent_bytes::sha256_hex(signed_body),
            ),
        ])
        .collect();
    let runtime_asked_over_another: Vec<(String, String)> = plain
        .iter()
        .cloned()
        .chain([
            (SIGN_AS_HEADER.to_string(), "ssm us-east-1".to_string()),
            (
                SIGNED_PAYLOAD_HEADER.to_string(),
                sigv4_sent_bytes::sha256_hex(other_body),
            ),
        ])
        .collect();
    let runtime_asked_over_nothing: Vec<(String, String)> = plain
        .iter()
        .cloned()
        .chain([(SIGN_AS_HEADER.to_string(), "ssm us-east-1".to_string())])
        .collect();
    let signed_headers: &[(&str, &str)] = &[
        ("content-type", JSON_MEDIA_TYPE),
        ("host", "localhost:5333"),
        ("x-amz-target", "AmazonSSM.GetParameter"),
    ];
    let its_own = client_signed(&Signing {
        method: "POST",
        url: PROBE_URL,
        headers: signed_headers,
        body: signed_body,
        key_id: &identity.access_key_id,
        secret: &identity.secret_access_key,
        region: "us-east-1",
        service: "ssm",
    });
    let anothers = client_signed(&Signing {
        method: "POST",
        url: PROBE_URL,
        headers: signed_headers,
        body: signed_body,
        key_id: &identity.access_key_id,
        secret: "a-secret-that-is-not-the-environments",
        region: "us-east-1",
        service: "ssm",
    });
    /// One row: the case, the mode in force, the headers presented, the body sent, and the
    /// admission.
    type Admitting<'a> = (&'a str, Value, Vec<(String, String)>, &'a [u8], Admission);
    let rows: Vec<Admitting<'_>> = vec![
        (
            "an unsigned request where clients need not authenticate",
            json!({ "none": true }),
            plain.clone(),
            signed_body,
            Admission::Admitted,
        ),
        (
            "an unsigned request under the runtime's credentials",
            json!({ "runtimeCredentials": {} }),
            plain.clone(),
            signed_body,
            Admission::Unsigned,
        ),
        (
            "an unsigned request where the mode states clients must authenticate",
            json!({ "none": false }),
            plain.clone(),
            signed_body,
            Admission::Unsigned,
        ),
        (
            "an unsigned request under a key the service issues",
            json!({ "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" } }),
            plain,
            signed_body,
            Admission::Unsigned,
        ),
        (
            "a request the runtime's own signer was asked to sign",
            json!({ "runtimeCredentials": {} }),
            runtime_asked.clone(),
            signed_body,
            Admission::Admitted,
        ),
        (
            "a request whose body was replaced after that signer ran",
            json!({ "runtimeCredentials": {} }),
            runtime_asked_over_another,
            signed_body,
            Admission::NotItsOwnSignature,
        ),
        (
            "a statement that commits to no payload at all",
            json!({ "runtimeCredentials": {} }),
            runtime_asked_over_nothing,
            signed_body,
            Admission::Unsigned,
        ),
        (
            "that same statement where a key the service issues is in force",
            json!({ "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" } }),
            runtime_asked,
            signed_body,
            Admission::Unsigned,
        ),
        (
            "a request the client signed with the environment's credential",
            json!({ "runtimeCredentials": {} }),
            its_own.clone(),
            signed_body,
            Admission::Admitted,
        ),
        (
            "the same request with the body it was signed over replaced",
            json!({ "runtimeCredentials": {} }),
            its_own.clone(),
            other_body,
            Admission::NotItsOwnSignature,
        ),
        (
            "a signature computed with another secret",
            json!({ "runtimeCredentials": {} }),
            anothers,
            signed_body,
            Admission::NotItsOwnSignature,
        ),
        (
            "a request signed with the environment's credential where a key is in force",
            json!({ "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" } }),
            its_own.clone(),
            signed_body,
            Admission::NotItsOwnSignature,
        ),
        (
            "an unsigned request under a key the service issues, where it carries its secret",
            json!({
                "extensionKey": {
                    "accessKeyId": &identity.access_key_id,
                    "secretKey": { "literal": &identity.secret_access_key },
                },
            }),
            its_own,
            signed_body,
            Admission::Admitted,
        ),
    ];
    for (case, mode, headers, body, expected) in rows {
        let request = asking(&headers, body);
        let actual = admitted(&request, &mode, Some(&identity));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?} under {mode}, got {actual:?}"
        );
    }
}

/// RULE: a request presenting a signature is refused where this environment holds no credential
/// to verify it against at all, rather than served.
#[test]
fn a_signature_is_refused_where_no_credential_verifies_it() {
    let identity = environment_credential();
    let body = br#"{"Name":"/probe/one"}"#;
    let headers = client_signed(&Signing {
        method: "POST",
        url: PROBE_URL,
        headers: &[("host", "localhost:5333")],
        body,
        key_id: &identity.access_key_id,
        secret: &identity.secret_access_key,
        region: "us-east-1",
        service: "ssm",
    });
    let request = asking(&headers, body);
    let actual = admitted(&request, &json!({ "runtimeCredentials": {} }), None);
    assert_eq!(
        actual,
        Admission::NotItsOwnSignature,
        "case \"an environment holding no credential\": expected the signature to be refused, \
         got {actual:?}"
    );
}

/// RULE: every refusal this interface words carries its own status, the class in `__type` and
/// in the header a client reads one from, the one sentence of that class, and the `reason`
/// where the class carries one — and no value of the request.
#[test]
fn each_refusal_carries_its_class_and_its_one_sentence() {
    /// One row: the case, the answer, the status, the class, the sentence, and the reason.
    type Refusing<'a> = (&'a str, Answered, u16, &'a str, &'a str, Option<&'a str>);
    let rows: Vec<Refusing<'_>> = vec![
        (
            "a profile the runtime cannot resolve",
            refused(
                PROFILE_NOT_FOUND_STATUS,
                PROFILE_NOT_FOUND_TYPE,
                PROFILE_NOT_FOUND_MESSAGE,
                Some(PROFILE_NOT_FOUND_REASON),
            ),
            502,
            "BadGatewayException",
            PROFILE_NOT_FOUND_MESSAGE,
            Some("PROFILE_NOT_FOUND"),
        ),
        (
            "a request no bound entry serves",
            unknown_operation(),
            400,
            "ValidationException",
            "No operation matches the request",
            Some("UNKNOWN_OPERATION"),
        ),
        (
            "an unsigned request where signing is required",
            refused(
                MISSING_AUTHENTICATION_STATUS,
                MISSING_AUTHENTICATION_TYPE,
                MISSING_AUTHENTICATION_MESSAGE,
                None,
            ),
            400,
            "MissingAuthenticationTokenException",
            "The request isn't signed. Sign it with the extension's access key id and secret \
             key.",
            None,
        ),
        (
            "a signature that is not the request's own",
            refused(
                INVALID_SIGNATURE_STATUS,
                INVALID_SIGNATURE_TYPE,
                INVALID_SIGNATURE_MESSAGE,
                None,
            ),
            400,
            "InvalidSignatureException",
            "The request signature we calculated does not match the signature you provided. \
             Check your AWS Secret Access Key and signing method.",
            None,
        ),
    ];
    for (case, answer, status, class, message, reason) in rows {
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {}",
            answer.status
        );
        let document: Value = ::serde_json::from_slice(&answer.body)
            .unwrap_or_else(|error| panic!("case {case:?}: expected a JSON document, got {error}"));
        assert_eq!(
            document["__type"],
            json!(class),
            "case {case:?}: expected the class {class:?}, got {document}"
        );
        assert_eq!(
            document["message"],
            json!(message),
            "case {case:?}: expected the sentence {message:?}, got {document}"
        );
        assert_eq!(
            document.get("reason").and_then(Value::as_str),
            reason,
            "case {case:?}: expected the reason {reason:?}, got {document}"
        );
        assert!(
            answer.headers.iter().any(|(name, value)| name
                .eq_ignore_ascii_case(ERROR_TYPE_HEADER)
                && value == class),
            "case {case:?}: expected the class in the error-type header, got {:?}",
            answer.headers
        );
    }
}

/// One entry of a loaded profile reported with the `executionRole` and the `name` a row states:
/// the two values that decide WHO an interface's calls are made as.
fn entry_running_as(role: Option<&str>, name: Option<&str>) -> Value {
    let mut document = entry(
        "parameterstore",
        None,
        None,
        &[("ssm", &["GetParameter", "GetParameters"])],
    );
    if let Some(role) = role {
        document["executionRole"] = json!(role);
    }
    if let Some(name) = name {
        document["name"] = json!(name);
    }
    document
}

/// RULE: an interface's calls are made AS the execution role its entry names — whatever role the
/// control plane reports for that entry — and as the invocation's own identity only where the
/// entry names none; the session of that role is opened under the entry's own name, and under the
/// runtime's own name where that name is no name a session may be opened under.
///
/// The rows differ along what the rule generalises over: whether the entry names a role and which
/// one, and what the entry is named — a plain name, one carrying the characters a session name
/// admits, one carrying a character it does not, no name at all, and the published length bound
/// on both sides.
#[test]
fn an_interfaces_calls_are_made_as_the_execution_role_its_entry_names() {
    let role = "arn:aws:iam::000000000000:role/cx-extension-role";
    let another = "arn:aws:iam::000000000000:role/another-extension-role";
    // The longest name a session may be opened under, and one character past it
    // (`AssumeRole`'s own `RoleSessionName`, len 2..64).
    let longest = "e".repeat(*SESSION_NAME_LENGTH.end());
    let past = "e".repeat(SESSION_NAME_LENGTH.end() + 1);
    // (case, the entry's executionRole, its name, the role its calls are made as, the session)
    type RunningAs<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>, &'a str);
    let rows: &[RunningAs<'_>] = &[
        (
            "an entry naming an execution role",
            Some(role),
            Some("parameterstore"),
            Some(role),
            "parameterstore",
        ),
        (
            "an entry naming another role",
            Some(another),
            Some("parameterstore"),
            Some(another),
            "parameterstore",
        ),
        (
            "an entry naming no role at all",
            None,
            Some("parameterstore"),
            None,
            "parameterstore",
        ),
        (
            "an entry whose role the control plane reports as nothing",
            Some(""),
            Some("parameterstore"),
            None,
            "parameterstore",
        ),
        (
            "a name carrying the characters a session name admits",
            Some(role),
            Some("read_parameters-2"),
            Some(role),
            "read_parameters-2",
        ),
        (
            "a name carrying a character no session name admits",
            Some(role),
            Some("read parameters"),
            Some(role),
            RUNTIME_SESSION_NAME,
        ),
        (
            "an entry the control plane reports no name for",
            Some(role),
            None,
            Some(role),
            RUNTIME_SESSION_NAME,
        ),
        (
            "the longest name a session may be opened under",
            Some(role),
            Some(longest.as_str()),
            Some(role),
            longest.as_str(),
        ),
        (
            "one character past that length",
            Some(role),
            Some(past.as_str()),
            Some(role),
            RUNTIME_SESSION_NAME,
        ),
    ];
    for (case, named_role, named, expected_role, expected_session) in rows {
        let entries = vec![entry_running_as(*named_role, *named)];
        let served = served_interface(&entries, "/parameterstore")
            .unwrap_or_else(|| panic!("case {case:?}: the entry must serve its own base path"));
        assert_eq!(
            served.execution_role.as_deref(),
            *expected_role,
            "case {case:?}: expected the calls to be made as {expected_role:?}, got {:?}",
            served.execution_role
        );
        assert_eq!(
            served.session_name, *expected_session,
            "case {case:?}: expected the session {expected_session:?}, got {:?}",
            served.session_name
        );
    }
}
