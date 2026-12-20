// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal this control plane answers a request that addresses its resource by an
//! identifier the member naming it cannot admit, driven end to end over the wire path (a
//! `restJson1` request through the multi-service router into the mounted service).
//!
//! THE RULE UNDER TEST: an identifier bound to an `@httpLabel` that falls outside the
//! `@pattern` or `@length` its member declares is refused by input validation — the modelled
//! `ValidationException` at HTTP 400, naming that member and the constraint it broke — ahead of
//! the access decision, for the resource families of this endpoint whose own recorded refusal
//! shows that order; the families whose recorded refusal shows the access decision taken FIRST
//! answer that decision instead (`src/service/authorization.rs` names both sets and states the
//! evidence). A client that cannot tell "your request is malformed" from "you may not do this"
//! grants itself permissions it already holds and never learns which identifier it got wrong.
//!
//! WHAT THE RULE DOES NOT COVER, asserted beside it so it stays bounded:
//!
//! * the families that order the two stages the other way round still answer the access
//!   decision for the same caller and the same kind of identifier, in a sentence that closes at
//!   the ACTION: such a call names no resource of the account, so the decision was taken on
//!   none and the refusal states none;
//! * the same call under an identifier a resource of that family CAN carry is refused in the
//!   sentence that names the resource and the rule, so the wording follows the identifier
//!   rather than the family;
//! * a caller no readable statement allows the action to is refused 403 whatever family it
//!   calls: the ORDER only decides what the callers IAM does not refuse are told, never
//!   whether IAM refuses;
//! * an identifier INSIDE its member's format reaches the operation, which answers the modelled
//!   not-found for one naming nothing.
//!
//! The rows span what the rule generalises over: the resource family (configuration bundles,
//! datasets, payments, the policy surface, memories and harnesses on one side; runtimes,
//! capacity providers, browsers, browser profiles, code interpreters and gateways on the
//! other), the method (GET, POST, PUT, DELETE, PATCH), the position of the offending label (the
//! only label of a route, and the PARENT label of a child route), and the way the identifier
//! leaves its member's format (a leading digit the grammar admits nowhere, no minted suffix at
//! all, a suffix one character short and one past it, upper case where the grammar admits none,
//! a character outside the member's class, and a value past the length the grammar bounds).
//!
//! Every call below is signed with the credential this emulator publishes — the caller the
//! recorded sessions this rule comes from were signed as — through the harness
//! `runtime_identifier_authorization.rs` already drives this decision with, reused rather than
//! copied.
//!
//! Sources: `smithy_query(query="operation", operation="GetConfigurationBundle,\
//! GetConfigurationBundleVersion,ListConfigurationBundleVersions,GetDataset,DeleteDataset,\
//! GetPaymentManager,GetPaymentConnector,GetPolicyEngineSummary,UpdatePolicyEngine,GetMemory,\
//! GetGateway,DeleteGateway,CreateGatewayRule,BatchPutGatewayRateLimits,GetHarness,\
//! GetAgentRuntime,GetCapacityProvider,GetBrowser,GetBrowserProfile,GetCodeInterpreter")` for
//! every route, the member it addresses its resource by, and that member's `@pattern` and
//! `@length`.

use serde_json::{json, Value};

use crate::runtime_identifier_authorization::{
    allow, not_authorized, Harness, AMBIENT_KEY_ID, REGION, USER_KEY_ID,
};

/// The error codes `restJson1` carries in `__type` and in `x-amzn-errortype`.
const VALIDATION_EXCEPTION: &str = "ValidationException";
/// See [`VALIDATION_EXCEPTION`].
const ACCESS_DENIED: &str = "AccessDeniedException";
/// See [`VALIDATION_EXCEPTION`].
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The text that separates a constraint clause's subject from the requirement it states, which
/// every form of this endpoint's refusal carries and no access refusal does.
const CONSTRAINT_CLAUSE: &str = "failed to satisfy constraint";

/// The clause an access refusal of this endpoint opens with, which no constraint refusal
/// carries.
const NOT_AUTHORIZED_CLAUSE: &str = "is not authorized to perform";

/// A `paymentConnectorId` inside `PaymentConnectorId`'s `@length(12, 211)` and its
/// `@pattern`, so the child label of the payments route below is never the member at fault.
const VALID_CONNECTOR_ID: &str = "connector-abcdefghij";

/// A `policyEngineId` inside `ResourceId`'s `@length(12, 59)` and its `@pattern`, so the parent
/// label of the nested policy route below is never the member at fault.
const VALID_POLICY_ENGINE_ID: &str = "Engine-abcdefghij";

/// One request of the table: what it is a case of, how it is sent, the operation it names and
/// the member whose constraint a refusal about the request's members would state.
struct Addressed {
    case: &'static str,
    /// The operation's own shape name, which is also the action it is performed under.
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
}

/// Every family whose backend states the member's own clause ahead of the access decision, one
/// row per (family, method, way the identifier leaves its member's format).
fn validated_rows() -> Vec<Addressed> {
    // A datasetId past the 110 characters `DatasetId`'s grammar bounds: the length is part of
    // the expression, so no shorter member declares it separately.
    let over_long_dataset = "d".repeat(111);
    vec![
        Addressed {
            // The form a caller derives from a bundle name: a stem with no minted
            // `-<10 characters>` suffix at all.
            case: "GetConfigurationBundle, a bundleId carrying no minted suffix",
            operation: "GetConfigurationBundle",
            method: "GET",
            uri: "/configuration-bundles/probenosuffix".to_string(),
            body: None,
            member: "bundleId",
        },
        Addressed {
            case: "GetConfigurationBundleVersion, the parent bundleId with a leading digit",
            operation: "GetConfigurationBundleVersion",
            method: "GET",
            uri: "/configuration-bundles/9bundle-abcdefghij/versions/\
                  00000000-0000-0000-0000-000000000000"
                .to_string(),
            body: None,
            member: "bundleId",
        },
        Addressed {
            case: "ListConfigurationBundleVersions, the same parent label on a POST route",
            operation: "ListConfigurationBundleVersions",
            method: "POST",
            uri: "/configuration-bundles/9bundle-abcdefghij/versions".to_string(),
            body: None,
            member: "bundleId",
        },
        Addressed {
            case: "GetDataset, a datasetId carrying a character its class excludes",
            operation: "GetDataset",
            method: "GET",
            uri: "/datasets/bad.dataset".to_string(),
            body: None,
            member: "datasetId",
        },
        Addressed {
            case: "DeleteDataset, a datasetId past the length its grammar bounds",
            operation: "DeleteDataset",
            method: "DELETE",
            uri: format!("/datasets/{over_long_dataset}"),
            body: None,
            member: "datasetId",
        },
        Addressed {
            case: "GetPaymentManager, a paymentManagerId carrying upper case",
            operation: "GetPaymentManager",
            method: "GET",
            uri: "/payments/managers/BADMANAGER-abcdefghij".to_string(),
            body: None,
            member: "paymentManagerId",
        },
        Addressed {
            case: "GetPaymentConnector, the same parent label beside a well-formed child",
            operation: "GetPaymentConnector",
            method: "GET",
            uri: format!(
                "/payments/managers/BADMANAGER-abcdefghij/connectors/{VALID_CONNECTOR_ID}"
            ),
            body: None,
            member: "paymentManagerId",
        },
        Addressed {
            case: "GetPolicyEngineSummary, a policyEngineId carrying upper case in its suffix",
            operation: "GetPolicyEngineSummary",
            method: "GET",
            uri: "/policy-engine-summaries/Engine-ABCDEFGHIJ".to_string(),
            body: None,
            member: "policyEngineId",
        },
        Addressed {
            case: "UpdatePolicyEngine, the same member on a PATCH route carrying a body",
            operation: "UpdatePolicyEngine",
            method: "PATCH",
            uri: "/policy-engines/Engine-ABCDEFGHIJ".to_string(),
            body: Some(json!({"description": {"optionalValue": "a description"}})),
            member: "policyEngineId",
        },
        Addressed {
            case: "GetPolicySummary, the child policyId beside a well-formed parent",
            operation: "GetPolicySummary",
            method: "GET",
            uri: format!(
                "/policy-engines/{VALID_POLICY_ENGINE_ID}/policy-summaries/Policy-ABCDEFGHIJ"
            ),
            body: None,
            member: "policyId",
        },
        Addressed {
            case: "GetMemory, a memoryId with a leading digit",
            operation: "GetMemory",
            method: "GET",
            uri: "/memories/1notamemory-abcdefghij/details".to_string(),
            body: None,
            member: "memoryId",
        },
        Addressed {
            case: "GetHarness, a harnessId carrying no minted suffix",
            operation: "GetHarness",
            method: "GET",
            uri: "/harnesses/1notaharness".to_string(),
            body: None,
            member: "harnessId",
        },
    ]
}

/// The families whose backend answers the access decision for such a call instead, across their
/// methods and the ways an identifier leaves its member's format.
fn access_decided_rows() -> Vec<Addressed> {
    vec![
        Addressed {
            case: "GetAgentRuntime, an agentRuntimeId carrying no minted suffix",
            operation: "GetAgentRuntime",
            method: "GET",
            uri: "/runtimes/probe_runtime_from_log_group/".to_string(),
            body: None,
            member: "agentRuntimeId",
        },
        Addressed {
            case: "GetCapacityProvider, a capacityProviderId with a leading digit",
            operation: "GetCapacityProvider",
            method: "GET",
            uri: "/capacity-providers/9notaprovider-abcdefghij".to_string(),
            body: None,
            member: "capacityProviderId",
        },
        Addressed {
            case: "GetBrowser, a browserId carrying a character its class excludes",
            operation: "GetBrowser",
            method: "GET",
            uri: "/browsers/probe.browser-abcdefghij".to_string(),
            body: None,
            member: "browserId",
        },
        Addressed {
            case: "GetBrowserProfile, a profileId with a leading digit",
            operation: "GetBrowserProfile",
            method: "GET",
            uri: "/browser-profiles/9notaprofile-abcdefghij".to_string(),
            body: None,
            member: "profileId",
        },
        Addressed {
            case: "GetCodeInterpreter, a codeInterpreterId whose suffix is one past",
            operation: "GetCodeInterpreter",
            method: "GET",
            uri: "/code-interpreters/probeinterp-abcdefghijk".to_string(),
            body: None,
            member: "codeInterpreterId",
        },
        Addressed {
            case: "GetGateway, a gatewayIdentifier carrying upper case",
            operation: "GetGateway",
            method: "GET",
            uri: "/gateways/BADGATEWAY-abcdefghij/".to_string(),
            body: None,
            member: "gatewayIdentifier",
        },
        Addressed {
            case: "DeleteGateway, the same member on a DELETE route",
            operation: "DeleteGateway",
            method: "DELETE",
            uri: "/gateways/BADGATEWAY-abcdefghij/".to_string(),
            body: None,
            member: "gatewayIdentifier",
        },
        Addressed {
            // A CHILD route of the same family, carrying a well-formed body: the decision
            // precedes every statement about the request's members, so the body's own members
            // are never reported — and a body the walk accepts shows the refusal is about
            // neither.
            case: "CreateGatewayRule, the parent gatewayIdentifier carrying no minted suffix",
            operation: "CreateGatewayRule",
            method: "POST",
            uri: "/gateways/notagateway/rules".to_string(),
            body: Some(json!({
                "priority": 1,
                "actions": [{"routeToTarget": {"staticRoute": {"targetName": "probeTarget"}}}],
            })),
            member: "gatewayIdentifier",
        },
        Addressed {
            case: "BatchPutGatewayRateLimits, the same parent whose suffix is one short",
            operation: "BatchPutGatewayRateLimits",
            method: "PUT",
            uri: "/gateways/nogateway-abcdefghi/rate-limits/batch".to_string(),
            body: Some(json!({
                "rateLimits": [{
                    "dimensionKeys": ["targetName"],
                    "entries": [{
                        "dimensions": {"targetName": "probeTarget"},
                        "requests": [{"rate": 1, "period": "second"}],
                    }],
                }],
            })),
            member: "gatewayIdentifier",
        },
    ]
}

/// RULE: the identifier a route addresses its resource by is refused 400 `ValidationException`,
/// naming that member and the constraint it broke, for the caller this emulator publishes.
#[tokio::test]
async fn an_unnameable_addressing_identifier_is_the_modelled_constraint_refusal() {
    let harness = Harness::new();

    for row in validated_rows() {
        let case = row.case;
        let answer = harness.send(row.method, &row.uri, row.body.as_ref()).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert!(
            answer.message.contains(row.member) && answer.message.contains(CONSTRAINT_CLAUSE),
            "case {case:?}: expected a constraint clause naming {:?}, got {:?}",
            row.member,
            answer.message
        );
        assert!(
            !answer.message.contains(NOT_AUTHORIZED_CLAUSE),
            "case {case:?}: a constraint refusal states no access verdict, got {:?}",
            answer.message
        );
    }
}

/// The same rule at the level of the whole sentence, for one representative family: the clause
/// is the one that family's backend words, and nothing of the access decision survives in it.
#[tokio::test]
async fn the_refusal_states_the_clause_the_serving_backend_words() {
    let harness = Harness::new();
    let answer = harness
        .send("GET", "/configuration-bundles/probenosuffix", None)
        .await;
    let case = "GetConfigurationBundle, a bundleId carrying no minted suffix";
    // `ConfigurationBundleId`'s `@pattern` as this backend publishes it: unanchored, with no
    // echo of the value (`validation_message_rendering.rs` holds both rules and the families
    // they hold for). Source: `smithy_query(query="operation",
    // operation="GetConfigurationBundle")`.
    let expected = "1 validation error detected: Value at 'bundleId' failed to satisfy \
                    constraint: Member must satisfy regular expression pattern: \
                    [a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}";
    assert_eq!(
        answer.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message
    );
}

/// THE RULE'S BOUNDARY, over the families: the ones whose recorded refusal shows the access
/// decision taken first answer that decision for the same caller and the same kind of
/// identifier, with no report about the member at all.
#[tokio::test]
async fn the_families_that_decide_access_first_answer_that_decision() {
    let harness = Harness::new();

    for row in access_decided_rows() {
        let case = row.case;
        let answer = harness.send(row.method, &row.uri, row.body.as_ref()).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (403, ACCESS_DENIED),
            "case {case:?}: expected 403 {ACCESS_DENIED}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert!(
            !answer.message.contains(CONSTRAINT_CLAUSE),
            "case {case:?}: an access refusal states no constraint clause, got {:?}",
            answer.message
        );
    }
}

/// THE SAME BOUNDARY at the level of the whole sentence: a call that names no resource of its
/// family had its decision taken on no resource, so the refusal closes at the ACTION — the
/// principal that signed and `bedrock-agentcore:<OperationName>`, and nothing else — while the
/// same route under an identifier a resource of that family CAN carry is refused in the sentence
/// that names the resource and the rule. The wording follows the identifier, not the family.
#[tokio::test]
async fn the_access_refusal_of_an_unnameable_identifier_closes_at_the_action() {
    let harness = Harness::new();
    let principal =
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::state::ambient_identity().arn;

    for row in access_decided_rows() {
        let case = row.case;
        let answer = harness.send(row.method, &row.uri, row.body.as_ref()).await;
        let expected = not_authorized(&principal, row.operation);
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (403, ACCESS_DENIED),
            "case {case:?}: expected 403 {ACCESS_DENIED}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
        assert!(
            !answer.message.contains(row.member),
            "case {case:?}: the refusal reports no member, got {:?}",
            answer.message
        );
    }

    // The other half: an identifier a gateway CAN carry names a resource, so the decision is
    // taken against that resource's own ARN and the refusal states it and the rule that withheld
    // the grant — the tree's shared sentence. The caller here is an IAM user holding no
    // document, since the account's own published credential reaches the operation for a call
    // that names a resource of the account.
    let user = harness.given_user();
    harness.given_policy(None);
    let nameable = "probegateway-abcdefghij";
    let answer = harness
        .send_as(
            USER_KEY_ID,
            REGION,
            "GET",
            &format!("/gateways/{nameable}/"),
            None,
        )
        .await;
    let action = "bedrock-agentcore:GetGateway";
    let resource = format!(
        "arn:aws:bedrock-agentcore:{REGION}:{}:gateway/{nameable}",
        ::engine::emulator_account_id()
    );
    let expected = format!(
        "User: {user} is not authorized to perform: {action} on resource: {resource} because no \
         identity-based policy allows the {action} action"
    );
    let case = "GetGateway, a gatewayIdentifier a gateway can carry";
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (403, ACCESS_DENIED),
        "case {case:?}: expected 403 {ACCESS_DENIED}, got {} {:?} with {:?}",
        answer.status,
        answer.code,
        answer.message
    );
    assert_eq!(
        answer.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message
    );
}

/// THE RULE'S BOUNDARY, over the caller: the order decides what a caller IAM does not refuse is
/// told, never whether IAM refuses — a principal no readable statement allows is refused 403 for
/// every family alike, and the same principal allowed the namespace is answered the member's
/// clause.
#[tokio::test]
async fn a_caller_with_no_readable_grant_is_refused_for_every_family() {
    let harness = Harness::new();
    harness.given_user();
    harness.given_policy(None);

    let rows = validated_rows();
    for row in &rows {
        let case = row.case;
        let answer = harness
            .send_as(USER_KEY_ID, REGION, row.method, &row.uri, row.body.as_ref())
            .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (403, ACCESS_DENIED),
            "case {case:?}: a principal no statement allows is refused 403 {ACCESS_DENIED}, got \
             {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
    }

    harness.given_policy(Some(&allow(r#""bedrock-agentcore:*""#, r#""*""#)));
    for row in &rows {
        let case = row.case;
        let answer = harness
            .send_as(USER_KEY_ID, REGION, row.method, &row.uri, row.body.as_ref())
            .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a principal the policies allow is answered the member's clause, got \
             {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert!(
            answer.message.contains(row.member),
            "case {case:?}: expected a clause naming {:?}, got {:?}",
            row.member,
            answer.message
        );
    }
}

/// THE RULE'S BOUNDARY, over the identifier: one INSIDE its member's format is answered by the
/// operation, which reports the modelled not-found for an identifier naming nothing — the same
/// routes, the same caller, a well-formed identifier.
#[tokio::test]
async fn an_identifier_inside_the_modelled_format_reaches_the_operation() {
    let harness = Harness::new();

    // (case, method, uri) — one well-formed identifier per family, none of which this account
    // holds, over the operations of those families this emulator serves.
    let rows: [(&str, &str, String); 5] = [
        (
            "GetConfigurationBundle on a well-formed bundleId naming nothing",
            "GET",
            "/configuration-bundles/probeBundle-abcdefghij".to_string(),
        ),
        (
            "GetDataset on a well-formed datasetId naming nothing",
            "GET",
            "/datasets/probe-dataset".to_string(),
        ),
        (
            "GetPaymentManager on a well-formed paymentManagerId naming nothing",
            "GET",
            "/payments/managers/probemanager-abcdefghij".to_string(),
        ),
        (
            "GetGateway on a well-formed gatewayIdentifier naming nothing",
            "GET",
            "/gateways/probegateway-abcdefghij/".to_string(),
        ),
        (
            "GetPolicyEngineSummary on a well-formed policyEngineId naming nothing",
            "GET",
            format!("/policy-engine-summaries/{VALID_POLICY_ENGINE_ID}"),
        ),
    ];

    for (case, method, uri) in rows {
        let answer = harness.send(method, &uri, None).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (404, RESOURCE_NOT_FOUND),
            "case {case:?}: expected 404 {RESOURCE_NOT_FOUND}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
    }
}

/// The published credential and the IAM user are two different principals, which the rows above
/// rely on: the table's 400 is the published credential's answer, and the 403 is the user's.
#[tokio::test]
async fn the_two_callers_the_rows_above_use_are_distinct_principals() {
    let harness = Harness::new();
    let user = harness.given_user();
    harness.given_policy(None);
    let ambient =
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::state::ambient_identity().arn;
    assert_ne!(
        user, ambient,
        "case \"the two callers\": the IAM user and the published credential must name two \
         principals, got {user:?} for both"
    );
    assert_ne!(
        USER_KEY_ID, AMBIENT_KEY_ID,
        "case \"the two keys\": the rows sign as two different keys"
    );
}
