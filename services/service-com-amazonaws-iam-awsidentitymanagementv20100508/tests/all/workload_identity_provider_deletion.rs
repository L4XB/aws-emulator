// SPDX-License-Identifier: CC0-1.0

//! `DeleteWorkloadIdentityProvider` and its reporting half
//! `GetWorkloadIdentityProviderDeletionStatus`, end to end over the awsQuery wire.
//!
//! The rule under test: deleting a workload identity provider FORGETS the record its ARN was
//! held under, so both identities a collection holds at most one provider under — the name
//! the ARN carries and the domain the provider claimed — are free again, and the next
//! provider created under either is a NEW provider with an id of its own. The submit answers
//! a `DeletionTaskId` the account really holds a deletion under, which
//! `GetWorkloadIdentityProviderDeletionStatus` reports the deleted provider's ARN and the
//! deletion's status by, and an ARN the collection holds no provider under is refused
//! `NoSuchEntity` with nothing recorded.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over (the naming
//! scheme and whether the provider claimed a domain, the domain's label depth, whether the
//! provider carried a description or tags, and how an ARN fails to name a held provider), so
//! no single request is the specification.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, XML members) of a provider that was PERSISTED. The
//! awsQuery harness (`call`, `element`, `optional`, `error_code`, `param`, `borrowed`) is the
//! one `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own and every suite in
//! this crate shares.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_lifecycle::{borrowed, optional, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The awsQuery error code and status `NoSuchEntityException` carries
/// (`smithy_query(query="operation", operation="DeleteWorkloadIdentityProvider")` ->
/// `awsQueryError {code: NoSuchEntity, httpResponseCode: 404}`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// One provider the rows create and then delete: the members that decide what the delete has
/// to give up (a name, and for a `SPIFFE` provider the domain it claimed).
struct Deleted {
    /// `ProviderName` — the resource name segment of the provider's ARN.
    name: &'static str,
    /// `Scheme`, one of the values `workloadIdentityProviderSchemeType` declares.
    scheme: &'static str,
    /// `WorkloadIdentityDomain`, "required when Scheme is SPIFFE … Do not include it when
    /// Scheme is NONE".
    domain: Option<&'static str>,
    /// `Description`, which a provider need not carry.
    description: Option<&'static str>,
    /// The tags the create attaches, in request order.
    tags: &'static [(&'static str, &'static str)],
}

impl Deleted {
    fn params(&self) -> Vec<(String, String)> {
        let mut params = vec![param("ProviderName", self.name), param("Scheme", self.scheme)];
        if let Some(domain) = self.domain {
            params.push(param("WorkloadIdentityDomain", domain));
        }
        if let Some(description) = self.description {
            params.push(param("Description", description));
        }
        for (index, (key, value)) in self.tags.iter().enumerate() {
            let position = index + 1;
            params.push(param(&format!("Tags.member.{position}.Key"), key));
            params.push(param(&format!("Tags.member.{position}.Value"), value));
        }
        params
    }
}

/// The table: a provider claiming no domain, `SPIFFE` providers claiming domains of one, two
/// and several labels, descriptions present and absent, and tag counts from none to several.
const DELETED: &[Deleted] = &[
    Deleted {
        name: "PathsOnly",
        scheme: "NONE",
        domain: None,
        description: None,
        tags: &[],
    },
    Deleted {
        name: "PaymentsProd",
        scheme: "SPIFFE",
        domain: Some("payments.example.com"),
        description: Some("The payments fleet's issuer"),
        tags: &[("env", "prod")],
    },
    Deleted {
        name: "single-label",
        scheme: "SPIFFE",
        domain: Some("example"),
        description: None,
        tags: &[("zeta", "last"), ("alpha", "first")],
    },
    Deleted {
        name: "deep.named_provider-9",
        scheme: "SPIFFE",
        domain: Some("a.b.c.d.prod.example.org"),
        description: Some("Nested trust domain"),
        tags: &[("team", "platform"), ("env", "dev")],
    },
];

/// The ARN a provider named `name` in `collection` carries.
fn expected_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-provider/{name}")
}

/// Create the provider `case` names and answer the `ProviderId` it was minted.
async fn create(router: &MultiServiceRouter, case_name: &str, case: &Deleted) -> String {
    let params = case.params();
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case_name:?}: the fixture create must be served, got {status} with body {body}"
    );
    element(&body, "ProviderId")
}

/// Delete the provider at `arn`, asserting the submit is served, and answer the
/// `DeletionTaskId` it hands back.
async fn delete(router: &MultiServiceRouter, case_name: &str, arn: &str) -> String {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    let (status, body) = call(
        router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case_name:?}: expected HTTP 200 from the delete, got {status} with body {body}"
    );
    let deletion_task_id = element(&body, "DeletionTaskId");
    // `DeletionTaskIdType` is modelled len 1..1000
    // (`smithy_query(query="operation", operation="DeleteWorkloadIdentityProvider")`).
    assert!(
        (1..=1000).contains(&deletion_task_id.chars().count()),
        "case {case_name:?}: expected a DeletionTaskId of 1..1000 characters, got \
         {deletion_task_id:?}"
    );
    deletion_task_id
}

/// Read the provider at `arn`, answering the status and body of the read.
async fn read(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    call(
        router,
        "GetWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

/// Read the status of the deletion `deletion_task_id` names.
async fn deletion_status(
    router: &MultiServiceRouter,
    deletion_task_id: &str,
) -> (u16, String) {
    let params = vec![param("DeletionTaskId", deletion_task_id)];
    call(
        router,
        "GetWorkloadIdentityProviderDeletionStatus",
        &borrowed(&params),
    )
    .await
}

// ---------------------------------------------------------------------------
// What the delete gives up
// ---------------------------------------------------------------------------

/// RULE: the delete forgets the provider its ARN named, so the read of that ARN reports no
/// provider and the name is free — and a provider created under the freed name is a NEW
/// provider, which carries an id no earlier provider of the account carried.
#[tokio::test]
async fn a_deleted_provider_is_forgotten_and_its_name_mints_a_new_provider() {
    let router = router();
    let mut minted: Vec<String> = Vec::new();
    let mut tokens: Vec<String> = Vec::new();

    for case in DELETED {
        let case_name = case.name;
        let arn = expected_arn(account_id(), case.name);
        let held_id = create(&router, case_name, case).await;
        minted.push(held_id.clone());

        let deletion_task_id = delete(&router, case_name, &arn).await;
        assert!(
            !tokens.contains(&deletion_task_id),
            "case {case_name:?}: every submit must mint its own token, got the held \
             {deletion_task_id:?}"
        );
        tokens.push(deletion_task_id);

        // The provider is gone: the ARN it was held under names no provider at all.
        let (status, body) = read(&router, &arn).await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case_name:?}: expected the deleted provider to be gone, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case_name:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );

        // The name — and the domain the provider claimed — are free, so the same create is
        // served again, and what it creates is a DIFFERENT provider.
        let fresh_id = create(&router, case_name, case).await;
        assert!(
            !minted.contains(&fresh_id),
            "case {case_name:?}: expected the provider created under the freed name to carry \
             an id of its own, got the held {fresh_id:?}"
        );
        minted.push(fresh_id.clone());

        // It reads back under the SAME ARN — the name decides the ARN — with the new id.
        let (status, body) = read(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case_name:?}: expected the provider created again to read back, got \
             {status}: {body}"
        );
        assert_eq!(
            element(&body, "ProviderId"),
            fresh_id,
            "case {case_name:?}: expected the new provider's own id, got {body}"
        );
        assert_eq!(
            optional(&body, "WorkloadIdentityDomain").as_deref(),
            case.domain,
            "case {case_name:?}: expected the domain claimed again, got {body}"
        );
    }
}

/// RULE: a domain roots the identifiers of at most one provider, so once the provider
/// claiming it is deleted the domain is claimable by a provider of ANOTHER name.
#[tokio::test]
async fn a_deleted_providers_domain_is_claimable_again() {
    let router = router();
    // The rows span the domain shapes the rule holds over: one label, two, and several.
    for (index, domain) in ["example", "payments.example.com", "a.b.prod.example.org"]
        .iter()
        .enumerate()
    {
        let holder = format!("Holder{index}");
        let newcomer = format!("Newcomer{index}");
        let claim = |name: &str| {
            vec![
                param("ProviderName", name),
                param("Scheme", "SPIFFE"),
                param("WorkloadIdentityDomain", domain),
            ]
        };
        let params = claim(&holder);
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {domain:?}: the fixture create must be served, got {status}: {body}"
        );

        let arn = expected_arn(account_id(), &holder);
        delete(&router, domain, &arn).await;

        let params = claim(&newcomer);
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {domain:?}: expected the freed domain to be claimable, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "ProviderName"),
            newcomer,
            "case {domain:?}: expected the newcomer to hold the domain, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// Deletes of what nothing is held under
// ---------------------------------------------------------------------------

/// RULE: "a provider that does not exist returns NoSuchEntityException rather than success,
/// so a mis-addressed ARN cannot read as a completed delete" — the refusal records no
/// deletion and hands back no token, and the provider the collection does hold is untouched.
#[tokio::test]
async fn a_delete_of_an_arn_nothing_is_held_under_is_refused() {
    let router = router();
    let held = &DELETED[1];
    let held_id = create(&router, "the held provider", held).await;
    let held_arn = expected_arn(account_id(), held.name);

    // The rows span what the rule generalises over: a name nothing is held under, another
    // collection's ARN, the held name in another case, an ARN of another IAM resource type,
    // and the held provider's own ARN once its deletion has been submitted.
    let rows = [
        (
            "a name nothing is held under",
            expected_arn(account_id(), "Absent"),
        ),
        (
            "another collection's ARN",
            expected_arn("o-a1b2c3d4e5", held.name),
        ),
        (
            "the held name in another case",
            expected_arn(account_id(), &held.name.to_lowercase()),
        ),
        (
            "an ARN of another resource type",
            format!("arn:aws:iam::{}:saml-provider/{}", account_id(), held.name),
        ),
    ];
    for (case_name, arn) in &rows {
        let params = vec![param("WorkloadIdentityProviderArn", arn)];
        let (status, body) = call(
            &router,
            "DeleteWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case_name:?}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with body \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case_name:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );
        assert!(
            !body.contains("DeletionTaskId"),
            "case {case_name:?}: a refused delete must record no deletion, got {body}"
        );
    }

    // The provider the collection holds was left exactly as it was.
    let (status, body) = read(&router, &held_arn).await;
    assert_eq!(
        status, 200,
        "expected the held provider to survive every refused delete, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "ProviderId"),
        held_id,
        "expected the held provider to be untouched, got {body}"
    );

    // And a second delete of a provider already deleted is the same refusal: the first one
    // is what deleted it.
    delete(&router, "the held provider", &held_arn).await;
    let case_name = "a provider already deleted";
    let params = vec![param("WorkloadIdentityProviderArn", &held_arn)];
    let (status, body) = call(
        &router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, NO_SUCH_ENTITY_STATUS,
        "case {case_name:?}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        NO_SUCH_ENTITY_CODE,
        "case {case_name:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
    );
}

// ---------------------------------------------------------------------------
// The deletion a caller polls
// ---------------------------------------------------------------------------

/// RULE: the token the submit answers names a deletion the account HOLDS — the status read
/// reports the ARN of the provider the deletion applied to, and the deletion is `IN_PROGRESS`
/// until the instant it is due and `SUCCEEDED` from then on.
#[tokio::test]
async fn a_submitted_deletion_is_reported_in_flight_and_then_done() {
    let router = router();
    let mut submitted: Vec<(&str, String, String)> = Vec::new();

    for case in DELETED {
        let case_name = case.name;
        let arn = expected_arn(account_id(), case.name);
        create(&router, case_name, case).await;
        let deletion_task_id = delete(&router, case_name, &arn).await;

        // The deletion is in flight the instant it is submitted: the span it is due after is
        // never zero, so the caller that polls straight away sees the transient state.
        let (status, body) = deletion_status(&router, &deletion_task_id).await;
        assert_eq!(
            status, 200,
            "case {case_name:?}: expected the submitted deletion to be readable, got {status}: \
             {body}"
        );
        assert_eq!(
            element(&body, "WorkloadIdentityProviderArn"),
            arn,
            "case {case_name:?}: expected the deletion to name the provider it applied to, got \
             {body}"
        );
        assert_eq!(
            element(&body, "Status"),
            state::DELETION_TASK_STATUS_IN_PROGRESS,
            "case {case_name:?}: expected the deletion to be in flight, got {body}"
        );

        submitted.push((case_name, arn, deletion_task_id));
    }

    // Wait for the CONDITION the clock owes, re-reading until it holds or a deadline far
    // past the span the emulator gives the deletion passes.
    let deadline = Instant::now()
        + Duration::from_secs(
            u64::try_from(state::WORKLOAD_IDENTITY_PROVIDER_DELETION_SECONDS)
                .expect("the deletion span is a positive number of seconds")
                * 20
                + 30,
        );
    for (case_name, arn, deletion_task_id) in &submitted {
        loop {
            let (status, body) = deletion_status(&router, deletion_task_id).await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: expected the deletion to stay readable, got {status}: \
                 {body}"
            );
            let reported = element(&body, "Status");
            if reported == state::DELETION_TASK_STATUS_SUCCEEDED {
                assert_eq!(
                    element(&body, "WorkloadIdentityProviderArn"),
                    *arn,
                    "case {case_name:?}: expected the finished deletion to name the same \
                     provider, got {body}"
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case_name:?}: expected the deletion the clock owed to be done, it still \
                 reports {reported:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// RULE: a token the account holds no deletion under names no deletion to report, whatever
/// the token looks like — it is refused `NoSuchEntity` (HTTP 404).
#[tokio::test]
async fn a_status_read_of_a_token_nothing_is_held_under_is_refused() {
    let router = router();
    let case = &DELETED[0];
    let arn = expected_arn(account_id(), case.name);
    create(&router, case.name, case).await;
    let held = delete(&router, case.name, &arn).await;

    // The rows span what the rule generalises over: a token of the shape this service mints
    // that it never minted, one character short of a token it did mint, a token with
    // something appended, and a value of another shape entirely.
    let rows = [
        ("a uuid nothing was minted for", "00000000-0000-0000-0000-000000000000".to_string()),
        ("a held token cut short", held[..held.len() - 1].to_string()),
        ("a held token with a tail", format!("{held}0")),
        ("a value of another shape", "task/aws-service-role/x/y/z".to_string()),
    ];
    for (case_name, token) in rows {
        let (status, body) = deletion_status(&router, &token).await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case_name:?}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with body \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case_name:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );
    }

    // The token the submit DID answer still reports its deletion, so the rows above are
    // refused for naming no deletion rather than because nothing is readable.
    let (status, body) = deletion_status(&router, &held).await;
    assert_eq!(
        status, 200,
        "expected the submitted deletion to still be readable, got {status}: {body}"
    );
}
