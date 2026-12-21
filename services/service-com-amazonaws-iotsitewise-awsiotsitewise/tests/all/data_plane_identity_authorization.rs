// SPDX-License-Identifier: CC0-1.0

//! WHO may read and write one IoT SiteWise data stream, driven end to end over the
//! same `MultiServiceRouter` the emulator boots with, so what is asserted is what a
//! client holding those credentials sees.
//!
//! THE RULE UNDER TEST: every data-plane read and write of this service is authorized
//! against the IAM identity-based policies in force on the principal its credentials
//! name, for the action `iotsitewise:<OperationName>` on the resource the call
//! ADDRESSES — the asset's ARN when it names an `(assetId, propertyId)` pair, and the
//! data stream's `time-series/<TimeSeriesId>` ARN when it names a `propertyAlias` —
//! before anything is served or stored. A call no readable `Allow` covers falls to
//! IAM's default deny: the single-stream reads answer HTTP 403 `AccessDeniedException`
//! and serve nothing, and the batches refuse the entry IN the response with the
//! `AccessDeniedException` entry code while the sibling entries an `Allow` DOES cover
//! are served and stored in the same request. The refusal names the asset by its ARN and
//! a stream addressed by alias by that ALIAS, which is the only name the caller holds for
//! it.
//!
//! The role, its inline policy and the assumed-role session live in the IAM and STS
//! stores of the SAME shared engine — the stores those services' own handlers write —
//! so the document under test is the one `iam:PutRolePolicy` stores and the principal a
//! refusal blames is the one `sts:GetCallerIdentity` answers for the key the request
//! signed with.
//!
//! The tables span what the rule generalises over: the operation (each of the four
//! single-stream reads and each of the four batch operations, the ingest among them),
//! the addressing form (the id pair and the alias, which address two different resource
//! types), and the policy in force (an `Allow` scoped to the one asset the caller may
//! reach, and one scoped to the one data stream it may reach).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use super::asset_lifecycle::{call, create_asset, create_model, property_id, REGION};
use super::support::now_seconds;

/// This service's IAM action prefix: its `arnNamespace`, which is also the name every
/// request to it is signed under (`smithy_query(query="service_info")`).
const ACTION_PREFIX: &str = "iotsitewise";

/// The error shape an authorization refusal carries, and the status the model gives it
/// (`smithy_query(query="shape", shape="AccessDeniedException")`: httpError 403). The
/// same name is a value of every data-plane batch's own per-entry error code enum.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The access key id the gated calls sign with, the role it is a session of, and the
/// session's own name.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESITEWISE1";
const ROLE: &str = "sitewise-ingestor";
const SESSION: &str = "ingest-session";

/// The name of the inline policy the role carries.
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The property every asset of these suites carries.
const PROPERTY: &str = "Temperature";

/// The alias of the data stream no asset property owns that the alias rows address.
const STREAM_ALIAS: &str = "/company/windfarm/3/turbine/7/temperature";

/// The `type` of interpolation the interpolated read asks for. Source:
/// `smithy_query(query="shape", shape="InterpolationType")`.
const LINEAR: &str = "LINEAR_INTERPOLATION";

/// This service beside the IAM and STS services over ONE shared engine, so the policy
/// and the session a case seeds are the ones those services hold.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Pin authentication off so the suite is independent of the process-wide switch.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iotsitewise_awsiotsitewise::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Dispatch one request signed with `access_key_id` and return `(status, parsed body)`.
///
/// The crate's shared `call` signs with the account's own published credential, which
/// holds no IAM policy and which this gate therefore does not bound; a gated row has to
/// present the SESSION's key instead, which is what the credential scope below carries.
async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| Bytes::from(serde_json::to_vec(&value).expect("a serializable body")))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/iotsitewise/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .body(payload)
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(bytes.as_ref()).into_owned())
        })
    };
    (status, parsed)
}

/// The ARN the account holds the role under — the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id())
}

/// The principal ARN the seeded session speaks for — what its refusals must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::engine::emulator_account_id()
    )
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLESITEWISEROLE".to_string(),
            arn: role_arn.clone(),
            create_date: DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: ::engine::emulator_account_id().to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Put `document` in force on the role, replacing whatever it carried, as
/// `iam:PutRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: &Value) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.role_inline_policies.insert(
        iam::name_key(ROLE),
        BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: document.to_string(),
            },
        )]),
    );
}

/// A policy allowing every action of this service on `resource` ALONE — the
/// least-privilege shape a scoped ingestion or reader role carries.
fn allow_on(resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": format!("{ACTION_PREFIX}:*"),
            "Resource": resource,
        }],
    })
}

/// The sentence IAM refuses an unauthorized request with: who was refused, which
/// action, on which resource, and which of its rules refused it.
///
/// Spelled out here as an INDEPENDENT oracle rather than read from the shared builder
/// the handlers word their refusals with, so one wording bug cannot agree with itself.
fn not_authorized(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The `message` an error body carries.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// The wire error code of an error body (`__type`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// An epoch second as the ISO-8601 `date-time` an `@httpQuery`-bound timestamp travels
/// as.
fn iso(seconds: i64) -> String {
    DateTime::from_secs(seconds)
        .fmt(Format::DateTime)
        .expect("a formattable instant")
}

/// One asset of its own model carrying a single DOUBLE measurement property; answers
/// `(assetId, assetArn, propertyId)`.
async fn asset(router: &MultiServiceRouter, name: &str) -> (String, String, String) {
    let model_id = create_model(
        router,
        &format!("{name}Model"),
        json!([{
            "name": PROPERTY,
            "dataType": "DOUBLE",
            "unit": "Celsius",
            "type": {"measurement": {}},
        }]),
    )
    .await;
    let asset_id = create_asset(router, name, &model_id).await;
    let (status, described) = call(router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset {name}: got {status} {described}");
    let arn = described["assetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("DescribeAsset {name}: no assetArn in {described}"))
        .to_string();
    let property = property_id(&described["assetProperties"], PROPERTY);
    (asset_id, arn, property)
}

/// Ingest one reading through the account's own credential, which this gate does not
/// bound, so a gated READ has a stored value to be refused or served.
async fn seed(router: &MultiServiceRouter, asset_id: &str, property: &str, seconds: i64) {
    let (status, body) = call(
        router,
        "POST",
        "/properties",
        Some(json!({"entries": [{
            "entryId": "seed",
            "assetId": asset_id,
            "propertyId": property,
            "propertyValues": [{
                "value": {"doubleValue": 87.5},
                "timestamp": {"timeInSeconds": seconds},
            }],
        }]})),
    )
    .await;
    assert_eq!(status, 200, "seeding {asset_id}: got {status} {body}");
    assert_eq!(
        body["errorEntries"].as_array().map(Vec::len),
        Some(0),
        "seeding {asset_id}: expected every entry stored, got {body}"
    );
}

/// Every `timeInSeconds` the stream `(asset_id, property)` holds, read through the
/// account's own credential so the check sees the store rather than the gate.
async fn stored_seconds(
    router: &MultiServiceRouter,
    asset_id: &str,
    property: &str,
) -> Vec<i64> {
    let (status, body) = call(
        router,
        "GET",
        &format!("/properties/history?assetId={asset_id}&propertyId={property}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "GetAssetPropertyValueHistory {asset_id}: got {status} {body}"
    );
    body["assetPropertyValueHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|sample| sample["timestamp"]["timeInSeconds"].as_i64())
        .collect()
}

/// Every `timeInSeconds` the data stream `alias` holds, read the same way.
async fn stored_alias_seconds(router: &MultiServiceRouter, alias: &str) -> Vec<i64> {
    let (status, body) = call(
        router,
        "GET",
        &format!("/properties/history?propertyAlias={alias}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "GetAssetPropertyValueHistory {alias}: got {status} {body}"
    );
    body["assetPropertyValueHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|sample| sample["timestamp"]["timeInSeconds"].as_i64())
        .collect()
}

/// One single-stream read under the gate: the case it stands for, the operation it
/// names and the query that addresses one property of an asset by its id pair.
///
/// The query is a closure because every row addresses TWO assets in turn — the one the
/// role's policy covers and the one it withholds — so the row holds how to build the
/// request rather than the request itself.
type SingleRead = (
    &'static str,
    &'static str,
    Box<dyn Fn(&str, &str) -> String>,
);

#[tokio::test]
async fn a_single_stream_read_outside_the_roles_policy_is_refused_and_serves_nothing() {
    let (router, engine) = emulator();
    given_session(&engine);

    let (granted_id, granted_arn, granted_property) = asset(&router, "Granted").await;
    let (withheld_id, withheld_arn, withheld_property) = asset(&router, "Withheld").await;
    let seeded = now_seconds() - 600;
    seed(&router, &granted_id, &granted_property, seeded).await;
    seed(&router, &withheld_id, &withheld_property, seeded).await;

    // The role may reach the granted asset and nothing else: the least-privilege shape
    // a per-site or per-tenant reader role carries.
    given_role_policy(&engine, &allow_on(&granted_arn));

    let window = (iso(seeded - 60), iso(seeded + 60));
    // One row per single-stream read of the data endpoint, each with a request the
    // modelled constraints admit, so a refused row is refused by the gate rather than
    // by the request layer and an allowed row reaches the operation's own answer.
    // (case, operation, the query naming one property of an asset)
    let reads: Vec<SingleRead> = vec![
        (
            "the latest value",
            "GetAssetPropertyValue",
            Box::new(|asset_id: &str, property: &str| {
                format!("/properties/latest?assetId={asset_id}&propertyId={property}")
            }),
        ),
        (
            "the value history",
            "GetAssetPropertyValueHistory",
            Box::new(|asset_id: &str, property: &str| {
                format!("/properties/history?assetId={asset_id}&propertyId={property}")
            }),
        ),
        ("the aggregates", "GetAssetPropertyAggregates", {
            let (start, end) = window.clone();
            Box::new(move |asset_id: &str, property: &str| {
                format!(
                    "/properties/aggregates?assetId={asset_id}&propertyId={property}\
                     &aggregateTypes=COUNT&resolution=1m&startDate={start}&endDate={end}"
                )
            })
        }),
        (
            "the interpolated values",
            "GetInterpolatedAssetPropertyValues",
            Box::new(move |asset_id: &str, property: &str| {
                format!(
                    "/properties/interpolated?assetId={asset_id}&propertyId={property}\
                     &startTimeInSeconds={}&endTimeInSeconds={}&intervalInSeconds=60\
                     &quality=GOOD&type={LINEAR}",
                    seeded - 60,
                    seeded + 60
                )
            }),
        ),
    ];

    for (case, operation, uri) in reads {
        let action = format!("{ACTION_PREFIX}:{operation}");

        let (status, body) = call_as(
            &router,
            SESSION_KEY_ID,
            "GET",
            &uri(&withheld_id, &withheld_property),
            None,
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?} on the withheld asset: expected HTTP {ACCESS_DENIED_STATUS} \
             {ACCESS_DENIED}, got {status} {body}"
        );
        assert_eq!(
            message(&body),
            not_authorized(&session_arn(), &action, &withheld_arn),
            "case {case:?} on the withheld asset: expected IAM's wording, got {:?}",
            message(&body)
        );

        let (status, body) = call_as(
            &router,
            SESSION_KEY_ID,
            "GET",
            &uri(&granted_id, &granted_property),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} on the granted asset: expected the operation's own answer, got \
             {status} {body}"
        );
    }
}

/// One batch operation under the gate: its name, the route it is addressed by, the two
/// entries that ride in ONE request, and whether its error entries nest the per-entry
/// errors (the ingest reports a LIST of errors per entry, the reads one error each).
struct BatchCase {
    case: &'static str,
    operation: &'static str,
    uri: &'static str,
    nested_errors: bool,
    body: Value,
}

/// The `errorEntries` element keyed `entry_id`, or `None`.
fn error_entry<'a>(body: &'a Value, entry_id: &str) -> Option<&'a Value> {
    body["errorEntries"]
        .as_array()?
        .iter()
        .find(|entry| entry["entryId"] == entry_id)
}

#[tokio::test]
async fn each_batch_entry_is_authorized_on_its_own_resource() {
    let (router, engine) = emulator();
    given_session(&engine);

    let (granted_id, granted_arn, granted_property) = asset(&router, "Granted").await;
    let (withheld_id, withheld_arn, withheld_property) = asset(&router, "Withheld").await;
    let seeded = now_seconds() - 600;
    seed(&router, &granted_id, &granted_property, seeded).await;
    seed(&router, &withheld_id, &withheld_property, seeded).await;
    given_role_policy(&engine, &allow_on(&granted_arn));

    // The instant the ingest row writes, distinct from the seeded one so the store
    // itself says which entry landed.
    let written = now_seconds() - 300;
    let allowed_entry = json!({
        "entryId": "allowed",
        "assetId": granted_id,
        "propertyId": granted_property,
    });
    let refused_entry = json!({
        "entryId": "refused",
        "assetId": withheld_id,
        "propertyId": withheld_property,
    });
    let with = |entry: &Value, extra: Value| {
        let mut entry = entry.clone();
        for (name, value) in extra.as_object().expect("an object of members") {
            entry[name.as_str()] = value.clone();
        }
        entry
    };
    let reading = json!({
        "propertyValues": [{
            "value": {"doubleValue": 12.5},
            "timestamp": {"timeInSeconds": written},
        }],
    });
    let history_window = json!({"startDate": seeded - 60, "endDate": seeded + 60});
    let aggregate_window = json!({
        "aggregateTypes": ["COUNT"],
        "resolution": "1m",
        "startDate": seeded - 60,
        "endDate": seeded + 60,
    });

    let cases = vec![
        BatchCase {
            case: "the ingest",
            operation: "BatchPutAssetPropertyValue",
            uri: "/properties",
            nested_errors: true,
            body: json!({"entries": [
                with(&allowed_entry, reading.clone()),
                with(&refused_entry, reading.clone()),
            ]}),
        },
        BatchCase {
            case: "the batch latest read",
            operation: "BatchGetAssetPropertyValue",
            uri: "/properties/batch/latest",
            nested_errors: false,
            body: json!({"entries": [allowed_entry.clone(), refused_entry.clone()]}),
        },
        BatchCase {
            case: "the batch history read",
            operation: "BatchGetAssetPropertyValueHistory",
            uri: "/properties/batch/history",
            nested_errors: false,
            body: json!({"entries": [
                with(&allowed_entry, history_window.clone()),
                with(&refused_entry, history_window.clone()),
            ]}),
        },
        BatchCase {
            case: "the batch aggregate read",
            operation: "BatchGetAssetPropertyAggregates",
            uri: "/properties/batch/aggregates",
            nested_errors: false,
            body: json!({"entries": [
                with(&allowed_entry, aggregate_window.clone()),
                with(&refused_entry, aggregate_window.clone()),
            ]}),
        },
    ];

    for BatchCase {
        case,
        operation,
        uri,
        nested_errors,
        body,
    } in cases
    {
        let action = format!("{ACTION_PREFIX}:{operation}");
        let expected = not_authorized(&session_arn(), &action, &withheld_arn);
        let (status, answered) =
            call_as(&router, SESSION_KEY_ID, "POST", uri, Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a per-entry refusal is reported IN the response, got {status} \
             {answered}"
        );
        assert_eq!(
            answered["errorEntries"]
                .as_array()
                .map(|entries| entries
                    .iter()
                    .map(|entry| entry["entryId"].clone())
                    .collect::<Vec<Value>>()),
            Some(vec![json!("refused")]),
            "case {case:?}: expected exactly the withheld entry to be refused, got {answered}"
        );
        let refused = error_entry(&answered, "refused").expect("the refused entry");
        let (code, reported) = match nested_errors {
            true => {
                let error = &refused["errors"][0];
                (error["errorCode"].clone(), error["errorMessage"].clone())
            }
            false => (refused["errorCode"].clone(), refused["errorMessage"].clone()),
        };
        assert_eq!(
            code,
            json!(ACCESS_DENIED),
            "case {case:?}: expected the {ACCESS_DENIED} entry code, got {answered}"
        );
        assert_eq!(
            reported,
            json!(expected),
            "case {case:?}: expected IAM's wording, got {reported}"
        );
        if nested_errors {
            assert_eq!(
                refused["errors"][0]["timestamps"],
                json!([{"timeInSeconds": written}]),
                "case {case:?}: expected the refused entry's own timestamps, got {answered}"
            );
        } else {
            assert!(
                answered["successEntries"]
                    .as_array()
                    .is_some_and(|entries| entries
                        .iter()
                        .any(|entry| entry["entryId"] == "allowed")),
                "case {case:?}: expected the granted entry to be served, got {answered}"
            );
        }
    }

    // Nothing of the refused entry reached the withheld stream, and the sibling entry
    // the policy DOES cover was stored in the same request.
    assert_eq!(
        stored_seconds(&router, &withheld_id, &withheld_property).await,
        vec![seeded],
        "the withheld stream must hold only what the account's own credential seeded"
    );
    assert_eq!(
        stored_seconds(&router, &granted_id, &granted_property).await,
        vec![seeded, written],
        "the granted stream must hold the entry the policy covers"
    );
}

#[tokio::test]
async fn an_alias_addressed_entry_is_authorized_against_the_data_stream() {
    let (router, engine) = emulator();
    given_session(&engine);

    let (_granted_id, granted_arn, _granted_property) = asset(&router, "Granted").await;

    // A data stream no asset property owns, created by the account's own credential's
    // ingest exactly as a client creates one, so the alias rows address a stream this
    // service minted a `TimeSeriesId` for.
    let seeded = now_seconds() - 600;
    let (status, body) = call(
        &router,
        "POST",
        "/properties",
        Some(json!({"entries": [{
            "entryId": "stream",
            "propertyAlias": STREAM_ALIAS,
            "propertyValues": [{
                "value": {"doubleValue": 41.0},
                "timestamp": {"timeInSeconds": seeded},
            }],
        }]})),
    )
    .await;
    assert_eq!(status, 200, "creating the data stream: got {status} {body}");
    assert_eq!(
        body["errorEntries"].as_array().map(Vec::len),
        Some(0),
        "creating the data stream: expected the entry stored, got {body}"
    );
    let (status, described) = call(
        &router,
        "GET",
        &format!("/timeseries/describe?alias={STREAM_ALIAS}"),
        None,
    )
    .await;
    assert_eq!(status, 200, "DescribeTimeSeries: got {status} {described}");
    let stream_arn = described["timeSeriesArn"]
        .as_str()
        .expect("a timeSeriesArn")
        .to_string();

    let action = format!("{ACTION_PREFIX}:BatchPutAssetPropertyValue");
    let written = now_seconds() - 300;
    let entry = json!({"entries": [{
        "entryId": "by-alias",
        "propertyAlias": STREAM_ALIAS,
        "propertyValues": [{
            "value": {"doubleValue": 42.0},
            "timestamp": {"timeInSeconds": written},
        }],
    }]});

    // (case, the resource the role's one Allow is scoped to, whether the entry is
    // refused) — an alias names the data STREAM, so a role scoped to an asset does not
    // cover it and a role scoped to that stream does.
    let rows = [
        ("an asset-scoped role", granted_arn.clone(), true),
        ("a time-series-scoped role", stream_arn.clone(), false),
    ];
    for (case, resource, refused) in rows {
        given_role_policy(&engine, &allow_on(&resource));
        let (status, answered) = call_as(
            &router,
            SESSION_KEY_ID,
            "POST",
            "/properties",
            Some(entry.clone()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a per-entry refusal is reported IN the response, got {status} \
             {answered}"
        );
        if refused {
            let error = &answered["errorEntries"][0];
            assert_eq!(
                (
                    answered["errorEntries"].as_array().map(Vec::len),
                    error["entryId"].clone(),
                    error["errors"][0]["errorCode"].clone(),
                ),
                (Some(1), json!("by-alias"), json!(ACCESS_DENIED)),
                "case {case:?}: expected only the alias-addressed entry to be refused, got \
                 {answered}"
            );
            assert_eq!(
                error["errors"][0]["errorMessage"],
                json!(not_authorized(&session_arn(), &action, STREAM_ALIAS)),
                "case {case:?}: expected the refusal to name the data stream the request \
                 addressed, got {answered}"
            );
            assert_eq!(
                stored_alias_seconds(&router, STREAM_ALIAS).await,
                vec![seeded],
                "case {case:?}: nothing of a refused entry may reach the stream"
            );
        } else {
            assert_eq!(
                answered["errorEntries"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: expected the entry stored, got {answered}"
            );
            assert_eq!(
                stored_alias_seconds(&router, STREAM_ALIAS).await,
                vec![seeded, written],
                "case {case:?}: expected the entry's point in the stream"
            );
        }
    }
}
