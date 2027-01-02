// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of `ListStandardsControlAssociations`: whether one security
//! control is enabled or disabled in each standard the caller's hub has enabled.
//!
//! RULE: the call reports one association per enabled standards subscription whose own
//! control set addresses the named control — the standard's ARN, the control's
//! standard-agnostic id and ARN, the status that subscription holds for the control,
//! and the standard's own published text for it — omitting every subscription whose
//! controls are not updatable yet, paged by `MaxResults`/`NextToken`.
//!
//! The expectation is not a second copy of the control catalog: which standard publishes
//! which control is read back from `DescribeStandardsControls`, the operation that
//! reports a subscription's own controls, so the two reads of one hub cannot disagree.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter`, so a
//! route, a status code or a serialized member that is wrong on the wire fails here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The account every emulated caller presents.
const ACCOUNT_ID: &str = "000000000000";

/// The Region most cases sign for.
const REGION: &str = "us-east-1";

/// A second Region, so "a hub belongs to one account AND Region" is observable.
const OTHER_REGION: &str = "eu-west-1";

/// The client-input error the CSPM surface declares for a request it will not accept.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// How long a wait on a transition the clock owes may take before a case gives up: far
/// longer than any span the service owes, so a loaded host is not a failure.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// One published standard of the catalog, named the way `BatchEnableStandards` names it.
///
/// Source: the AWS Security Hub user guide's "Security Hub standards reference" (the
/// `standards/<slug>/v/<version>` ARNs); the CIS AWS Foundations Benchmark v1.2.0 entry
/// kept the partition-wide `ruleset/` form that predates them.
struct StandardRow {
    slug: &'static str,
    version: &'static str,
    partition_wide_ruleset: bool,
}

/// Every standard of the published catalog, so the hub under test has each one enabled
/// and no standard is left out of the association set.
const STANDARDS: [StandardRow; 15] = [
    StandardRow {
        slug: "ai-security-best-practices",
        version: "1.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "aws-foundational-security-best-practices",
        version: "1.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "aws-resource-tagging-standard",
        version: "1.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "azure-foundational-security-best-practices",
        version: "1.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "cis-aws-foundations-benchmark",
        version: "1.2.0",
        partition_wide_ruleset: true,
    },
    StandardRow {
        slug: "cis-aws-foundations-benchmark",
        version: "1.4.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "cis-aws-foundations-benchmark",
        version: "3.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "cis-aws-foundations-benchmark",
        version: "5.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "cis-azure-foundations-benchmark",
        version: "4.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "cis-gcp-foundation-benchmark",
        version: "4.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "cri-profile",
        version: "2.2.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "nist-800-171",
        version: "2.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "nist-800-53",
        version: "5.0.0",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "pci-dss",
        version: "3.2.1",
        partition_wide_ruleset: false,
    },
    StandardRow {
        slug: "pci-dss",
        version: "4.0.1",
        partition_wide_ruleset: false,
    },
];

impl StandardRow {
    /// The ARN of the standard itself, which `BatchEnableStandards` names it by.
    fn standards_arn(&self, region: &str) -> String {
        if self.partition_wide_ruleset {
            format!(
                "arn:aws:securityhub:::ruleset/{}/v/{}",
                self.slug, self.version
            )
        } else {
            format!(
                "arn:aws:securityhub:{region}::standards/{}/v/{}",
                self.slug, self.version
            )
        }
    }

    /// The ARN of the caller's subscription to this standard.
    fn subscription_arn(&self, region: &str) -> String {
        format!(
            "arn:aws:securityhub:{region}:{ACCOUNT_ID}:subscription/{}/v/{}",
            self.slug, self.version
        )
    }

    /// The ARN of one control of the caller's subscription to this standard.
    fn control_arn(&self, region: &str, control_id: &str) -> String {
        format!(
            "arn:aws:securityhub:{region}:{ACCOUNT_ID}:control/{}/v/{}/{control_id}",
            self.slug, self.version
        )
    }
}

/// The standard-agnostic ARN a security control is addressed by, which the summary
/// reports and which the call also accepts in place of the id.
fn security_control_arn(region: &str, security_control_id: &str) -> String {
    format!("arn:aws:securityhub:{region}:{ACCOUNT_ID}:security-control/{security_control_id}")
}

/// One emulator with the Security Hub service mounted, driven over HTTP.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Dispatch one request signed for `region` and return `(status, parsed body)`.
    async fn call(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{region}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn enable_in(&self, region: &str) -> (u16, Value) {
        self.call(region, "POST", "/accounts", Some(json!({}))).await
    }

    async fn enable_standards_in(&self, region: &str, standards_arns: &[String]) -> (u16, Value) {
        let requests: Vec<Value> = standards_arns
            .iter()
            .map(|arn| json!({ "StandardsArn": arn }))
            .collect();
        self.call(
            region,
            "POST",
            "/standards/register",
            Some(json!({ "StandardsSubscriptionRequests": requests })),
        )
        .await
    }

    async fn describe_controls_in(&self, region: &str, subscription_arn: &str) -> (u16, Value) {
        self.call(
            region,
            "GET",
            &format!("/standards/controls/{subscription_arn}?MaxResults=100"),
            None,
        )
        .await
    }

    async fn update_control_in(
        &self,
        region: &str,
        control_arn: &str,
        body: Value,
    ) -> (u16, Value) {
        self.call(
            region,
            "PATCH",
            &format!("/standards/control/{control_arn}"),
            Some(body),
        )
        .await
    }

    async fn enabled_standards_in(&self, region: &str) -> (u16, Value) {
        self.call(region, "POST", "/standards/get", Some(json!({}))).await
    }

    /// `ListStandardsControlAssociations` with the query string spelled out, so a case
    /// can also send one that leaves the required parameter out.
    async fn list_associations_with_query(&self, region: &str, query: &str) -> (u16, Value) {
        let path = if query.is_empty() {
            "/associations".to_string()
        } else {
            format!("/associations?{query}")
        };
        self.call(region, "GET", &path, None).await
    }

    async fn list_associations(&self, region: &str, identifier: &str) -> (u16, Value) {
        self.list_associations_with_query(region, &format!("SecurityControlId={identifier}"))
            .await
    }

    /// A harness whose `REGION` hub has every published standard enabled, waited until
    /// each subscription reports its controls.
    async fn every_standard_ready() -> Self {
        let harness = Self::new();
        let (status, body) = harness.enable_in(REGION).await;
        assert_eq!(
            status, 200,
            "case enabling the hub: expected 200, got {status} with {body}"
        );
        // `StandardsSubscriptionRequests` is `@length(min: 1, max: 25)`, so the whole
        // catalog fits in one batch.
        let arns: Vec<String> = STANDARDS
            .iter()
            .map(|standard| standard.standards_arn(REGION))
            .collect();
        let (status, body) = harness.enable_standards_in(REGION, &arns).await;
        assert_eq!(
            status, 200,
            "case enabling every standard: expected 200, got {status} with {body}"
        );
        for standard in &STANDARDS {
            harness
                .wait_until_controls_are_reported(REGION, &standard.subscription_arn(REGION))
                .await;
        }
        harness
    }

    /// Look at `DescribeStandardsControls` until the subscription reports its controls —
    /// its `PENDING` -> `READY` transition has then been materialised — or
    /// [`SETTLE_DEADLINE`] passes. The wait is on the CONDITION, never on a fixed pause,
    /// so it ends as soon as the transition the enabling call owes falls due, whatever
    /// speed the host runs at.
    async fn wait_until_controls_are_reported(&self, region: &str, subscription_arn: &str) {
        let started = std::time::Instant::now();
        loop {
            let (status, body) = self.describe_controls_in(region, subscription_arn).await;
            assert_eq!(
                status, 200,
                "case {subscription_arn}: DescribeStandardsControls expected 200, got {status} \
                 with {body}"
            );
            if !controls_of(&body).is_empty() {
                return;
            }
            assert!(
                started.elapsed() < SETTLE_DEADLINE,
                "case {subscription_arn}: expected the subscription to report its controls once \
                 the transition it owes fell due, last read {body}"
            );
            tokio::task::yield_now().await;
        }
    }

    /// Which control ids each enabled standard of `REGION` publishes, read back from
    /// `DescribeStandardsControls` so the expectation is the emulator's own answer about
    /// the subscription rather than a second copy of the catalog.
    async fn published_controls(&self) -> BTreeMap<String, BTreeSet<String>> {
        let mut published = BTreeMap::new();
        for standard in &STANDARDS {
            let (status, body) = self
                .describe_controls_in(REGION, &standard.subscription_arn(REGION))
                .await;
            assert_eq!(
                status, 200,
                "case {}: DescribeStandardsControls expected 200, got {status} with {body}",
                standard.slug
            );
            let ids: BTreeSet<String> = controls_of(&body)
                .iter()
                .map(|control| member(control, "ControlId"))
                .collect();
            published.insert(standard.standards_arn(REGION), ids);
        }
        published
    }
}

/// The `Controls` of a `DescribeStandardsControls` response.
fn controls_of(body: &Value) -> Vec<Value> {
    body["Controls"]
        .as_array()
        .unwrap_or_else(|| panic!("Controls must be a list: {body}"))
        .clone()
}

/// The `StandardsControlAssociationSummaries` of a response.
fn summaries_of(body: &Value) -> Vec<Value> {
    body["StandardsControlAssociationSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("StandardsControlAssociationSummaries must be a list: {body}"))
        .clone()
}

/// A string member of an object, or the empty string when it is absent.
fn member(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

/// The `StandardsArn`s a response associated the control with.
fn associated_standards(body: &Value) -> BTreeSet<String> {
    summaries_of(body)
        .iter()
        .map(|summary| member(summary, "StandardsArn"))
        .collect()
}

/// The error code of a refusal body, whichever casing the envelope uses.
fn error_code(body: &Value) -> String {
    body["Code"]
        .as_str()
        .or_else(|| body["code"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The message of a refusal body, whichever casing the envelope uses.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The security controls these cases ask about, chosen to span what the rule
/// generalises over: a control several standards publish, a control exactly one
/// standard publishes, a control of a non-AWS provider, a customizable control and one
/// that no enabled standard publishes at all. The ids are `SecurityControlId`s of this
/// service's published control catalog (`smithy_query(query="doc",
/// shape="SecurityControlDefinition")` describes the shape they are reported in).
const CONTROL_IDS: [&str; 6] = [
    "S3.1",
    "Bedrock.1",
    "AzureStorage.1",
    "EC2.52",
    "IAM.7",
    "SageMaker.3",
];

/// RULE: a control is reported as an association of every enabled standard whose own
/// control set addresses it, and of no other standard — with the standard's own
/// published text for the control and the status that subscription holds for it.
#[tokio::test]
async fn a_control_is_reported_in_each_enabled_standard_that_publishes_it() {
    let harness = Harness::every_standard_ready().await;
    let published = harness.published_controls().await;

    for control_id in CONTROL_IDS {
        let expected: BTreeSet<String> = published
            .iter()
            .filter(|(_, ids)| ids.contains(control_id))
            .map(|(standards_arn, _)| standards_arn.clone())
            .collect();
        assert!(
            !expected.is_empty(),
            "case {control_id}: this case only says something while some enabled standard \
             publishes the control, and none does"
        );

        let (status, body) = harness.list_associations(REGION, control_id).await;
        assert_eq!(
            status, 200,
            "case {control_id}: expected 200, got {status} with {body}"
        );
        let actual = associated_standards(&body);
        assert_eq!(
            actual, expected,
            "case {control_id}: expected the standards that publish it {expected:?}, got {actual:?}"
        );
        assert!(
            body["NextToken"].is_null(),
            "case {control_id}: the whole set fits in one page, got {body}"
        );

        for summary in summaries_of(&body) {
            let standards_arn = member(&summary, "StandardsArn");
            let case = format!("{control_id} in {standards_arn}");
            assert_eq!(
                member(&summary, "SecurityControlId"),
                control_id,
                "case {case}: the summary reports the control asked about, got {summary}"
            );
            assert_eq!(
                member(&summary, "SecurityControlArn"),
                security_control_arn(REGION, control_id),
                "case {case}: expected the control's standard-agnostic ARN, got {summary}"
            );
            assert_eq!(
                member(&summary, "AssociationStatus"),
                "ENABLED",
                "case {case}: enabling a standard enables its controls, got {summary}"
            );
            assert!(
                !member(&summary, "UpdatedAt").is_empty(),
                "case {case}: the association carries the instant its status was last set, \
                 got {summary}"
            );
            // `UpdatedAt` targets `Timestamp`, which the model marks
            // `@timestampFormat("date-time")`, so it travels as an RFC 3339 string and
            // never as an epoch number.
            let updated_at = member(&summary, "UpdatedAt");
            assert!(
                DateTime::from_str(&updated_at, Format::DateTime).is_ok(),
                "case {case}: expected UpdatedAt as an RFC 3339 date-time, got \
                 {updated_at:?} in {summary}"
            );
            assert!(
                summary["UpdatedReason"].is_null(),
                "case {case}: nobody has changed the control's status, so there is no reason \
                 to report, got {summary}"
            );

            // The standard's own published text for the control, as the operation that
            // reports that subscription's controls gives it.
            let standard = STANDARDS
                .iter()
                .find(|standard| standard.standards_arn(REGION) == standards_arn)
                .unwrap_or_else(|| panic!("case {case}: an unknown standard was reported"));
            let (_, controls) = harness
                .describe_controls_in(REGION, &standard.subscription_arn(REGION))
                .await;
            let control = controls_of(&controls)
                .into_iter()
                .find(|control| member(control, "ControlId") == control_id)
                .unwrap_or_else(|| panic!("case {case}: the standard must publish the control"));
            for (summary_member, control_member) in [
                ("StandardsControlTitle", "Title"),
                ("StandardsControlDescription", "Description"),
            ] {
                let expected = member(&control, control_member);
                let actual = member(&summary, summary_member);
                assert_eq!(
                    actual, expected,
                    "case {case}: expected {summary_member} to be the standard's own \
                     {control_member} {expected:?}, got {actual:?}"
                );
            }
        }
    }
}

/// RULE: the control may be named by its id or by its standard-agnostic ARN — "the
/// control (identified with SecurityControlId, SecurityControlArn, or a mix of both
/// parameters)" — and both name the same control, so both answer the same associations.
#[tokio::test]
async fn the_control_may_be_named_by_its_id_or_by_its_arn() {
    let harness = Harness::every_standard_ready().await;
    for control_id in CONTROL_IDS {
        let (by_id_status, by_id) = harness.list_associations(REGION, control_id).await;
        let arn = security_control_arn(REGION, control_id);
        let (by_arn_status, by_arn) = harness.list_associations(REGION, &arn).await;
        assert_eq!(
            by_id_status, by_arn_status,
            "case {control_id}: expected the ARN form to be answered like the id form, got \
             {by_arn_status} against {by_id_status}"
        );
        assert_eq!(
            by_arn, by_id,
            "case {control_id}: expected the ARN form to answer {by_id}, got {by_arn}"
        );
    }
}

/// RULE: the association reports the status the SUBSCRIPTION holds for the control, so
/// disabling the control in one standard reports that standard's association as
/// `DISABLED` with the reason the change carried — and leaves every other standard's
/// association for the same control as it was.
#[tokio::test]
async fn disabling_a_control_in_one_standard_changes_that_standards_association() {
    let harness = Harness::every_standard_ready().await;
    let control_id = "S3.1";
    let reason = "Compensating control in place";

    let (status, before) = harness.list_associations(REGION, control_id).await;
    assert_eq!(
        status, 200,
        "case before the change: expected 200, got {status} with {before}"
    );
    let standards = associated_standards(&before);
    assert!(
        standards.len() > 1,
        "case before the change: this case needs the control in more than one standard, got \
         {standards:?}"
    );

    // The standard whose association is changed, and the ones that must not move.
    let changed = STANDARDS
        .iter()
        .find(|standard| {
            standard.slug == "aws-foundational-security-best-practices"
                && standards.contains(&standard.standards_arn(REGION))
        })
        .expect("the foundational standard publishes this control");
    let (status, body) = harness
        .update_control_in(
            REGION,
            &changed.control_arn(REGION, control_id),
            json!({ "ControlStatus": "DISABLED", "DisabledReason": reason }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case disabling the control: expected 200, got {status} with {body}"
    );

    let (status, after) = harness.list_associations(REGION, control_id).await;
    assert_eq!(
        status, 200,
        "case after the change: expected 200, got {status} with {after}"
    );
    assert_eq!(
        associated_standards(&after),
        standards,
        "case after the change: disabling a control does not end its association, got {after}"
    );
    for summary in summaries_of(&after) {
        let standards_arn = member(&summary, "StandardsArn");
        let case = format!("{control_id} in {standards_arn}");
        if standards_arn == changed.standards_arn(REGION) {
            assert_eq!(
                member(&summary, "AssociationStatus"),
                "DISABLED",
                "case {case}: expected the changed standard's association to be DISABLED, \
                 got {summary}"
            );
            assert_eq!(
                member(&summary, "UpdatedReason"),
                reason,
                "case {case}: expected the reason the change carried, got {summary}"
            );
        } else {
            assert_eq!(
                member(&summary, "AssociationStatus"),
                "ENABLED",
                "case {case}: a control's status belongs to one subscription, got {summary}"
            );
            assert!(
                summary["UpdatedReason"].is_null(),
                "case {case}: this standard's association was not changed, got {summary}"
            );
        }
    }

    // The same change, read back through the operation that reports the subscription's
    // own controls: one control status, two readers.
    let (_, controls) = harness
        .describe_controls_in(REGION, &changed.subscription_arn(REGION))
        .await;
    let control = controls_of(&controls)
        .into_iter()
        .find(|control| member(control, "ControlId") == control_id)
        .expect("the standard publishes the control");
    assert_eq!(
        member(&control, "ControlStatus"),
        "DISABLED",
        "case the subscription's own read: expected DISABLED, got {control}"
    );
}

/// RULE: `MaxResults` bounds the page and `NextToken` resumes it, so walking the pages
/// of one control answers each of its associations exactly once, in the order one
/// unpaged call answers them.
#[tokio::test]
async fn max_results_bounds_the_page_and_next_token_resumes_it() {
    let harness = Harness::every_standard_ready().await;
    let control_id = "S3.1";
    let (status, whole) = harness.list_associations(REGION, control_id).await;
    assert_eq!(
        status, 200,
        "case the unpaged call: expected 200, got {status} with {whole}"
    );
    let expected: Vec<String> = summaries_of(&whole)
        .iter()
        .map(|summary| member(summary, "StandardsArn"))
        .collect();
    assert!(
        expected.len() > 2,
        "case the unpaged call: this case needs several associations, got {expected:?}"
    );

    for page_size in [1, 2, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut query = format!("SecurityControlId={control_id}&MaxResults={page_size}");
        loop {
            let (status, body) = harness.list_associations_with_query(REGION, &query).await;
            let case = format!("page size {page_size} at {query}");
            assert_eq!(
                status, 200,
                "case {case}: expected 200, got {status} with {body}"
            );
            let page = summaries_of(&body);
            assert!(
                page.len() <= page_size,
                "case {case}: expected at most {page_size} summaries, got {}",
                page.len()
            );
            walked.extend(page.iter().map(|summary| member(summary, "StandardsArn")));
            match body["NextToken"].as_str() {
                Some(token) => {
                    query =
                        format!("SecurityControlId={control_id}&MaxResults={page_size}&NextToken={token}");
                }
                None => break,
            }
        }
        assert_eq!(
            walked, expected,
            "case page size {page_size}: expected the pages to walk {expected:?} once, got \
             {walked:?}"
        );
    }
}

/// One request outside the rule, and the refusal it earns.
struct Refused {
    /// What the case is about, named in every assertion.
    case: &'static str,
    /// The query string the request carries.
    query: String,
    /// The status and error code the refusal carries.
    status: u16,
    code: &'static str,
    /// The whole message, when this service publishes a sentence for the class.
    message: Option<String>,
}

/// RULE: a request outside the modelled input is refused with the client-input error
/// this operation's model declares (HTTP 400 `InvalidInputException`), naming what about
/// the request was refused — and an identifier no published control answers to names no
/// control to report.
#[tokio::test]
async fn requests_outside_the_rule_are_refused() {
    let harness = Harness::every_standard_ready().await;

    // The cases span: the required parameter left out, an id no control is published
    // under, a standard's own requirement id (which is not a security control id), a
    // cursor this operation never issued, and a page size outside the published range.
    let refused = vec![
        Refused {
            case: "the required parameter left out",
            query: String::new(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: Some("Missing required parameter: 'SecurityControlId'.".to_string()),
        },
        Refused {
            case: "an id no control is published under",
            query: "SecurityControlId=S3.999".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: Some(
                "A security control with the provided SecurityControlId: S3.999 does not exist."
                    .to_string(),
            ),
        },
        Refused {
            case: "a standard's own requirement id",
            query: "SecurityControlId=CIS.1.1".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: Some(
                "A security control with the provided SecurityControlId: CIS.1.1 does not exist."
                    .to_string(),
            ),
        },
        Refused {
            case: "a cursor this operation never issued",
            query: "SecurityControlId=S3.1&NextToken=not-a-token".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: None,
        },
        Refused {
            case: "a page size below the published floor",
            query: "SecurityControlId=S3.1&MaxResults=0".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: None,
        },
        Refused {
            case: "a page size above the published ceiling",
            query: "SecurityControlId=S3.1&MaxResults=101".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: None,
        },
        Refused {
            case: "a page size that is not a number",
            query: "SecurityControlId=S3.1&MaxResults=ten".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: Some(
                "Invalid parameter 'MaxResults'. Expected a number, value was a ten.".to_string(),
            ),
        },
        Refused {
            case: "a page size one past the largest whole number its member holds",
            query: "SecurityControlId=S3.1&MaxResults=2147483648".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: Some(
                "Invalid parameter 'MaxResults'. Expected a number, value was a 2147483648."
                    .to_string(),
            ),
        },
        Refused {
            case: "a page size that is a number with a fraction",
            query: "SecurityControlId=S3.1&MaxResults=2.5".to_string(),
            status: 400,
            code: INVALID_INPUT_EXCEPTION,
            message: Some(
                "Invalid parameter 'MaxResults'. Expected a number, value was a 2.5.".to_string(),
            ),
        },
    ];

    for request in refused {
        let case = request.case;
        let (status, body) = harness
            .list_associations_with_query(REGION, &request.query)
            .await;
        assert_eq!(
            status, request.status,
            "case {case}: expected {}, got {status} with {body}",
            request.status
        );
        assert_eq!(
            error_code(&body),
            request.code,
            "case {case}: expected the error code {}, got {body}",
            request.code
        );
        if let Some(expected) = request.message {
            let actual = error_message(&body);
            assert_eq!(
                actual, expected,
                "case {case}: expected the message {expected:?}, got {actual:?}"
            );
        }
    }

    // Each published bound of `MaxResults` is ACCEPTED, so the refusals above are about
    // the values outside the range and not about naming the parameter at all.
    for page_size in [1, 100] {
        let (status, body) = harness
            .list_associations_with_query(REGION, &format!("SecurityControlId=S3.1&MaxResults={page_size}"))
            .await;
        assert_eq!(
            status, 200,
            "case the published bound {page_size}: expected 200, got {status} with {body}"
        );
    }
}

/// RULE: a REST operation is selected by the request's method and path, so a request that
/// leaves out a parameter the operation's input declares `@required` in the query string
/// reaches that operation and is refused for the absent parameter — never answered as a
/// request that names no operation at all.
///
/// The rows are every operation of this service whose input binds a `@required` member to
/// the query string (`smithy_query(query="operation", operation="ListStandardsControlAssociations,\
/// GetSecurityControlDefinition,UntagResource")` reports each input's `required` members and
/// their `httpQuery` bindings), so the rule is pinned beyond the operation this suite is
/// about; each row differs in the member left out and in whether the route carries a label.
#[tokio::test]
async fn a_required_query_parameter_left_out_reaches_the_operation_it_addresses() {
    let harness = Harness::new();

    // (case, method, path, the parameter the refusal names)
    let rows: Vec<(&str, &str, String, &str)> = vec![
        (
            "ListStandardsControlAssociations without its control",
            "GET",
            "/associations".to_string(),
            "SecurityControlId",
        ),
        (
            "ListStandardsControlAssociations with only its page size",
            "GET",
            "/associations?MaxResults=1".to_string(),
            "SecurityControlId",
        ),
        (
            "GetSecurityControlDefinition without its control",
            "GET",
            "/securityControl/definition".to_string(),
            "SecurityControlId",
        ),
        (
            "UntagResource without its tag keys",
            "DELETE",
            // The ARN travels in the single, non-greedy `{ResourceArn}` segment, so its
            // `/` is escaped the way an SDK escapes it; the server decodes the label back.
            format!("/tags/arn:aws:securityhub:{REGION}:{ACCOUNT_ID}:hub%2Fdefault"),
            "TagKeys",
        ),
    ];

    for (case, method, path, parameter) in rows {
        let (status, body) = harness.call(REGION, method, &path, None).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_INPUT_EXCEPTION,
            "case {case}: expected {INVALID_INPUT_EXCEPTION}, got {body}"
        );
        let expected = format!("Missing required parameter: '{parameter}'.");
        let actual = error_message(&body);
        assert_eq!(
            actual, expected,
            "case {case}: expected the message {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the hub is per account AND Region, so an account that has not enabled Security
/// Hub CSPM in the Region it asks in is refused `InvalidAccessException`, whatever the
/// control it asks about.
#[tokio::test]
async fn a_region_without_a_hub_is_refused() {
    let harness = Harness::every_standard_ready().await;
    let (status, body) = harness.list_associations(OTHER_REGION, "S3.1").await;
    assert_eq!(
        status, 401,
        "case a Region with no hub: expected 401, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidAccessException",
        "case a Region with no hub: expected InvalidAccessException, got {body}"
    );
}

/// RULE: "this operation omits standards control associations for standard
/// subscriptions where StandardsControlsUpdatable has value NOT_READY_FOR_UPDATES" — so
/// a standard still being enabled is not reported, and every standard reported IS one
/// whose controls are updatable; once the transition the enabling call owes falls due,
/// the standard is reported.
#[tokio::test]
async fn a_subscription_whose_controls_are_not_updatable_is_omitted() {
    let harness = Harness::new();
    let (status, body) = harness.enable_in(REGION).await;
    assert_eq!(
        status, 200,
        "case enabling the hub: expected 200, got {status} with {body}"
    );
    let control_id = "S3.1";

    // Read the associations FIRST: a subscription reported here is updatable at this
    // instant, so it is still updatable when the enabled standards are read below. The
    // check needs no assumption about how fast the host runs.
    let (status, associations) = harness.list_associations(REGION, control_id).await;
    assert_eq!(
        status, 200,
        "case listing while a standard is still enabling: expected 200, got {status} with \
         {associations}"
    );
    let (status, enabled) = harness.enabled_standards_in(REGION).await;
    assert_eq!(
        status, 200,
        "case reading the enabled standards: expected 200, got {status} with {enabled}"
    );
    let updatable: BTreeSet<String> = enabled["StandardsSubscriptions"]
        .as_array()
        .unwrap_or_else(|| panic!("StandardsSubscriptions must be a list: {enabled}"))
        .iter()
        .filter(|subscription| member(subscription, "StandardsControlsUpdatable") == "READY_FOR_UPDATES")
        .map(|subscription| member(subscription, "StandardsArn"))
        .collect();
    for standards_arn in associated_standards(&associations) {
        assert!(
            updatable.contains(&standards_arn),
            "case {standards_arn}: a standard whose controls are not updatable is omitted, and \
             this one was reported while updatable holds only for {updatable:?}"
        );
    }

    // Once the transition the enabling call owes has fallen due, the default standard
    // that publishes the control IS reported.
    let foundational = STANDARDS
        .iter()
        .find(|standard| standard.slug == "aws-foundational-security-best-practices")
        .expect("the catalog publishes the foundational standard");
    harness
        .wait_until_controls_are_reported(REGION, &foundational.subscription_arn(REGION))
        .await;
    let (status, settled) = harness.list_associations(REGION, control_id).await;
    assert_eq!(
        status, 200,
        "case listing once the transition fell due: expected 200, got {status} with {settled}"
    );
    assert!(
        associated_standards(&settled).contains(&foundational.standards_arn(REGION)),
        "case the settled read: expected the foundational standard's association, got {settled}"
    );
}
