// SPDX-License-Identifier: CC0-1.0

//! The ONE ARN parse every surface of this service addressed by an ARN reads a value with,
//! driven end to end over HTTP through one operation per surface that reads it.
//!
//! The rule: a value is an ARN of this service only when it is the literal `arn` followed
//! by five `:`-separated fields whose second names this service's `arnNamespace`, with a
//! non-empty partition and a non-empty resource portion, and the resource portion is
//! everything past the account field, colons included — so EVERY operation addressed by an
//! ARN refuses a value outside that form and resolves one inside it to the same resource,
//! whatever partition or region the value names.
//!
//! The two surfaces here are the two that read a value as an ARN: the resource surface,
//! which reads a `ResourceArn` (`DeleteResourcePolicy`, with `PutResourcePolicy` and
//! `GetResourcePolicy` beside it for the round trip), and the assessment read, which reads
//! an `AssessmentIdentifier` of its ARN form (`DescribeAssessment`). Each one reached its
//! own spelling of that parse before; this suite is what keeps both on the one answer.
//!
//! The rows differ along what the parse generalises over: the leading literal, how the
//! namespace field is spelled and which field it stands in, how many fields the value has,
//! whether the partition and the resource portion are present at all, and — for the
//! acceptance rows — the partition and region, which the parse reports without
//! constraining.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::ops::types::ControlAssessment;
use service_com_amazonaws_marketplacecatalog_awsmpseymour::state::{
    service_state, AssessmentRecord, EntityRecord,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// This service's `arnNamespace`, which is also its SigV4 signing name
/// (`smithy_query(query="service_info")`): the field an ARN of this service carries in its
/// service position. Written out here rather than read from the crate, so a wrong
/// implementation cannot make this suite pass by quoting its own constant back.
const ARN_NAMESPACE: &str = "aws-marketplace";

/// A SigV4 credential scope naming that signing name, which is what routes a request here.
const SIGNED_FOR_US_EAST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region [`SIGNED_FOR_US_EAST_1`] signs for.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The syntax the resource surface publishes for a resource ARN, quoted verbatim in the
/// refusal for one outside it: the modelled `ResourceARN` `@pattern`
/// (`smithy_query(query="shape", shape="ResourceARN")`).
const RESOURCE_ARN_PATTERN: &str =
    r"^arn:[\w+=/,.@-]+:aws-marketplace:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$";

/// The syntax the assessment read publishes for an `AssessmentIdentifier`, quoted verbatim
/// in the refusal for one outside it: the two forms that member's doc documents, as two
/// separately anchored alternatives joined by `|`.
const ASSESSMENT_IDENTIFIER_PATTERN: &str = concat!(
    r"(^assessment-[a-zA-Z0-9]+$)|(^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*::",
    r"[a-zA-Z0-9-]+/Assessment/assessment-[a-zA-Z0-9]+$)"
);

/// The entity type the ARNs here name: one of the product types `CreateProduct` creates
/// (`EntitySummary$AmiProductSummary`, suffix dropped).
const ENTITY_TYPE: &str = "AmiProduct";

/// The id of the entity the resource ARNs here name, inside `ResourceId`'s `^[\w\-]+$`.
const ENTITY_ID: &str = "ent-one-parse-1";

/// The id of the assessment this suite seeds, inside `AssessmentIdentifier`'s
/// `assessment-[a-zA-Z0-9]+` form.
const ASSESSMENT_ID: &str = "assessment-4b19de";

/// A resource-based policy inside `ResourcePolicyJson`: one statement stating its effect,
/// its action and the principal it is granted to.
const POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":\
     [{\"Effect\":\"Allow\",\"Principal\":\"*\",\"Action\":\"aws-marketplace:DescribeEntity\"}]}";

/// The document `GetResourcePolicy` reports for an entity nothing is attached to.
const NO_POLICY: &str = "{}";

/// One emulator whose store already holds the entity the resource surface acts on and the
/// assessment the assessment read resolves.
///
/// The records are seeded rather than produced by a change set, because the rule under test
/// is about the value a call is ADDRESSED with, not about how the records came to exist
/// (`resource_policy_lifecycle.rs` drives that path). Every policy here is attached, read
/// and cleared through the operations themselves.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = service_state(&*engine).expect("the marketplace catalog store");
        let mut store = state.lock();
        store.entities.insert(
            ENTITY_ID.to_string(),
            EntityRecord {
                id: ENTITY_ID.to_string(),
                entity_type: ENTITY_TYPE.to_string(),
                entity_type_version: Some("1.0".to_string()),
                arn: arn("arn", "aws", ARN_NAMESPACE, REGION, ACCOUNT, &entity_resource()),
                revision: 1,
                name: Some("a one-parse product".to_string()),
                visibility: "Draft".to_string(),
                last_modified_date: "2026-01-01T00:00:00Z".to_string(),
                details: json!({}),
                tags: Vec::new(),
            },
        );
        store.assessments.insert(
            ASSESSMENT_ID.to_string(),
            AssessmentRecord {
                id: ASSESSMENT_ID.to_string(),
                arn: arn("arn", "aws", ARN_NAMESPACE, REGION, ACCOUNT, &assessment_resource()),
                framework_id: "AMISecurity@1".to_string(),
                framework: "AMISecurity".to_string(),
                delivery_option_id: Some("do-1".to_string()),
                // A security framework reports the delivery option it evaluated and no
                // listing tier.
                tier: None,
                entity_revision: None,
                entity_id: None,
                change_set_id: None,
                result: "PASS".to_string(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                expires_at: "2026-02-01T00:00:00Z".to_string(),
                controls: vec![ControlAssessment {
                    control_id: Some("control-1".to_string()),
                    control_assessment_result: Some("PASS".to_string()),
                    verification_source: Some("AWS_VERIFIED".to_string()),
                    errors: None,
                    control_summary: None,
                }],
                // A finished assessment: nothing of it is still running.
                runs_until: None,
                tags: Vec::new(),
            },
        );
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `Message` of a refusal, under either casing a protocol spells it.
    fn message(&self) -> String {
        let lower = self.text("/message");
        if lower.is_empty() {
            self.text("/Message")
        } else {
            lower
        }
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_US_EAST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// `DeleteResourcePolicy` as the model binds it: `DELETE /DeleteResourcePolicy` with the
/// ARN in the `resourceArn` query parameter (`httpQuery`).
async fn delete_resource_policy(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/DeleteResourcePolicy?resourceArn={resource_arn}"),
        None,
    )
    .await
}

/// `GetResourcePolicy`: `GET /GetResourcePolicy`, the ARN in the same query parameter.
async fn get_resource_policy(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/GetResourcePolicy?resourceArn={resource_arn}"),
        None,
    )
    .await
}

async fn put_resource_policy(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    call(
        router,
        "POST",
        "/PutResourcePolicy",
        Some(json!({"ResourceArn": resource_arn, "Policy": POLICY})),
    )
    .await
}

async fn describe_assessment(router: &MultiServiceRouter, identifier: &str) -> Answer {
    call(
        router,
        "POST",
        "/DescribeAssessment",
        Some(json!({"Catalog": CATALOG, "AssessmentIdentifier": identifier})),
    )
    .await
}

/// An ARN written field by field, so a row can mutate exactly one field of the shared
/// parse's form and leave the rest of the value alone.
fn arn(
    literal: &str,
    partition: &str,
    namespace: &str,
    region: &str,
    account: &str,
    resource: &str,
) -> String {
    format!("{literal}:{partition}:{namespace}:{region}:{account}:{resource}")
}

/// The resource portion an entity's ARN carries, as this catalog writes it.
fn entity_resource() -> String {
    format!("{CATALOG}/{ENTITY_TYPE}/{ENTITY_ID}")
}

/// The resource portion an assessment's ARN carries, as this catalog writes it.
fn assessment_resource() -> String {
    format!("{CATALOG}/Assessment/{ASSESSMENT_ID}")
}

/// The fault the resource surface states for a value that is no resource ARN of this
/// service: the sentence it publishes, built from the request.
fn invalid_resource_arn(value: &str) -> String {
    format!(
        "[Requested resource arn '{value}' is invalid. \
         It should match with {RESOURCE_ARN_PATTERN}.]"
    )
}

/// The fault the assessment read states for an identifier that is neither accepted form.
fn invalid_assessment_identifier(value: &str) -> String {
    format!(
        "[Requested assessment identifier '{value}' is invalid. \
         It should match with {ASSESSMENT_IDENTIFIER_PATTERN}.]"
    )
}

/// One row of the refusal table: the case, and the two values it sends — one whose resource
/// portion names an entity and one whose resource portion names the seeded assessment —
/// with the SAME mutation applied to the shared half of each.
struct Row {
    case: &'static str,
    entity: String,
    assessment: String,
}

/// A row that mutates the leading literal, the partition or the namespace field of an
/// otherwise well-formed ARN of this service.
fn mutated(case: &'static str, literal: &str, partition: &str, namespace: &str) -> Row {
    Row {
        case,
        entity: arn(
            literal,
            partition,
            namespace,
            REGION,
            ACCOUNT,
            &entity_resource(),
        ),
        assessment: arn(
            literal,
            partition,
            namespace,
            REGION,
            ACCOUNT,
            &assessment_resource(),
        ),
    }
}

/// A row that sends one literal value to both surfaces — for a mutation that is not a
/// per-field one, such as dropping a field or running the fields together.
fn verbatim(case: &'static str, value: String) -> Row {
    Row {
        case,
        entity: value.clone(),
        assessment: value,
    }
}

/// RULE: a value that is not the literal `arn` followed by five `:`-separated fields whose
/// second names this service's `arnNamespace`, with a non-empty partition and a non-empty
/// resource portion, is an ARN of this service on NO surface — so each operation addressed
/// by one refuses it with the modelled `ValidationException` and its 422, quoting the
/// syntax that surface publishes, however well the rest of the value is written.
#[tokio::test]
async fn every_arn_surface_refuses_what_the_one_arn_parse_refuses() {
    let router = emulator();

    let rows = vec![
        // The leading literal: an ARN begins with `arn` and nothing else.
        mutated("the literal spelled aws", "aws", "aws", ARN_NAMESPACE),
        mutated("the literal in upper case", "ARN", "aws", ARN_NAMESPACE),
        mutated("no literal at all", "", "aws", ARN_NAMESPACE),
        // The partition: a field the parse reports but requires to be present.
        mutated("an empty partition field", "arn", "", ARN_NAMESPACE),
        // The namespace field: another service's, one differing only in case, and one this
        // service's namespace is a prefix or a suffix of — the comparison is the whole
        // field.
        mutated("another service's namespace", "arn", "aws", "s3"),
        mutated("the namespace in upper case", "arn", "aws", "AWS-MARKETPLACE"),
        mutated("an empty namespace field", "arn", "aws", ""),
        mutated(
            "a namespace this one is a prefix of",
            "arn",
            "aws",
            "aws-marketplace-deployment",
        ),
        mutated(
            "a namespace this one is a suffix of",
            "arn",
            "aws",
            "not-aws-marketplace",
        ),
        // The namespace in the wrong FIELD: the fields are read positionally.
        mutated(
            "the namespace in the partition field",
            "arn",
            ARN_NAMESPACE,
            "aws",
        ),
        // The resource portion: present, and everything past the account field.
        verbatim(
            "an empty resource portion",
            format!("arn:aws:{ARN_NAMESPACE}:{REGION}:{ACCOUNT}:"),
        ),
        verbatim(
            "a resource portion carrying colons, which stays whole",
            format!(
                "arn:aws:{ARN_NAMESPACE}:{REGION}:{ACCOUNT}:{CATALOG}:{ENTITY_TYPE}:{ENTITY_ID}"
            ),
        ),
        // Too few fields: a value that stops before the resource field carries no
        // resource at all.
        verbatim(
            "no resource field",
            format!("arn:aws:{ARN_NAMESPACE}:{REGION}:{ACCOUNT}"),
        ),
        verbatim(
            "nothing past the namespace field",
            format!("arn:aws:{ARN_NAMESPACE}"),
        ),
        verbatim("the namespace alone", ARN_NAMESPACE.to_string()),
        // The fields run together: the separators are what make them fields.
        verbatim(
            "no separators at all",
            format!("arnaws{ARN_NAMESPACE}{REGION}{ACCOUNT}{}", entity_resource()),
        ),
    ];

    for Row {
        case,
        entity,
        assessment,
    } in rows
    {
        for (surface, answer, sentence) in [
            (
                "DeleteResourcePolicy",
                delete_resource_policy(&router, &entity).await,
                invalid_resource_arn(&entity),
            ),
            (
                "DescribeAssessment",
                describe_assessment(&router, &assessment).await,
                invalid_assessment_identifier(&assessment),
            ),
        ] {
            assert_eq!(
                (answer.status, answer.error_code()),
                (422, "ValidationException"),
                "case {case:?} on {surface}: a value the one ARN parse does not read as an \
                 ARN of this service is refused as malformed, got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            let actual = answer.message();
            assert_eq!(
                actual, sentence,
                "case {case:?} on {surface}: the refusal must quote the syntax that surface \
                 publishes, got {actual:?}"
            );
        }
    }
}

/// RULE, the other half: a value the one parse DOES read as an ARN of this service's
/// namespace reaches each surface's own decision on the fields it reports, and the
/// partition and region are reported without being constrained — so the same resource is
/// addressed through an ARN written with any partition and any region.
#[tokio::test]
async fn every_arn_surface_resolves_what_the_one_arn_parse_accepts() {
    let router = emulator();

    // Rows differ along the two fields that say WHERE a resource lives rather than which
    // resource it is: the partition (this emulator's and the other published ones) and the
    // region (the signed one, another, and none at all, which the published resource-ARN
    // syntax admits).
    let places: &[(&str, &str, &str)] = &[
        ("this partition and region", "aws", REGION),
        ("another region", "aws", "eu-west-1"),
        ("no region", "aws", ""),
        ("the china partition", "aws-cn", "cn-north-1"),
        ("the govcloud partition", "aws-us-gov", "us-gov-west-1"),
    ];

    for &(case, partition, region) in places {
        let entity = arn(
            "arn",
            partition,
            ARN_NAMESPACE,
            region,
            ACCOUNT,
            &entity_resource(),
        );
        let assessment = arn(
            "arn",
            partition,
            ARN_NAMESPACE,
            region,
            ACCOUNT,
            &assessment_resource(),
        );

        // The resource surface: the ARN names an entity resource of this catalog, so the
        // clear is the success it is for a resource carrying no policy.
        let answer = delete_resource_policy(&router, &entity).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (200, ""),
            "case {case:?}: DeleteResourcePolicy must act on the entity resource the ARN \
             names, got {} {:?} with {:?}",
            answer.status,
            answer.error_code(),
            answer.body
        );

        // The assessment read: the resource portion selects the record, so the very same
        // value resolves to the held assessment.
        let answer = describe_assessment(&router, &assessment).await;
        assert_eq!(
            (answer.status, answer.text("/AssessmentId")),
            (200, ASSESSMENT_ID.to_string()),
            "case {case:?}: DescribeAssessment must serve the assessment the ARN names, got \
             {} with {:?}",
            answer.status,
            answer.body
        );
    }
}

/// RULE, applied to state rather than to a refusal: the parse reports which resource an ARN
/// names from its resource portion alone, so a policy attached through an ARN written for
/// one place is the policy read back, and cleared, through an ARN written for another — the
/// resource is the same resource.
#[tokio::test]
async fn a_policy_attached_through_one_arn_form_is_read_and_cleared_through_another() {
    let router = emulator();

    let attached = arn("arn", "aws", ARN_NAMESPACE, REGION, ACCOUNT, &entity_resource());
    let read = arn("arn", "aws", ARN_NAMESPACE, "ap-south-1", ACCOUNT, &entity_resource());
    let cleared = arn("arn", "aws-cn", ARN_NAMESPACE, "cn-north-1", ACCOUNT, &entity_resource());

    let answer = put_resource_policy(&router, &attached).await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (200, ""),
        "case \"attach\": PutResourcePolicy must attach the policy to the entity the ARN \
         names, got {} {:?} with {:?}",
        answer.status,
        answer.error_code(),
        answer.body
    );

    let answer = get_resource_policy(&router, &read).await;
    assert_eq!(
        (answer.status, answer.text("/Policy")),
        (200, POLICY.to_string()),
        "case \"read through another region\": the ARN names the same resource, so the \
         attached policy must be reported, got {} with {:?}",
        answer.status,
        answer.body
    );

    let answer = delete_resource_policy(&router, &cleared).await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (200, ""),
        "case \"clear through another partition\": the ARN names the same resource, so the \
         clear must succeed, got {} {:?} with {:?}",
        answer.status,
        answer.error_code(),
        answer.body
    );

    let answer = get_resource_policy(&router, &attached).await;
    assert_eq!(
        (answer.status, answer.text("/Policy")),
        (200, NO_POLICY.to_string()),
        "case \"read after the clear\": the policy attached through one form must be gone \
         after a clear through another, got {} with {:?}",
        answer.status,
        answer.body
    );
}
