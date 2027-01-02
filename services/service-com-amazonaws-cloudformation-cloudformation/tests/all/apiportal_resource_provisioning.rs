// SPDX-License-Identifier: CC0-1.0

//! API Portal's four resource types a stack declares, end to end: the product, one page of it,
//! the portal that publishes the products it includes and the sharing policy put on a product
//! exist in THAT service under the identifier it minted, the values each type publishes are the
//! ones that service reported, a changed declaration reaches the product where it stands,
//! deleting the stack takes the resources away — and a declaration that service refuses fails the
//! RESOURCE and rolls the stack back rather than being refused at submit.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so `Ref` resolves to the handle that
//! service reports for the resource, `Fn::GetAtt` carries what that service reported, and a
//! refusal of the owning call is the resource provider's own failure on the resource, never the
//! `Template format error: Unrecognized resource types` refusal a type CloudFormation does not
//! know is answered with.
//!
//! The deploy rows differ along what the rule generalises over: which of the four types the stack
//! declares, how the resource is configured (a product with a description and a selection
//! configuration against one with neither, a portal that includes a product against one that
//! includes none), how many tags the declaration gives the resource, and which published return
//! value the output reads.
//!
//! Everything goes over the wire each service speaks through the router this suite builds — the
//! CloudFormation calls over its awsQuery wire, the API Portal calls over that service's own
//! `restJson1` wire — so what is asserted is what a client that deploys the template and then
//! calls API Portal observes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, failed_resource_reason, member, physical_resource_id, settled_stack,
    settled_stack_status, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::output_value;

/// The four resource types under test.
const PRODUCT: &str = "AWS::APIPortal::Product";
const PRODUCT_PAGE: &str = "AWS::APIPortal::ProductPage";
const PORTAL: &str = "AWS::APIPortal::Portal";
const SHARING_POLICY: &str = "AWS::APIPortal::ProductSharingPolicy";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with, which
/// is what the defect this suite pins answered for a type AWS publishes — so no row of any table
/// here may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// That service's signing name, which is also its ARN namespace (that model's `sigv4Name` /
/// `awsService.arnNamespace`).
const APIPORTAL: &str = "apiportal";

/// The `HandlerErrorCode` class a provider files a refused request under, and the one it files a
/// resource the owning service does not hold under.
const NOT_FOUND: &str = "NotFound";

/// The sentence API Portal words for a product it holds none of, which a page declared against an
/// unknown product must surface as the failed resource's reason.
const PRODUCT_NOT_FOUND: &str = "Product not found";

/// A product id of the right FORM that no store holds: ten lowercase characters inside
/// `ProductId`'s own `^[a-z0-9]+$`, so the request reaches the handler rather than being refused
/// by the constraint envelope ahead of it.
const UNKNOWN_PRODUCT_ID: &str = "p999999999";

/// CloudFormation, and API Portal, which OWNS the declared types — on ONE engine, as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_apiportal_apiportalcontrolservice::EmulatedService::new(engine),
    );
    router
}

/// One API Portal call over the `restJson1` wire its model declares, on the method and URI that
/// operation's own `@http` binding names.
async fn apiportal(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match &body {
        Some(document) => bytes::Bytes::from(document.to_string()),
        None => bytes::Bytes::new(),
    };
    let host = format!("{APIPORTAL}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{APIPORTAL}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(payload)
        .expect("a well-formed API Portal request");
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

/// Submit `template` as `stack_name` and answer the `CreateStack` body: a type AWS publishes is
/// ADMITTED, so this never sees the template-format refusal — which is exactly the defect this
/// suite pins.
async fn submitted(router: &MultiServiceRouter, case: &str, stack_name: &str, template: &str) {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
}

/// The `PortalContent` every portal row declares: the display name shown in the portal and the
/// colours its theme is drawn in, which `PortalContent` requires.
fn portal_content(display_name: &str) -> Value {
    json!({
        "DisplayName": display_name,
        "Description": "declared by a template",
        "Theme": {
            "CustomColors": {
                "BackgroundColor": "#ffffff",
                "NavigationColor": "#101010",
                "HeaderColor": "#202020",
                "TextColor": "#0a0a0a",
                "AccentColor": "#0066cc",
                "ErrorValidationColor": "#cc0000",
            },
        },
    })
}

/// The `Authorization` every portal row declares: readers do not sign in, and access to
/// individual products is not controlled per reader.
fn portal_authorization() -> Value {
    json!({
        "AuthorizationConfig": { "None": {} },
        "FineGrainedAccessControl": "DISABLED",
    })
}

/// One row of the deploy table: which type the stack declares beside the product every row
/// carries, how it is configured, and which of the product's published values the child reads to
/// name it.
struct Deploy {
    case: &'static str,
    resource_type: &'static str,
    properties: Value,
    /// The product attribute the child's declaration names the product by, or `None` for a row
    /// that declares the product alone.
    names_product_by: Option<&'static str>,
}

fn deploy_rows() -> Vec<Deploy> {
    vec![
        Deploy {
            case: "a product with a description, a CUSTOM selection configuration and two tags",
            resource_type: PRODUCT,
            properties: Value::Null,
            names_product_by: None,
        },
        Deploy {
            case: "a page of that product, naming it by the id that service minted",
            resource_type: PRODUCT_PAGE,
            properties: json!({
                "DisplayContent": { "Title": "Overview", "Body": "# Overview\nWelcome." },
            }),
            names_product_by: Some("ProductId"),
        },
        Deploy {
            case: "a page of that product, naming it by the ARN its Ref returns",
            resource_type: PRODUCT_PAGE,
            properties: json!({
                "DisplayContent": { "Title": "Quotas", "Body": "Limits apply." },
                "Tags": { "team": "docs" },
            }),
            names_product_by: Some("ProductArn"),
        },
        Deploy {
            case: "a portal that includes that product",
            resource_type: PORTAL,
            properties: json!({
                "PortalContent": portal_content("Developer portal"),
                "EndpointConfiguration": { "None": {} },
                "Authorization": portal_authorization(),
            }),
            names_product_by: Some("IncludedProductArns"),
        },
        Deploy {
            case: "a portal that includes no product at all",
            resource_type: PORTAL,
            properties: json!({
                "PortalContent": portal_content("Empty portal"),
                "EndpointConfiguration": { "None": {} },
                "Authorization": portal_authorization(),
                "Tags": { "tier": "gold" },
            }),
            names_product_by: None,
        },
        Deploy {
            case: "the sharing policy of that product",
            resource_type: SHARING_POLICY,
            properties: json!({
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "AWS": "111122223333" },
                        "Action": ["apiportal:GetProduct"],
                        "Resource": "*",
                    }],
                },
            }),
            names_product_by: Some("ProductId"),
        },
    ]
}

/// The product every row declares, which the child rows then name.
fn product_declaration() -> Value {
    json!({
        "Type": PRODUCT,
        "Properties": {
            "DisplayName": "Orders",
            "Description": "declared by a template",
            "ApiSelectionConfiguration": { "ApiSelectionMode": "CUSTOM" },
            "Tags": { "owner": "estate", "tier": "prod" },
        },
    })
}

/// The declared resource under test, with the product of the same template named the way the row
/// names it.
fn declaration(row: &Deploy) -> Value {
    if row.resource_type == PRODUCT {
        return product_declaration();
    }
    let mut properties = row.properties.clone();
    match row.names_product_by {
        Some("IncludedProductArns") => {
            properties["IncludedProductArns"] = json!([{ "Ref": "P" }]);
        }
        Some(attribute) => {
            properties["ProductId"] = json!({ "Fn::GetAtt": ["P", attribute] });
        }
        None => {}
    }
    json!({ "Type": row.resource_type, "Properties": properties })
}

/// The `Fn::GetAtt` attributes one type publishes, which the deploy table reads one output per.
fn published_attributes(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        PRODUCT => &["ProductArn", "ProductId"],
        PRODUCT_PAGE => &["ProductPageArn", "ProductPageId"],
        PORTAL => &["PortalArn", "PortalId"],
        _ => &["ProductId"],
    }
}

/// That service's own read of the resource the stack published, by the handle every call of that
/// service on it takes.
async fn read_back(
    router: &MultiServiceRouter,
    resource_type: &str,
    published: &Value,
    product_id: &str,
) -> (u16, Value) {
    let uri = match resource_type {
        PRODUCT => format!("/products/{}", attribute(published, "ProductId")),
        PRODUCT_PAGE => format!(
            "/products/{product_id}/productpages/{}",
            attribute(published, "ProductPageId")
        ),
        PORTAL => format!("/portals/{}", attribute(published, "PortalId")),
        _ => format!("/products/{product_id}/sharingpolicy"),
    };
    apiportal(router, "GET", &uri, None).await
}

/// One published output of the deployed stack.
fn attribute(published: &Value, name: &str) -> String {
    published
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The member that service's own read reports the resource's identity under.
fn identity_member(resource_type: &str) -> &'static str {
    match resource_type {
        PRODUCT => "productId",
        PRODUCT_PAGE => "productPageId",
        PORTAL => "portalId",
        _ => "productId",
    }
}

/// RULE: a template declaring any `AWS::APIPortal::*` type is admitted, the resource is created in
/// API Portal itself, the stack publishes the handle that service minted as `Ref` and every value
/// the type publishes as `Fn::GetAtt` is the one that service reports for the resource, and
/// `DeleteStack` takes the resource away.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_apiportal_resource_is_created_read_back_and_deleted_in_that_service() {
    for (row_index, row) in deploy_rows().iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let stack = format!("apiportal-deploy-{row_index}");
        let attributes = published_attributes(row.resource_type);
        let mut outputs = json!({ "Ref": { "Value": { "Ref": "R" } } });
        for name in attributes {
            outputs[*name] = json!({ "Value": { "Fn::GetAtt": ["R", name] } });
        }
        outputs["TheProductId"] = json!({ "Value": { "Fn::GetAtt": ["P", "ProductId"] } });
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": { "P": product_declaration(), "R": declaration(row) },
            "Outputs": outputs,
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;

        // Every value the type publishes is a value API Portal really minted: an id inside its own
        // `^[a-z0-9]{10,30}$` and an ARN of this service's own form.
        let mut published = json!({});
        for name in attributes {
            let value = output_value(&described, name).unwrap_or_default();
            assert!(
                !value.is_empty(),
                "case {case:?}: expected a value for {name}, got none"
            );
            assert!(
                is_minted(name, &value),
                "case {case:?}: expected {name} to carry a value that service minted, got \
                 {value:?}"
            );
            published[*name] = json!(value);
        }
        let product_id = output_value(&described, "TheProductId").unwrap_or_default();

        // `Ref` publishes the type's primary identifier, which is also the resource's physical id,
        // so a client reading the stack's resources reaches the same resource.
        let published_ref = output_value(&described, "Ref").unwrap_or_default();
        let recorded = physical_resource_id(&router, case, &stack, "R").await;
        assert_eq!(
            recorded, published_ref,
            "case {case:?}: expected the resource's physical id to be what Ref publishes, got \
             {recorded:?}"
        );

        // ...and that service itself reports the resource under the id it minted.
        let (status, read) = read_back(&router, row.resource_type, &published, &product_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected API Portal to hold the resource the stack published, got \
             {status} with {read}"
        );
        let member_name = identity_member(row.resource_type);
        let expected_identity = match row.resource_type {
            PRODUCT => attribute(&published, "ProductId"),
            PRODUCT_PAGE => attribute(&published, "ProductPageId"),
            PORTAL => attribute(&published, "PortalId"),
            _ => product_id.clone(),
        };
        assert_eq!(
            read.get(member_name).and_then(Value::as_str),
            Some(expected_identity.as_str()),
            "case {case:?}: expected the read to report {expected_identity}, got {read}"
        );

        // A portal that includes the product includes the ARN that service minted for it.
        if row.names_product_by == Some("IncludedProductArns") {
            let included = read["includedProductArns"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                included,
                vec![json!(format!(
                    "arn:aws:{APIPORTAL}:{REGION}:{}:products/{product_id}",
                    ::engine::emulator_account_id()
                ))],
                "case {case:?}: expected the portal to include the product the stack created, got \
                 {read}"
            );
        }

        // Deleting the stack takes the resource away: that service no longer holds it.
        let (delete_status, delete_body) =
            call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            delete_status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {delete_status} with \
             {delete_body}"
        );
        let deleted = settled_stack(case, &router, REGION, &stack).await;
        let settled = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            settled.is_empty() || settled == "DELETE_COMPLETE",
            "case {case:?}: expected the delete to complete, got {settled:?} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let (gone_status, gone) =
            read_back(&router, row.resource_type, &published, &product_id).await;
        assert_eq!(
            gone_status, 404,
            "case {case:?}: expected API Portal to hold the resource no longer, got {gone_status} \
             with {gone}"
        );
    }
}

/// Whether one published value is of the form API Portal mints for it: an id inside
/// `ProductId`'s own `^[a-z0-9]{10,30}$`, or an ARN of this service naming the resource.
fn is_minted(attribute_name: &str, value: &str) -> bool {
    if attribute_name.ends_with("Arn") {
        return value.starts_with(&format!("arn:aws:{APIPORTAL}:{REGION}:"));
    }
    (10..=30).contains(&value.len())
        && value
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

/// RULE: a declaration the OWNING service refuses fails that RESOURCE and rolls the stack back,
/// carrying that service's own sentence as the reason — never a refusal of the submit, and never a
/// stack that completed while the resource it declared exists nowhere.
///
/// The rows differ in which child type names a product that service holds none of, which is the
/// one refusal both of them earn.
#[tokio::test(flavor = "current_thread")]
async fn a_child_naming_a_product_that_service_does_not_hold_rolls_the_stack_back() {
    let rows: &[(&str, &str, Value)] = &[
        (
            "a page declared under a product id no store holds",
            PRODUCT_PAGE,
            json!({
                "ProductId": UNKNOWN_PRODUCT_ID,
                "DisplayContent": { "Title": "Overview", "Body": "# Overview" },
            }),
        ),
        (
            "a sharing policy declared on a product id no store holds",
            SHARING_POLICY,
            json!({
                "ProductId": UNKNOWN_PRODUCT_ID,
                "PolicyDocument": { "Version": "2012-10-17", "Statement": [] },
            }),
        ),
    ];

    for (row_index, (case, resource_type, properties)) in rows.iter().enumerate() {
        let router = emulator();
        let stack = format!("apiportal-unknown-product-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "R": { "Type": resource_type, "Properties": properties },
            },
        })
        .to_string();

        submitted(&router, case, &stack, &template).await;
        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached,
            "ROLLBACK_COMPLETE",
            "case {case:?}: expected the refused resource to roll the stack back, got {reached} \
             with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            &stack,
            "R",
            "CREATE_FAILED",
        )
        .await;
        assert!(
            reason.contains(PRODUCT_NOT_FOUND),
            "case {case:?}: expected the reason to carry API Portal's own sentence \
             {PRODUCT_NOT_FOUND:?}, got {reason:?}"
        );
        assert!(
            reason.contains(NOT_FOUND),
            "case {case:?}: expected the reason to file the failure under {NOT_FOUND:?}, got \
             {reason:?}"
        );
        assert!(
            !reason.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected a provider failure rather than a template-format refusal, \
             got {reason:?}"
        );
    }
}

/// RULE: a changed declaration of a product reaches the product the stack already has — that
/// service's own update call — so the resource keeps the identity it was created under and reports
/// what the new declaration asked for.
///
/// The rows differ in which property the second deployment restates.
#[tokio::test(flavor = "current_thread")]
async fn a_changed_product_declaration_reaches_the_product_where_it_stands() {
    let rows: &[(&str, &str, &str)] = &[
        ("a renamed product", "DisplayName", "Orders v2"),
        (
            "a re-described product",
            "Description",
            "the orders catalogue",
        ),
    ];

    for (row_index, (case, property, changed)) in rows.iter().enumerate() {
        let router = emulator();
        let stack = format!("apiportal-update-{row_index}");
        let template = |value: &str| {
            let mut properties = json!({
                "DisplayName": "Orders",
                "Description": "declared by a template",
                "ApiSelectionConfiguration": { "ApiSelectionMode": "CUSTOM" },
            });
            properties[*property] = json!(value);
            json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": { "P": { "Type": PRODUCT, "Properties": properties }},
                "Outputs": {
                    "ProductId": { "Value": { "Fn::GetAtt": ["P", "ProductId"] } },
                },
            })
            .to_string()
        };

        submitted(&router, case, &stack, &template("Orders")).await;
        let created = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            created,
            "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {created} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(case, &router, REGION, &stack).await;
        let product_id = output_value(&described, "ProductId").unwrap_or_default();

        let (status, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &template(changed)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
        );
        let updated = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            updated,
            "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {updated} with reasons {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );
        let after = settled_stack(case, &router, REGION, &stack).await;
        assert_eq!(
            output_value(&after, "ProductId").unwrap_or_default(),
            product_id,
            "case {case:?}: expected the product to keep the identity it was created under"
        );

        let (read_status, read) =
            apiportal(&router, "GET", &format!("/products/{product_id}"), None).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected API Portal to hold {product_id}, got {read_status} with \
             {read}"
        );
        let member_name = if *property == "DisplayName" {
            "displayName"
        } else {
            "description"
        };
        assert_eq!(
            read.get(member_name).and_then(Value::as_str),
            Some(*changed),
            "case {case:?}: expected the product to report the changed {property}, got {read}"
        );
    }
}
