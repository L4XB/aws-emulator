// SPDX-License-Identifier: CC0-1.0

//! The registry record and the provisioning schema of a PUBLIC resource type Amazon Web
//! Services publishes.
//!
//! The rule every case here holds the service to: **the CloudFormation extension registry of
//! every account and Region holds a public record for every resource type Amazon Web Services
//! publishes — whether or not this emulator provisions one and whether or not the type
//! publishes a return value — and every record it holds is described with the provisioning
//! schema that defines the type: a `Schema` naming the type, defining the properties it has,
//! and declaring the properties a resource of it cannot be created without where the type's
//! schema requires any.** A client reads the registry BEFORE it issues a call, so a record
//! answered without its schema cannot be told apart from a type that is not registered at all,
//! and a published type the registry does not hold tells a caller the account cannot provision
//! it.
//!
//! The rows differ along what the rule generalises over: whether the type publishes return
//! values of its own, whether the workspace records its handler block, whether this emulator
//! provisions one at all, whether a resource provider stands behind the type, and whether its
//! schema declares one required property, several, or none.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{call, member, refusal, router, xml_text};

/// The registry's modelled 404 and the message it carries, spelled out rather than read from
/// the crate.
const NOT_FOUND_CODE: &str = "TypeNotFoundException";

async fn describe_type(router: &MultiServiceRouter, type_name: &str) -> (u16, String) {
    call(
        router,
        "DescribeType",
        &[member("Type", "RESOURCE"), member("TypeName", type_name)],
    )
    .await
}

/// The `<Schema>` of a read that must succeed, parsed.
async fn schema_of(router: &MultiServiceRouter, type_name: &str) -> Value {
    let (status, body) = describe_type(router, type_name).await;
    assert_eq!(
        status, 200,
        "case {type_name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    let schema = xml_text(&body, "Schema")
        .unwrap_or_else(|| panic!("case {type_name:?}: expected a <Schema>, got {body:?}"));
    serde_json::from_str(&schema).unwrap_or_else(|error| {
        panic!("case {type_name:?}: expected the schema to be JSON, got {schema:?} ({error})")
    })
}

/// One row: a published resource type, why it is a row, the properties its schema must
/// declare `required`, and the handlers its schema must declare, in NAME order.
///
/// Source for each required list: the type's own entry in the "AWS resource and property
/// types reference" of the CloudFormation User Guide — every property it publishes with
/// "Required: Yes" — which is the `required` list of the type's resource provider definition
/// schema. `AWS::CloudFormation::StackSet` publishes `PermissionModel` ("describes how the IAM
/// roles required for stack set operations are created") and `StackSetName` that way;
/// `AWS::CloudFormation::Stack` publishes the `StackName` a stack is created under, which
/// CloudFormation's own `CreateStack` declares required too. A type whose required list is
/// empty here is one no property of which the reference publishes as required, or one this
/// emulator records no required list for — in both cases the schema declares no `required` at
/// all, since an empty list would state that a resource of the type can be created with no
/// property whatsoever.
///
/// Source for each handler block: the events the type's own owning service publishes calls for
/// — a log group is created, read, changed in place, enumerated and removed, while a Lake
/// Formation data cells filter is created, read, enumerated and removed and never changed in
/// place (every property of it "Update requires: Replacement"). A row with no handler is a
/// type whose block the workspace does not record, which states none rather than an empty one.
struct Row {
    case: &'static str,
    type_name: &'static str,
    required: &'static [&'static str],
    handlers: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a type that publishes return values and whose handler block is recorded",
        type_name: "AWS::ApiGateway::RestApi",
        required: &[],
        handlers: &["create", "delete", "list", "read", "update"],
    },
    Row {
        case: "a type whose provider answers every event, read back through the registry",
        type_name: "AWS::Logs::LogGroup",
        required: &[],
        handlers: &["create", "delete", "list", "read", "update"],
    },
    Row {
        case: "a type that publishes NO return value, provisioned by this emulator",
        type_name: "AWS::CloudFormation::Stack",
        required: &["StackName"],
        handlers: &[],
    },
    Row {
        case: "a type this emulator provisions nothing of, with several required properties",
        type_name: "AWS::CloudFormation::StackSet",
        required: &["PermissionModel", "StackSetName"],
        handlers: &[],
    },
    Row {
        case: "another service's type, whose provider declares no update handler",
        type_name: "AWS::LakeFormation::DataCellsFilter",
        required: &[],
        handlers: &["create", "delete", "list", "read"],
    },
    Row {
        case: "a type no resource provider stands behind",
        type_name: "AWS::CloudFormation::WaitCondition",
        required: &[],
        handlers: &[],
    },
    Row {
        case: "a type whose required list is one property of a nested service, whose provider \
               declares no update handler",
        type_name: "AWS::Logs::LogStream",
        required: &["LogGroupName"],
        handlers: &["create", "delete", "list", "read"],
    },
];

/// Every row is described with the document that defines it: a `Schema` naming the type, with
/// each property its `required` list carries defined in its own `properties`, so a client can
/// read off the registry which property a resource of the type cannot be created without.
#[tokio::test]
async fn every_published_resource_type_is_described_with_its_schema() {
    let router = router();

    for Row {
        case,
        type_name,
        required,
        handlers,
    } in ROWS
    {
        let document = schema_of(&router, type_name).await;
        let named = document.get("typeName").and_then(Value::as_str);
        assert_eq!(
            named,
            Some(*type_name),
            "case {case:?}: expected the schema to name its own type, got {named:?} in \
             {document:?}"
        );
        let declared: Vec<String> = document
            .get("required")
            .and_then(Value::as_array)
            .map(|properties| {
                properties
                    .iter()
                    .map(|property| property.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            declared, *required,
            "case {case:?}: expected the required properties {required:?}, got {declared:?} \
             in {document:?}"
        );
        // Every required property is defined in the document it is required by: a client
        // reading the list off the registry can read what the property is in the same place.
        for property in *required {
            let defined = document
                .pointer(&format!("/properties/{property}"))
                .and_then(|property| property.get("type"))
                .and_then(Value::as_str);
            assert_eq!(
                defined,
                Some("string"),
                "case {case:?}: expected {property:?} to be defined, got {defined:?} in \
                 {document:?}"
            );
        }
        // The events the type's provider answers, which is what tells a client which actions
        // the type supports: declared for a type whose handler block the workspace records,
        // and stated as nothing at all — rather than as an empty block — for one it does not.
        let mut declared: Vec<String> = document
            .get("handlers")
            .and_then(Value::as_object)
            .map(|handlers| handlers.keys().cloned().collect())
            .unwrap_or_default();
        declared.sort();
        assert_eq!(
            declared, *handlers,
            "case {case:?}: expected the handlers {handlers:?}, got {declared:?} in \
             {document:?}"
        );
    }
}

/// A name the registry holds NO record for is still refused with the modelled 404, so the
/// records above are a catalogue rather than an answer for any name at all.
///
/// The rows differ along what the name is: a type under a namespace that publishes resource
/// types but not this one, a namespace that publishes none, and a resource type a template
/// TRANSFORM expands away before anything provisions one — no handler package stands behind
/// that last one, so no account's registry holds it.
#[tokio::test]
async fn a_name_the_public_registry_holds_no_record_for_is_refused() {
    let router = router();

    for (case, type_name) in [
        ("a namespace that publishes no such type", "AWS::SQS::NotAQueue"),
        ("a namespace that publishes nothing", "AWS::NotAService::NotAType"),
        (
            "a type the AWS::Serverless-2016-10-31 transform expands away",
            "AWS::Serverless::Function",
        ),
    ] {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} with {body:?}"
        );
        assert_eq!(
            refusal(&body),
            (
                NOT_FOUND_CODE.to_string(),
                format!("The type '{type_name}' cannot be found."),
            ),
            "case {case:?}: expected the registry's own 404 naming the type, got {body:?}"
        );
    }
}
