// SPDX-License-Identifier: CC0-1.0

//! WHO the organization's Certificate inventory is served to, end to end over the wire
//! (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! The rule under test: a read of the organization's inventory is served only to a caller
//! this emulator can place in the inventory's management scope — "The caller must be the
//! organization's management account or its delegated administrator. If the caller's
//! account is not in an organization, or the caller is neither of these accounts, the
//! operation returns AccessDeniedException. The message names the unmet condition"
//! (`GetInventoryConfiguration` doc) — and that refusal is answered BEFORE, and instead
//! of, any answer about whether the organization has a configuration at all, which is what
//! `ResourceNotFoundException` is reserved for: "Before the first PutInventoryConfiguration
//! call, the operation returns ResourceNotFoundException" (same doc). A caller that is not
//! the management account stands in the scope only as the organization's delegated
//! administrator for the inventory, which is confirmed against an inventory that exists:
//! "Before the first PutInventoryConfiguration call ... only the management account can
//! call it; a delegated administrator receives AccessDeniedException"
//! (`ListInventoryUsages` doc).
//!
//! WHERE the account stands is AWS Organizations' own record of it, so every standing here
//! is established through THAT service's own operations over the same router: mounting that
//! control plane leaves the account in no organization, accepting the invitation it has
//! received makes it a member of an organization another account manages, and
//! `CreateOrganization` makes it the management account of one it creates. Nothing here
//! writes either service's store by hand, and every ACM answer is read back over the wire.
//!
//! The rows span the three standings an account can hold, each before and after the
//! organization has a configuration.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{call, error_code};

/// What a caller the service cannot place in the inventory's management scope is told,
/// whichever standing its account holds: the condition it does not meet is the
/// delegated-administrator confirmation. Fixed text — it carries nothing of the request.
const NOT_CONFIRMED_MESSAGE: &str = "The caller could not be confirmed as the organization's \
                                     delegated administrator for the inventory. Try again \
                                     later.";

/// Where the account stands in an organization when a case begins.
#[derive(Debug, Clone, Copy)]
enum Standing {
    /// Belongs to an organization ANOTHER account manages — the standing accepting the
    /// invitation the AWS Organizations control plane presents reaches.
    MemberAccount,
    /// Belongs to no organization at all: a standalone account.
    Standalone,
    /// Manages an organization of its own, having created it.
    ManagementAccount,
}

/// A router serving ACM beside AWS Organizations over one engine, with the account placed
/// in `standing` through AWS Organizations' own operations.
async fn router_with_standing(standing: Standing) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    place_in_standing(&router, standing).await;
    router
}

/// Take the account to `standing` through AWS Organizations' own operations.
async fn place_in_standing(router: &MultiServiceRouter, standing: Standing) {
    match standing {
        Standing::MemberAccount => accept_the_invitation(router).await,
        // What mounting that control plane leaves, so there is nothing to call.
        Standing::Standalone => {}
        Standing::ManagementAccount => {
            let (status, body) =
                call_organizations(router, "CreateOrganization", &json!({ "FeatureSet": "ALL" }))
                    .await;
            assert_eq!(
                status, 200,
                "case \"managing an organization\": CreateOrganization must succeed, got \
                 {status} {body:?}"
            );
        }
    }
}

/// Accept the invitation to join an organization this account has received, which is how an
/// account comes to belong to an organization ANOTHER account manages.
async fn accept_the_invitation(router: &MultiServiceRouter) {
    let (status, listed) = call_organizations(router, "ListHandshakesForAccount", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"joining an organization\": ListHandshakesForAccount must succeed, got {status} \
         {listed:?}"
    );
    let handshake_id = listed["Handshakes"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case \"joining an organization\": expected a received invitation, got {listed:?}")
        })
        .to_owned();
    let (status, body) = call_organizations(
        router,
        "AcceptHandshake",
        &json!({ "HandshakeId": handshake_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"joining an organization\": AcceptHandshake must succeed, got {status} {body:?}"
    );
}

/// The management account's own `DeleteOrganization`, which is how an account that
/// MANAGES an organization comes to belong to none: "You can't remove a management account
/// from an organization" (`MasterCannotLeaveOrganizationException`), so the organization
/// itself goes.
async fn delete_organization(router: &MultiServiceRouter) {
    let (status, body) = call_organizations(router, "DeleteOrganization", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"deleting the organization\": DeleteOrganization must succeed, got {status} \
         {body:?}"
    );
}

/// Call one AWS Organizations operation over the wire, as a client of THAT service does
/// (`X-Amz-Target: AWSOrganizationsV20161128.<Op>`, awsJson1_1).
async fn call_organizations(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "organizations.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSOrganizationsV20161128.{operation}"),
        )
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDTEST/20240101/us-east-1/organizations/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0000",
        )
        .body(Bytes::from(body.to_string()))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `Message` member of a refusal body: `AccessDeniedException` models it with a capital
/// M (`smithy_query(query="shape", shape="com.amazonaws.acm#AccessDeniedException")`), so
/// that is the member a client reads the unmet condition from.
fn capital_message(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// A `PutInventoryConfiguration` body that turns collection on over every account and
/// Region, naming the lower plan: the shortest request that operation accepts.
fn enable_everything() -> Value {
    json!({
        "RegionalScope": { "Mode": "ALL_REGIONS" },
        "AccountScope": { "Mode": "ALL_ACCOUNTS" },
        "Status": "ENABLED",
        "InventoryTier": "ESSENTIALS",
    })
}

/// A read from outside the inventory's management scope is refused `AccessDeniedException`
/// — with the sentence naming the condition THAT caller does not meet — rather than told
/// whether the organization has a configuration; a caller inside the scope whose
/// organization has none is the one answered `ResourceNotFoundException`.
#[tokio::test]
async fn a_read_from_outside_the_management_scope_is_refused_as_access_denied() {
    // (case, the standing, the wire code owed, the `Message` owed — empty where the
    // refusal is not the organization-scope one)
    let rows: &[(&str, Standing, &str, &str)] = &[
        (
            "a member account of an organization another account manages",
            Standing::MemberAccount,
            "AccessDeniedException",
            NOT_CONFIRMED_MESSAGE,
        ),
        (
            "an account that belongs to no organization",
            Standing::Standalone,
            "AccessDeniedException",
            NOT_CONFIRMED_MESSAGE,
        ),
        (
            "the management account of its own organization",
            Standing::ManagementAccount,
            "ResourceNotFoundException",
            "",
        ),
    ];

    for (case, standing, code, message) in rows {
        let router = router_with_standing(*standing).await;
        let (status, response) = call(&router, "GetInventoryConfiguration", &json!({})).await;

        assert_eq!(
            status, 400,
            "case {case:?}: the read must be refused with 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            *code,
            "case {case:?}: expected {code}, got {response:?}"
        );
        if !message.is_empty() {
            assert_eq!(
                capital_message(&response),
                *message,
                "case {case:?}: expected the Message {message:?}, got {:?}",
                capital_message(&response)
            );
        }
    }
}

/// Once the organization HAS a configuration, a caller inside the management scope reads it
/// back — the management account, and the delegated administrator a non-management caller
/// is confirmed as against the inventory that now exists. An account that then leaves its
/// organization is refused again, with the configuration still stored: the standing is
/// judged before anything about the configuration is answered.
#[tokio::test]
async fn a_read_is_served_to_a_caller_inside_the_scope_once_the_organization_has_one() {
    // (case, the standing the save is made in)
    let served: &[(&str, Standing)] = &[
        (
            "the management account of its own organization",
            Standing::ManagementAccount,
        ),
        (
            "a delegated administrator confirmed against the stored inventory",
            Standing::MemberAccount,
        ),
    ];

    for (case, standing) in served {
        let router = router_with_standing(*standing).await;
        let (status, saved) =
            call(&router, "PutInventoryConfiguration", &enable_everything()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the save must succeed, got {status} {saved:?}"
        );

        let (status, read) = call(&router, "GetInventoryConfiguration", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must be served, got {status} {read:?}"
        );
        assert_eq!(
            read["Configuration"]["Status"],
            json!("ENABLED"),
            "case {case:?}: the read must report the saved configuration, got {read:?}"
        );
    }

    // The same configuration, read by an account that has since left its organization
    // behind: the standing is judged before anything about the configuration is answered.
    let router = router_with_standing(Standing::ManagementAccount).await;
    let (status, saved) = call(&router, "PutInventoryConfiguration", &enable_everything()).await;
    assert_eq!(
        status, 200,
        "case \"the save before the organization goes\": the save must succeed, got {status} \
         {saved:?}"
    );
    delete_organization(&router).await;

    let (status, response) = call(&router, "GetInventoryConfiguration", &json!({})).await;
    assert_eq!(
        status, 400,
        "case \"a read once the account is in no organization\": the read must be refused with \
         400, got {status} {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "AccessDeniedException",
        "case \"a read once the account is in no organization\": expected \
         AccessDeniedException, got {response:?}"
    );
    assert_eq!(
        capital_message(&response),
        NOT_CONFIRMED_MESSAGE,
        "case \"a read once the account is in no organization\": expected the Message {:?}, got \
         {:?}",
        NOT_CONFIRMED_MESSAGE,
        capital_message(&response)
    );
}
