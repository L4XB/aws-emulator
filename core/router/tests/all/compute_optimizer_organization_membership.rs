// SPDX-License-Identifier: CC0-1.0

//! Compute Optimizer's organization-facing surfaces over the organization AWS Organizations
//! records, both services mounted on one engine and driven only over the wire.
//!
//! RULE: WHICH accounts an organization holds, and whether an account manages one, is AWS
//! Organizations' record — no operation of the Compute Optimizer API creates a member account
//! — so every Compute Optimizer surface served only to an organization's management account
//! (the reader of the organization's enrollment statuses, the organization-wide
//! `includeMemberAccounts`, and a preference at the organization-level scope) is decided from
//! that service's record AT THE INSTANT of the request: refused with the modelled HTTP 400
//! `InvalidParameterValueException` while that service records no organization this account
//! created, served once it does, and refused again once that organization is gone. The member
//! accounts the statuses reader reports are that organization's roster minus its management
//! account, whose own enrollment `GetEnrollmentStatus` reports instead.
//!
//! Only a cross-service suite can pin this: the membership lives in the Organizations store,
//! the surfaces are Compute Optimizer's, and the client that creates the organization and then
//! reads those surfaces uses both wires. Both services are mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them, and every call goes over the wire each service
//! publishes (`awsJson1_1` with an `X-Amz-Target` for Organizations, `awsJson1_0` with one for
//! Compute Optimizer).
//!
//! The rows span what the rule generalises over: which Compute Optimizer surface is driven,
//! over the whole `OrganizationFeatureSet` catalogue the organization can be created with —
//! which the rule does not depend on — and in both directions, an organization created and
//! then deleted.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region both control planes are addressed in. Organization membership is
/// organization-wide, so the Region selects nothing; one is needed because the credential
/// scope is what routes a request.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefix AWS Organizations routes on (that crate's `OPERATIONS.md`).
const ORGANIZATIONS_TARGET_PREFIX: &str = "AWSOrganizationsV20161128";

/// The `X-Amz-Target` prefix Compute Optimizer routes on (that crate's `OPERATIONS.md`).
const COMPUTE_OPTIMIZER_TARGET_PREFIX: &str = "ComputeOptimizerService";

/// The `OrganizationFeatureSet` values an organization can be created with
/// (`smithy_query(query="shape",shape="OrganizationFeatureSet")`): the rule under test holds
/// whichever of them the organization was created with, so every row is driven over each.
const FEATURE_SETS: &[&str] = &["ALL", "CONSOLIDATED_BILLING"];

/// The refusal Compute Optimizer answers a caller that manages no organization when it asks
/// for its organization's enrollment statuses, spelled out here because the wording is the
/// requirement.
const NOT_A_MANAGEMENT_ACCOUNT_MESSAGE: &str =
    "You can't get enrollment statuses for member accounts of an organization. This might be \
     because you aren't a user of an organization account, or you aren't the management \
     account or delegated administrator of the organization.";

/// The refusal it answers the organization-wide `includeMemberAccounts` and the
/// organization-level preference scope with, likewise spelled out.
const INCLUDE_MEMBER_ACCOUNTS_MESSAGE: &str = "Cannot include member accounts. This could be \
     because you are not an AWS Organization user or you are not the master account in the \
     organization.";

/// One Compute Optimizer surface served only to an organization's management account: the
/// operation, the request it is driven with, and the refusal it carries while the caller
/// manages no organization.
struct Surface {
    /// The operation this row drives.
    operation: &'static str,
    /// The body it carries.
    request: fn() -> Value,
    /// The message the modelled 400 carries while AWS Organizations records no organization
    /// this account manages.
    refusal: &'static str,
}

/// Every surface this suite drives, each over both wires in both directions.
fn surfaces() -> Vec<Surface> {
    vec![
        Surface {
            operation: "GetEnrollmentStatusesForOrganization",
            request: || json!({}),
            refusal: NOT_A_MANAGEMENT_ACCOUNT_MESSAGE,
        },
        Surface {
            operation: "UpdateEnrollmentStatus",
            request: || json!({"status": "Active", "includeMemberAccounts": true}),
            refusal: INCLUDE_MEMBER_ACCOUNTS_MESSAGE,
        },
        Surface {
            operation: "PutRecommendationPreferences",
            request: || {
                json!({
                    "resourceType": "Ec2Instance",
                    "scope": {"name": "Organization", "value": "ALL_ACCOUNTS"},
                    "lookBackPeriod": "DAYS_93",
                })
            },
            refusal: INCLUDE_MEMBER_ACCOUNTS_MESSAGE,
        },
        Surface {
            operation: "GetRecommendationPreferences",
            request: || {
                json!({
                    "resourceType": "Ec2Instance",
                    "scope": {"name": "Organization", "value": "ALL_ACCOUNTS"},
                })
            },
            refusal: INCLUDE_MEMBER_ACCOUNTS_MESSAGE,
        },
        Surface {
            operation: "DeleteRecommendationPreferences",
            request: || {
                json!({
                    "resourceType": "Ec2Instance",
                    "scope": {"name": "Organization", "value": "ALL_ACCOUNTS"},
                    "recommendationPreferenceNames": ["LookBackPeriodPreference"],
                })
            },
            refusal: INCLUDE_MEMBER_ACCOUNTS_MESSAGE,
        },
    ]
}

/// What one call answered: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// Assert this answer is the operation's success.
    fn assert_served(&self, case: &str) {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected the surface to be served, got {}: {}",
            self.status, self.body
        );
    }

    /// Assert this answer is the modelled 400 `InvalidParameterValueException` carrying
    /// `message`.
    fn assert_refused(&self, case: &str, message: &str) {
        assert_eq!(
            self.status, 400,
            "case {case:?}: expected the modelled 400, got {}: {}",
            self.status, self.body
        );
        assert!(
            self.body["__type"]
                .as_str()
                .unwrap_or_default()
                .contains("InvalidParameterValueException"),
            "case {case:?}: expected InvalidParameterValueException, got {}",
            self.body
        );
        assert_eq!(
            self.body["message"].as_str().unwrap_or_default(),
            message,
            "case {case:?}: expected the service's own wording, got {}",
            self.body
        );
    }
}

/// Compute Optimizer and AWS Organizations on one engine, exactly as `core/router/src/lib.rs`
/// mounts them.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// Both services on one fresh engine, and nothing else: the account this emulator presents
    /// belongs to no organization at all, which is what a mount leaves — AWS Organizations is
    /// opt-in per account.
    fn mounted() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These callers sign nothing, so they must not be refused for it; the credential scope
        // below is what routes each request and names its Region.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_computeoptimizer_computeoptimizerservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                engine,
            ),
        );
        Self { router }
    }

    /// One AWS Organizations `awsJson1_1` call, routed by its `X-Amz-Target`.
    async fn organizations(&self, operation: &str, body: &Value) -> Answer {
        self.call(
            "organizations",
            "application/x-amz-json-1.1",
            &format!("{ORGANIZATIONS_TARGET_PREFIX}.{operation}"),
            body,
        )
        .await
    }

    /// One Compute Optimizer `awsJson1_0` call, routed by its `X-Amz-Target`.
    async fn compute_optimizer(&self, operation: &str, body: &Value) -> Answer {
        self.call(
            "compute-optimizer",
            "application/x-amz-json-1.0",
            &format!("{COMPUTE_OPTIMIZER_TARGET_PREFIX}.{operation}"),
            body,
        )
        .await
    }

    /// Dispatch one request and read the answer off it.
    async fn call(
        &self,
        signing_name: &str,
        content_type: &str,
        target: &str,
        body: &Value,
    ) -> Answer {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", content_type)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=not-verified"
                ),
            )
            .header("x-amz-target", target)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer { status, body }
    }

    /// Create the organization this account manages, over AWS Organizations' own wire, and
    /// answer the management account id it reports.
    async fn create_organization(&self, case: &str, feature_set: &str) -> String {
        let answer = self
            .organizations("CreateOrganization", &json!({"FeatureSet": feature_set}))
            .await;
        answer.assert_served(case);
        answer.body["Organization"]["MasterAccountId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a created organization names its management account, got {}",
                    answer.body
                )
            })
            .to_string()
    }

    /// Delete the organization this account manages, over the same wire.
    async fn delete_organization(&self, case: &str) {
        let answer = self.organizations("DeleteOrganization", &json!({})).await;
        answer.assert_served(case);
    }

    /// Opt the account in to Compute Optimizer: its OWN enrollment, which no organization is
    /// needed for and which the preference surfaces require.
    async fn opt_in(&self, case: &str) {
        let answer = self
            .compute_optimizer(
                "UpdateEnrollmentStatus",
                &json!({"status": "Active", "includeMemberAccounts": false}),
            )
            .await;
        answer.assert_served(case);
    }
}

/// Each organization-facing surface is refused while AWS Organizations records no organization
/// this account created, served once it records one, and refused again once that organization
/// is deleted — the whole round trip over both wires, for every feature set an organization can
/// be created with.
#[tokio::test]
async fn the_organization_surfaces_follow_the_recorded_organization() {
    for feature_set in FEATURE_SETS {
        for surface in surfaces() {
            let case = format!("{} under FeatureSet={feature_set}", surface.operation);
            // One emulator per row: the surfaces write (an enrollment, a preference), so a row
            // is driven against a store no other row has touched.
            let emulator = Emulator::mounted();
            emulator.opt_in(&case).await;

            let before = emulator
                .compute_optimizer(surface.operation, &(surface.request)())
                .await;
            before.assert_refused(&format!("{case} before the organization"), surface.refusal);

            emulator.create_organization(&case, feature_set).await;
            let during = emulator
                .compute_optimizer(surface.operation, &(surface.request)())
                .await;
            during.assert_served(&format!("{case} with the organization recorded"));

            emulator.delete_organization(&case).await;
            let after = emulator
                .compute_optimizer(surface.operation, &(surface.request)())
                .await;
            after.assert_refused(&format!("{case} after the organization went"), surface.refusal);
        }
    }
}

/// The accounts the statuses reader reports are the organization's roster minus its management
/// account: an organization holding its management account alone is served an EMPTY list of
/// member accounts rather than a row for the caller itself — and the account's own enrollment,
/// which `GetEnrollmentStatus` reports, confirms and counts no member account either, so no
/// member account is invented by creating an organization.
#[tokio::test]
async fn the_management_account_is_no_member_row_of_its_own_organization() {
    for feature_set in FEATURE_SETS {
        let case = format!("an organization under FeatureSet={feature_set}");
        let emulator = Emulator::mounted();
        let management_account = emulator.create_organization(&case, feature_set).await;
        emulator.opt_in(&case).await;

        let statuses = emulator
            .compute_optimizer("GetEnrollmentStatusesForOrganization", &json!({}))
            .await;
        statuses.assert_served(&case);
        let reported = statuses.body["accountEnrollmentStatuses"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            reported.is_empty(),
            "case {case:?}: an organization holding only its management account ({management_account}) \
             holds no member account, got {}",
            statuses.body
        );

        let own = emulator
            .compute_optimizer("GetEnrollmentStatus", &json!({}))
            .await;
        own.assert_served(&case);
        assert_eq!(
            own.body["status"], "Active",
            "case {case:?}: the account's own enrollment is what it wrote, got {}",
            own.body
        );
        assert_eq!(
            own.body["memberAccountsEnrolled"],
            json!(false),
            "case {case:?}: an organization with no member account confirms none enrolled, got {}",
            own.body
        );
        assert_eq!(
            own.body["numberOfMemberAccountsOptedIn"],
            json!(0),
            "case {case:?}: an organization with no member account counts none opted in, got {}",
            own.body
        );
    }
}
