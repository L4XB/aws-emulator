// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the Amazon Connect Cases estate deploys: the case
//! domain, the template beneath it, the case created from that template and the item related to
//! that case are each created in Amazon Connect Cases' own control plane, beside the Amazon
//! Connect Customer Profiles domain the same estate is wired to — and deleting the stacks takes
//! every one of them away.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is DEPLOYED by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) is the identifier that service minted, the values the type publishes
//! are the ones that service reported, and nothing about the type itself is a template-format
//! error.** Three crates have to agree for that to hold (CloudFormation submits the template and
//! makes the calls, Amazon Connect Cases serves the four `AWS::Cases::*` types and Customer
//! Profiles the domain beside them), so the suite lives here: a crate-local test can only ever
//! see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: WHICH of the four
//! Cases types a body declares and how deep in the estate it sits, whether the declaration
//! states the optional properties of a template (its description, its status) at all, which
//! related-item content the association carries, how many field values the case is created
//! with, the template spelling (JSON with long-form intrinsics, YAML with the short-form tags)
//! and which published return value an output reads (`Ref`, `Fn::GetAtt <Type>Arn`,
//! `Fn::GetAtt <Type>Id`, `Fn::GetAtt DomainStatus`).
//!
//! Nothing here waits a fixed time: a stack's transition is clock-owed, so every wait polls the
//! condition until it holds or a generous deadline passes ([`poll_until`], [`settled_stack`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery percent-encoder and the XML readers every awsQuery suite in this crate shares,
// written once in `all/query_wire.rs` so no suite re-derives the encoding or the reading its
// assertions depend on.
use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stacks and the resources
/// they deploy belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the span a stack owes, so a loaded host still reaches the condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Amazon Connect Cases' signing name, which is also its ARN namespace (`sigv4Name: cases`,
/// `awsService.arnNamespace: cases`), and Customer Profiles' (`sigv4Name: profile`).
const CASES: &str = "cases";
const PROFILES: &str = "profile";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The four resource types under test, and the Customer Profiles domain the estate is wired to.
const CASES_DOMAIN_TYPE: &str = "AWS::Cases::Domain";
const CASES_TEMPLATE_TYPE: &str = "AWS::Cases::Template";
const CASES_CASE_TYPE: &str = "AWS::Cases::Case";
const CASES_RELATED_ITEM_TYPE: &str = "AWS::Cases::RelatedItem";
const PROFILES_DOMAIN_TYPE: &str = "AWS::CustomerProfiles::Domain";

/// The reserved system field every case must carry a value for ("The following fields are
/// required when creating a case: ... title"), and the reserved field a case names the customer
/// it is about in — both provisioned into every domain by that service itself.
const TITLE_FIELD: &str = "title";
const CUSTOMER_FIELD: &str = "customer_id";

/// Build the emulator with the three services this suite exercises, on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, the Amazon Connect Cases control plane
/// the stack calls for its four types, and Customer Profiles for the domain beside them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_connectcases_amazonconnectcases::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_customerprofiles_customerprofiles_20200815::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one operation of a `restJson1` service over the method and URI its own `@http` binding
/// names.
async fn rest_json(
    router: &MultiServiceRouter,
    service: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|document| document.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(service))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon Connect Cases call.
async fn cases(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    rest_json(router, CASES, method, uri, body).await
}

/// `GetDomain` for one case domain id (`POST /domains/{domainId}`).
async fn get_cases_domain(router: &MultiServiceRouter, domain_id: &str) -> (u16, Value) {
    let uri = format!("/domains/{}", form_encode(domain_id));
    cases(router, "POST", &uri, Some(json!({}))).await
}

/// The domain ids `ListDomains` reports (`POST /domains-list`).
async fn listed_cases_domains(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, answered) = cases(router, "POST", "/domains-list", Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListDomains, got {status} with {answered}"
    );
    answered
        .get("domains")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .filter_map(|summary| summary.get("domainId").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `GetTemplate` for one template of one domain.
async fn get_cases_template(
    router: &MultiServiceRouter,
    domain_id: &str,
    template_id: &str,
) -> (u16, Value) {
    let uri = format!(
        "/domains/{}/templates/{}",
        form_encode(domain_id),
        form_encode(template_id)
    );
    cases(router, "POST", &uri, Some(json!({}))).await
}

/// `GetCase` for one case, asking for the values of `fields`.
async fn get_cases_case(
    router: &MultiServiceRouter,
    domain_id: &str,
    case_id: &str,
    fields: &[&str],
) -> (u16, Value) {
    let uri = format!(
        "/domains/{}/cases/{}",
        form_encode(domain_id),
        form_encode(case_id)
    );
    let asked: Vec<Value> = fields.iter().map(|id| json!({ "id": id })).collect();
    cases(router, "POST", &uri, Some(json!({ "fields": asked }))).await
}

/// The items `SearchAllRelatedItems` reports for one domain, as
/// `(relatedItemId, caseId, type)` triples.
async fn searched_related_items(
    router: &MultiServiceRouter,
    case: &str,
    domain_id: &str,
) -> Vec<(String, String, String)> {
    let uri = format!("/domains/{}/related-items-search", form_encode(domain_id));
    let (status, answered) = cases(router, "POST", &uri, Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SearchAllRelatedItems, got {status} with \
         {answered}"
    );
    answered
        .get("relatedItems")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some((
                        item.get("relatedItemId")
                            .and_then(Value::as_str)?
                            .to_string(),
                        item.get("caseId").and_then(Value::as_str)?.to_string(),
                        item.get("type").and_then(Value::as_str)?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tags Amazon Connect Cases itself holds for one resource, read through its own
/// `ListTagsForResource` (`GET /tags/{arn}`), as `(key, value)` pairs.
async fn held_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> std::collections::BTreeMap<String, String> {
    let uri = format!("/tags/{}", form_encode(arn));
    let (status, answered) = cases(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListTagsForResource, got {status} with {answered}"
    );
    answered
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| {
                    Some((key.clone(), value.as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `GetDomain` of the Customer Profiles domain beside the estate (`GET /domains/{DomainName}`).
async fn get_profiles_domain(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    let uri = format!("/domains/{}", form_encode(name));
    rest_json(router, PROFILES, "GET", &uri, None).await
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes, panicking with `case` and
/// whatever the last look saw.
///
/// Every wait in this suite goes through here: what is being waited for is a CONDITION the clock
/// makes true, never an elapsed time, so nothing in this file sleeps for a span and then
/// asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F) -> String
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return seen;
        }
        if Instant::now() >= deadline {
            panic!("case {case:?}: timed out waiting for {waiting_for}; last saw {seen}");
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a stack status is one a deployment STOPS in, rather than one it is passing through:
/// CloudFormation's own statuses end in `_IN_PROGRESS` while work is outstanding.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, or until CloudFormation
/// stops reporting it at all — which the rollback of a create that never completed and a
/// deletion that did both reach — and answer the last body either way.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    poll_until(case, "the stack to rest in a terminal status", || async {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        if status != 200 {
            return (true, body);
        }
        let settled = opt_element(&body, "StackStatus").is_some_and(|it| is_terminal(&it));
        (settled, body)
    })
    .await
}

/// Every reason the stack's own events carry, which is what says WHICH resource failed and
/// what the service that owns it answered. Read only to word a failed assertion.
async fn stack_event_reasons(
    router: &MultiServiceRouter,
    stack_name: &str,
) -> Vec<(String, String)> {
    let (_, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    elements(&body, "LogicalResourceId")
        .into_iter()
        .zip(elements(&body, "ResourceStatusReason"))
        .collect()
}

/// Create a stack, wait for it to settle and answer the `DescribeStacks` body, asserting the
/// submit was admitted and the create completed.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every Amazon Connect Cases type to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let settled = settled_stack(router, case, stack_name).await;
    assert_eq!(
        opt_element(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create of {stack_name} to complete, got {settled} with \
         failure reasons {:?}",
        stack_event_reasons(router, stack_name).await
    );
    settled
}

/// One output the stack must report, as the text it carries.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// What one row expects of the estate its two stacks declare.
struct Expected {
    /// The `Name` the case domain's declaration states.
    domain_name: &'static str,
    /// The `DomainName` the Customer Profiles domain's declaration states.
    profiles_domain_name: &'static str,
    /// The `Name` the template's declaration states.
    template_name: &'static str,
    /// The `Description` the template's declaration states, where it states one; Amazon
    /// Connect Cases reports none at all for a template created without one.
    template_description: Option<&'static str>,
    /// The `Status` the template's declaration states, or the status that service gives a
    /// template created without one.
    template_status: &'static str,
    /// The case's title field value.
    title: &'static str,
    /// The customer field value the case carries, where the row writes one.
    customer: Option<&'static str>,
    /// The `RelatedItemType` the association carries.
    related_item_type: &'static str,
    /// The content the association carries, under the type's own `Content` property.
    related_item_content: Value,
    /// The tags the case's declaration asks for, where it asks for any — the tag MAP
    /// `CreateCase`'s own `tags` member takes, whose keys are the caller's own.
    case_tags: Value,
    /// The entity the case's declaration names as having created it, where it names one.
    performed_by: Option<Value>,
    /// Whether the estate's declarations name the resources above them by the ARN each type's
    /// own `Ref` returns rather than by the identifier `Fn::GetAtt` publishes: both name the
    /// one resource, so both have to reach that service as the identifier its calls take.
    reference_by_arn: bool,
}

/// One row: the two template bodies of the estate and what the resources they declare must be.
struct Row {
    case: &'static str,
    /// The stack the domains are declared in, and the stack the template, the case and the
    /// related item are declared in.
    domains_stack: &'static str,
    estate_stack: &'static str,
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: the Cases domain beside the Customer Profiles domain, then a
        // template carrying every optional property, a case carrying the customer the Profiles
        // domain is for beside its title, and a `Comment` related item. JSON, long-form
        // intrinsics.
        Row {
            case: "the whole estate, every optional property stated, JSON",
            domains_stack: "cases-estate-domains",
            estate_stack: "cases-estate-records",
            expected: Expected {
                domain_name: "cases-estate-domain",
                profiles_domain_name: "cases-estate-profiles",
                template_name: "cases-estate-template",
                template_description: Some("the estate's intake template"),
                template_status: "Active",
                title: "a customer asked about an order",
                customer: Some("cases-estate-profiles"),
                related_item_type: "Comment",
                related_item_content: json!({
                    "Comment": {"Body": "the agent called back", "ContentType": "Text/Plain"}
                }),
                case_tags: json!({"queue": "orders", "Tier": "gold"}),
                performed_by: Some(json!({
                    "UserArn": format!(
                        "arn:aws:connect:{REGION}:{ACCOUNT_ID}:instance/\
                         11111111-2222-3333-4444-555555555555/agent/\
                         22222222-3333-4444-5555-666666666666"
                    )
                })),
                reference_by_arn: false,
            },
        },
        // The same estate with NOTHING optional stated — no template description, no status,
        // no tags, no performing entity, and a case carrying only the one field value the
        // service requires of every case — a `Contact` related item instead of a comment, and
        // the resources above each declaration named by the ARN their `Ref` returns rather
        // than by the identifier `Fn::GetAtt` publishes. YAML, short-form tags.
        Row {
            case: "the minimal estate, references by Ref, a contact related item, YAML",
            domains_stack: "cases-minimal-domains",
            estate_stack: "cases-minimal-records",
            expected: Expected {
                domain_name: "cases-minimal-domain",
                profiles_domain_name: "cases-minimal-profiles",
                template_name: "cases-minimal-template",
                template_description: None,
                template_status: "Active",
                title: "a customer reported a fault",
                customer: None,
                related_item_type: "Contact",
                related_item_content: json!({
                    "Contact": {
                        "ContactArn": format!(
                            "arn:aws:connect:{REGION}:{ACCOUNT_ID}:instance/\
                             11111111-2222-3333-4444-555555555555/contact/\
                             66666666-7777-8888-9999-aaaaaaaaaaaa"
                        )
                    }
                }),
                case_tags: Value::Null,
                performed_by: None,
                reference_by_arn: true,
            },
        },
    ]
}

/// The body of the stack that declares the two DOMAINS, reading back every return value each
/// type publishes.
fn domains_template(expected: &Expected) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "CasesDomain": {
                "Type": CASES_DOMAIN_TYPE,
                "Properties": {"Name": expected.domain_name},
            },
            "ProfilesDomain": {
                "Type": PROFILES_DOMAIN_TYPE,
                "Properties": {
                    "DomainName": expected.profiles_domain_name,
                    "DefaultExpirationDays": 30,
                },
            },
        },
        "Outputs": {
            "CasesDomainRef": {"Value": {"Ref": "CasesDomain"}},
            "CasesDomainArn": {"Value": {"Fn::GetAtt": ["CasesDomain", "DomainArn"]}},
            "CasesDomainId": {"Value": {"Fn::GetAtt": ["CasesDomain", "DomainId"]}},
            "CasesDomainStatus": {"Value": {"Fn::GetAtt": ["CasesDomain", "DomainStatus"]}},
            "ProfilesDomainRef": {"Value": {"Ref": "ProfilesDomain"}},
        },
    })
    .to_string()
}

/// The body of the stack that declares the TEMPLATE, the CASE and the RELATED ITEM beneath the
/// domain the first stack created, in JSON with long-form intrinsics.
fn estate_template_json(expected: &Expected, domain_id: &str) -> String {
    let mut template_properties = json!({
        "DomainId": domain_id,
        "Name": expected.template_name,
    });
    if let Some(description) = expected.template_description {
        template_properties["Description"] = json!(description);
        template_properties["Status"] = json!(expected.template_status);
    }
    let mut case_properties = json!({
        "DomainId": domain_id,
        "TemplateId": {"Fn::GetAtt": ["CaseTemplate", "TemplateId"]},
        "Fields": case_fields(expected),
    });
    if !expected.case_tags.is_null() {
        case_properties["Tags"] = expected.case_tags.clone();
    }
    if let Some(performed_by) = expected.performed_by.clone() {
        case_properties["PerformedBy"] = performed_by;
    }
    json!({
        "Resources": {
            "CaseTemplate": {"Type": CASES_TEMPLATE_TYPE, "Properties": template_properties},
            "Case": {"Type": CASES_CASE_TYPE, "Properties": case_properties},
            "Note": {
                "Type": CASES_RELATED_ITEM_TYPE,
                "Properties": {
                    "DomainId": domain_id,
                    "CaseId": {"Fn::GetAtt": ["Case", "CaseId"]},
                    "Type": expected.related_item_type,
                    "Content": expected.related_item_content.clone(),
                },
            },
        },
        "Outputs": {
            "TemplateRef": {"Value": {"Ref": "CaseTemplate"}},
            "TemplateId": {"Value": {"Fn::GetAtt": ["CaseTemplate", "TemplateId"]}},
            "CaseRef": {"Value": {"Ref": "Case"}},
            "CaseId": {"Value": {"Fn::GetAtt": ["Case", "CaseId"]}},
            "NoteRef": {"Value": {"Ref": "Note"}},
            "NoteId": {"Value": {"Fn::GetAtt": ["Note", "RelatedItemId"]}},
        },
    })
    .to_string()
}

/// The same estate in YAML with the short-form intrinsic tags, naming the resources above each
/// declaration by the ARN their own `Ref` returns rather than by the identifier `Fn::GetAtt`
/// publishes — so the rule is asserted over both template spellings a client writes and both
/// ways a declaration names a sibling of this family.
fn estate_template_yaml(expected: &Expected, domain_id: &str) -> String {
    let content = serde_json::to_string(&expected.related_item_content)
        .expect("the related-item content serializes");
    let fields = serde_json::to_string(&Value::Array(case_fields(expected)))
        .expect("the case's field values serialize");
    format!(
        "\
Resources:
  CaseTemplate:
    Type: {CASES_TEMPLATE_TYPE}
    Properties:
      DomainId: {domain_id}
      Name: {}
  Case:
    Type: {CASES_CASE_TYPE}
    Properties:
      DomainId: {domain_id}
      TemplateId: !Ref CaseTemplate
      Fields: {fields}
  Note:
    Type: {CASES_RELATED_ITEM_TYPE}
    Properties:
      DomainId: {domain_id}
      CaseId: !Ref Case
      Type: {}
      Content: {content}
Outputs:
  TemplateRef:
    Value: !Ref CaseTemplate
  TemplateId:
    Value: !GetAtt CaseTemplate.TemplateId
  CaseRef:
    Value: !Ref Case
  CaseId:
    Value: !GetAtt Case.CaseId
  NoteRef:
    Value: !Ref Note
  NoteId:
    Value: !GetAtt Note.RelatedItemId
",
        expected.template_name, expected.related_item_type
    )
}

/// The field values the case is created with: the title every case must carry, and the customer
/// the row writes where it writes one.
fn case_fields(expected: &Expected) -> Vec<Value> {
    let mut fields = vec![json!({
        "Id": TITLE_FIELD,
        "Value": {"StringValue": expected.title},
    })];
    if let Some(customer) = expected.customer {
        fields.push(json!({
            "Id": CUSTOMER_FIELD,
            "Value": {"StringValue": customer},
        }));
    }
    fields
}

/// The value of one field `GetCase` reported, by its id.
fn reported_field(reported: &Value, field_id: &str) -> Option<String> {
    reported
        .get("fields")
        .and_then(Value::as_array)?
        .iter()
        .find(|field| field.get("id").and_then(Value::as_str) == Some(field_id))
        .and_then(|field| field.get("value"))
        .and_then(|value| value.get("stringValue"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[tokio::test]
async fn a_deployed_cases_estate_is_held_by_amazon_connect_cases() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let expected = &row.expected;

        // The first stack: the case domain beside the Customer Profiles domain.
        let domains = create_and_settle(
            &router,
            case,
            row.domains_stack,
            &domains_template(expected),
        )
        .await;
        let domain_ref = published(case, &domains, "CasesDomainRef");
        let domain_arn = published(case, &domains, "CasesDomainArn");
        let domain_id = published(case, &domains, "CasesDomainId");
        let domain_status = published(case, &domains, "CasesDomainStatus");
        let profiles_ref = published(case, &domains, "ProfilesDomainRef");

        // "Ref returns the domain ARN", and `Fn::GetAtt DomainArn` is that same ARN: one
        // resource has one identity however it is read.
        assert_eq!(
            domain_ref, domain_arn,
            "case {case:?}: expected Ref and DomainArn to be the one ARN that service minted, \
             got {domain_ref:?} and {domain_arn:?}"
        );
        assert_eq!(
            domain_arn,
            format!("arn:aws:cases:{REGION}:{ACCOUNT_ID}:domain/{domain_id}"),
            "case {case:?}: expected the ARN to address the domain that service minted"
        );
        // The identity is the SERVICE's: read the domain back through its own control plane and
        // the values the stack published are the ones it reports.
        let (status, reported) = get_cases_domain(&router, &domain_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Connect Cases to hold the domain the stack created, \
             got {status} with {reported}"
        );
        assert_eq!(
            (
                reported.get("name").and_then(Value::as_str),
                reported.get("domainArn").and_then(Value::as_str),
                reported.get("domainStatus").and_then(Value::as_str),
            ),
            (
                Some(expected.domain_name),
                Some(domain_arn.as_str()),
                Some(domain_status.as_str()),
            ),
            "case {case:?}: expected the domain the declaration asked for, got {reported}"
        );
        assert!(
            listed_cases_domains(&router, case).await.contains(&domain_id),
            "case {case:?}: expected ListDomains to report the domain the stack created"
        );
        // The Customer Profiles domain beside it: "Ref returns the DomainName", which is what
        // that service's own read resolves.
        assert_eq!(
            profiles_ref, expected.profiles_domain_name,
            "case {case:?}: expected the Profiles domain's Ref to be its own DomainName, got \
             {profiles_ref:?}"
        );
        let (status, profiles) = get_profiles_domain(&router, &profiles_ref).await;
        assert_eq!(
            (status, profiles.get("DefaultExpirationDays")),
            (200, Some(&json!(30))),
            "case {case:?}: expected Customer Profiles to hold the domain the stack created, \
             got {status} with {profiles}"
        );

        // The second stack: the template, the case and the related item beneath that domain,
        // in the spelling this row uses.
        let estate_body = if expected.reference_by_arn {
            estate_template_yaml(expected, &domain_id)
        } else {
            estate_template_json(expected, &domain_id)
        };
        let estate = create_and_settle(&router, case, row.estate_stack, &estate_body).await;
        let template_ref = published(case, &estate, "TemplateRef");
        let template_id = published(case, &estate, "TemplateId");
        let case_ref = published(case, &estate, "CaseRef");
        let case_id = published(case, &estate, "CaseId");
        let note_ref = published(case, &estate, "NoteRef");
        let note_id = published(case, &estate, "NoteId");

        // Each type's `Ref` is the ARN that service minted for the resource, built over the
        // resources above it.
        for (what, published_ref, expected_arn) in [
            (
                "the template",
                &template_ref,
                format!("arn:aws:cases:{REGION}:{ACCOUNT_ID}:domain/{domain_id}/template/{template_id}"),
            ),
            (
                "the case",
                &case_ref,
                format!("arn:aws:cases:{REGION}:{ACCOUNT_ID}:domain/{domain_id}/case/{case_id}"),
            ),
            (
                "the related item",
                &note_ref,
                format!(
                    "arn:aws:cases:{REGION}:{ACCOUNT_ID}:domain/{domain_id}/case/{case_id}/\
                     related-item/{note_id}"
                ),
            ),
        ] {
            assert_eq!(
                published_ref, &expected_arn,
                "case {case:?}: expected {what}'s Ref to be the ARN that service minted, got \
                 {published_ref:?}"
            );
        }

        // Every one of the three really exists in the service that owns it.
        let (status, reported) = get_cases_template(&router, &domain_id, &template_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Connect Cases to hold the template the stack \
             created, got {status} with {reported}"
        );
        assert_eq!(
            (
                reported.get("name").and_then(Value::as_str),
                reported.get("status").and_then(Value::as_str),
                reported.get("description").and_then(Value::as_str),
            ),
            (
                Some(expected.template_name),
                Some(expected.template_status),
                expected.template_description,
            ),
            "case {case:?}: expected the template the declaration asked for, got {reported}"
        );

        let asked: Vec<&str> = if expected.customer.is_some() {
            vec![TITLE_FIELD, CUSTOMER_FIELD]
        } else {
            vec![TITLE_FIELD]
        };
        let (status, reported) = get_cases_case(&router, &domain_id, &case_id, &asked).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon Connect Cases to hold the case the stack created, \
             got {status} with {reported}"
        );
        assert_eq!(
            reported.get("templateId").and_then(Value::as_str),
            Some(template_id.as_str()),
            "case {case:?}: expected the case to be created from the stack's template, got \
             {reported}"
        );
        assert_eq!(
            reported_field(&reported, TITLE_FIELD).as_deref(),
            Some(expected.title),
            "case {case:?}: expected the title the declaration wrote, got {reported}"
        );
        assert_eq!(
            reported_field(&reported, CUSTOMER_FIELD).as_deref(),
            expected.customer,
            "case {case:?}: expected the customer field the declaration wrote, got {reported}"
        );
        // The tag set the declaration asked for is one that service holds for the case, under
        // the keys the declaration chose — `CreateCase`'s own `tags` member takes it — beside
        // the three CloudFormation records on every resource it provisions.
        if let Some(declared) = expected.case_tags.as_object() {
            let held = held_tags(&router, case, &case_ref).await;
            for (key, value) in declared {
                assert_eq!(
                    held.get(key).map(String::as_str),
                    value.as_str(),
                    "case {case:?}: expected the case to carry the tag {key:?} the declaration \
                     asked for, got {held:?}"
                );
            }
            for recorded in [
                "aws:cloudformation:stack-name",
                "aws:cloudformation:stack-id",
                "aws:cloudformation:logical-id",
            ] {
                assert!(
                    held.contains_key(recorded),
                    "case {case:?}: expected CloudFormation's own {recorded:?} tag on the case \
                     it created, got {held:?}"
                );
            }
            assert_eq!(
                held.get("aws:cloudformation:logical-id").map(String::as_str),
                Some("Case"),
                "case {case:?}: expected the logical-id tag to name the resource's place in the \
                 stack, got {held:?}"
            );
        }

        let items = searched_related_items(&router, case, &domain_id).await;
        assert_eq!(
            items,
            vec![(
                note_id.clone(),
                case_id.clone(),
                expected.related_item_type.to_string()
            )],
            "case {case:?}: expected the related item the stack associated with the case"
        );

        // Deleting the stacks takes every one of those resources away in the service that held
        // them — the estate first, since the domain the records live in cannot go before them.
        for stack_name in [row.estate_stack, row.domains_stack] {
            let (status, deleted) =
                cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DeleteStack for {stack_name}, got \
                 {status} with body {deleted}"
            );
            let settled = settled_stack(&router, case, stack_name).await;
            assert!(
                !settled.contains("DELETE_FAILED"),
                "case {case:?}: expected {stack_name} to delete, got {settled} with failure \
                 reasons {:?}",
                stack_event_reasons(&router, stack_name).await
            );
        }
        let last = poll_until(case, "Amazon Connect Cases to let the domain go", || async {
            let listed = listed_cases_domains(&router, case).await;
            (listed.is_empty(), format!("{listed:?}"))
        })
        .await;
        assert_eq!(
            last, "[]",
            "case {case:?}: expected the domain to be gone from Amazon Connect Cases, got {last}"
        );
        let (status, reported) = get_cases_domain(&router, &domain_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected that service's own not-found for the deleted domain, got \
             {status} with {reported}"
        );
    }
}

/// The estate's declarations are admitted by every operation that submits a template, not only
/// by the create that deploys one: the catalogue a body is held to is the same for all of them.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_cases_types() {
    let router = build_router();
    let case = "a body declaring all four Amazon Connect Cases types";
    let body = json!({
        "Resources": {
            "CasesDomain": {
                "Type": CASES_DOMAIN_TYPE,
                "Properties": {"Name": "cases-admission-domain"},
            },
            "CaseTemplate": {
                "Type": CASES_TEMPLATE_TYPE,
                "Properties": {"DomainId": "a-domain-id", "Name": "cases-admission-template"},
            },
            "Case": {
                "Type": CASES_CASE_TYPE,
                "Properties": {
                    "DomainId": "a-domain-id",
                    "TemplateId": "a-template-id",
                    "Fields": [{"Id": TITLE_FIELD, "Value": {"StringValue": "a title"}}],
                },
            },
            "Note": {
                "Type": CASES_RELATED_ITEM_TYPE,
                "Properties": {
                    "DomainId": "a-domain-id",
                    "CaseId": "a-case-id",
                    "Type": "Comment",
                    "Content": {"Comment": {"Body": "a note", "ContentType": "Text/Plain"}},
                },
            },
        }
    })
    .to_string();

    for (action, members) in [
        (
            "ValidateTemplate",
            vec![("TemplateBody", body.as_str())],
        ),
        (
            "CreateChangeSet",
            vec![
                ("StackName", "cases-admission-change-set"),
                ("ChangeSetName", "a-change-set"),
                ("ChangeSetType", "CREATE"),
                ("TemplateBody", body.as_str()),
            ],
        ),
    ] {
        let (status, answered) = cloudformation(&router, action, &members).await;
        assert!(
            !answered.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected {action} to recognise every declared type, got {answered}"
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action}, got {status} with {answered}"
        );
    }
}
