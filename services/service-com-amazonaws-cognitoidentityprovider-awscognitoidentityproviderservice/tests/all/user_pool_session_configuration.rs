// SPDX-License-Identifier: CC0-1.0

//! `GetUserPoolSessionConfiguration` and `SetUserPoolSessionConfiguration` over
//! the wire, driven through the router exactly as an SDK drives them (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: a user pool holds ONE pool-wide session configuration —
//! a `UserSessionTracking` mode and a `TokenSession.MaxPerUser` ceiling — which
//! `SetUserPoolSessionConfiguration` REPLACES whole ("This operation performs a
//! full replacement of the pool-level session configuration; every request
//! parameter is required") and `GetUserPoolSessionConfiguration` renders back,
//! both naming the pool the request resolved. A pool no set has reached holds no
//! configuration and reports the documented defaults: "If you have never called
//! SetUserPoolSessionConfiguration for the user pool, this operation returns the
//! default values: UserSessionTracking as DISABLED and a MaxPerUser value of 20"
//! (`smithy_query(query="doc",shape="GetUserPoolSessionConfiguration")`), and
//! reporting them configures nothing. A set is served only where the pool's
//! stored feature plan includes session tracking — "The user pool must be in the
//! Essentials or Plus tier. Otherwise, this operation returns a
//! FeatureUnavailableInTierException"
//! (`smithy_query(query="doc",shape="SetUserPoolSessionConfiguration")`) — and
//! only in the Region holding the pool's primary replica; a refused set stores
//! nothing.
//!
//! The rows span what the rule generalises over: both modelled
//! `UserSessionTrackingType` values, the `MaxPerUser` range on each published
//! bound and one past it (`MaxSessionsPerUserType` is `@range` 1..100,
//! `smithy_query(query="shape",shape="UserPoolTokenSessionConfigType")`), each
//! modelled feature plan plus the one a create names none on, and each role a
//! Region can hold for the pool. Every assertion names its case and reports the
//! value it saw.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::feature_plan_gate::tier_refusal_message;
use super::saml_signing_certificate::{call, error_code, error_message, ok, router};

/// The Region every pool of this suite is created in, which holds its primary
/// replica.
const PRIMARY_REGION: &str = "us-east-1";

/// The Region a replica of the pool is added to, so a case can address one.
const REPLICA_REGION: &str = "eu-west-1";

/// A Region no pool of this suite is ever replicated to, which therefore holds
/// no pool of its id at all.
const AWAY_REGION: &str = "ap-south-1";

/// The configuration a pool needs to be replicated at all: "a user pool with
/// multi-Region replication requires a customer-managed key", which this suite
/// names without creating one, exactly as the sibling replica suites do.
const MULTI_REGION_KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/multi-region-example";

/// The `UserSessionTracking` a pool no set has reached reports, and the
/// `TokenSession.MaxPerUser` beside it — the documented defaults.
const DEFAULT_TRACKING: &str = "DISABLED";
const DEFAULT_MAX_PER_USER: i64 = 20;

/// The modelled feature plans in INCLUSION order, cheapest first
/// (`smithy_query(query="shape",shape="UserPoolTierType")`).
const TIERS_IN_ORDER: [&str; 3] = ["LITE", "ESSENTIALS", "PLUS"];

/// The plan a `CreateUserPool` request that names none carries: "Defaults to
/// `ESSENTIALS`" (`CreateUserPool.UserPoolTier`).
const DEFAULT_TIER: &str = "ESSENTIALS";

/// The cheapest plan whose features include pool-wide session tracking, from
/// this operation's own "must be in the Essentials or Plus tier".
const SESSION_TRACKING_FLOOR: &str = "ESSENTIALS";

/// The feature name a tier refusal gives pool-wide session tracking.
const SESSION_TRACKING_FEATURE: &str = "User Session Tracking";

/// The refusal a Region that does not serve an operation answers: entirely fixed
/// text for this error class, naming neither the operation, the Region nor the
/// pool.
const NOT_ENABLED_IN_REGION: (u16, &str, &str) = (
    400,
    "OperationNotEnabledException",
    "This operation is not enabled in this region for this User Pool",
);

/// A pool created in `PRIMARY_REGION` named `name`, on `tier` when the row names
/// one, replicable when `replicable`, and its minted id.
async fn pool(
    router: &MultiServiceRouter,
    name: &str,
    tier: Option<&str>,
    replicable: bool,
) -> String {
    let mut request = json!({ "PoolName": name });
    let body = request
        .as_object_mut()
        .unwrap_or_else(|| panic!("case {name:?}: the request is an object"));
    if let Some(tier) = tier {
        body.insert("UserPoolTier".to_string(), json!(tier));
    }
    if replicable {
        body.insert(
            "KeyConfiguration".to_string(),
            json!({ "KeyType": "CUSTOMER_MANAGED_KEY", "KmsKeyArn": MULTI_REGION_KEY_ARN }),
        );
    }
    let created = ok(router, PRIMARY_REGION, "CreateUserPool", &request).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a minted pool id: {created}"))
        .to_string()
}

/// The whole session configuration a response reports, as the three members the
/// two operations share.
fn reported(payload: &Value) -> Value {
    json!({
        "UserPoolId": payload.get("UserPoolId").cloned().unwrap_or(Value::Null),
        "UserSessionTracking": payload
            .get("UserSessionTracking")
            .cloned()
            .unwrap_or(Value::Null),
        "TokenSession": payload.get("TokenSession").cloned().unwrap_or(Value::Null),
    })
}

/// The configuration `GetUserPoolSessionConfiguration` reports for
/// `user_pool_id` in `region`.
async fn read_back(router: &MultiServiceRouter, region: &str, user_pool_id: &str) -> Value {
    let payload = ok(
        router,
        region,
        "GetUserPoolSessionConfiguration",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    reported(&payload)
}

/// The configuration a pool holding `tracking` and `max_per_user` reports.
fn configuration(user_pool_id: &str, tracking: &str, max_per_user: i64) -> Value {
    json!({
        "UserPoolId": user_pool_id,
        "UserSessionTracking": tracking,
        "TokenSession": { "MaxPerUser": max_per_user },
    })
}

#[tokio::test]
async fn a_pool_reports_the_session_configuration_its_last_set_stored() {
    let router = router();
    let user_pool_id = pool(&router, "session-config-round-trip", None, false).await;

    // Before any set the pool holds no configuration, so it reports the
    // documented defaults and names itself.
    let before = read_back(&router, PRIMARY_REGION, &user_pool_id).await;
    assert_eq!(
        before,
        configuration(&user_pool_id, DEFAULT_TRACKING, DEFAULT_MAX_PER_USER),
        "a pool no set has reached reports the documented defaults, got {before}"
    );
    // Reading is not configuring: the same answer comes back, and the pool is
    // still one no set has reached.
    let again = read_back(&router, PRIMARY_REGION, &user_pool_id).await;
    assert_eq!(
        again, before,
        "reading the configuration must leave the pool as it found it, got {again}"
    );

    // One pool, set after set: each row both stores its own configuration and
    // proves the previous one did not survive. The rows differ along the mode
    // (both modelled `UserSessionTrackingType` values) and along the ceiling
    // (each published bound of `MaxSessionsPerUserType` and interior values the
    // reported divergence did not cite).
    for (case, tracking, max_per_user) in [
        ("tracking on at the published minimum", "ENABLED", 1),
        ("tracking on at the published maximum", "ENABLED", 100),
        ("tracking on at an interior ceiling", "ENABLED", 37),
        ("tracking off at an interior ceiling", "DISABLED", 7),
        (
            "tracking off at the value the defaults carry",
            "DISABLED",
            DEFAULT_MAX_PER_USER,
        ),
        ("tracking on again at another ceiling", "ENABLED", 99),
    ] {
        let expected = configuration(&user_pool_id, tracking, max_per_user);
        let answered = ok(
            &router,
            PRIMARY_REGION,
            "SetUserPoolSessionConfiguration",
            &json!({
                "UserPoolId": user_pool_id,
                "UserSessionTracking": tracking,
                "TokenSession": { "MaxPerUser": max_per_user },
            }),
        )
        .await;
        assert_eq!(
            reported(&answered),
            expected,
            "case {case:?}: the set must answer the configuration it stored, got {answered}"
        );

        let stored = read_back(&router, PRIMARY_REGION, &user_pool_id).await;
        assert_eq!(
            stored, expected,
            "case {case:?}: the stored configuration must read back, got {stored}"
        );
    }
}

#[tokio::test]
async fn a_ceiling_outside_the_published_range_is_refused_and_stores_nothing() {
    let router = router();
    let user_pool_id = pool(&router, "session-config-range", None, false).await;

    // The configuration the pool is left holding, so a refusal has something to
    // leave alone.
    let held = configuration(&user_pool_id, "ENABLED", 20);
    ok(
        &router,
        PRIMARY_REGION,
        "SetUserPoolSessionConfiguration",
        &json!({
            "UserPoolId": user_pool_id,
            "UserSessionTracking": "ENABLED",
            "TokenSession": { "MaxPerUser": 20 },
        }),
    )
    .await;

    // Each published bound of `MaxSessionsPerUserType` (`@range` 1..100) and one
    // past it on either side.
    for (case, max_per_user, admitted) in [
        ("one below the published minimum", 0, false),
        ("the published minimum", 1, true),
        ("the published maximum", 100, true),
        ("one above the published maximum", 101, false),
    ] {
        let (status, payload) = call(
            &router,
            PRIMARY_REGION,
            "SetUserPoolSessionConfiguration",
            &json!({
                "UserPoolId": user_pool_id,
                "UserSessionTracking": "ENABLED",
                "TokenSession": { "MaxPerUser": max_per_user },
            }),
        )
        .await;

        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a ceiling inside the range is stored, got {status} with {payload}"
            );
            let stored = read_back(&router, PRIMARY_REGION, &user_pool_id).await;
            assert_eq!(
                stored,
                configuration(&user_pool_id, "ENABLED", max_per_user),
                "case {case:?}: the stored ceiling must read back, got {stored}"
            );
            // Put the pool back where the refused rows expect to find it.
            ok(
                &router,
                PRIMARY_REGION,
                "SetUserPoolSessionConfiguration",
                &json!({
                    "UserPoolId": user_pool_id,
                    "UserSessionTracking": "ENABLED",
                    "TokenSession": { "MaxPerUser": 20 },
                }),
            )
            .await;
            continue;
        }

        assert_eq!(
            (status, error_code(&payload)),
            (400, "InvalidParameterException"),
            "case {case:?}: a ceiling outside the range is refused, got {status} with {payload}"
        );
        let bound = if max_per_user < 1 {
            "Member must have value greater than or equal to 1"
        } else {
            "Member must have value less than or equal to 100"
        };
        let message = error_message(&payload);
        assert!(
            message.contains(bound),
            "case {case:?}: the refusal must state {bound:?}, got {message:?}"
        );
        let stored = read_back(&router, PRIMARY_REGION, &user_pool_id).await;
        assert_eq!(
            stored, held,
            "case {case:?}: a refused set must leave the stored configuration alone, got {stored}"
        );
    }
}

#[tokio::test]
async fn session_tracking_is_served_from_its_floor_plan_upwards() {
    let router = router();

    // Every modelled plan, plus the pool that names none and so carries the
    // documented default.
    let plans: Vec<(String, Option<&str>, &str)> = TIERS_IN_ORDER
        .iter()
        .map(|tier| (format!("the {tier} plan"), Some(*tier), *tier))
        .chain(std::iter::once((
            "the default plan".to_string(),
            None,
            DEFAULT_TIER,
        )))
        .collect();

    for (plan_case, requested, effective) in plans {
        let case = format!("session tracking on a pool in {plan_case}");
        let user_pool_id = pool(
            &router,
            &format!("session-config-{}", effective.to_lowercase()),
            requested,
            false,
        )
        .await;

        let (status, payload) = call(
            &router,
            PRIMARY_REGION,
            "SetUserPoolSessionConfiguration",
            &json!({
                "UserPoolId": user_pool_id,
                "UserSessionTracking": "ENABLED",
                "TokenSession": { "MaxPerUser": 5 },
            }),
        )
        .await;
        let stored = read_back(&router, PRIMARY_REGION, &user_pool_id).await;

        if plan_includes(effective, SESSION_TRACKING_FLOOR) {
            assert_eq!(
                status, 200,
                "case {case:?}: the plan includes session tracking, got {status} with {payload}"
            );
            assert_eq!(
                stored,
                configuration(&user_pool_id, "ENABLED", 5),
                "case {case:?}: the stored configuration must read back, got {stored}"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "FeatureUnavailableInTierException",
                tier_refusal_message(effective, SESSION_TRACKING_FEATURE).as_str()
            ),
            "case {case:?}: expected the tier refusal naming the pool's stored plan, got \
             {status} with {payload}"
        );
        // A refused set configures nothing, so the pool still reports the
        // documented defaults — and the READ is served on every plan.
        assert_eq!(
            stored,
            configuration(&user_pool_id, DEFAULT_TRACKING, DEFAULT_MAX_PER_USER),
            "case {case:?}: a refused set must leave the pool unconfigured, got {stored}"
        );
    }
}

#[tokio::test]
async fn only_the_region_holding_the_primary_replica_serves_the_configuration() {
    let router = router();
    let user_pool_id = pool(&router, "session-config-replica", None, true).await;
    ok(
        &router,
        PRIMARY_REGION,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": user_pool_id, "RegionName": REPLICA_REGION }),
    )
    .await;

    let set = json!({
        "UserPoolId": user_pool_id,
        "UserSessionTracking": "ENABLED",
        "TokenSession": { "MaxPerUser": 9 },
    });
    let read = json!({ "UserPoolId": user_pool_id });

    // A Region holding only a SECONDARY replica serves "a limited set" of
    // operations that the pool's own session configuration is outside of, so
    // both halves are refused there with the fixed sentence of that class.
    for (case, operation, body) in [
        (
            "the read in a secondary replica Region",
            "GetUserPoolSessionConfiguration",
            &read,
        ),
        (
            "the set in a secondary replica Region",
            "SetUserPoolSessionConfiguration",
            &set,
        ),
    ] {
        let (status, payload) = call(&router, REPLICA_REGION, operation, body).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            NOT_ENABLED_IN_REGION,
            "case {case:?}: expected {NOT_ENABLED_IN_REGION:?}, got {status} with {payload}"
        );
    }

    // A Region the pool was never replicated to holds no pool of its id at all,
    // and neither does a Region that holds no such pool under an id nothing
    // minted: both are the absent pool each half reports.
    let absent_id = format!("{AWAY_REGION}_nosuchpool");
    for (case, region, operation, body, named) in [
        (
            "the read in a Region the pool is absent from",
            AWAY_REGION,
            "GetUserPoolSessionConfiguration",
            read.clone(),
            user_pool_id.clone(),
        ),
        (
            "the set in a Region the pool is absent from",
            AWAY_REGION,
            "SetUserPoolSessionConfiguration",
            set.clone(),
            user_pool_id.clone(),
        ),
        (
            "the read of an id nothing minted",
            PRIMARY_REGION,
            "GetUserPoolSessionConfiguration",
            json!({ "UserPoolId": absent_id }),
            absent_id.clone(),
        ),
        (
            "the set of an id nothing minted",
            PRIMARY_REGION,
            "SetUserPoolSessionConfiguration",
            json!({
                "UserPoolId": absent_id,
                "UserSessionTracking": "ENABLED",
                "TokenSession": { "MaxPerUser": 9 },
            }),
            absent_id.clone(),
        ),
    ] {
        let (status, payload) = call(&router, region, operation, &body).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "ResourceNotFoundException",
                format!("User pool {named} does not exist.").as_str()
            ),
            "case {case:?}: expected the absent-pool refusal, got {status} with {payload}"
        );
    }

    // The Region that does hold the primary replica serves both halves, so what
    // the Region refused is the Region rather than the request.
    let answered = ok(
        &router,
        PRIMARY_REGION,
        "SetUserPoolSessionConfiguration",
        &set,
    )
    .await;
    assert_eq!(
        reported(&answered),
        configuration(&user_pool_id, "ENABLED", 9),
        "the pool's own Region must serve the set, got {answered}"
    );
    let stored = read_back(&router, PRIMARY_REGION, &user_pool_id).await;
    assert_eq!(
        stored,
        configuration(&user_pool_id, "ENABLED", 9),
        "the pool's own Region must serve the read, got {stored}"
    );
}

/// Whether `tier` includes a feature whose floor is `floor`: the plans are
/// ordered by inclusion, so every plan from the floor upwards includes it.
fn plan_includes(tier: &str, floor: &str) -> bool {
    let rank = |plan: &str| {
        TIERS_IN_ORDER
            .iter()
            .position(|known| *known == plan)
            .unwrap_or_else(|| panic!("{plan} is one of the modelled plans"))
    };
    rank(tier) >= rank(floor)
}
