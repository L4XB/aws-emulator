// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the AWS Service Catalog governance types deploys: the
//! portfolio, the product, the membership of the one in the other, every constraint the
//! portfolio puts on the product, the self-service action and the binding of that action to a
//! product version are each created in Service Catalog's own control plane, the handles the
//! stack publishes resolve through that service's own reads, and deleting the stack takes them
//! all away again.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) resolves in that service, and what that service refuses is a FAILED
//! RESOURCE rather than a template-format error.** Two crates have to agree for that to hold
//! (CloudFormation submits the template and makes the calls, Service Catalog serves them), so
//! the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: WHICH of the
//! governance types the stack declares (the launch-role constraint stated by a role ARN and by
//! a local role name, the notification constraint, the template constraint, the resource-update
//! constraint, the stack-set constraint, the self-service action and its binding), how many
//! resources one stack declares, the template spelling (JSON with long-form intrinsics and YAML
//! with the short-form tags), and whether a constraint is read back by its own id or out of the
//! portfolio's constraint list.
//!
//! The refusal rows differ along the value Service Catalog itself will not take: a stack-set
//! constraint whose `AccountList` names something that is no AWS account (too few digits, too
//! many, a name, digits with separators), which fails the RESOURCE with that service's own
//! `InvalidParametersException` and rolls the stack back — never the `Template format error:
//! Unrecognized resource types` a type CloudFormation does not know is refused with, which no
//! row of either table may ever see.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stack's resources belong
/// to.
const REGION: &str = "us-east-1";

/// How long the suite is willing to wait for a stack operation to settle, and how often it
/// looks again. Generous: the suite waits for the CONDITION (the stack's status) rather than
/// for a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for every one of these types.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The `X-Amz-Target` prefix of AWS Service Catalog's awsJson1_1 wire: its service shape's own
/// name.
const SERVICE_CATALOG_TARGET_PREFIX: &str = "AWS242ServiceCatalogService";

/// The ten resource types under test, as the "AWS resource and property types reference"
/// spells them.
const PORTFOLIO: &str = "AWS::ServiceCatalog::Portfolio";
const PRODUCT: &str = "AWS::ServiceCatalog::CloudFormationProduct";
const PRODUCT_ASSOCIATION: &str = "AWS::ServiceCatalog::PortfolioProductAssociation";
const LAUNCH_ROLE_CONSTRAINT: &str = "AWS::ServiceCatalog::LaunchRoleConstraint";
const LAUNCH_NOTIFICATION_CONSTRAINT: &str = "AWS::ServiceCatalog::LaunchNotificationConstraint";
const LAUNCH_TEMPLATE_CONSTRAINT: &str = "AWS::ServiceCatalog::LaunchTemplateConstraint";
const RESOURCE_UPDATE_CONSTRAINT: &str = "AWS::ServiceCatalog::ResourceUpdateConstraint";
const STACK_SET_CONSTRAINT: &str = "AWS::ServiceCatalog::StackSetConstraint";
const SERVICE_ACTION: &str = "AWS::ServiceCatalog::ServiceAction";
const SERVICE_ACTION_ASSOCIATION: &str = "AWS::ServiceCatalog::ServiceActionAssociation";

/// A template source `CreateProduct` accepts for a product's first version
/// (`ProvisioningArtifactProperties$Info`: "`LoadTemplateFromURL`: the URL of the
/// CloudFormation template in Amazon S3 or GitHub in JSON format").
const TEMPLATE_URL: &str = "https://s3.amazonaws.com/example-bucket/product.json";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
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
        service_com_amazonaws_servicecatalog_aws242servicecatalogservice::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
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

/// Call one AWS Service Catalog operation on its awsJson1_1 wire.
async fn service_catalog(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("servicecatalog.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{SERVICE_CATALOG_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization("servicecatalog"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// Why a stack's resources failed, as CloudFormation records it on the stack's own events.
async fn failure_reasons(router: &MultiServiceRouter, stack_name: &str) -> Vec<String> {
    let (_, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    elements(&body, "ResourceStatusReason")
}

/// The `DescribeStacks` body once the stack rests in a status that is not in progress, or the
/// last one read when the deadline passes. Waits for the CONDITION, looking again until the
/// stack has settled.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        let settled = opt_element(&body, "StackStatus")
            .is_some_and(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if settled || std::time::Instant::now() >= deadline {
            return body;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Create the stack `stack_name` from `template` and answer its settled `DescribeStacks` body.
///
/// Every row asserts the same two things about the submit itself: it is ACCEPTED, and the
/// answer never carries the refusal reserved for a type CloudFormation does not know.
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
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every AWS::ServiceCatalog::* type \
         here is one a template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every declared type to be recognised, got {body}"
    );
    settled_stack(router, case, stack_name).await
}

/// Delete the stack and wait for it to settle, answering the last `DescribeStacks` body.
async fn delete_and_settle(router: &MultiServiceRouter, case: &str, stack_name: &str) {
    let (status, body) =
        cloudformation(router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (_, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        let gone = opt_element(&body, "StackStatus")
            .is_none_or(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if gone || std::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The stack's status, and its outputs as the key/value map a client reads them as.
fn settled(case: &str, body: &str) -> (String, std::collections::BTreeMap<String, String>) {
    let status = opt_element(body, "StackStatus")
        .unwrap_or_else(|| panic!("case {case:?}: no StackStatus in {body}"));
    (status, outputs_of(body))
}

/// One output of a settled stack, which is what a declaration's `Ref` or `Fn::GetAtt`
/// resolved to.
fn output(
    case: &str,
    outputs: &std::collections::BTreeMap<String, String>,
    key: &str,
) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {key} among the outputs {outputs:?}"))
}

/// The one template every deploy row submits, parameterised by the spelling it is written in.
///
/// It declares the whole governance plane at once: a portfolio, a product with one version, the
/// product's membership of the portfolio, four of the five constraint types on that pair, a
/// self-service action and the binding of that action to the product's version. The
/// stack-set constraint is NOT among them — "you cannot have both a `LAUNCH` and a `STACKSET`
/// constraint" (`CreateConstraint$Parameters`) — so it is declared by its own row, on a
/// portfolio and a product of its own.
fn governance_template(suffix: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Portfolio": {
                "Type": PORTFOLIO,
                "Properties": {
                    "DisplayName": format!("cfn-portfolio-{suffix}"),
                    "ProviderName": "platform-engineering",
                    "Description": "the governed portfolio",
                    "Tags": [{"Key": "team", "Value": "platform"}],
                },
            },
            "Product": {
                "Type": PRODUCT,
                "Properties": {
                    "Name": format!("cfn-product-{suffix}"),
                    "Owner": "platform-engineering",
                    "Description": "the governed product",
                    "ProvisioningArtifactParameters": [{
                        "Name": "v1",
                        "Description": "the first version",
                        "Info": {"LoadTemplateFromURL": TEMPLATE_URL},
                    }],
                },
            },
            "Assoc": {
                "Type": PRODUCT_ASSOCIATION,
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                },
            },
            "LaunchRole": {
                "Type": LAUNCH_ROLE_CONSTRAINT,
                "DependsOn": "Assoc",
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                    "Description": "launch with the catalogue role",
                    "RoleArn": "arn:aws:iam::000000000000:role/SCLaunchRole",
                },
            },
            "Notification": {
                "Type": LAUNCH_NOTIFICATION_CONSTRAINT,
                "DependsOn": "Assoc",
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                    "Description": "tell the platform team",
                    "NotificationArns": ["arn:aws:sns:us-east-1:000000000000:catalog-launches"],
                },
            },
            "TemplateRules": {
                "Type": LAUNCH_TEMPLATE_CONSTRAINT,
                "DependsOn": "Assoc",
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                    "Description": "only the approved sizes",
                    "Rules": "{\"Rule1\":{\"Assertions\":[{\"Assert\":{\"Fn::Contains\":[[\"t3.micro\"],{\"Ref\":\"InstanceType\"}]},\"AssertDescription\":\"approved sizes only\"}]}}",
                },
            },
            "ResourceUpdate": {
                "Type": RESOURCE_UPDATE_CONSTRAINT,
                "DependsOn": "Assoc",
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                    "Description": "tags may be updated",
                    "TagUpdateOnProvisionedProduct": "ALLOWED",
                },
            },
            "Action": {
                "Type": SERVICE_ACTION,
                "Properties": {
                    "Name": format!("cfn-restart-{suffix}"),
                    "DefinitionType": "SSM_AUTOMATION",
                    "Description": "restart the instance",
                    "Definition": [
                        {"Key": "Name", "Value": "AWS-RestartEC2Instance"},
                        {"Key": "Version", "Value": "1"},
                        {"Key": "AssumeRole", "Value": "LAUNCH_ROLE"},
                        {"Key": "Parameters", "Value": "[{\"Name\":\"InstanceId\",\"Type\":\"TARGET\"}]"},
                    ],
                },
            },
            "ActionAssoc": {
                "Type": SERVICE_ACTION_ASSOCIATION,
                "Properties": {
                    "ProductId": {"Ref": "Product"},
                    "ProvisioningArtifactId": {"Fn::GetAtt": ["Product", "ProvisioningArtifactIds"]},
                    "ServiceActionId": {"Ref": "Action"},
                },
            },
        },
        "Outputs": {
            "PortfolioId": {"Value": {"Ref": "Portfolio"}},
            "ProductId": {"Value": {"Ref": "Product"}},
            "ArtifactId": {"Value": {"Fn::GetAtt": ["Product", "ProvisioningArtifactIds"]}},
            "LaunchRoleId": {"Value": {"Ref": "LaunchRole"}},
            "NotificationId": {"Value": {"Ref": "Notification"}},
            "TemplateRulesId": {"Value": {"Ref": "TemplateRules"}},
            "ResourceUpdateId": {"Value": {"Ref": "ResourceUpdate"}},
            "ActionId": {"Value": {"Ref": "Action"}},
        },
    })
    .to_string()
}

/// The YAML spelling of a smaller governance stack: a portfolio, a product, the membership and
/// ONE constraint — the launch-role constraint stated by a LOCAL ROLE NAME rather than by a
/// role ARN, which is the other form that constraint's parameters take ("you are required to
/// specify either the `RoleArn` or the `LocalRoleName` but can't use both").
fn local_role_template() -> String {
    format!(
        "\
Resources:
  Portfolio:
    Type: {PORTFOLIO}
    Properties:
      DisplayName: cfn-portfolio-local-role
      ProviderName: platform-engineering
  Product:
    Type: {PRODUCT}
    Properties:
      Name: cfn-product-local-role
      Owner: platform-engineering
      ProvisioningArtifactParameters:
        - Name: v1
          Info:
            LoadTemplateFromURL: {TEMPLATE_URL}
  Assoc:
    Type: {PRODUCT_ASSOCIATION}
    Properties:
      PortfolioId: !Ref Portfolio
      ProductId: !Ref Product
  LaunchRole:
    Type: {LAUNCH_ROLE_CONSTRAINT}
    DependsOn: Assoc
    Properties:
      PortfolioId: !Ref Portfolio
      ProductId: !Ref Product
      LocalRoleName: SCBasicLaunchRole
Outputs:
  PortfolioId:
    Value: !Ref Portfolio
  ProductId:
    Value: !Ref Product
  LaunchRoleId:
    Value: !Ref LaunchRole
"
    )
}

/// A stack-set constraint's own stack: the portfolio, the product, the membership and the
/// `STACKSET` constraint, whose `AccountList` names the accounts the product's stack set is
/// launched into.
fn stack_set_template(suffix: &str, accounts: &Value, regions: &Value) -> String {
    json!({
        "Resources": {
            "Portfolio": {
                "Type": PORTFOLIO,
                "Properties": {
                    "DisplayName": format!("cfn-portfolio-{suffix}"),
                    "ProviderName": "platform-engineering",
                },
            },
            "Product": {
                "Type": PRODUCT,
                "Properties": {
                    "Name": format!("cfn-product-{suffix}"),
                    "Owner": "platform-engineering",
                    "ProvisioningArtifactParameters": [{
                        "Name": "v1",
                        "Info": {"LoadTemplateFromURL": TEMPLATE_URL},
                    }],
                },
            },
            "Assoc": {
                "Type": PRODUCT_ASSOCIATION,
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                },
            },
            "StackSetConstraint": {
                "Type": STACK_SET_CONSTRAINT,
                "DependsOn": "Assoc",
                "Properties": {
                    "PortfolioId": {"Ref": "Portfolio"},
                    "ProductId": {"Ref": "Product"},
                    "Description": "launch into the platform accounts",
                    "AccountList": accounts,
                    "RegionList": regions,
                    "AdminRole": "arn:aws:iam::000000000000:role/SCStackSetAdminRole",
                    "ExecutionRole": "SCStackSetExecutionRole",
                    "StackInstanceControl": "ALLOWED",
                },
            },
        },
        "Outputs": {
            "PortfolioId": {"Value": {"Ref": "Portfolio"}},
            "ProductId": {"Value": {"Ref": "Product"}},
            "ConstraintId": {"Value": {"Ref": "StackSetConstraint"}},
        },
    })
    .to_string()
}

/// The whole governance plane deploys, and every handle the stack publishes resolves through
/// Service Catalog's own reads.
#[tokio::test]
async fn a_governance_stack_is_provisioned_in_service_catalog() {
    let router = build_router();
    let case = "the whole governance plane, JSON spelling";
    let stack_name = "sc-governance-round-trip";
    let body = create_and_settle(&router, case, stack_name, &governance_template("round-trip"))
        .await;
    let (status, outputs) = settled(case, &body);
    assert_eq!(
        status,
        "CREATE_COMPLETE",
        "case {case:?}: expected CREATE_COMPLETE, got {status:?} because {:?}",
        failure_reasons(&router, stack_name).await
    );

    // The portfolio the stack published is one Service Catalog really holds, under the display
    // name and the provider the declaration asked for.
    let portfolio_id = output(case, &outputs, "PortfolioId");
    let (code, described) =
        service_catalog(&router, "DescribePortfolio", &json!({ "Id": portfolio_id })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribePortfolio to resolve {portfolio_id:?}, got {code} with \
         {described}"
    );
    assert_eq!(
        described["PortfolioDetail"]["DisplayName"],
        json!("cfn-portfolio-round-trip"),
        "case {case:?}: expected the declared display name, got {described}"
    );
    assert_eq!(
        described["PortfolioDetail"]["ProviderName"],
        json!("platform-engineering"),
        "case {case:?}: expected the declared provider, got {described}"
    );

    // And so is the product, with the version the declaration described.
    let product_id = output(case, &outputs, "ProductId");
    let artifact_id = output(case, &outputs, "ArtifactId");
    let (code, product) = service_catalog(
        &router,
        "DescribeProductAsAdmin",
        &json!({ "Id": product_id }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeProductAsAdmin to resolve {product_id:?}, got {code} \
         with {product}"
    );
    assert_eq!(
        product["ProductViewDetail"]["ProductViewSummary"]["Name"],
        json!("cfn-product-round-trip"),
        "case {case:?}: expected the declared product name, got {product}"
    );
    let reported_artifacts: Vec<String> = product["ProvisioningArtifactSummaries"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["Id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        reported_artifacts.contains(&artifact_id),
        "case {case:?}: expected the published ProvisioningArtifactIds {artifact_id:?} among \
         {reported_artifacts:?}"
    );

    // The membership is one that service reports for the product.
    let (code, portfolios) = service_catalog(
        &router,
        "ListPortfoliosForProduct",
        &json!({ "ProductId": product_id }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListPortfoliosForProduct to answer, got {code} with {portfolios}"
    );
    let holding: Vec<String> = portfolios["PortfolioDetails"]
        .as_array()
        .map(|details| {
            details
                .iter()
                .filter_map(|detail| detail["Id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        holding.contains(&portfolio_id),
        "case {case:?}: expected {portfolio_id:?} among the portfolios holding the product, got \
         {holding:?}"
    );

    // Each constraint the stack published is one that service holds, of the kind the declaring
    // type names and carrying the parameters its declaration stated.
    let constraints: &[(&str, &str, &str, &str)] = &[
        ("LaunchRoleId", "LAUNCH", "RoleArn", "arn:aws:iam::000000000000:role/SCLaunchRole"),
        (
            "NotificationId",
            "NOTIFICATION",
            "NotificationArns",
            "arn:aws:sns:us-east-1:000000000000:catalog-launches",
        ),
        ("TemplateRulesId", "TEMPLATE", "Rule1", "approved sizes only"),
        (
            "ResourceUpdateId",
            "RESOURCE_UPDATE",
            "TagUpdateOnProvisionedProduct",
            "ALLOWED",
        ),
    ];
    for (output_key, constraint_type, carried, value) in constraints {
        let id = output(case, &outputs, output_key);
        let (code, constraint) =
            service_catalog(&router, "DescribeConstraint", &json!({ "Id": id })).await;
        assert_eq!(
            code, 200,
            "case {case:?}/{output_key}: expected DescribeConstraint to resolve {id:?}, got \
             {code} with {constraint}"
        );
        assert_eq!(
            constraint["ConstraintDetail"]["Type"],
            json!(constraint_type),
            "case {case:?}/{output_key}: expected a {constraint_type} constraint, got \
             {constraint}"
        );
        assert_eq!(
            constraint["ConstraintDetail"]["PortfolioId"],
            json!(portfolio_id),
            "case {case:?}/{output_key}: expected the constraint on {portfolio_id:?}, got \
             {constraint}"
        );
        assert_eq!(
            constraint["ConstraintDetail"]["ProductId"],
            json!(product_id),
            "case {case:?}/{output_key}: expected the constraint on {product_id:?}, got \
             {constraint}"
        );
        let parameters = constraint["ConstraintParameters"].as_str().unwrap_or_default();
        assert!(
            parameters.contains(carried) && parameters.contains(value),
            "case {case:?}/{output_key}: expected the parameters to carry {carried:?} and \
             {value:?}, got {parameters:?}"
        );
    }

    // All four are on the portfolio, which is the list a client reads them out of.
    let (code, listed) = service_catalog(
        &router,
        "ListConstraintsForPortfolio",
        &json!({ "PortfolioId": portfolio_id, "ProductId": product_id }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListConstraintsForPortfolio to answer, got {code} with {listed}"
    );
    let listed_types: Vec<String> = listed["ConstraintDetails"]
        .as_array()
        .map(|details| {
            details
                .iter()
                .filter_map(|detail| detail["Type"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for (_, constraint_type, _, _) in constraints {
        assert!(
            listed_types.contains(&(*constraint_type).to_string()),
            "case {case:?}: expected {constraint_type:?} among the portfolio's constraints, got \
             {listed_types:?}"
        );
    }

    // The self-service action is one that service holds, with the definition the declaration's
    // `{Key, Value}` list states, and it is bound to the product version the stack published.
    let action_id = output(case, &outputs, "ActionId");
    let (code, action) =
        service_catalog(&router, "DescribeServiceAction", &json!({ "Id": action_id })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeServiceAction to resolve {action_id:?}, got {code} with \
         {action}"
    );
    assert_eq!(
        action["ServiceActionDetail"]["Definition"]["Name"],
        json!("AWS-RestartEC2Instance"),
        "case {case:?}: expected the declared definition, got {action}"
    );
    assert_eq!(
        action["ServiceActionDetail"]["ServiceActionSummary"]["DefinitionType"],
        json!("SSM_AUTOMATION"),
        "case {case:?}: expected the declared definition type, got {action}"
    );
    let (code, bound) = service_catalog(
        &router,
        "ListServiceActionsForProvisioningArtifact",
        &json!({ "ProductId": product_id, "ProvisioningArtifactId": artifact_id }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListServiceActionsForProvisioningArtifact to answer, got {code} \
         with {bound}"
    );
    let bound_ids: Vec<String> = bound["ServiceActionSummaries"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["Id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        bound_ids.contains(&action_id),
        "case {case:?}: expected {action_id:?} bound to the product version, got {bound_ids:?}"
    );

    // Deleting the stack takes every one of them away again.
    delete_and_settle(&router, case, stack_name).await;
    for (output_key, _, _, _) in constraints {
        let id = output(case, &outputs, output_key);
        let (code, gone) =
            service_catalog(&router, "DescribeConstraint", &json!({ "Id": id })).await;
        assert_eq!(
            code, 400,
            "case {case:?}/{output_key}: expected the constraint to be gone after the stack's \
             delete, got {code} with {gone}"
        );
    }
    let (code, gone) =
        service_catalog(&router, "DescribePortfolio", &json!({ "Id": portfolio_id })).await;
    assert_eq!(
        code, 400,
        "case {case:?}: expected the portfolio to be gone after the stack's delete, got {code} \
         with {gone}"
    );
}

/// The same rule over the OTHER form a launch-role constraint's parameters take, in the YAML
/// spelling and with a smaller stack: a local role name rather than a role ARN.
#[tokio::test]
async fn a_launch_role_constraint_may_name_a_local_role() {
    let router = build_router();
    let case = "a local role name, YAML spelling";
    let stack_name = "sc-governance-local-role";
    let body = create_and_settle(&router, case, stack_name, &local_role_template()).await;
    let (status, outputs) = settled(case, &body);
    assert_eq!(
        status,
        "CREATE_COMPLETE",
        "case {case:?}: expected CREATE_COMPLETE, got {status:?} because {:?}",
        failure_reasons(&router, stack_name).await
    );
    let id = output(case, &outputs, "LaunchRoleId");
    let (code, constraint) =
        service_catalog(&router, "DescribeConstraint", &json!({ "Id": id })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeConstraint to resolve {id:?}, got {code} with \
         {constraint}"
    );
    assert_eq!(
        constraint["ConstraintDetail"]["Type"],
        json!("LAUNCH"),
        "case {case:?}: expected a LAUNCH constraint, got {constraint}"
    );
    let parameters = constraint["ConstraintParameters"].as_str().unwrap_or_default();
    assert!(
        parameters.contains("LocalRoleName") && parameters.contains("SCBasicLaunchRole"),
        "case {case:?}: expected the parameters to carry the declared local role, got \
         {parameters:?}"
    );
    assert!(
        !parameters.contains("RoleArn"),
        "case {case:?}: expected no RoleArn in the parameters the declaration did not state, got \
         {parameters:?}"
    );
}

/// A stack-set constraint deploys, and its `AccountList`, `RegionList` and roles reach Service
/// Catalog as the `STACKSET` parameter document that kind of constraint takes.
///
/// The rows differ along what the account list names — the account the catalogue lives in,
/// which Service Catalog names `self`, or accounts named by id — and along the Regions the
/// stack set is launched into and how many of them there are.
#[tokio::test]
async fn a_stack_set_constraint_is_provisioned_in_service_catalog() {
    let router = build_router();
    let rows: &[(&str, &str, Value, Value)] = &[
        (
            "the catalogue's own account, one Region",
            "sc-stackset-self",
            json!(["self"]),
            json!(["us-east-1"]),
        ),
        (
            "two accounts named by id, three Regions",
            "sc-stackset-ids",
            json!(["000000000000", "210987654321"]),
            json!(["us-east-1", "eu-west-1", "ap-south-1"]),
        ),
    ];
    for (case, stack_name, accounts, regions) in rows {
        let body = create_and_settle(
            &router,
            case,
            stack_name,
            &stack_set_template(stack_name, accounts, regions),
        )
        .await;
        let (status, outputs) = settled(case, &body);
        assert_eq!(
            status,
            "CREATE_COMPLETE",
            "case {case:?}: expected CREATE_COMPLETE, got {status:?} because {:?}",
            failure_reasons(&router, stack_name).await
        );
        let id = output(case, &outputs, "ConstraintId");
        let (code, constraint) =
            service_catalog(&router, "DescribeConstraint", &json!({ "Id": id })).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected DescribeConstraint to resolve {id:?}, got {code} with \
             {constraint}"
        );
        assert_eq!(
            constraint["ConstraintDetail"]["Type"],
            json!("STACKSET"),
            "case {case:?}: expected a STACKSET constraint, got {constraint}"
        );
        let parameters = constraint["ConstraintParameters"].as_str().unwrap_or_default();
        let document: Value = serde_json::from_str(parameters).unwrap_or_else(|_| {
            panic!("case {case:?}: the parameters are JSON, got {parameters:?}")
        });
        assert_eq!(
            document["Properties"]["AccountList"], *accounts,
            "case {case:?}: expected the declared account list, got {document}"
        );
        assert_eq!(
            document["Properties"]["RegionList"], *regions,
            "case {case:?}: expected the declared region list, got {document}"
        );
        assert_eq!(
            document["Properties"]["ExecutionRole"],
            json!("SCStackSetExecutionRole"),
            "case {case:?}: expected the declared execution role, got {document}"
        );
        assert_eq!(
            document["Properties"]["StackInstanceControl"],
            json!("ALLOWED"),
            "case {case:?}: expected the declared stack-instance control, got {document}"
        );
    }
}

/// An `AccountList` entry that names no account fails the RESOURCE with Service Catalog's own
/// refusal and rolls the stack back — never a template-format error.
///
/// The rows differ along WHAT the offending entry is: the account list names its accounts by
/// id, and the one exception is the list that is exactly the `self` keyword — so that keyword
/// beside an id, a name, digits with separators and an empty entry are each outside the rule.
#[tokio::test]
async fn an_account_list_that_names_no_account_fails_the_resource() {
    let router = build_router();
    let rows: &[(&str, &str, Value)] = &[
        (
            "the keyword beside an account id",
            "sc-stackset-mixed",
            json!(["self", "123456789012"]),
        ),
        (
            "the keyword twice",
            "sc-stackset-twice",
            json!(["self", "self"]),
        ),
        ("a name", "sc-stackset-name", json!(["platform-account"])),
        (
            "digits with separators",
            "sc-stackset-separators",
            json!(["1234-5678-9012"]),
        ),
        (
            "an account id beside a name",
            "sc-stackset-id-and-name",
            json!(["000000000000", "platform-account"]),
        ),
        ("an empty entry", "sc-stackset-empty-entry", json!([""])),
    ];
    for (case, stack_name, accounts) in rows {
        let body = create_and_settle(
            &router,
            case,
            stack_name,
            &stack_set_template(stack_name, accounts, &json!(["us-east-1"])),
        )
        .await;
        let (status, _) = settled(case, &body);
        assert_eq!(
            status, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back on Service Catalog's refusal, got \
             {status:?}"
        );
        let reasons = failure_reasons(&router, stack_name).await;
        assert!(
            reasons.iter().any(|reason| reason.contains("AccountList")),
            "case {case:?}: expected a refusal naming the AccountList, got {reasons:?}"
        );
        assert!(
            reasons
                .iter()
                .any(|reason| reason.contains("(Service: ServiceCatalog, Status Code: 400")),
            "case {case:?}: expected the refusal to carry that service's own SDK diagnostic, \
             got {reasons:?}"
        );
        assert!(
            !reasons
                .iter()
                .any(|reason| reason.contains(UNRECOGNIZED_TYPES)),
            "case {case:?}: expected the type to be recognised, got {reasons:?}"
        );
    }
}
