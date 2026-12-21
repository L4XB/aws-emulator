// SPDX-License-Identifier: CC0-1.0

//! The two presentations an `ec2Query` request arrives in, and what the front door answers a
//! request that presents NO credential — driven over the wire the service actually speaks, on
//! an emulator that VERIFIES every request, which is how a client reaches it.
//!
//! RULE 1 — a call of this API that presents no SigV4 credential at all, in neither of SigV4's
//! two presentations, is refused for the credential parameter it did not carry: HTTP 400,
//! `<Code>MissingParameter</Code>` and the sentence `The request must contain the parameter
//! AWSAccessKeyId`, in this API's own error document (`<Response><Errors><Error>…`) under the
//! media type EC2 declares and closed by the `<RequestID>` that envelope carries — never in a
//! document a client of this wire cannot parse, and never a 5xx a client's retry path would
//! retry. It holds whichever action the call names, however the request is addressed (this
//! API's endpoint host, or an ADDRESS that names no service at all — which is what a client
//! pointed at this emulator dials), and whichever way the request presents nothing.
//!
//! RULE 2 — an `ec2Query` request states its parameters in the form-encoded body it `POST`s, or
//! in its QUERY STRING when it sends them in the URI: the form a SigV4 PRESIGNED call takes,
//! whose authorization travels in the query beside the call's own parameters. Such a request is
//! SERVED — dispatched to the action its list names and answered from the same store a
//! body-carried call reads — rather than refused as a request naming no action.
//!
//! Why both rules are read here, on the assembled wire rather than per handler: neither is a
//! fact of any one operation. The first is the answer the front door gives before an operation
//! is reached at all, and the second is how the front door reads any request's parameters, so
//! each case below drives the production `MultiServiceRouter` with request authentication ON —
//! what is asserted is what an EC2 client observes.
//!
//! Every table row is a distinct input along what each rule generalises over: the action named,
//! the way the request is addressed, the way it presents nothing (RULE 1); and which
//! presentation carries the parameter list, which parameters it carries, and which action it
//! names (RULE 2). The codes and sentences are spelled out here as literals rather than read
//! from the service's own constants: a suite importing those would pass by agreeing with itself.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message, API_VERSION};

/// The Region every call here is addressed in, and signed or presigned for.
const REGION: &str = "us-west-2";

/// The media type EC2 answers an ec2Query response in, success and refusal alike.
const EC2_CONTENT_TYPE: &str = "text/xml;charset=UTF-8";

/// The code EC2 answers a call that presents no credential at all, and the sentence it states
/// for it — fixed text with no variable part.
const MISSING_PARAMETER: &str = "MissingParameter";
const MISSING_CREDENTIAL_SENTENCE: &str = "The request must contain the parameter AWSAccessKeyId";

/// The validity a presigned call below states: generous, so no case of this suite depends on
/// how fast the host runs.
const PRESIGNED_VALIDITY: Duration = Duration::from_secs(900);

/// An emulator that VERIFIES every request, as the served emulator does, with this service
/// mounted on one engine.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(ec2::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router
}

/// The key pair that emulator accepts: the one it publishes at start, which is what a client of
/// it is configured with.
fn published_credentials() -> (String, String) {
    let published =
        ::emulator_server::request_authentication::SigV4Authenticator::minted_credentials()
            .expect("an authenticating emulator publishes its key pair");
    (
        published.access_key_id.clone(),
        published.secret_access_key.clone(),
    )
}

/// This API's own regional endpoint host, which names this service.
fn endpoint_host() -> String {
    format!("ec2.{REGION}.amazonaws.com")
}

/// The address a client pointed at THIS emulator dials: an address, so nothing in the request
/// names a service at all.
const EMULATOR_ADDRESS: &str = "127.0.0.1:9297";

/// What one call answered.
#[derive(Debug)]
struct Answer {
    status: u16,
    content_type: String,
    body: String,
}

/// The form body `parameters` makes, as a client's own encoder writes it.
fn form(parameters: &[(&str, &str)]) -> String {
    parameters
        .iter()
        .map(|(name, value)| format!("{}={}", encoded(name), encoded(value)))
        .collect::<Vec<String>>()
        .join("&")
}

/// Percent-encode one component down to RFC 3986's unreserved set, as a client encodes a
/// parameter name or value.
fn encoded(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// Dispatch one request and read the answer a client sees off it.
async fn answered(router: &MultiServiceRouter, request: ::http::Request<bytes::Bytes>) -> Answer {
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// One `POST "/"` of `parameters` to `host`, carrying the `Authorization` header `header` when
/// a row gives one — which is how a call that presents NO credential arrives.
async fn posted(
    router: &MultiServiceRouter,
    host: &str,
    header: Option<&str>,
    parameters: &[(&str, &str)],
) -> Answer {
    let mut builder = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(header) = header {
        builder = builder.header("authorization", header);
    }
    let request = builder
        .body(bytes::Bytes::from(form(parameters)))
        .expect("a well-formed ec2Query request");
    answered(router, request).await
}

/// One `POST "/"` of `parameters` SIGNED the way a client signs this API: SigV4 in the
/// `Authorization` header, with the key pair this emulator publishes.
///
/// The signing is the emulator's own recipe (`service_common::in_process_sigv4`), the one its
/// verifier re-signs with, so what is asserted is a call the emulator accepts rather than one
/// this suite waved through.
async fn signed(router: &MultiServiceRouter, parameters: &[(&str, &str)]) -> Answer {
    let (key_id, secret) = published_credentials();
    let host = endpoint_host();
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.as_str())
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(parameters).into_bytes())
        .expect("a well-formed ec2Query request");
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request, "ec2", REGION, &key_id, &secret,
    )
    .await
    .expect("the request signs");
    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(parts, bytes::Bytes::from(body));
    answered(router, request).await
}

/// One PRESIGNED `GET` of this API carrying `parameters` in its query string, signed with the
/// key pair this emulator publishes.
///
/// The URL is minted by the emulator's own presigner
/// (`emulator_server::request_authentication::presign_url`), the counterpart of the verifier
/// that reads it, so the call is one the emulator really admits.
async fn presigned(router: &MultiServiceRouter, parameters: &[(&str, &str)]) -> Answer {
    let (key_id, secret) = published_credentials();
    let host = endpoint_host();
    let endpoint = format!("https://{host}");
    let url = ::emulator_server::request_authentication::presign_url(
        &::emulator_server::request_authentication::PresignTarget {
            endpoint: &endpoint,
            method: "GET",
            signing_name: "ec2",
            region: REGION,
            path: "/",
            query: parameters,
            headers: &[],
        },
        &key_id,
        &secret,
        SystemTime::now(),
        PRESIGNED_VALIDITY.as_secs(),
    )
    .expect("the target presigns");
    let request = ::http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", host.as_str())
        .body(bytes::Bytes::new())
        .expect("a well-formed presigned request");
    answered(router, request).await
}

/// Assert `answer` is EC2's refusal of a call that presented no credential (RULE 1).
fn assert_missing_credential(case: &str, answer: &Answer) {
    let Answer {
        status,
        content_type,
        body,
    } = answer;
    assert_eq!(
        *status, 400,
        "case {case:?}: expected HTTP 400 for a call presenting no credential, got {status} \
         with {body}"
    );
    assert_eq!(
        content_type, EC2_CONTENT_TYPE,
        "case {case:?}: expected {EC2_CONTENT_TYPE:?}, got {content_type:?} with {body}"
    );
    assert!(
        !body.contains("__type"),
        "case {case:?}: a client of this wire parses XML, so the refusal is never a JSON \
         document, got {body}"
    );
    assert!(
        body.contains("<Response><Errors><Error>"),
        "case {case:?}: expected this API's own error envelope, got {body}"
    );
    let code = error_code(body);
    assert_eq!(
        code, MISSING_PARAMETER,
        "case {case:?}: expected the code {MISSING_PARAMETER:?}, got {code:?} in {body}"
    );
    let message = error_message(body);
    assert_eq!(
        message, MISSING_CREDENTIAL_SENTENCE,
        "case {case:?}: expected {MISSING_CREDENTIAL_SENTENCE:?}, got {message:?}"
    );
    assert!(
        element(body, "RequestID").is_some_and(|id| !id.is_empty()),
        "case {case:?}: the refusal names the request it answers, got {body}"
    );
}

/// RULE 1: whichever action it names, however it is addressed and however it presents nothing,
/// a call that presents no credential is refused for the credential parameter it left out — and
/// writes nothing.
#[tokio::test]
async fn a_call_presenting_no_credential_is_refused_for_the_parameter_it_left_out() {
    let router = emulator();
    let host = endpoint_host();
    let another_scheme = "Basic YS1jYWxsZXI6YS1zZWNyZXQ=";
    let group = "unauthenticated-group";

    /// One row: how the request is addressed, what it presents, and the call it names.
    struct Row<'r> {
        case: &'static str,
        host: &'r str,
        header: Option<&'r str>,
        parameters: Vec<(&'r str, &'r str)>,
    }
    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "a read, on this API's own endpoint host",
            host: host.as_str(),
            header: None,
            parameters: vec![("Action", "DescribeSecurityGroups"), ("Version", API_VERSION)],
        },
        Row {
            case: "another read, so the answer is the front door's and not one handler's",
            host: host.as_str(),
            header: None,
            parameters: vec![("Action", "DescribeKeyPairs"), ("Version", API_VERSION)],
        },
        Row {
            case: "a read on the ADDRESS a client pointed at this emulator dials, which names \
                   no service at all",
            host: EMULATOR_ADDRESS,
            header: None,
            parameters: vec![("Action", "DescribeVpcs"), ("Version", API_VERSION)],
        },
        Row {
            case: "a MUTATION, which is refused before it writes anything",
            host: EMULATOR_ADDRESS,
            header: None,
            parameters: vec![
                ("Action", "CreateSecurityGroup"),
                ("Version", API_VERSION),
                ("GroupName", group),
                ("GroupDescription", "created by an unauthenticated call"),
            ],
        },
        Row {
            case: "a call naming no API version either, so only its action states this API",
            host: EMULATOR_ADDRESS,
            header: None,
            parameters: vec![("Action", "DescribeSecurityGroups")],
        },
        Row {
            case: "a call whose Authorization header names another authentication scheme, \
                   which presents no AWS credential",
            host: host.as_str(),
            header: Some(another_scheme),
            parameters: vec![("Action", "DescribeSecurityGroups"), ("Version", API_VERSION)],
        },
        Row {
            case: "a call whose Authorization header is empty",
            host: host.as_str(),
            header: Some("   "),
            parameters: vec![("Action", "DescribeSecurityGroups"), ("Version", API_VERSION)],
        },
    ];

    for row in &rows {
        let answer = posted(&router, row.host, row.header, &row.parameters).await;
        assert_missing_credential(row.case, &answer);
    }

    // A refused call writes nothing: the group the mutation row named is not one the account
    // holds, read back through a call the emulator DOES admit.
    let read = signed(
        &router,
        &[
            ("Action", "DescribeSecurityGroups"),
            ("Version", API_VERSION),
            ("GroupName.1", group),
        ],
    )
    .await;
    assert_eq!(
        read.status, 400,
        "case 'after every row': the group an unauthenticated call named must not exist, got \
         {} with {}",
        read.status, read.body
    );
    assert!(
        !elements(&read.body, "groupName").contains(&group.to_string()),
        "case 'after every row': a call refused for its credential writes nothing, got {}",
        read.body
    );
}

/// RULE 2: a presigned call states its parameter list in its query string, and is served from
/// the same store a body-carried call writes — the action it names, the resources it narrows to
/// and the filters it applies all read from that list.
#[tokio::test]
async fn a_presigned_call_states_its_parameters_in_its_query_string_and_is_served() {
    let router = emulator();
    let group = "presigned-read-group";

    // The group this suite reads back, created through a body-carried, header-signed call: the
    // two presentations reach ONE store, which is what makes the read below a round trip.
    let created = signed(
        &router,
        &[
            ("Action", "CreateSecurityGroup"),
            ("Version", API_VERSION),
            ("GroupName", group),
            ("GroupDescription", "read back through a presigned URL"),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case 'the create': expected HTTP 200, got {} with {}",
        created.status, created.body
    );
    let group_id =
        element(&created.body, "groupId").unwrap_or_else(|| panic!("no <groupId> in {}", created.body));

    /// One row: the parameters the presigned URL carries, and the group ids the answer must
    /// report.
    struct Row<'r> {
        case: &'static str,
        parameters: Vec<(&'r str, &'r str)>,
        /// The response element the answer must be, and the ids it must report — `None` where
        /// the row only requires the call to be served.
        envelope: &'static str,
        reports: Option<Vec<String>>,
    }
    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "a presigned read narrowed to nothing, which reports every group the account \
                   holds",
            parameters: vec![("Action", "DescribeSecurityGroups"), ("Version", API_VERSION)],
            envelope: "DescribeSecurityGroupsResponse",
            reports: None,
        },
        Row {
            case: "a presigned read narrowed by the id the create minted, read from the query",
            parameters: vec![
                ("Action", "DescribeSecurityGroups"),
                ("Version", API_VERSION),
                ("GroupId.1", group_id.as_str()),
            ],
            envelope: "DescribeSecurityGroupsResponse",
            reports: Some(vec![group_id.clone()]),
        },
        Row {
            case: "a presigned read narrowed by the group's NAME, so a second parameter of the \
                   query is read too",
            parameters: vec![
                ("Action", "DescribeSecurityGroups"),
                ("Version", API_VERSION),
                ("GroupName.1", group),
            ],
            envelope: "DescribeSecurityGroupsResponse",
            reports: Some(vec![group_id.clone()]),
        },
        Row {
            case: "a presigned read narrowed by a FILTER, whose nested keys are read from the \
                   query as well",
            parameters: vec![
                ("Action", "DescribeSecurityGroups"),
                ("Version", API_VERSION),
                ("Filter.1.Name", "group-name"),
                ("Filter.1.Value.1", group),
            ],
            envelope: "DescribeSecurityGroupsResponse",
            reports: Some(vec![group_id.clone()]),
        },
        Row {
            case: "a presigned read of another action, so the dispatch is the front door's and \
                   not one operation's",
            parameters: vec![("Action", "DescribeKeyPairs"), ("Version", API_VERSION)],
            envelope: "DescribeKeyPairsResponse",
            reports: None,
        },
        Row {
            case: "a presigned read whose query carries no API version, which this API's own \
                   endpoint still serves",
            parameters: vec![("Action", "DescribeSecurityGroups")],
            envelope: "DescribeSecurityGroupsResponse",
            reports: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let answer = presigned(&router, &row.parameters).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.content_type, EC2_CONTENT_TYPE,
            "case {case:?}: expected {EC2_CONTENT_TYPE:?}, got {:?}",
            answer.content_type
        );
        assert!(
            answer.body.contains(&format!("<{}", row.envelope)),
            "case {case:?}: expected the <{}> envelope, got {}",
            row.envelope,
            answer.body
        );
        if let Some(expected) = &row.reports {
            let reported = elements(&answer.body, "groupId");
            assert_eq!(
                &reported, expected,
                "case {case:?}: expected the groups {expected:?}, got {reported:?} in {}",
                answer.body
            );
        }
    }

    // The same reading decides the ACTION, so a presigned call naming an action this API does
    // not have is refused as the unknown action it names rather than as a call naming none.
    let unknown = presigned(
        &router,
        &[("Action", "NotAnActionOfThisApi"), ("Version", API_VERSION)],
    )
    .await;
    assert_eq!(
        unknown.status, 400,
        "case 'a presigned call naming no action of this API': expected HTTP 400, got {} with {}",
        unknown.status, unknown.body
    );
    let code = error_code(&unknown.body);
    assert_eq!(
        code, "InvalidAction",
        "case 'a presigned call naming no action of this API': expected InvalidAction, got \
         {code:?} in {}",
        unknown.body
    );
    assert!(
        error_message(&unknown.body).contains("NotAnActionOfThisApi"),
        "case 'a presigned call naming no action of this API': the refusal names the action the \
         request named, got {}",
        unknown.body
    );
}
