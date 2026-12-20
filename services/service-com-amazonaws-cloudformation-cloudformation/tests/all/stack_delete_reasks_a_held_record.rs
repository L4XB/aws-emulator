// SPDX-License-Identifier: CC0-1.0

//! Deleting a stack whose resource the OWNING SERVICE still sees held by something else, end
//! to end over the awsQuery wire.
//!
//! RULE under test: **a stack deletion RE-ASKS the owning service about a resource it refused
//! to delete because something ELSE still holds it — whatever error code that service words
//! that class with — because the holder can itself be on its way out of the same teardown, so
//! a stack every one of whose resources can be given up reaches `DELETE_COMPLETE` rather than
//! `DELETE_FAILED`; a refusal that is still standing when the re-asking runs out is the
//! deletion's own failure, reported on the resource it was about.**
//!
//! Amazon API Gateway words that class as `ConflictException` (HTTP 409): `DeleteAuthorizer`
//! refuses while a `Method` of the api still names the authorizer in its `authorizerId`
//! (`smithy_query(query="operation", operation="DeleteAuthorizer")` models that error on the
//! call), and `DeleteModel` refuses while a method still names the model in its
//! `requestModels` ("a key-value map specifying data schemas … the value is a `Model` name").
//! The holder in both cases is a METHOD, which lives on the api's `Resource` — a stack
//! resource of its own whose delete takes its methods with it — so the refusal clears as soon
//! as the teardown reaches that resource, however the method got there.
//!
//! Why it matters: a client that deletes a stack waits for `DELETE_COMPLETE`, and a teardown
//! that gives up on the first conflict leaves the stack in `DELETE_FAILED` with its api, its
//! role and its functions still standing — so the wait never returns and a second deploy of
//! the same template collides with what the first left behind.
//!
//! The rows differ along what the rule generalises over: WHICH record of the api is held (an
//! authorizer and a model, two different resource types with two different refusal sentences),
//! and WHETHER the holder is itself on its way out — the last row's method sits on a resource
//! the stack does not own, so nothing in the teardown ever takes it away and the bound is
//! what the deletion reports.

use serde_json::{json, Value};

use crate::apigateway_vpc_link_resources::{apigateway, apigateway_with_body};
use crate::harness::{quoted_and_class, settled_stack_status};
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, router, settled_stack,
    wait_for_the_transition, xml_text, ACCOUNT_ID, REGION,
};

/// The stack statuses this suite is stated about.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const DELETE_FAILED: &str = "DELETE_FAILED";

/// The `HandlerErrorCode` a conflict is reported under, which is what says the refusal was
/// about the resource being held rather than about the declaration.
const RESOURCE_CONFLICT: &str = "ResourceConflict";

/// The content type a row's method maps its model to.
const JSON: &str = "application/json";

/// The logical ids the templates declare. The held record is declared under a logical id
/// that sorts AFTER the api's `Resource`, so it is created after that resource and therefore
/// deleted before it: the teardown reaches the conflict first and the resource that clears it
/// second, which is the order the recorded trajectory produces.
const API: &str = "Api";
const GATED: &str = "GatedResource";
const HOLDER: &str = "HeldRecord";

/// WHICH record of the api the method holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// An `AWS::ApiGateway::Authorizer` the method names in its `authorizerId`.
    Authorizer,
    /// An `AWS::ApiGateway::Model` the method names in its `requestModels`.
    Model,
}

/// One row: the stack it deploys, which record the method holds, and whether the method sits
/// on a resource the STACK owns.
struct Row {
    case: &'static str,
    stack: &'static str,
    held: Held,
    /// Whether the method that holds the record sits on the stack's own `Resource`. `false`
    /// puts it on a resource created outside the stack, which no teardown takes away.
    holder_in_the_stack: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an authorizer a method on the stack's own resource still names",
        stack: "apigw-authorizer-held-by-a-method",
        held: Held::Authorizer,
        holder_in_the_stack: true,
    },
    Row {
        case: "a model a method on the stack's own resource still names",
        stack: "apigw-model-held-by-a-method",
        held: Held::Model,
        holder_in_the_stack: true,
    },
    Row {
        case: "an authorizer a method outside the stack still names",
        stack: "apigw-authorizer-held-from-outside",
        held: Held::Authorizer,
        holder_in_the_stack: false,
    },
];

/// The name the row's model is created under, which the method then names.
fn model_name(row: &Row) -> String {
    format!("Held{}", row.stack.replace('-', ""))
}

/// The template one row deploys: the api, the resource the held record's holder will sit on
/// (for the row whose holder is the stack's own), and the record itself.
fn template(row: &Row) -> String {
    let mut resources = json!({
        API: {
            "Type": "AWS::ApiGateway::RestApi",
            "Properties": { "Name": format!("{}-api", row.stack) },
        },
    });
    if row.holder_in_the_stack {
        resources[GATED] = json!({
            "Type": "AWS::ApiGateway::Resource",
            "Properties": {
                "RestApiId": { "Ref": API },
                "ParentId": { "Fn::GetAtt": [API, "RootResourceId"] },
                "PathPart": "gated",
            },
        });
    }
    let holder = match row.held {
        Held::Authorizer => json!({
            "Type": "AWS::ApiGateway::Authorizer",
            "Properties": {
                "RestApiId": { "Ref": API },
                "Name": format!("{}-gate", row.stack),
                "Type": "TOKEN",
                "IdentitySource": "method.request.header.Authorization",
                "AuthorizerUri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                     arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:{}-gate/invocations",
                    row.stack
                ),
            },
        }),
        Held::Model => json!({
            "Type": "AWS::ApiGateway::Model",
            "Properties": {
                "RestApiId": { "Ref": API },
                "Name": model_name(row),
                "ContentType": JSON,
                "Schema": {
                    "$schema": "http://json-schema.org/draft-04/schema#",
                    "title": "Held",
                    "type": "object",
                },
            },
        }),
    };
    resources[HOLDER] = holder;
    let mut outputs = json!({
        "ApiId": { "Value": { "Ref": API } },
        "RootResourceId": { "Value": { "Fn::GetAtt": [API, "RootResourceId"] } },
        "HeldId": { "Value": { "Ref": HOLDER } },
    });
    if row.holder_in_the_stack {
        outputs["GatedId"] = json!({ "Value": { "Ref": GATED } });
    }
    json!({ "Resources": resources, "Outputs": outputs }).to_string()
}

/// One of the settled stack's outputs.
fn published(case: &str, body: &str, key: &str) -> String {
    crate::stack_lifecycle::output_value(body, key)
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key} output: {body}"))
}

/// RULE: the deletion re-asks a refusal that says something else holds the resource, and
/// reports one that is still standing when the re-asking runs out.
#[tokio::test]
async fn a_stack_deletion_reasks_a_resource_another_record_still_holds() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (status, created) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );
        wait_for_the_transition().await;
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, CREATE_COMPLETE,
            "case {case:?}: the stack must settle {CREATE_COMPLETE}, got {settled:?}"
        );
        let (status, described) = call(
            &router,
            "DescribeStacks",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {status} {described}"
        );
        let api = published(case, &described, "ApiId");
        let held = published(case, &described, "HeldId");

        // WHERE the holding method sits: the stack's own resource, or one created outside the
        // stack, which no teardown of it takes away.
        let resource = if row.holder_in_the_stack {
            published(case, &described, "GatedId")
        } else {
            let root = published(case, &described, "RootResourceId");
            let (status, created) = apigateway_with_body(
                &router,
                "POST",
                &format!("/restapis/{api}/resources/{root}"),
                Some(&json!({ "pathPart": "outside" })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: CreateResource must answer 201, got {status} {created}"
            );
            created
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: CreateResource returned no id"))
                .to_string()
        };

        // The METHOD that holds the record, attached through API Gateway's own wire: a method
        // is not a resource of this stack at all, which is exactly the case the rule is about.
        let method = match row.held {
            Held::Authorizer => json!({ "authorizationType": "CUSTOM", "authorizerId": held }),
            Held::Model => json!({
                "authorizationType": "NONE",
                "requestModels": { JSON: held },
            }),
        };
        let (status, attached) = apigateway_with_body(
            &router,
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET"),
            Some(&method),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: PutMethod must answer 201, got {status} {attached}"
        );

        let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} {body}"
        );
        wait_for_the_transition().await;
        let body = settled_stack(&router, case, row.stack).await;
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();

        if row.holder_in_the_stack {
            // The holder went away with the resource it sat on, so the re-ask carried the
            // delete through and the deletion is complete — a stack this service no longer
            // reports at all is one whose deletion was carried out.
            assert!(
                reported.is_empty() || reported == DELETE_COMPLETE,
                "case {case:?}: expected the deletion to be carried out, got {reported:?} with \
                 {body}"
            );
            // ...and the owning service holds nothing of the api afterwards.
            let (status, read) = apigateway(&router, "GET", &format!("/restapis/{api}")).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected API Gateway to hold no api {api:?} afterwards, got \
                 {status} {read}"
            );
        } else {
            // Nothing took the holder away, so the refusal outlived the re-asking and is the
            // deletion's own failure, reported on the resource it was about.
            assert_eq!(
                reported, DELETE_FAILED,
                "case {case:?}: expected the standing refusal to fail the deletion, got \
                 {reported:?} with {body}"
            );
            let reason = resource_event_reason(&router, row.stack, HOLDER, DELETE_FAILED).await;
            let (quoted, class) = quoted_and_class(case, &reason);
            assert_eq!(
                class, RESOURCE_CONFLICT,
                "case {case:?}: expected the refusal to be classed as a conflict, got {reason:?}"
            );
            assert!(
                quoted.contains("GET"),
                "case {case:?}: expected the refusal to name the holding method, got {quoted:?}"
            );
            // ...and the record the refusal was about is still there, which is what the
            // refusal said.
            let (status, read) = apigateway(
                &router,
                "GET",
                &format!("/restapis/{api}/authorizers/{held}"),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the refused authorizer to still be held, got {status} \
                 {read}"
            );
        }
    }
}
