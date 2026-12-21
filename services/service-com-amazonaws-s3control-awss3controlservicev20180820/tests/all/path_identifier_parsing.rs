// SPDX-License-Identifier: CC0-1.0

//! What S3 Control answers a request path carrying an identifier it cannot read
//! as one of its own, driven end to end over HTTP.
//!
//! The rule under test: an identifier bound as an `@httpLabel` is part of the
//! request TARGET, so it is read while the URI is resolved to a resource — ahead
//! of input validation and ahead of every store — and a label in no form the
//! service assigns for that resource addresses no resource at all. Such a request
//! is refused `400 InvalidURI` with the fixed sentence "Couldn't parse the
//! specified URI." and the resource-relative path it addressed in the `<URI>`
//! member beside it, and it reads, writes and releases nothing. A label the path
//! CAN carry is resolved instead: it reaches the resource it names, and names
//! nothing when no such resource is held — the missing-resource refusal of that
//! resource's own class.
//!
//! The rows below span the identifier spaces whose labels this rule covers and,
//! inside each, what the rule generalises over: the length of the label (at the
//! modelled bound and past it), whether it carries characters the modelled pattern
//! admits, whether it is written in the form the service assigns, whether the
//! wire's own escapes are part of it, and whether the resource it would name is
//! actually held. The sibling suites cover the two spaces that read their own
//! labels the same way — an access point's name
//! (`access_point_reads_and_refusals`) and the tagging surface's resource ARN
//! (`tagged_resource_arn_forms`) — and the forms themselves are read in the unit
//! tests of `state::path_identifiers`.

use crate::access_grants_data_plane::{create_grant, create_instance, create_location};
use crate::access_grants_refusal_identities::assert_names_the_request;
use crate::access_point_lifecycle::{call_in_region, Emulator, Reply, ACCOUNT, REGION};
use crate::multi_region_access_point_lifecycle::{create as create_mrap, CreateCase};

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::path_identifiers::ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN;
use service_com_amazonaws_s3control_awss3controlservicev20180820::state::{
    ACCESS_GRANTS_LOCATION_DEFAULT_ID, PERMISSION_READ,
};

/// The wire `<Code>` S3 Control answers a request target it could not parse with.
/// Spelled out here rather than imported, so a change to it has to fail.
const UNPARSABLE_CODE: &str = "InvalidURI";

/// The fixed sentence beside [`UNPARSABLE_CODE`]: no part of it comes from the
/// request.
const UNPARSABLE_MESSAGE: &str = "Couldn't parse the specified URI.";

/// The HTTP status of an [`UNPARSABLE_CODE`] refusal: the caller's request target
/// is the thing to fix.
const UNPARSABLE_STATUS: u16 = 400;

/// A location id written in the form S3 Access Grants ASSIGNS one in that no
/// registration ever handed out.
///
/// `pub(crate)` because the sibling suites that address a location no instance
/// holds address it by an id of this form: an id outside the assigned form is not
/// a location that is missing but a path that names no location at all.
pub(crate) const UNASSIGNED_LOCATION_ID: &str = "11111111-1111-4111-8111-111111111111";

/// A grant id written in that same assigned form, which no create handed out. See
/// [`UNASSIGNED_LOCATION_ID`].
pub(crate) const UNASSIGNED_GRANT_ID: &str = "22222222-2222-4222-8222-222222222222";

/// The scope the one registered location below is registered for.
const LOCATION_SCOPE: &str = "s3://reports-bucket/";

/// The sub-prefix the one grant below narrows that scope by.
const GRANT_SUB_PREFIX: &str = "team-a/*";

/// The Multi-Region Access Point the rows below address by name, and the bucket
/// it associates.
const MRAP_NAME: &str = "parsing-mrap";
const MRAP_BUCKET: &str = "reports";

/// The longest name the modelled `MultiRegionAccessPointName` admits (`len 0..50`,
/// pattern `^[a-z0-9][-a-z0-9]{1,48}[a-z0-9]$`), so 50 characters.
const LONGEST_MRAP_NAME: &str = "mrapnamemrapnamemrapnamemrapnamemrapnamemrapname50";

/// The maximum the modelled `AsyncRequestTokenARN` admits (`len 1..1024`, pattern
/// `^arn:.+$`).
const LONGEST_MODELLED_TOKEN_LEN: usize = 1024;

/// The modelled maximum of `AccessGrantsLocationId` and `AccessGrantId`, which are
/// both `len 1..64` with pattern `^[a-zA-Z0-9\-]+$`
/// (`smithy_query(query="shape", shape="AccessGrantsLocationId,AccessGrantId")`).
const LONGEST_MODELLED_GRANTS_ID_LEN: usize = 64;

/// The resources every row below is run against: the account's Access Grants
/// instance with one registered location and one grant on it, and one
/// Multi-Region Access Point. Answers the ids and the token the service assigned
/// them, which are the control rows — every identifier this service really handed
/// out is one its own paths can carry.
struct Addressed {
    emulator: Emulator,
    location_id: String,
    grant_id: String,
    request_token: String,
}

async fn addressed() -> Addressed {
    let emulator = Emulator::start();
    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: expected the Access Grants instance to be created"
    );
    let location = create_location(&emulator, ACCOUNT, REGION, LOCATION_SCOPE).await;
    let location_id = location
        .text("AccessGrantsLocationId")
        .unwrap_or_else(|| panic!("setup: the registration answers its id, got {}", location.body));
    let grant = create_grant(
        &emulator,
        ACCOUNT,
        REGION,
        &location_id,
        Some(GRANT_SUB_PREFIX),
        PERMISSION_READ,
    )
    .await;
    let grant_id = grant
        .text("AccessGrantId")
        .unwrap_or_else(|| panic!("setup: the create answers the grant id, got {}", grant.body));
    let submitted = create_mrap(
        &emulator,
        &CreateCase::new("the access point the rows address", MRAP_NAME, "t-parse", &[MRAP_BUCKET]),
    )
    .await;
    let request_token = submitted.text("RequestTokenARN").unwrap_or_else(|| {
        panic!(
            "setup: the create answers its request token, got {}",
            submitted.body
        )
    });
    Addressed {
        emulator,
        location_id,
        grant_id,
        request_token,
    }
}

/// Send one request for this account, in this Region, exactly as a client
/// addresses it.
async fn send(emulator: &Emulator, call: &Call) -> Reply {
    call_in_region(
        &emulator.router,
        REGION,
        call.method,
        &call.path,
        ACCOUNT,
        &call.body,
    )
    .await
}

/// The role an update moves a location to: the shape the modelled `IAMRoleArn`
/// pattern (`^arn:[^:]+:iam::\d{12}:role/`) states.
const UPDATE_ROLE: &str = "arn:aws:iam::123456789012:role/parsing";

/// The request document `UpdateAccessGrantsLocation` carries, so the one route of
/// these spaces that takes a body is driven with a document the model admits —
/// which is what makes its refusal about the path rather than about the document.
fn update_body() -> String {
    format!(
        "<UpdateAccessGrantsLocationRequest \
         xmlns=\"http://awss3control.amazonaws.com/doc/2018-08-20/\">\
         <IAMRoleArn>{UPDATE_ROLE}</IAMRoleArn></UpdateAccessGrantsLocationRequest>"
    )
}

/// One request: the method, the path and the body a route takes.
struct Call {
    operation: &'static str,
    method: &'static str,
    path: String,
    body: String,
}

/// Every route that addresses an S3 Access Grants LOCATION by id, for one id.
fn location_calls(location_id: &str) -> Vec<Call> {
    let path = format!("/v20180820/accessgrantsinstance/location/{location_id}");
    vec![
        Call {
            operation: "GetAccessGrantsLocation",
            method: "GET",
            path: path.clone(),
            body: String::new(),
        },
        Call {
            operation: "UpdateAccessGrantsLocation",
            method: "PUT",
            path: path.clone(),
            body: update_body(),
        },
        Call {
            operation: "DeleteAccessGrantsLocation",
            method: "DELETE",
            path,
            body: String::new(),
        },
    ]
}

/// Every route that addresses an access GRANT by id, for one id.
fn grant_calls(grant_id: &str) -> Vec<Call> {
    let path = format!("/v20180820/accessgrantsinstance/grant/{grant_id}");
    vec![
        Call {
            operation: "GetAccessGrant",
            method: "GET",
            path: path.clone(),
            body: String::new(),
        },
        Call {
            operation: "DeleteAccessGrant",
            method: "DELETE",
            path,
            body: String::new(),
        },
    ]
}

/// Every route that addresses a Multi-Region Access Point BY NAME, for one name:
/// the access point itself and the two sub-resources whose route binds the name.
fn multi_region_access_point_calls(name: &str) -> Vec<Call> {
    let path = format!("/v20180820/mrap/instances/{name}");
    vec![
        Call {
            operation: "GetMultiRegionAccessPoint",
            method: "GET",
            path: path.clone(),
            body: String::new(),
        },
        Call {
            operation: "GetMultiRegionAccessPointPolicy",
            method: "GET",
            path: format!("{path}/policy"),
            body: String::new(),
        },
        Call {
            operation: "GetMultiRegionAccessPointPolicyStatus",
            method: "GET",
            path: format!("{path}/policystatus"),
            body: String::new(),
        },
    ]
}

/// The one route that polls an asynchronous request by its token.
fn async_request_calls(token: &str) -> Vec<Call> {
    vec![Call {
        operation: "DescribeMultiRegionAccessPointOperation",
        method: "GET",
        path: format!("/v20180820/async-requests/mrap/{token}"),
        body: String::new(),
    }]
}

/// The resource-relative path a refusal names the target it could not parse in:
/// the request path without this service's API version segment.
fn addressed_resource(path: &str) -> String {
    path.strip_prefix("/v20180820/").unwrap_or(path).to_string()
}

/// Assert `reply` is the refusal of a request target this service could not
/// parse: the status and code a client branches on, the fixed sentence with
/// nothing of the request interpolated into it, the `<URI>` member naming
/// `addressed` — the resource path the request addressed, with the identifier as
/// the codec reads it — and the pair that names the response.
fn assert_unparsable(case: &str, call: &Call, reply: &Reply, addressed: &str) {
    assert_eq!(
        (reply.status, reply.code(), reply.text("Message")),
        (
            UNPARSABLE_STATUS,
            UNPARSABLE_CODE.to_string(),
            Some(UNPARSABLE_MESSAGE.to_string())
        ),
        "case {case:?}: expected {} on {:?} to answer the unparsable-target refusal, got {} with \
         body {}",
        call.operation,
        call.path,
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.text("URI").as_deref(),
        Some(addressed),
        "case {case:?}: expected {} to name the resource path it could not parse, got body {}",
        call.operation,
        reply.body
    );
    assert_names_the_request(case, call.operation, reply);
}

#[tokio::test]
async fn a_path_identifier_in_no_assigned_form_is_refused_as_an_unparsable_target() {
    let fixture = addressed().await;
    let overlong_grants_id = "f".repeat(LONGEST_MODELLED_GRANTS_ID_LEN + 1);
    let longest_grants_id = "f".repeat(LONGEST_MODELLED_GRANTS_ID_LEN);

    // Each row is a label in no form the service assigns for the resource its
    // path addresses, differing from the others in length (past the modelled
    // maximum, at it, and well inside it), in the characters it carries, and in
    // how it departs from the assigned form.
    let mut cases: Vec<(String, Call)> = Vec::new();
    for (case, location_id) in [
        (
            "a location id one character past the modelled maximum",
            overlong_grants_id.clone(),
        ),
        (
            "a location id at the modelled maximum",
            longest_grants_id.clone(),
        ),
        (
            "a location id of the modelled pattern in no assigned form",
            "abc-123".to_string(),
        ),
        (
            "a location id carrying a character outside the modelled pattern",
            "loc_1".to_string(),
        ),
        (
            "the assigned form with its hyphens dropped",
            UNASSIGNED_LOCATION_ID.replace('-', ""),
        ),
        (
            "the assigned form written in upper-case hex",
            "AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE".to_string(),
        ),
        (
            "the assigned form one character longer",
            format!("{UNASSIGNED_LOCATION_ID}0"),
        ),
    ] {
        for call in location_calls(&location_id) {
            cases.push((case.to_string(), call));
        }
    }
    for (case, grant_id) in [
        (
            "a grant id of the modelled pattern in no assigned form",
            "abc-123".to_string(),
        ),
        (
            "a grant id carrying a character outside the modelled pattern",
            "grant_1".to_string(),
        ),
        (
            "a grant id one character past the modelled maximum",
            overlong_grants_id,
        ),
        ("a grant id at the modelled maximum", longest_grants_id),
        (
            // `default` is the id the documentation NAMES for the default
            // location; no grant carries it, so as a grant id it is no assigned
            // form at all.
            "the default location id addressed as a grant",
            ACCESS_GRANTS_LOCATION_DEFAULT_ID.to_string(),
        ),
    ] {
        for call in grant_calls(&grant_id) {
            cases.push((case.to_string(), call));
        }
    }
    for (case, name) in [
        (
            "an access point name one character past the modelled maximum",
            format!("{LONGEST_MRAP_NAME}x"),
        ),
        (
            "an access point name far past the modelled maximum",
            "m".repeat(200),
        ),
    ] {
        for call in multi_region_access_point_calls(&name) {
            cases.push((case.to_string(), call));
        }
    }
    for (case, token) in [
        (
            "a request token at the modelled maximum length",
            format!("arn:{}", "a".repeat(LONGEST_MODELLED_TOKEN_LEN - "arn:".len())),
        ),
        (
            "a request token one character past the longest this service mints",
            format!(
                "arn:aws:s3:{}",
                "a".repeat(ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN + 1 - "arn:aws:s3:".len())
            ),
        ),
    ] {
        for call in async_request_calls(&token) {
            cases.push((case.to_string(), call));
        }
    }

    for (case, call) in &cases {
        let reply = send(&fixture.emulator, call).await;
        assert_unparsable(case, call, &reply, &addressed_resource(&call.path));
    }
    // A label of no assigned form is read ahead of every store, so none of the
    // refusals above read, changed or released anything: the location, the grant
    // and the access point are all still exactly there.
    for call in location_calls(&fixture.location_id)
        .into_iter()
        .chain(grant_calls(&fixture.grant_id))
        .chain(multi_region_access_point_calls(MRAP_NAME))
        .chain(async_request_calls(&fixture.request_token))
        .filter(|call| call.method == "GET")
    {
        let reply = send(&fixture.emulator, &call).await;
        assert_eq!(
            reply.status, 200,
            "expected {} to still answer the resource the refusals never touched, got {} with \
             body {}",
            call.operation, reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn an_identifier_the_path_can_carry_is_resolved_against_the_store() {
    let fixture = addressed().await;

    // Each row is a label the path CAN carry — the form the service assigns, or
    // the id the documentation names — naming a resource the store does not
    // hold, with the missing-resource refusal of that resource's own class.
    let mut cases: Vec<(&str, Call, u16, &str)> = Vec::new();
    for call in location_calls(UNASSIGNED_LOCATION_ID) {
        cases.push((
            "an assigned form no registration handed out",
            call,
            404,
            "NoSuchAccessGrantsLocationError",
        ));
    }
    for call in location_calls(ACCESS_GRANTS_LOCATION_DEFAULT_ID) {
        cases.push((
            "the documented default id with no default location registered",
            call,
            404,
            "NoSuchAccessGrantsLocationError",
        ));
    }
    for call in grant_calls(UNASSIGNED_GRANT_ID) {
        cases.push((
            "an assigned form no create handed out",
            call,
            404,
            "NoSuchAccessGrantError",
        ));
    }
    for call in multi_region_access_point_calls(LONGEST_MRAP_NAME) {
        cases.push((
            "a name at the modelled maximum that names no access point",
            call,
            404,
            "NoSuchMultiRegionAccessPoint",
        ));
    }
    for call in async_request_calls("not-an-arn") {
        cases.push((
            // A token is opaque to its holder, so one the path can carry is
            // RESOLVED whatever its text: unknown is unknown.
            "a token that is no ARN at all",
            call,
            404,
            "NoSuchAsyncRequest",
        ));
    }
    for call in async_request_calls(&"a".repeat(ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN)) {
        cases.push((
            "a token at the longest length this service mints",
            call,
            404,
            "NoSuchAsyncRequest",
        ));
    }

    for (case, call, status, code) in &cases {
        let reply = send(&fixture.emulator, call).await;
        assert_eq!(
            (reply.status, reply.code()),
            (*status, (*code).to_string()),
            "case {case:?}: expected {} on {:?} to resolve the identifier and answer {code}, got \
             {} with body {}",
            call.operation,
            call.path,
            reply.status,
            reply.body
        );
        assert!(
            reply.text("URI").is_none(),
            "case {case:?}: expected {} to name no unparsable target, got body {}",
            call.operation,
            reply.body
        );
    }

    // The control rows: every identifier this service itself assigned is one its
    // own paths carry, and each reaches the resource it names.
    for (case, call) in [
        ("the registered location", location_calls(&fixture.location_id)),
        ("the created grant", grant_calls(&fixture.grant_id)),
        (
            "the created access point",
            multi_region_access_point_calls(MRAP_NAME),
        ),
        (
            "the token the create answered",
            async_request_calls(&fixture.request_token),
        ),
    ] {
        for call in call.into_iter().filter(|call| call.method == "GET") {
            let reply = send(&fixture.emulator, &call).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected {} to answer the resource it addresses, got {} with \
                 body {}",
                call.operation, reply.status, reply.body
            );
        }
    }
}

#[tokio::test]
async fn an_escaped_identifier_is_read_and_named_as_the_codec_reads_it() {
    let fixture = addressed().await;

    // The escapes are the WIRE's, not part of the identifier: a client that
    // percent-encodes a label addresses the same resource, so the form is read
    // off the decoded identifier and the refusal names the path with the
    // identifier as the codec reads it — never the escapes the request happened
    // to carry.
    //
    // (case, the label as the path carries it, the identifier it decodes to)
    let token = format!("arn:{}", "a".repeat(LONGEST_MODELLED_TOKEN_LEN - "arn:".len()));
    let escaped_token = token.replacen(':', "%3A", 1);
    for (case, call, addressed) in [
        (
            "an escaped separator inside a location id",
            location_calls("abc%2D123").remove(0),
            "accessgrantsinstance/location/abc-123".to_string(),
        ),
        (
            "an escaped separator inside a grant id",
            grant_calls("abc%2D123").remove(0),
            "accessgrantsinstance/grant/abc-123".to_string(),
        ),
        (
            "an escaped scheme separator inside a request token",
            async_request_calls(&escaped_token).remove(0),
            format!("async-requests/mrap/{token}"),
        ),
    ] {
        let reply = send(&fixture.emulator, &call).await;
        assert_unparsable(case, &call, &reply, &addressed);
    }

    // And the same reading admits an identifier whose ESCAPED form the service
    // would not recognise: the documented default location id, with one
    // character written as its escape, addresses that location and is resolved
    // against the store like any other.
    let escaped_default = format!(
        "%{:02X}{}",
        ACCESS_GRANTS_LOCATION_DEFAULT_ID.as_bytes()[0],
        &ACCESS_GRANTS_LOCATION_DEFAULT_ID[1..]
    );
    let call = location_calls(&escaped_default).remove(0);
    let reply = send(&fixture.emulator, &call).await;
    assert_eq!(
        (reply.status, reply.code()),
        (404, "NoSuchAccessGrantsLocationError".to_string()),
        "expected the escaped default location id to be resolved against the store, got {} with \
         body {}",
        reply.status,
        reply.body
    );
}
