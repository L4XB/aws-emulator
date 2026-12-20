// SPDX-License-Identifier: CC0-1.0

//! How the handler that owns a resource type NAMES the resource inside its own diagnostic.
//!
//! A resource type's registry schema points `primaryIdentifier` at the property that
//! identifies one of its resources, and a request may carry that identifier either as the
//! bare value or as the schema's identifier map — "Primary identifiers can be specified as
//! a string or JSON" (`GetResource$Identifier`). Which of the two a HANDLER echoes back
//! when it reports a resource it could not find is that handler's own business: one built
//! on the generic resource-provider base class repeats the identifier the request carried,
//! while one that resolves that identifier against the type's schema first names the
//! resource as the schema's identifier map, `{"/properties/<property>":"<value>"}`.
//!
//! So the rendering is PER TYPE, and this module is where that is stated: the types whose
//! handler is recorded naming the resource as the map, with the property their schema's
//! `primaryIdentifier` points at. Every other type is named by the identifier the request
//! carried.
//!
//! The same schema member decides WHAT the primary identifier of a resource IS. A schema
//! may point `primaryIdentifier` at more than one property — the resource of such a type is
//! identified by a COMBINATION of values, not by one — and the identifier of one of its
//! resources is those values joined by the registry's delimiter
//! ([`COMPOUND_IDENTIFIER_DELIMITER`]). That is the one form every answer of this service
//! names such a resource by and the one form a request addresses it by, so it is derived
//! here, from the type's own schema, rather than guessed per operation.

use super::*;

/// The delimiter the values of a COMPOUND primary identifier are joined by.
///
/// A resource type whose schema points `primaryIdentifier` at several properties is
/// identified by all of them together, and Cloud Control API carries that combination as one
/// `Identifier` string: the values in the order the schema lists the pointers, separated by
/// `|`. It is the form the console and the CLI show such an identifier in, and the form
/// `GetResource`/`UpdateResource`/`DeleteResource` take it back in.
pub const COMPOUND_IDENTIFIER_DELIMITER: char = '|';

/// The property a resource type's schema points its SINGLE `primaryIdentifier` pointer at,
/// for the types where that property is NOT the one the name convention would pick.
///
/// Catalog source: the `primaryIdentifier` of each type's published resource provider
/// definition schema, with the `/properties/` prefix dropped. The convention
/// [`super::identifier_property_candidates`] falls back to answers "which property would a
/// type name after its own resource", which is the right answer across most of the registry
/// and the wrong one wherever a schema points somewhere else: `AWS::EC2::KeyPair` is
/// identified by `/properties/KeyName` and has no `KeyPairName` at all, so a resource of it
/// addressed by the convention's answer would be addressed by a property the type does not
/// have — and a create would mint an identifier of its own beside the name the request
/// supplied.
///
/// A type absent from here is identified by the convention, which is what it is for, unless
/// the workspace's own record of the type's `primaryIdentifier` states it
/// ([`::service_common::cfn_provisioning::declared_identifiers`]) — the record the registry
/// reports that member from, which [`primary_identifier_property`] reads first so the two
/// cannot name different properties. A type a PROVIDER stands behind states the same property
/// itself ([`super::native::NativeResourceProvider::identifier_property`]), and nothing may
/// make the two disagree: one type identified two ways is one resource under two handles.
const PRIMARY_IDENTIFIER_PROPERTIES: &[(&str, &str)] = &[
    ("AWS::SecurityAgent::AgentSpace", "AgentSpaceId"),
    // An `AWS::SQS::QueueInlinePolicy` is the access policy OF ONE QUEUE, so what identifies it
    // is that queue: its schema points `primaryIdentifier` at `/properties/Queue`, the url of
    // the queue whose policy it is, and the type carries no name or id of its own at all. The
    // convention's answer — a property named after the type's own resource segment — names no
    // property the type has. Its plural sibling `AWS::SQS::QueuePolicy` is NOT here: that
    // schema points `primaryIdentifier` at a read-only `Id` no desired state carries, which is
    // the provider's to assign ([`super::native::NativeResourceProvider::assigned_identifier`]).
    ("AWS::SQS::QueueInlinePolicy", "Queue"),
];

/// The prefix the OWNING service writes at the front of an identifier it MINTS, for the types
/// whose minted identifier carries one.
///
/// Catalog source: the identifiers each owning service is recorded assigning. A service that
/// mints a resource's identifier generally stamps the kind of resource into it — an agent
/// space answers to `as-<uuid>` — so an identifier without that stamp is one no call of that
/// service would take back. A type absent from here is minted without a prefix.
const MINTED_IDENTIFIER_PREFIXES: &[(&str, &str)] =
    &[("AWS::SecurityAgent::AgentSpace", "as-")];

/// The prefix an identifier this service MINTS for `type_name` carries
/// ([`MINTED_IDENTIFIER_PREFIXES`]), or the empty string for a type whose minted identifier
/// carries none.
pub fn minted_identifier_prefix(type_name: &str) -> &'static str {
    MINTED_IDENTIFIER_PREFIXES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map_or("", |(_, prefix)| *prefix)
}

/// The property `type_name`'s schema points its single `primaryIdentifier` pointer at, where
/// that is recorded ([`PRIMARY_IDENTIFIER_PROPERTIES`]); `None` for every other type, whose
/// identifier property the name convention answers.
pub fn primary_identifier_property(type_name: &str) -> Option<&'static str> {
    // The workspace's own record of the type's `primaryIdentifier`, where it holds one: the
    // registry REPORTS that member and this service RESOLVES a reference against it, so the
    // two read one record ([`::service_common::cfn_provisioning`]).
    if let Some(declared) = ::service_common::cfn_provisioning::declared_identifiers(type_name) {
        if let [single] = declared.primary {
            return Some(single);
        }
    }
    PRIMARY_IDENTIFIER_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, property)| *property)
}

/// The SECONDARY identifiers a resource type's schema declares, by `TypeName` — the
/// properties a request may address one of its resources by BESIDE the primary identifier.
///
/// Catalog source: the `additionalIdentifiers` list of each type's published resource provider
/// definition schema, with the `/properties/` prefix of each pointer dropped.
/// `GetResource$Identifier` admits "any secondary identifier defined for the resource type in
/// its resource schema" alongside the primary one, and that admission is what this catalogue
/// is: a type whose own service addresses a resource by a name as well as by the id it minted
/// publishes that name as a secondary identifier, so a client that holds the name can read,
/// update and delete the resource without first looking its id up.
///
/// A type absent from here declares none, so its primary identifier is the whole set a
/// reference can name.
const _ADDITIONAL_IDENTIFIERS_LIVE_IN_THE_WORKSPACE_RECORD: () = ();

/// The properties `type_name`'s schema declares as SECONDARY identifiers
/// ([`ADDITIONAL_IDENTIFIERS`]), or none where it declares no such identifier.
fn additional_identifier_properties(type_name: &str) -> &'static [&'static [&'static str]] {
    ::service_common::cfn_provisioning::declared_identifiers(type_name)
        .map_or(&[], |declared| declared.additional)
}

/// The properties a resource type's registry schema points `primaryIdentifier` at, for the
/// types whose identifier is made of MORE THAN ONE of them — in the order the schema lists
/// the pointers, which is the order their values are joined in.
///
/// Catalog source: the `primaryIdentifier` list each type's published resource provider
/// definition schema declares, with the `/properties/` prefix of each pointer dropped. A row
/// is a statement about the TYPE, not about what this emulator's own CloudFormation registry
/// derives for it: that registry serves a schema built from the properties a type publishes
/// as return values, which is a different (narrower) record. Every type the CloudFormation
/// crate records as composite —
/// `service-com-amazonaws-cloudformation-cloudformation/src/state/template/return_values.rs`
/// (`composite_identity_properties`), which joins those same values with the same delimiter —
/// is here with the same properties in the same order, and has to stay that way.
///
/// A type absent from here is identified by ONE property, which is the rule
/// [`super::derive_identifier`] applies: the property the type's schema points its single
/// pointer at.
const COMPOUND_PRIMARY_IDENTIFIERS: &[(&str, &[&str])] = &[
    (
        "AWS::ACMPCA::Permission",
        &["CertificateAuthorityArn", "Principal"],
    ),
    (
        "AWS::AmplifyUIBuilder::Component",
        &["AppId", "EnvironmentName", "Id"],
    ),
    (
        "AWS::AmplifyUIBuilder::Form",
        &["AppId", "EnvironmentName", "Id"],
    ),
    (
        "AWS::AmplifyUIBuilder::Theme",
        &["AppId", "EnvironmentName", "Id"],
    ),
    (
        "AWS::ApplicationAutoScaling::ScalableTarget",
        &["ResourceId", "ScalableDimension", "ServiceNamespace"],
    ),
    (
        "AWS::Cognito::IdentityPoolPrincipalTag",
        &["IdentityPoolId", "IdentityProviderName"],
    ),
    ("AWS::EKS::AccessEntry", &["ClusterName", "PrincipalArn"]),
    ("AWS::Logs::LogStream", &["LogGroupName", "LogStreamName"]),
    (
        "AWS::Logs::SubscriptionFilter",
        &["FilterName", "LogGroupName"],
    ),
    ("AWS::WAFv2::IPSet", WAFV2_ENTITY_IDENTIFIER),
    ("AWS::WAFv2::RegexPatternSet", WAFV2_ENTITY_IDENTIFIER),
    ("AWS::WAFv2::RuleGroup", WAFV2_ENTITY_IDENTIFIER),
    ("AWS::WAFv2::WebACL", WAFV2_ENTITY_IDENTIFIER),
    (
        "AWS::WAFv2::WebACLAssociation",
        &["ResourceArn", "WebACLArn"],
    ),
];

/// The pointers each of the four AWS WAF (WAFv2) ENTITY types declares its `primaryIdentifier`
/// as: the entity's name, the `Id` AWS WAF assigned it and the `Scope` of the namespace it
/// lives in — the triple every call of that service on one entity is addressed by.
///
/// One row for the four, since the four schemas declare the same three pointers in the same
/// order (a web ACL, a rule group, an IP set and a regex pattern set each live in a scope,
/// under a name, with an id that service minted).
const WAFV2_ENTITY_IDENTIFIER: &[&str] = &["Name", "Id", "Scope"];

/// The properties `type_name`'s schema points `primaryIdentifier` at, for a type whose
/// identifier is made of several of them; `None` for every other type, whose identifier is
/// the value of one property.
pub fn compound_identifier_properties(type_name: &str) -> Option<&'static [&'static str]> {
    // The workspace's own record of the type's `primaryIdentifier`, for the same reason
    // [`primary_identifier_property`] reads it: one record, read by the registry that reports
    // the member and by this service, which resolves a reference against it.
    if let Some(declared) = ::service_common::cfn_provisioning::declared_identifiers(type_name) {
        if declared.primary.len() > 1 {
            return Some(declared.primary);
        }
    }
    COMPOUND_PRIMARY_IDENTIFIERS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, properties)| *properties)
}

/// Every property a resource of `type_name` carries its primary identifier in: the pointers
/// its schema's `primaryIdentifier` names where that is a combination, and otherwise the one
/// property `identifier_property` names.
///
/// The ONE reading of "which properties identify this resource", so the refusal that keeps a
/// patch from changing the identifier and the create-only set a patch is judged against
/// cannot disagree about a type.
pub fn identifier_properties(type_name: &str, identifier_property: &str) -> Vec<String> {
    match compound_identifier_properties(type_name) {
        Some(properties) => properties
            .iter()
            .map(|property| (*property).to_string())
            .collect(),
        None => vec![identifier_property.to_string()],
    }
}

/// The primary identifier the resource model `properties` describes, by the rule
/// `type_name`'s schema states: the values of the pointers of a compound identifier joined by
/// [`COMPOUND_IDENTIFIER_DELIMITER`], and otherwise the value `identifier_property` carries.
///
/// `None` when the model does not carry an identifier at all — a property missing, or
/// carrying something that cannot be one ([`super::identifier_text`]).
pub fn model_identifier(
    type_name: &str,
    properties: &Value,
    identifier_property: &str,
) -> Option<String> {
    let Some(pointers) = compound_identifier_properties(type_name) else {
        return properties.get(identifier_property).and_then(identifier_text);
    };
    let mut segments = Vec::with_capacity(pointers.len());
    for pointer in pointers {
        let (_, value) = property_named(properties, pointer)?;
        segments.push(identifier_text(value)?);
    }
    Some(segments.join(&COMPOUND_IDENTIFIER_DELIMITER.to_string()))
}

/// The primary identifier of the resource `properties` describes, for a type whose schema
/// points `primaryIdentifier` at several properties — or which of them keeps the model from
/// identifying a resource at all.
///
/// A pointer the model does not carry AT ALL is the service's to name where the type's schema
/// leaves it to the service ([`super::property_left_to_the_service`]): "if you don't specify a
/// name, CloudFormation generates a unique physical ID", and a create-only name a desired
/// state omits is generated the same way here rather than required of the caller — the
/// generated value travels back as part of the resource model, so the resource answers to the
/// identifier it was given. A pointer the schema declares `required` is the CALLER's, and the
/// validation of the model against that schema is what refuses a model without one before any
/// identifier is derived; a pointer carrying something that cannot be an identifier is named as
/// the offending property, whichever of the two it is.
pub fn derive_compound_identifier(
    properties: &Value,
    type_name: &str,
    pointers: &'static [&'static str],
) -> DerivedIdentifier {
    let mut segments = Vec::with_capacity(pointers.len());
    let mut named: Vec<(String, String)> = Vec::new();
    for pointer in pointers {
        let unusable = || DerivedIdentifier::Unusable {
            property: (*pointer).to_string(),
        };
        match property_named(properties, pointer) {
            // A segment the model CARRIES has to be one a resource can be named by: the
            // combination identifies a resource only when every one of its parts does.
            Some((_, value)) => match identifier_text(value) {
                Some(segment) => segments.push(segment),
                None => return unusable(),
            },
            // One the model does not carry at all is named here, where the type's schema says
            // the caller need not — and left to the stage that refuses it where it says the
            // caller must.
            None => {
                if !super::property_left_to_the_service(type_name, pointer) {
                    return unusable();
                }
                let generated = generated_name();
                segments.push(generated.clone());
                named.push(((*pointer).to_string(), generated));
            }
        }
    }
    // Of the properties the identifier is made of, the first is the one recorded as carrying
    // it: the whole combination is the type's, which [`identifier_properties`] answers from the
    // type's own schema wherever the set is needed.
    let property = pointers.first().copied().unwrap_or_default().to_string();
    let identifier = segments.join(&COMPOUND_IDENTIFIER_DELIMITER.to_string());
    if named.is_empty() {
        DerivedIdentifier::Carried {
            property,
            identifier,
        }
    } else {
        DerivedIdentifier::Generated {
            property,
            identifier,
            named,
        }
    }
}

/// A name this service generates for a resource the desired state left unnamed.
///
/// The form every identifier this service assigns itself is written in ([`mint_token`]): a
/// random UUID, whose characters are the unreserved ones of a URL, so a generated segment can
/// be carried in an identifier, a path and a query alike.
fn generated_name() -> String {
    mint_token()
}

/// The resource types whose handler names the resource as the PRIMARY-IDENTIFIER OBJECT
/// the type's registry schema declares, with the property that schema's
/// `primaryIdentifier` points at.
///
/// Catalog source: the refusal each type's handler is RECORDED answering through this API.
/// A type absent from here is named by the identifier the request carried, which is what
/// the handlers recorded for the other types of this emulator do.
const RENDERED_AS_SCHEMA_MAP: &[(&str, &str)] = &[("AWS::Logs::LogGroup", "LogGroupName")];

/// The resource as the handler that owns `type_name` names it: the identifier the request
/// carried, or the type's primary-identifier object where that handler renders one
/// ([`RENDERED_AS_SCHEMA_MAP`]).
pub fn handler_rendered_identifier(type_name: &str, identifier: &str) -> String {
    let Some((_, property)) = RENDERED_AS_SCHEMA_MAP
        .iter()
        .find(|(name, _)| *name == type_name)
    else {
        return identifier.to_string();
    };
    // The map is written by the JSON writer, so it carries the separators JSON gives it
    // and no whitespace of its own.
    let mut map = ::serde_json::Map::new();
    map.insert(
        format!("{PROPERTY_POINTER_PREFIX}{property}"),
        Value::String(identifier.to_string()),
    );
    Value::Object(map).to_string()
}

/// The identifier the resource ANSWERS TO for the reference a request addressed a resource
/// of `type_name` by — or why that reference names no resource of the type at all.
///
/// "Primary identifiers can be specified as a string or JSON"
/// (`GetResource$Identifier`), so a request may address a resource in either of two forms,
/// and both are read here, once, for every operation that takes an `Identifier`:
///
/// * the primary identifier itself, which for a type whose schema points
///   `primaryIdentifier` at several properties is their values joined by
///   [`COMPOUND_IDENTIFIER_DELIMITER`] — so a reference of that form carrying the wrong
///   number of values identifies no resource and is refused rather than looked up;
/// * a JSON object of the schema's identifier properties, keyed either by the property name
///   or by the pointer the schema spells it with (`/properties/<property>`), which is the
///   form a client builds from the type's registry schema. It names THOSE properties and no
///   others: a property that does not identify a resource of the type is refused rather
///   than resolved as if it did.
///
/// The identifier a JSON object may name is the type's PRIMARY one, or any SECONDARY
/// identifier its schema declares: `GetResource$Identifier` admits "any secondary identifier
/// defined for the resource type in its resource schema" beside the primary one, and the
/// workspace's record of each type's `additionalIdentifiers` is what it declares there
/// ([`additional_identifier_properties`]). A secondary identifier names the resource only in
/// the JSON form — the bare string form is the PRIMARY identifier, so a secondary identifier
/// written as one identifies nothing — which is why the admission is read here, where the two
/// forms are told apart. The value a secondary identifier carries is translated into the
/// primary identifier by the type's own provider, which is where the two are joined
/// ([`native::NativeResourceProvider::identifier_of_secondary`]); a value that provider
/// resolves to nothing is carried on as it was, so the read reports a resource that cannot be
/// found rather than a reference the caller may not use.
///
/// `assigned_property` is the property the OWNING service's provider holds a single-pointer
/// type's identifier under, where one stands behind the type ([`native`]'s
/// `identifier_property`); for every other type the properties that identify a resource are
/// the ones the type's own name convention gives it
/// ([`super::identifier_property_candidates`]).
pub fn addressed_identifier(
    native: &NativeResources,
    type_name: &str,
    reference: &str,
    assigned_property: Option<&str>,
) -> Result<String, String> {
    let pointers = compound_identifier_properties(type_name);
    if let Some(named) = identifier_object(reference) {
        // The identifier the type's schema declares, as the refusal lists it: the pointers
        // of a compound one, the property the owning service holds a single one under, or
        // the property the type's own name convention gives it.
        let declared: Vec<String> = match (pointers, assigned_property) {
            (Some(pointers), _) => pointers.iter().map(|p| (*p).to_string()).collect(),
            (None, Some(property)) => vec![property.to_string()],
            (None, None) => super::identifier_property_candidates(type_name)
                .into_iter()
                .take(1)
                .collect(),
        };
        // A reference may name the type's primary identifier or ONE of its secondary
        // identifiers, and exactly one of them: an object whose entries are a declared
        // secondary identifier's properties names THAT identifier, and the resource it names
        // is the one the type's provider resolves it to.
        let secondary = additional_identifier_properties(type_name)
            .iter()
            .find(|properties| names_exactly(&named, properties));
        if let Some(properties) = secondary {
            let mut segments = Vec::with_capacity(properties.len());
            for property in *properties {
                let carried = named
                    .iter()
                    .find(|(named, _)| named.eq_ignore_ascii_case(property))
                    .and_then(|(_, value)| identifier_text(value));
                match carried {
                    Some(segment) => segments.push(segment),
                    None => return Err(json_identifier_message(type_name, &declared)),
                }
            }
            let value = segments.join(&COMPOUND_IDENTIFIER_DELIMITER.to_string());
            return Ok(native
                .provider(type_name)
                .and_then(|provider| {
                    provider.identifier_of_secondary(properties.first().copied()?, &value)
                })
                .unwrap_or(value));
        }
        // "You must specify exactly one identifier … and no additional properties": the
        // object names ONE identifier's properties and nothing else, so an entry that is
        // not one of them makes the whole object name no identifier.
        let accepted: Vec<String> = match (pointers, assigned_property) {
            (None, None) => super::identifier_property_candidates(type_name),
            _ => declared.clone(),
        };
        if named.len() != declared.len()
            || named.iter().any(|(property, _)| {
                !accepted
                    .iter()
                    .any(|accepted| accepted.eq_ignore_ascii_case(property))
            })
        {
            return Err(json_identifier_message(type_name, &declared));
        }
        let mut segments = Vec::with_capacity(declared.len());
        for property in &declared {
            // A compound identifier's segments come in the order the SCHEMA lists the
            // pointers, whichever order the object's members arrived in; a single one is
            // the one entry's value, under whichever of the type's identifier properties
            // the object named it.
            let carried = match (pointers, named.as_slice()) {
                (None, [(_, value)]) => identifier_text(value),
                _ => named
                    .iter()
                    .find(|(named, _)| named.eq_ignore_ascii_case(property))
                    .and_then(|(_, value)| identifier_text(value)),
            };
            match carried {
                Some(segment) => segments.push(segment),
                None => return Err(json_identifier_message(type_name, &declared)),
            }
        }
        return Ok(segments.join(&COMPOUND_IDENTIFIER_DELIMITER.to_string()));
    }
    let Some(pointers) = pointers else {
        return Ok(reference.to_string());
    };
    let segments: Vec<&str> = reference
        .split(COMPOUND_IDENTIFIER_DELIMITER)
        .collect();
    if segments.len() != pointers.len() || segments.iter().any(|segment| segment.is_empty()) {
        return Err(malformed_identifier(reference, pointers));
    }
    Ok(reference.to_string())
}

/// What a reference that is not the primary identifier of the type is refused with: the
/// reference itself, and the identifier it is not valid for as the schema's own pointers.
///
/// RECORDED wording: "Identifier `<reference>` is not valid for identifier
/// [`<pointer>`, …]" — the reference the request carried, and the pointers the type's
/// `primaryIdentifier` declares, which is what tells a caller what to send instead.
fn malformed_identifier(reference: &str, properties: &[&str]) -> String {
    format!(
        "Identifier {reference} is not valid for identifier [{}]",
        pointer_list(properties.iter().map(|property| (*property).to_string()))
    )
}

/// What an identifier given in the JSON form is refused with when it does not name the
/// type's identifier: RECORDED wording, which states the rule — one identifier of the type's
/// own, and nothing beside it.
///
/// The identifiers are listed as a list OF identifiers, each the pointers one of them is
/// made of, because a type may declare more than one way to be addressed: its
/// `primaryIdentifier` and each set of its `additionalIdentifiers`
/// ([`additional_identifier_properties`]), which is exactly what a caller may send instead.
///
/// Every word of the template but the pointer list is FIXED text, the closing clause
/// included: it is what states what is disallowed, so a caller reading the refusal learns
/// that nothing may be specified beside the one identifier.
fn json_identifier_message(type_name: &str, declared: &[String]) -> String {
    let mut sets = vec![pointer_list(declared.iter().cloned())];
    for secondary in additional_identifier_properties(type_name) {
        sets.push(pointer_list(
            secondary.iter().map(|property| (*property).to_string()),
        ));
    }
    format!(
        "When specifying the identifier as JSON, you must specify exactly one identifier \
         from [{}], and no additional properties can be specified",
        sets.iter()
            .map(|set| format!("[{set}]"))
            .collect::<Vec<String>>()
            .join(", ")
    )
}

/// Whether `named` carries exactly the properties `properties` names and no others, ignoring
/// ASCII case the way every other reading of an identifier property does.
fn names_exactly(named: &[(String, Value)], properties: &[&str]) -> bool {
    named.len() == properties.len()
        && properties.iter().all(|property| {
            named
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(property))
        })
}

/// The properties as the pointers a type's schema spells them with, comma-separated — the
/// form every refusal above lists an identifier in.
fn pointer_list(properties: impl Iterator<Item = String>) -> String {
    properties
        .map(|property| format!("{PROPERTY_POINTER_PREFIX}{property}"))
        .collect::<Vec<String>>()
        .join(", ")
}

/// The identifier properties and values `reference` names, for a reference given in the JSON
/// form — `None` for one that is not a JSON object at all, which is a primary identifier
/// given as the string it is.
///
/// A key may be the property's name or the pointer the type's schema spells it with
/// ([`PROPERTY_POINTER_PREFIX`]), because that is the form a client reading the schema has:
/// the two name the same property.
fn identifier_object(reference: &str) -> Option<Vec<(String, Value)>> {
    let trimmed = reference.trim_start();
    if !trimmed.starts_with('{') {
        return None;
    }
    let named: Value = ::serde_json::from_str(trimmed).ok()?;
    let named = named.as_object()?;
    Some(
        named
            .iter()
            .map(|(property, value)| {
                let property = property
                    .strip_prefix(PROPERTY_POINTER_PREFIX)
                    .unwrap_or(property);
                (property.to_string(), value.clone())
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compound primary identifier is the values of the type's pointers in the schema's
    /// own order, joined by the registry's delimiter — and a model missing one of them
    /// identifies no resource, naming the part that is missing.
    #[test]
    fn a_compound_identifier_is_every_pointers_value_joined_by_the_delimiter() {
        let rows = [
            (
                "a log stream, whose identifier is its group and its own name",
                "AWS::Logs::LogStream",
                ::serde_json::json!({ "LogGroupName": "app", "LogStreamName": "host-1" }),
                Ok("app|host-1"),
            ),
            (
                "a subscription filter, an entry the delimiter rule is not stated for",
                "AWS::Logs::SubscriptionFilter",
                ::serde_json::json!({
                    "FilterName": "to-firehose",
                    "LogGroupName": "app",
                    "DestinationArn": "arn:aws:logs:us-east-1:000000000000:destination:d",
                }),
                Ok("to-firehose|app"),
            ),
            (
                "an access entry, identified by the cluster and the principal",
                "AWS::EKS::AccessEntry",
                ::serde_json::json!({
                    "ClusterName": "fleet",
                    "PrincipalArn": "arn:aws:iam::000000000000:role/r",
                }),
                Ok("fleet|arn:aws:iam::000000000000:role/r"),
            ),
            (
                "a scalable target, whose identifier embeds the resource it scales",
                "AWS::ApplicationAutoScaling::ScalableTarget",
                ::serde_json::json!({
                    "ResourceId": "table/orders",
                    "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
                    "ServiceNamespace": "dynamodb",
                    "MinCapacity": 1,
                    "MaxCapacity": 10,
                }),
                Ok("table/orders|dynamodb:table:ReadCapacityUnits|dynamodb"),
            ),
            (
                "a web ACL, identified by its name, the id AWS WAF minted and its scope",
                "AWS::WAFv2::WebACL",
                ::serde_json::json!({
                    "Name": "edge-acl",
                    "Id": "0b1e6a0e-7c44-4a29-9a4e-4d9b0cdc4f21",
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                }),
                Ok("edge-acl|0b1e6a0e-7c44-4a29-9a4e-4d9b0cdc4f21|REGIONAL"),
            ),
            (
                "an IP set, whose schema declares the same three pointers",
                "AWS::WAFv2::IPSet",
                ::serde_json::json!({
                    "Name": "listed",
                    "Id": "7f2d1a55-3c08-42b7-9f1e-2a6c58b0d913",
                    "Scope": "CLOUDFRONT",
                    "IPAddressVersion": "IPV4",
                }),
                Ok("listed|7f2d1a55-3c08-42b7-9f1e-2a6c58b0d913|CLOUDFRONT"),
            ),
            (
                "a model missing one part of the combination",
                "AWS::Logs::LogStream",
                ::serde_json::json!({ "LogStreamName": "host-1" }),
                Err("LogGroupName"),
            ),
            (
                "a model carrying a part that cannot be an identifier",
                "AWS::Logs::LogStream",
                ::serde_json::json!({ "LogGroupName": "app", "LogStreamName": "" }),
                Err("LogStreamName"),
            ),
        ];
        for (case, type_name, properties, expected) in rows {
            let pointers = compound_identifier_properties(type_name).unwrap_or_else(|| {
                panic!("case {case:?}: expected {type_name:?} to declare a compound identifier")
            });
            let derived = derive_compound_identifier(&properties, type_name, pointers);
            let expected = match expected {
                Ok(identifier) => DerivedIdentifier::Carried {
                    property: pointers[0].to_string(),
                    identifier: identifier.to_string(),
                },
                Err(property) => DerivedIdentifier::Unusable {
                    property: property.to_string(),
                },
            };
            assert_eq!(
                derived, expected,
                "case {case:?}: expected {expected:?}, got {derived:?}"
            );
            // The same identifier is read back off a model that carries it, which is what
            // lets an update check its patch left the identifier alone.
            if let DerivedIdentifier::Carried { identifier, .. } = &expected {
                let read = model_identifier(type_name, &properties, pointers[0]);
                assert_eq!(
                    read.as_deref(),
                    Some(identifier.as_str()),
                    "case {case:?}: expected the model to read back as {identifier:?}, got \
                     {read:?}"
                );
            }
        }
    }

    /// RULE: a pointer of a compound identifier the model does not carry is GENERATED where
    /// the type's schema leaves that property to the service, and the generated value travels
    /// back with the property it was generated for; a pointer the schema declares `required`,
    /// and one of a type whose schema is not recorded, keep the refusal.
    #[test]
    fn a_pointer_the_schema_leaves_to_the_service_is_generated() {
        let stream = "AWS::Logs::LogStream";
        let pointers = compound_identifier_properties(stream).expect("a compound identifier");
        // The rows differ along which pointer the model leaves out and whether the type's
        // schema leaves it to the service: a create-only name the schema does not require, the
        // same model under a type whose schema states nothing, and the required pointer.
        let generated_rows = [
            (
                "a stream named only by the group it is in",
                ::serde_json::json!({ "LogGroupName": "orders" }),
                "orders",
            ),
            (
                "a group whose name carries the punctuation the class admits",
                ::serde_json::json!({ "LogGroupName": "/aws/orders-v2" }),
                "/aws/orders-v2",
            ),
        ];
        for (case, properties, group) in generated_rows {
            let derived = derive_compound_identifier(&properties, stream, pointers);
            let DerivedIdentifier::Generated {
                property,
                identifier,
                named,
            } = &derived
            else {
                panic!("case {case:?}: expected a generated name, got {derived:?}");
            };
            assert_eq!(
                property, pointers[0],
                "case {case:?}: expected the identifier recorded under {:?}, got {property:?}",
                pointers[0]
            );
            let Some((generated_property, name)) = named.first() else {
                panic!("case {case:?}: expected the generated property to travel back, got {named:?}");
            };
            assert_eq!(
                (named.len(), generated_property.as_str()),
                (1, pointers[1]),
                "case {case:?}: expected only {:?} to be generated, got {named:?}",
                pointers[1]
            );
            assert_eq!(
                identifier,
                &format!("{group}{COMPOUND_IDENTIFIER_DELIMITER}{name}"),
                "case {case:?}: expected the carried segment joined to the generated one, got \
                 {identifier:?}"
            );
            // The generated name is one the identifier, a path and a query can all carry: the
            // unreserved characters of a URL and nothing else.
            assert!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')),
                "case {case:?}: expected a URL-safe generated name, got {name:?}"
            );
            // And it names THIS resource: a second create of the same model is a second
            // resource, so the two cannot be handed the same name.
            let again = derive_compound_identifier(&properties, stream, pointers);
            assert_ne!(
                &again, &derived,
                "case {case:?}: expected each create its own generated name, got {again:?} twice"
            );
        }

        // A pointer the schema declares `required` is the caller's: the model that leaves it
        // out is refused, not named here. So is every pointer of a type whose schema this
        // emulator does not record.
        let refused = [
            (
                "a stream naming no group to be in",
                stream,
                pointers,
                ::serde_json::json!({ "LogStreamName": "host-1" }),
                "LogGroupName",
            ),
            (
                "a web ACL whose service-assigned id the model does not carry",
                "AWS::WAFv2::WebACL",
                compound_identifier_properties("AWS::WAFv2::WebACL").expect("a compound identifier"),
                ::serde_json::json!({ "Name": "edge-acl", "Scope": "REGIONAL" }),
                "Id",
            ),
        ];
        for (case, type_name, pointers, properties, expected) in refused {
            let derived = derive_compound_identifier(&properties, type_name, pointers);
            assert_eq!(
                derived,
                DerivedIdentifier::Unusable {
                    property: expected.to_string()
                },
                "case {case:?}: expected the missing {expected:?} to be refused, got {derived:?}"
            );
        }
    }

    /// A type whose schema points `primaryIdentifier` at ONE property is identified by that
    /// property alone, so nothing here changes what every other type answers.
    #[test]
    fn a_single_pointer_type_is_identified_by_its_one_property() {
        for type_name in ["AWS::SQS::Queue", "AWS::Logs::LogGroup", "AWS::Kinesis::Stream"] {
            assert!(
                compound_identifier_properties(type_name).is_none(),
                "type {type_name:?}: expected no compound identifier"
            );
            assert_eq!(
                identifier_properties(type_name, "QueueUrl"),
                vec!["QueueUrl".to_string()],
                "type {type_name:?}: expected the one property the model carries"
            );
        }
        assert_eq!(
            identifier_properties("AWS::Logs::LogStream", "LogGroupName"),
            vec!["LogGroupName".to_string(), "LogStreamName".to_string()],
            "a compound identifier's properties are the schema's own pointers"
        );
    }

    /// A request may address a resource by its primary identifier or by a JSON object of the
    /// schema's identifier properties, and both resolve to the one identifier the resource
    /// answers to; a reference of neither form, or one naming a property that does not
    /// identify a resource of the type, identifies no resource.
    #[test]
    fn a_reference_resolves_to_the_identifier_the_resource_answers_to() {
        let rows = [
            (
                "a single-property type addressed by its identifier",
                "AWS::SQS::Queue",
                Some("QueueUrl"),
                "https://sqs.us-east-1.amazonaws.com/000000000000/orders",
                Ok("https://sqs.us-east-1.amazonaws.com/000000000000/orders"),
            ),
            (
                "the same type addressed as a JSON object of that property",
                "AWS::SQS::Queue",
                Some("QueueUrl"),
                "{\"QueueUrl\": \"https://sqs.us-east-1.amazonaws.com/000000000000/orders\"}",
                Ok("https://sqs.us-east-1.amazonaws.com/000000000000/orders"),
            ),
            (
                "the same object keyed by the pointer the schema spells",
                "AWS::Logs::LogGroup",
                Some("LogGroupName"),
                "{\"/properties/LogGroupName\": \"app\"}",
                Ok("app"),
            ),
            (
                "a type of this service's own store, by its conventional name property",
                "AWS::Kinesis::Stream",
                None,
                "{\"StreamName\": \"events\"}",
                Ok("events"),
            ),
            (
                "a compound type addressed by its delimited identifier",
                "AWS::Logs::LogStream",
                Some("LogGroupName"),
                "app|host-1",
                Ok("app|host-1"),
            ),
            (
                "a compound type addressed as a JSON object, in any member order",
                "AWS::Logs::LogStream",
                Some("LogGroupName"),
                "{\"LogStreamName\": \"host-1\", \"LogGroupName\": \"app\"}",
                Ok("app|host-1"),
            ),
            (
                "a three-part identifier as a JSON object",
                "AWS::ApplicationAutoScaling::ScalableTarget",
                None,
                "{\"ServiceNamespace\": \"dynamodb\", \"ResourceId\": \"table/orders\", \
                 \"ScalableDimension\": \"dynamodb:table:ReadCapacityUnits\"}",
                Ok("table/orders|dynamodb:table:ReadCapacityUnits|dynamodb"),
            ),
            (
                "a compound type addressed by one segment only",
                "AWS::Logs::LogStream",
                Some("LogGroupName"),
                "app",
                Err("Identifier app is not valid for identifier \
                     [/properties/LogGroupName, /properties/LogStreamName]"),
            ),
            (
                "a compound type addressed by too many segments",
                "AWS::Logs::LogStream",
                Some("LogGroupName"),
                "app|host-1|extra",
                Err("Identifier app|host-1|extra is not valid for identifier \
                     [/properties/LogGroupName, /properties/LogStreamName]"),
            ),
            (
                "a compound type addressed by a JSON object missing a part",
                "AWS::Logs::LogStream",
                Some("LogGroupName"),
                "{\"LogGroupName\":\"app\"}",
                Err("When specifying the identifier as JSON, you must specify exactly one \
                     identifier from [[/properties/LogGroupName, \
                     /properties/LogStreamName]], and no additional properties can be \
                     specified"),
            ),
            (
                "a compound type addressed by a JSON object carrying one property too many",
                "AWS::Logs::LogStream",
                Some("LogGroupName"),
                "{\"LogGroupName\":\"app\",\"LogStreamName\":\"host\",\"Extra\":\"x\"}",
                Err("When specifying the identifier as JSON, you must specify exactly one \
                     identifier from [[/properties/LogGroupName, \
                     /properties/LogStreamName]], and no additional properties can be \
                     specified"),
            ),
            (
                "a JSON object naming a property that identifies no resource",
                "AWS::SQS::Queue",
                Some("QueueUrl"),
                "{\"VisibilityTimeout\":\"30\"}",
                Err("When specifying the identifier as JSON, you must specify exactly one \
                     identifier from [[/properties/QueueUrl]], and no additional properties \
                     can be specified"),
            ),
            (
                "a JSON object naming two properties where one identifies the resource",
                "AWS::SQS::Queue",
                Some("QueueUrl"),
                "{\"QueueUrl\":\"https://queue/url\",\"QueueName\":\"orders\"}",
                Err("When specifying the identifier as JSON, you must specify exactly one \
                     identifier from [[/properties/QueueUrl]], and no additional properties \
                     can be specified"),
            ),
        ];
        // No provider stands behind any of the types above in this unit's engine, so every
        // reference resolves against the schema alone — which is what these rows are about.
        let native = NativeResources::for_engine(&());
        for (case, type_name, assigned, reference, expected) in rows {
            let resolved = addressed_identifier(&native, type_name, reference, assigned);
            match expected {
                Ok(identifier) => assert_eq!(
                    resolved.as_deref(),
                    Ok(identifier),
                    "case {case:?}: expected {identifier:?}, got {resolved:?}"
                ),
                Err(detail) => assert_eq!(
                    resolved.as_ref().err().map(String::as_str),
                    Some(detail),
                    "case {case:?}: expected the refusal {detail:?}, got {resolved:?}"
                ),
            }
        }
    }

    /// A type whose handler names the resource as the schema's identifier map is rendered
    /// as that map, built from the identifier the request carried; every other type is
    /// named by that identifier itself.
    #[test]
    fn the_identifier_is_rendered_as_the_owning_handler_names_it() {
        let rows = [
            (
                "AWS::Logs::LogGroup",
                "app-logs",
                "{\"/properties/LogGroupName\":\"app-logs\"}",
            ),
            (
                "AWS::Logs::LogGroup",
                "/aws/lambda/fn",
                "{\"/properties/LogGroupName\":\"/aws/lambda/fn\"}",
            ),
            ("AWS::SQS::Queue", "https://queue/url", "https://queue/url"),
            ("AWS::Kinesis::Stream", "events", "events"),
        ];
        for (type_name, identifier, expected) in rows {
            let rendered = handler_rendered_identifier(type_name, identifier);
            assert_eq!(
                rendered, expected,
                "type {type_name:?} with {identifier:?}: expected {expected:?}, got \
                 {rendered:?}"
            );
        }
    }

    /// The map is the JSON form a request may carry an identifier in, so it reads back as
    /// one object of the schema's pointer and the value.
    #[test]
    fn the_rendered_map_is_the_schemas_pointer_and_the_value() {
        let rendered = handler_rendered_identifier("AWS::Logs::LogGroup", "app-logs");
        let parsed: Value = ::serde_json::from_str(&rendered)
            .expect("the rendered identifier must be the JSON the reader takes");
        assert_eq!(
            parsed,
            ::serde_json::json!({ "/properties/LogGroupName": "app-logs" }),
            "unexpected identifier map, got {rendered:?}"
        );
    }
}
