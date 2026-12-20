// SPDX-License-Identifier: CC0-1.0

//! The readers of [`super`] that take no owning service: which identifier each of these six
//! types publishes a resource under, and the request one declaration is written as.

use super::*;

/// One deployed resource of one of these types, which is all the readers below need.
fn resource(resource_type: &str, physical_resource_id: &str, properties: Value) -> StoredResource {
    StoredResource {
        logical_id: "ABinding".to_string(),
        resource_type: resource_type.to_string(),
        physical_resource_id: physical_resource_id.to_string(),
        attributes: BTreeMap::new(),
        metadata: None,
        properties,
        materialised: true,
        deletion_policy: None,
        update_replace_policy: None,
    }
}

/// Every type these arms provision is a type a template may DECLARE and a type this emulator
/// provisions: a provisioned type the catalogue of recognised types does not carry would be
/// refused at submit with "Unrecognized resource types", and a recognised one with no
/// provisioner would reach `CREATE_COMPLETE` having created nothing.
#[test]
fn every_binding_type_is_recognized_and_provisioned() {
    for resource_type in [
        COGNITO_LOG_DELIVERY_CONFIGURATION,
        COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT,
        COGNITO_USER_POOL_UI_CUSTOMIZATION_ATTACHMENT,
        COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT,
        COGNITO_MANAGED_LOGIN_BRANDING,
        COGNITO_TERMS,
    ] {
        assert!(
            crate::state::resource_types::is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
             it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(resource_type).is_some(),
            "case {resource_type:?}: expected a provisioner, got none"
        );
    }
}

/// RULE: a resource of one of these types is published under its type's primary identifier —
/// the declared values that name the record in the owning service, joined — rather than under
/// an identifier CloudFormation generated.
///
/// The rows span what the rule generalises over: how many parts the identity has (one, two,
/// three), and whether the app-client part is a real client or the word that names the
/// pool-level level.
#[test]
fn a_binding_is_published_under_the_values_that_name_it() {
    // (case, the type, the declared properties, the identifier the resource must be published
    // under)
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a log delivery configuration, named by its pool alone",
            COGNITO_LOG_DELIVERY_CONFIGURATION,
            serde_json::json!({"UserPoolId": "us-west-2_1f14238ba"}),
            "us-west-2_1f14238ba",
        ),
        (
            "a risk configuration of one app client",
            COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT,
            serde_json::json!({"UserPoolId": "eu-west-1_zz9", "ClientId": "2abcdef"}),
            "eu-west-1_zz9|2abcdef",
        ),
        (
            "a risk configuration of the pool-level level",
            COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT,
            serde_json::json!({"UserPoolId": "eu-west-1_zz9", "ClientId": "ALL"}),
            "eu-west-1_zz9|ALL",
        ),
        (
            "a UI customization of one app client",
            COGNITO_USER_POOL_UI_CUSTOMIZATION_ATTACHMENT,
            serde_json::json!({"UserPoolId": "ap-south-1_q1", "ClientId": "7zzz", "CSS": ".x{}"}),
            "ap-south-1_q1|7zzz",
        ),
        (
            "a membership, named by its pool, its group and its user",
            COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT,
            serde_json::json!({
                "UserPoolId": "us-east-1_abc123",
                "GroupName": "store-admins",
                "Username": "ada",
            }),
            "us-east-1_abc123|store-admins|ada",
        ),
    ];
    for (case, resource_type, properties, expected) in rows {
        let created = binding_created(&resource(resource_type, "Stack-Binding-ABC", properties.clone()));
        assert_eq!(
            created.physical_resource_id.as_deref(),
            Some(*expected),
            "case {case:?}: expected the identifier {expected:?}, got {:?}",
            created.physical_resource_id
        );
        assert!(
            created.attributes.is_empty(),
            "case {case:?}: expected no attribute of its own, got {:?}",
            created.attributes
        );
    }
}

/// RULE: a managed-login resource is published under its pool and the identifier Amazon Cognito
/// MINTED, and publishes that identifier as its one attribute.
#[test]
fn a_managed_login_resource_is_published_under_the_id_the_service_minted() {
    // (case, the type, the attribute carrying the minted id, the answer the create gave)
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "a branding style",
            COGNITO_MANAGED_LOGIN_BRANDING,
            MANAGED_LOGIN_BRANDING_ID,
            serde_json::json!({"ManagedLoginBranding": {
                "ManagedLoginBrandingId": "dfe6e46c-4c0c-4bb0-9f99-ba4e0f16b9fa",
            }}),
        ),
        (
            "a set of terms documents",
            COGNITO_TERMS,
            TERMS_ID,
            serde_json::json!({"Terms": {
                "TermsId": "0f5b57f7-4f00-4f5f-8c2b-3f4e7f8f9a0b",
            }}),
        ),
    ];
    for (case, resource_type, attribute, answered) in rows {
        let container = if *resource_type == COGNITO_TERMS {
            TERMS
        } else {
            MANAGED_LOGIN_BRANDING
        };
        let declared = resource(
            resource_type,
            "Stack-Binding-ABC",
            serde_json::json!({"UserPoolId": "us-west-2_pool1", "ClientId": "4client"}),
        );
        let minted = minted_id(answered, container, attribute, &declared)
            .unwrap_or_else(|refusal| panic!("case {case:?}: expected an id, got {refusal:?}"));
        let created = minted_identity(&declared, attribute, minted.clone())
            .unwrap_or_else(|refusal| panic!("case {case:?}: expected a resource, got {refusal:?}"));
        let expected = format!("us-west-2_pool1|{minted}");
        assert_eq!(
            created.physical_resource_id.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the identifier {expected:?}, got {:?}",
            created.physical_resource_id
        );
        assert_eq!(
            created.attributes.get(*attribute).map(String::as_str),
            Some(minted.as_str()),
            "case {case:?}: expected the minted id published as {attribute}, got {:?}",
            created.attributes
        );
        // The minted half is read back off the record the create left, whether from the
        // attribute or from the identifier the resource is published under.
        let mut published = declared.clone();
        published.physical_resource_id = expected.clone();
        assert_eq!(
            recorded_id(&published, attribute).ok(),
            Some(minted.clone()),
            "case {case:?}: expected the minted id to be read back off the record, got none"
        );
    }
}

/// RULE: a threat-protection declaration reaches the owning service addressed by the level it
/// states, whichever level that is — the `ClientId` travels as written, the pool-level record
/// being the one that API's own `ALL` names.
///
/// The rows span the forms a declaration states the level in: a real app client, the word that
/// names the pool-level record, and a declaration that names no client at all.
#[test]
fn a_risk_declaration_is_addressed_by_the_level_it_states() {
    // (case, the declared `ClientId`, the `ClientId` the request must carry)
    let rows: &[(&str, Option<&str>, Option<&str>)] = &[
        ("one app client", Some("2abcdef"), Some("2abcdef")),
        ("the pool-level record", Some("ALL"), Some("ALL")),
        ("a declaration naming no client", None, None),
    ];
    for (case, declared, expected) in rows {
        let mut properties = serde_json::json!({
            "UserPoolId": "us-west-2_pool1",
            "RiskExceptionConfiguration": {"BlockedIPRangeList": ["10.0.0.0/8"]},
        });
        if let Some(client) = declared {
            properties["ClientId"] = Value::String((*client).to_string());
        }
        let declared_resource = resource(
            COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT,
            "us-west-2_pool1|ALL",
            properties,
        );
        let request = risk_request(&declared_resource, &declared_resource.properties)
            .unwrap_or_else(|refusal| panic!("case {case:?}: expected a request, got {refusal:?}"));
        assert_eq!(
            request.get("ClientId").and_then(Value::as_str),
            *expected,
            "case {case:?}: expected ClientId {expected:?}, got {:?}",
            request.get("ClientId")
        );
        assert_eq!(
            request.get("UserPoolId").and_then(Value::as_str),
            Some("us-west-2_pool1"),
            "case {case:?}: expected the pool the declaration names, got {:?}",
            request.get("UserPoolId")
        );
        assert!(
            request.get("RiskExceptionConfiguration").is_some(),
            "case {case:?}: expected the declared settings to travel, got {request:?}"
        );
    }
}

/// RULE: a logging declaration reaches the owning service with the destinations it asks for, and
/// one that states none asks for a pool with no destination at all — which is the request that
/// takes a configured pool back to where it started.
#[test]
fn a_logging_declaration_carries_the_destinations_it_states() {
    let destinations = serde_json::json!([{
        "EventSource": "userNotification",
        "LogLevel": "ERROR",
        "CloudWatchLogsConfiguration": {"LogGroupArn": "arn:aws:logs:us-west-2:000000000000:log-group:g"},
    }]);
    // (case, the declared properties, the `LogConfigurations` the request must carry)
    let rows: &[(&str, Value, Value)] = &[
        (
            "a declaration stating one destination",
            serde_json::json!({
                "UserPoolId": "us-west-2_pool1",
                "LogConfigurations": destinations,
            }),
            destinations.clone(),
        ),
        (
            "a declaration stating none",
            serde_json::json!({"UserPoolId": "us-west-2_pool1"}),
            serde_json::json!([]),
        ),
    ];
    for (case, properties, expected) in rows {
        let declared = resource(
            COGNITO_LOG_DELIVERY_CONFIGURATION,
            "us-west-2_pool1",
            properties.clone(),
        );
        let request = log_delivery_request(&declared, properties)
            .unwrap_or_else(|refusal| panic!("case {case:?}: expected a request, got {refusal:?}"));
        assert_eq!(
            request.get("LogConfigurations"),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {:?}",
            request.get("LogConfigurations")
        );
    }
}

/// RULE: a declared property no call here applies is REFUSED rather than dropped, so no resource
/// of these types is reported created with less than its declaration asked for.
#[test]
fn a_property_no_call_applies_is_refused() {
    // (case, the type, the published vocabulary, the declared properties, whether it is refused)
    let rows: &[(&str, &str, &[&str], Value, bool)] = &[
        (
            "every property of a membership",
            COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT,
            USER_TO_GROUP_PROPERTIES,
            serde_json::json!({"UserPoolId": "p", "GroupName": "g", "Username": "u"}),
            false,
        ),
        (
            "a property of no such type",
            COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT,
            USER_TO_GROUP_PROPERTIES,
            serde_json::json!({"UserPoolId": "p", "GroupName": "g", "Precedence": 1}),
            true,
        ),
        (
            "the whole terms vocabulary",
            COGNITO_TERMS,
            TERMS_PROPERTIES,
            serde_json::json!({
                "UserPoolId": "p",
                "ClientId": "c",
                "TermsName": "terms-of-use",
                "TermsSource": "LINK",
                "Enforcement": "NONE",
                "Links": {"cognito:default": "https://terms.example.com"},
            }),
            false,
        ),
    ];
    for (case, resource_type, published, properties, refused) in rows {
        let verdict = refuse_unapplied_properties(properties, resource_type, published);
        assert_eq!(
            verdict.is_err(),
            *refused,
            "case {case:?}: expected refused={refused:?}, got {verdict:?}"
        );
    }
}
