// SPDX-License-Identifier: CC0-1.0

//! How the access point SCOPE surface reads what a request ADDRESSES, driven end
//! to end over HTTP.
//!
//! The rule under test: the three scope operations are bound on one route,
//! `/v20180820/accesspoint/{Name}/scope`
//! (`smithy_query(query="operation",
//! operation="PutAccessPointScope,GetAccessPointScope,DeleteAccessPointScope")`),
//! and they address an access point of a DIRECTORY bucket — "creates or replaces
//! the access point scope for a directory bucket" (`PutAccessPointScope`), and
//! "scope is only supported for access points attached to directory buckets"
//! (`CreateAccessPointRequest$Scope`). Such an access point carries no alias host
//! of its own and is named in the directory-bucket form, "a base name that you
//! provide and suffix that includes the `ZoneID` … followed by `--xa-s3`"
//! (`CreateAccessPointRequest$Name`), so on this surface:
//!
//! * the NAME in the path is RESOLVED against this service's state rather than
//!   held to a shape — a name no access point of the account carries is reported
//!   absent, whatever its text and whatever the modelled bounds of the member it
//!   arrives in (`AccessPointName`, len 3..255) make of it, because no access
//!   point can have been created under such a name;
//! * the ACCOUNT the request names is read against the shape the model states
//!   for it (`AccountId`, `@pattern ^\d{12}$`) BEFORE the request is authorized,
//!   so a value of another shape — which names no account at all — is a request
//!   this service could not read rather than a request for another account's
//!   control plane, and the account it reports back is the one this service
//!   resolved for the caller.
//!
//! The rows differ along what those rules generalise over: the length and the
//! form of the name (the published directory-bucket form, a base name past the
//! general purpose name length, the modelled maximum and one past it), which of
//! the three scope operations is called, whether the access point exists, and how
//! the account id is misshapen (too many digits, too few, not digits at all).
//!
//! The harness is the directory-bucket suite's
//! ([`crate::object_store::ObjectStore`]): both services on one engine, every
//! directory bucket created through Amazon S3's own `CreateBucket` over the wire.

use crate::access_point_lifecycle::{call_at_authority, Reply, ACCOUNT, REGION, XMLNS};
use crate::directory_bucket_access_point_scope::{
    create_directory_bucket, directory_bucket_name, ZONE,
};
use crate::object_store::ObjectStore;

/// The bounds the MODEL states for the member an access point name arrives in
/// (`smithy_query(query="shape", shape="AccessPointName")`: len 3..255), which
/// this surface does NOT hold a request to — the rows below address names at the
/// maximum and past it alike.
const MODELLED_NAME_CHARS_MAX: usize = 255;

/// The answer this surface gives for an access point that is not there.
const NO_SUCH_ACCESS_POINT: (u16, &str) = (404, "NoSuchAccessPoint");
const NO_SUCH_ACCESS_POINT_MESSAGE: &str = "The specified accesspoint does not exist";

/// The answer this service gives a request it could not read.
const INVALID_REQUEST: (u16, &str) = (400, "InvalidRequest");
const INVALID_REQUEST_MESSAGE: &str = "Request invalid";

/// One call to the scope surface at the S3 Express control endpoint, addressed
/// in `account_id`.
async fn scope_call(
    store: &ObjectStore,
    method: &str,
    uri: &str,
    account_id: &str,
    body: &str,
) -> Reply {
    call_at_authority(
        &store.router,
        REGION,
        &format!("{account_id}.s3express-control.{REGION}.amazonaws.com"),
        false,
        method,
        uri,
        Some(account_id),
        body,
    )
    .await
}

/// The body of a `PutAccessPointScope` request restricting access to one prefix.
fn put_scope_body() -> String {
    format!(
        "<PutAccessPointScopeRequest xmlns=\"{XMLNS}\"><Scope><Prefixes>\
         <Prefix>reports/</Prefix></Prefixes></Scope></PutAccessPointScopeRequest>"
    )
}

/// The three operations the scope route binds, as `(operation, method, body)`.
fn scope_operations() -> [(&'static str, &'static str, String); 3] {
    [
        ("PutAccessPointScope", "PUT", put_scope_body()),
        ("GetAccessPointScope", "GET", String::new()),
        ("DeleteAccessPointScope", "DELETE", String::new()),
    ]
}

#[tokio::test]
async fn a_name_no_access_point_carries_is_reported_absent_whatever_its_text() {
    let store = ObjectStore::start();

    // (case, the name the request addresses). Every row is a name no access
    // point of the account carries, so each answer is the resolution's, and the
    // rows differ along the length and the form of the name: the published
    // directory-bucket form, a base name past the length a general purpose
    // access point's name may have, and the modelled maximum on both sides.
    let rows: [(&str, String); 7] = [
        (
            "the published directory-bucket form",
            format!("absent--{ZONE}--xa-s3"),
        ),
        (
            "a base name past the general purpose name length",
            format!("{}--{ZONE}--xa-s3", "r".repeat(60)),
        ),
        (
            "one inside the modelled maximum",
            "a".repeat(MODELLED_NAME_CHARS_MAX - 1),
        ),
        ("at the modelled maximum", "a".repeat(MODELLED_NAME_CHARS_MAX)),
        (
            "one past the modelled maximum",
            "a".repeat(MODELLED_NAME_CHARS_MAX + 1),
        ),
        (
            "far past the modelled maximum",
            "a".repeat(MODELLED_NAME_CHARS_MAX * 3),
        ),
        ("a name under the modelled minimum", "ab".to_string()),
    ];

    for (case, name) in rows {
        for (operation, method, body) in scope_operations() {
            let uri = format!("/v20180820/accesspoint/{name}/scope");
            let answered = scope_call(&store, method, &uri, ACCOUNT, &body).await;
            assert_eq!(
                (answered.status, answered.code().as_str()),
                NO_SUCH_ACCESS_POINT,
                "case {case:?} {operation}: expected the access point to be reported absent, \
                 got {} with body {}",
                answered.status,
                answered.body
            );
            assert_eq!(
                answered.text("Message").as_deref(),
                Some(NO_SUCH_ACCESS_POINT_MESSAGE),
                "case {case:?} {operation}: expected the fixed message, got body {}",
                answered.body
            );
            assert_eq!(
                answered.text("AccountId").as_deref(),
                Some(ACCOUNT),
                "case {case:?} {operation}: expected the account the request addressed, got \
                 body {}",
                answered.body
            );
            assert_eq!(
                answered.text("AccessPointName").as_deref(),
                Some(name.as_str()),
                "case {case:?} {operation}: expected the name the request addressed, got body \
                 {}",
                answered.body
            );
        }
    }

    // And the same surface still serves the access point that IS there, so the
    // rows above are about resolution and not about the route being unreachable.
    let bucket = directory_bucket_name("served", ZONE);
    let name = format!("served--{ZONE}--xa-s3");
    create_directory_bucket(&store, "a name that resolves", &bucket, ZONE).await;
    let created = scope_call(
        &store,
        "PUT",
        &format!("/v20180820/accesspoint/{name}"),
        ACCOUNT,
        &format!("<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>{bucket}</Bucket></CreateAccessPointRequest>"),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "expected the access point to be created, got {} with body {}",
        created.status, created.body
    );
    let reported = scope_call(
        &store,
        "GET",
        &format!("/v20180820/accesspoint/{name}/scope"),
        ACCOUNT,
        "",
    )
    .await;
    assert_eq!(
        reported.status, 200,
        "expected the scope of the created access point to be reported, got {} with body {}",
        reported.status, reported.body
    );
}

#[tokio::test]
async fn an_account_written_in_another_shape_is_read_before_the_request_is_authorized() {
    let store = ObjectStore::start();
    let bucket = directory_bucket_name("shaped", ZONE);
    let name = format!("shaped--{ZONE}--xa-s3");
    create_directory_bucket(&store, "the account shape", &bucket, ZONE).await;
    let created = scope_call(
        &store,
        "PUT",
        &format!("/v20180820/accesspoint/{name}"),
        ACCOUNT,
        &format!("<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>{bucket}</Bucket></CreateAccessPointRequest>"),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "expected the access point to be created, got {} with body {}",
        created.status, created.body
    );
    let scope_uri = format!("/v20180820/accesspoint/{name}/scope");

    // (case, the account the request is addressed in). Each is a value the
    // modelled `^\d{12}$` does not admit, differing in how: digits past the
    // count, digits short of it, no digits at all, and a value carrying a
    // separator among them.
    let misshapen: [(&str, String); 5] = [
        ("one digit past the modelled count", format!("{ACCOUNT}3")),
        ("two digits past the modelled count", format!("{ACCOUNT}34")),
        ("one digit short of the modelled count", ACCOUNT[1..].to_string()),
        ("no digits at all", "notanaccountid".to_string()),
        ("digits with a separator among them", "1234-5678-9012".to_string()),
    ];

    for (case, account) in misshapen {
        for (operation, method, body) in scope_operations() {
            let answered = scope_call(&store, method, &scope_uri, &account, &body).await;
            assert_eq!(
                (answered.status, answered.code().as_str()),
                INVALID_REQUEST,
                "case {case:?} {operation}: expected a misshapen account to be answered as a \
                 request that could not be read, got {} with body {}",
                answered.status,
                answered.body
            );
            assert_eq!(
                answered.text("Message").as_deref(),
                Some(INVALID_REQUEST_MESSAGE),
                "case {case:?} {operation}: expected the fixed message, got body {}",
                answered.body
            );
            // The member names the account this service resolved for the
            // caller — the account the request would have had to name — never
            // the value the request carried.
            assert_eq!(
                answered.text("AccountId").as_deref(),
                Some(ACCOUNT),
                "case {case:?} {operation}: expected the caller's own account to be named, got \
                 body {}",
                answered.body
            );
        }
    }

    // A WELL-SHAPED account that is not the caller's is a different answer: the
    // shape is read first, so what remains is an authorization failure.
    let foreign = "210987654321";
    let refused = scope_call(&store, "GET", &scope_uri, foreign, "").await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (403, "AccessDenied"),
        "case \"another account, well shaped\": expected an authorization failure, got {} with \
         body {}",
        refused.status,
        refused.body
    );
    assert_eq!(
        refused.text("AccountId").as_deref(),
        Some(foreign),
        "case \"another account, well shaped\": expected the account the request asked for, got \
         body {}",
        refused.body
    );

    // And the caller's own account still reaches the handler: the stage refuses
    // a shape, not every request.
    let served = scope_call(&store, "GET", &scope_uri, ACCOUNT, "").await;
    assert_eq!(
        served.status, 200,
        "case \"the caller's own account\": expected the scope to be reported, got {} with body \
         {}",
        served.status, served.body
    );
}
