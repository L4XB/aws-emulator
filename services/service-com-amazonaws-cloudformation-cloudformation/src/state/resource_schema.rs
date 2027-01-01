// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE SCHEMA the extension registry holds for a resource type: `Schema`, "the
//! schema that defines the extension", which `DescribeType` reports for the version it
//! describes.
//!
//! A resource type in the CloudFormation registry is defined by a JSON document — the
//! resource provider definition schema — and that document is the authority on which
//! properties the type has: it is what a client reads the registry to learn, and what
//! another service validating a payload against a resource type (AWS Config's
//! `PutResourceConfig` is one) resolves the type's contract from. A registry record whose
//! schema is absent cannot be told apart from a type that is not registered at all.
//!
//! The registry of every account and Region holds the public extensions Amazon Web
//! Services publishes without anybody registering them
//! ([`super::registry::aws_published`]), and for those this module is where the schema
//! comes from. It is DERIVED, not stored: a published type's record is not written by a
//! registry call, so there is no handler package anybody uploaded whose schema could have
//! been persisted. What this emulator knows about such a type is the type's own catalogue
//! entry — the properties a resource of it publishes, which
//! [`super::template::published_attribute_names`] carries straight out of that type's
//! "Return values" section, and the open-source repository its resource provider is built
//! from ([`super::registry::aws_published_source_url`]) — and the document carries exactly
//! that, under the member names the provider definition meta-schema fixes:
//!
//! * `typeName` — the type the registry record is for;
//! * `properties` — one entry per property the type publishes, nested where the published
//!   name is a path through one (`Endpoint.Address` is `Endpoint`'s `Address`), each typed
//!   `string` because every value this emulator reports for one is text, together with every
//!   property the type's primary identifier is made of where that identifier is RECORDED
//!   here ([`declared_primary_identifier`]) and every property its schema declares required
//!   ([`declared_required_properties`]), so each pointer and name below resolves;
//! * `required` — the properties a model of the type cannot be without, for a type whose
//!   required list the workspace records: the list a client reads to learn what a resource of
//!   the type cannot be created without, and the one the API that creates one holds a model
//!   to, so the registry and that API cannot state different requirements;
//! * `primaryIdentifier` — the JSON pointers into `properties` whose values identify one
//!   resource of the type, which is what tells a client which property to pass as the
//!   identifier of a resource of this type, for a type whose identifier this emulator
//!   RECORDS: the parts of a composite one, or the published return value that carries the
//!   resource's identity;
//! * `handlers` — one entry per event the type's resource provider answers (`create`,
//!   `read`, `update`, `delete`, `list`), for a type whose handler block the workspace
//!   records ([`::service_common::cfn_provisioning`]), each declaring the `permissions` that
//!   handler requires. That block is what states which
//!   actions the type supports and what each of them needs, so a client that pre-checks
//!   capability or builds a least-privilege role for the type reads it here, and the
//!   API that acts through those handlers gates on the same record;
//! * `sourceUrl` — the repository the type's resource provider is published in, for a type a
//!   provider stands behind ([`super::registry::published_source_url`], the same decision the
//!   record's own `SourceUrl` is made by).
//!
//! What it deliberately does NOT carry is anything the emulator does not know:
//!
//! * no `additionalProperties: false`, which would state that the properties above are
//!   ALL the type accepts — the writable properties of an AWS-published type are not
//!   known here, so the document is explicitly open;
//! * no `readOnlyProperties`/`createOnlyProperties` classification, since a published
//!   return value can also be a property a template sets (a queue's `QueueName` is both)
//!   and nothing here tells the two apart;
//! * no `primaryIdentifier` for a type whose identifier is NOT recorded here, because the
//!   property a resource of such a type is identified by is not something the return-value
//!   catalogue records — a pointer derived from the type's own name would be a guess, and a
//!   client addressing a resource by it would name a property the type does not have;
//! * no `handlers`, for a type whose handler block the workspace does not record: what a
//!   handler of such a type requires — the permissions [`schema_handler_permissions`] reads
//!   back out of a schema that declares them — is not something the return-value catalogue
//!   records either, and neither is the handler block itself;
//! * no `required`, for a type whose required list the workspace does not record: an empty
//!   list would state that a resource of the type can be created with no property at all;
//! * no `description`, which is prose about the type that this emulator holds nowhere —
//!   the same reason the record's own `Description` member stays absent.
//!
//! What decides whether there is a document at all is the REGISTRY, not how much of the above
//! is known: every record the registry holds for an Amazon-Web-Services-published resource
//! type is described with its document, because "a registry record whose schema is absent
//! cannot be told apart from a type that is not registered at all" — so a type the catalogues
//! carry little for is defined by a document carrying little, and only a type the registry
//! holds NO record for has no schema here ([`resource_type_schema`]). The other kind of record
//! with no schema is an extension whose defining document was never uploaded here: a private
//! extension registered from a handler package, or an extension a third party published into
//! the public registry.
//!
//! The other document the registry holds per extension is its ACCOUNT-LEVEL CONFIGURATION
//! schema ([`configuration_definition_schema`]): `ConfigurationSchema`, the document that
//! states which configuration data an account and Region can hold for the extension. It is
//! built here for the same reason the resource schema is — it is part of what an extension's
//! publisher declares about it, not something a registry call wrote — and it is reported for
//! an extension whose publisher declares configuration whether or not any has been set.

use ::serde_json::{json, Map, Value};

/// The meta-schema a CloudFormation resource provider definition declares itself against,
/// which is the `$schema` every published resource schema carries.
const PROVIDER_DEFINITION_META_SCHEMA: &str =
    "https://schema.cloudformation.us-east-1.amazonaws.com/provider.definition.schema.v1.json";

/// The meta-schema a CloudFormation provider's ACCOUNT-LEVEL CONFIGURATION definition
/// declares itself against, which is the `$schema` every configuration schema this registry
/// holds carries.
const PROVIDER_CONFIGURATION_META_SCHEMA: &str = "https://schema.cloudformation.us-east-1.amazonaws.com/\
     provider.configuration.definition.schema.v1.json";

/// The ACCOUNT-LEVEL CONFIGURATION SCHEMA of the extension `type_name`, built from the
/// configuration properties its publisher declares: the document that states which
/// configuration data an account and Region can hold for the extension, which is what
/// `DescribeType` reports as `ConfigurationSchema` and what a client reads to build the
/// payload `SetTypeConfiguration` takes.
///
/// It is a property of the extension's published DEFINITION rather than of one account's
/// data, so a read reports it whether or not any configuration has been set — otherwise a
/// client enumerating the registry could not tell an extension that takes configuration from
/// one that takes none.
///
/// `properties` carries each declared property as the PATH it occupies in the configuration
/// document (`A.B` is the `B` of `A`), so the document's shape is the shape of the
/// configuration rather than a flat list of dotted names — the same spelling
/// [`define_property`] builds a resource schema's properties from. The document carries what
/// is known and nothing else: the meta-schema it is declared against, the extension it
/// configures, and those properties. There is no `required` list and no
/// `additionalProperties: false`, which would state that a configuration is refused without
/// one of them or with anything else — nothing here refuses either.
///
/// `None` for an extension whose publisher declares no configuration at all: such an
/// extension has no configuration schema, which is not the same as an empty one.
pub fn configuration_definition_schema(type_name: &str, properties: &[&str]) -> Option<String> {
    if properties.is_empty() {
        return None;
    }
    let mut declared = Map::new();
    for property in properties {
        define_property(&mut declared, property);
    }
    let mut document = Map::new();
    document.insert(
        "$schema".to_string(),
        Value::String(PROVIDER_CONFIGURATION_META_SCHEMA.to_string()),
    );
    document.insert("typeName".to_string(), Value::String(type_name.to_string()));
    document.insert("properties".to_string(), Value::Object(declared));
    Some(Value::Object(document).to_string())
}

/// The resource schema of the resource type `type_name`, as the JSON text the registry
/// holds and `DescribeType` reports as `Schema`; `None` for a type this registry holds no
/// Amazon-Web-Services-published record for, which has no defining document here because it
/// has no record here either.
///
/// Every record the registry DOES hold is described with its document: "a registry record
/// whose schema is absent cannot be told apart from a type that is not registered at all", so
/// the membership question is asked once, of the registry itself
/// ([`super::registry::holds_aws_published_resource_type`]), rather than of how much this
/// emulator happens to know about the type. A type the catalogues carry little for is
/// therefore defined by a document carrying little — its own name, the properties it
/// publishes, and whichever of the blocks above the workspace records for it — and not by the
/// absence of one.
pub fn resource_type_schema(type_name: &str) -> Option<String> {
    PUBLISHED_RESOURCE_TYPE_SCHEMAS.get(type_name).cloned()
}

/// The document [`resource_type_schema`] answers with, for every resource type the registry
/// holds an Amazon-Web-Services-published record for
/// ([`super::registry::aws_published_resource_types`]) — built ONCE per process.
///
/// Each document is derived from the workspace's own static catalogues and from nothing else,
/// so the document for a type is the same text every time it is asked for; a read that
/// resolves the registry's records asks for one per RECORD, and the registry holds a record
/// per published type.
static PUBLISHED_RESOURCE_TYPE_SCHEMAS: ::std::sync::LazyLock<
    ::std::collections::BTreeMap<&'static str, String>,
> = ::std::sync::LazyLock::new(|| {
    super::registry::aws_published_resource_types()
        .map(|type_name| {
            let published = super::template::published_attribute_names(type_name);
            (type_name, document(type_name, published).to_string())
        })
        .collect()
});

/// The schema document for `type_name`, built from the properties it publishes.
fn document(type_name: &str, published: &[&str]) -> Value {
    let mut properties = Map::new();
    for property in published {
        define_property(&mut properties, property);
    }
    // The properties the type's primary identifier is made of are defined too, where that
    // identifier is recorded: every pointer the `primaryIdentifier` list below carries has to
    // resolve into this document's `properties`, which is what lets a client read the
    // identifier property of a type off its schema.
    let identifiers = declared_primary_identifier(type_name);
    for property in &identifiers {
        define_property(&mut properties, property);
    }
    // And the properties the type's schema declares REQUIRED, for the same reason: each name
    // the `required` list below carries is a property of the type, so a client reading the
    // list off the registry can read what that property is here.
    let required = declared_required_properties(type_name);
    for property in required {
        define_property(&mut properties, property);
    }
    let mut document = Map::new();
    document.insert(
        "$schema".to_string(),
        Value::String(PROVIDER_DEFINITION_META_SCHEMA.to_string()),
    );
    document.insert("typeName".to_string(), Value::String(type_name.to_string()));
    document.insert("properties".to_string(), Value::Object(properties));
    // "The properties a model of the type cannot be without", in the order the type's own
    // reference publishes them: the list a client reads to learn which properties a resource
    // of the type cannot be created without, and the one Cloud Control API holds a model to
    // ([`declared_required_properties`]). A type whose required list the workspace does not
    // record states none, rather than an empty list claiming the type requires nothing.
    if !required.is_empty() {
        document.insert(
            "required".to_string(),
            Value::Array(
                required
                    .iter()
                    .map(|property| Value::String((*property).to_string()))
                    .collect(),
            ),
        );
    }
    if !identifiers.is_empty() {
        document.insert(
            "primaryIdentifier".to_string(),
            Value::Array(
                identifiers
                    .iter()
                    .map(|property| Value::String(property_pointer(property)))
                    .collect(),
            ),
        );
    }
    if let Some(source_url) = super::registry::published_source_url(type_name) {
        document.insert("sourceUrl".to_string(), Value::String(source_url));
    }
    // The CHOICES the type's schema states at its root, where the workspace records any: a
    // model of the type satisfies the schema's own keywords AND each choice it states, so the
    // member is published here for a client to read — the same record the API that judges a
    // model holds it to ([`::service_common::cfn_provisioning::declared_root_compositions`]).
    // Every property a subschema of such a choice names is a property of the type, defined in
    // this same document for the reason the required list above is.
    for composition in ::service_common::cfn_provisioning::declared_root_compositions(type_name) {
        if let Some(declared) = document
            .get_mut("properties")
            .and_then(Value::as_object_mut)
        {
            for required in composition.subschemas {
                for property in *required {
                    define_property(declared, property);
                }
            }
        }
        document.insert(
            composition.keyword.member().to_string(),
            Value::Array(
                composition
                    .subschemas
                    .iter()
                    .map(|required| json!({ "required": required }))
                    .collect(),
            ),
        );
    }
    // The SECONDARY identifiers the type's schema declares, where the workspace records any:
    // each set is a further way a client may name one of its resources, and the API that takes
    // one reads the same record.
    let additional = ::service_common::cfn_provisioning::declared_identifiers(type_name)
        .map_or(&[] as &[&[&str]], |declared| declared.additional);
    if !additional.is_empty() {
        if let Some(declared) = document
            .get_mut("properties")
            .and_then(Value::as_object_mut)
        {
            for properties in additional {
                for property in *properties {
                    define_property(declared, property);
                }
            }
        }
        document.insert(
            "additionalIdentifiers".to_string(),
            Value::Array(
                additional
                    .iter()
                    .map(|properties| {
                        Value::Array(
                            properties
                                .iter()
                                .map(|property| Value::String(property_pointer(property)))
                                .collect(),
                        )
                    })
                    .collect(),
            ),
        );
    }
    // The events the type's resource provider answers, for a type whose handler block the
    // workspace records: one entry per declared handler, under the names the provider
    // definition meta-schema fixes, each declaring the `permissions` that handler requires —
    // "the permissions required for the handler to run". That list is what a client reads to
    // build the least-privilege role the type's actions need, so a handler is published WITH
    // it rather than as the bare statement that it exists.
    //
    // A type recorded with NO handler gets no member rather than an empty object: such a type
    // publishes no handler package at all, and an empty `handlers` object would be a claim
    // about a block its schema does not have.
    let handlers = ::service_common::cfn_provisioning::declared_handler_block(type_name)
        .unwrap_or_default();
    if !handlers.is_empty() {
        document.insert(
            "handlers".to_string(),
            Value::Object(
                handlers
                    .iter()
                    .map(|declared| {
                        (
                            declared.handler.to_string(),
                            json!({ "permissions": declared.permissions }),
                        )
                    })
                    .collect(),
            ),
        );
    }
    Value::Object(document)
}

/// The permissions the HANDLERS of an extension require, read out of the schema that defines
/// it — what `DescribeType` reports as `SchemaHandlerPermissions`.
///
/// A resource provider definition schema declares its handlers under `handlers`, one entry per
/// handler (`create`, `read`, `update`, `delete`, `list`), and each entry declares the
/// `permissions` that handler needs — "the permissions required for the handler to run"
/// (the provider definition meta-schema [`PROVIDER_DEFINITION_META_SCHEMA`] this registry
/// holds its schemas against). The permissions of an extension are therefore the union of
/// those lists, read off the schema the registry holds for the version being described rather
/// than held a second time beside it, and sorted so one document always reads back as the same
/// set.
///
/// The answer is a SET, possibly empty: an extension whose schema declares no handler — a type
/// whose handler block the workspace does not record ([`resource_type_schema`] documents what
/// such a document carries and what it deliberately does not) — and one the registry
/// holds no schema for at all both require no handler permission, which is what the empty set
/// says.
pub fn schema_handler_permissions(schema: Option<&str>) -> Vec<String> {
    let mut permissions: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    for handler in handlers_object(schema).values() {
        let declared = handler
            .get("permissions")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for permission in declared {
            if let Some(permission) = permission.as_str() {
                permissions.insert(permission.to_string());
            }
        }
    }
    permissions.into_iter().collect()
}

/// The `handlers` member of a provider definition schema: one entry per handler the extension
/// declares (`create`, `read`, `update`, `delete`, `list`), each with what that handler
/// declares about itself. The ONE reading of that member, since both what the handlers REQUIRE
/// ([`schema_handler_permissions`]) and WHICH of them exist
/// ([`declared_provisioning_type`]) are read out of it.
///
/// Empty for a schema that declares no handler and for text that is no such document at all.
fn handlers_object(schema: Option<&str>) -> Map<String, Value> {
    schema
        .and_then(|schema| ::serde_json::from_str::<Value>(schema).ok())
        .as_ref()
        .and_then(|document| document.get("handlers"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// The extension a provider definition schema DECLARES, under the `typeName` member the
/// meta-schema [`PROVIDER_DEFINITION_META_SCHEMA`] fixes — the member every schema this
/// registry holds carries ([`document`] writes it, and [`super::registry::type_tests_outcome`]
/// requires it of a version being tested).
///
/// `None` for text that is not such a document at all, which declares no extension.
pub fn declared_type_name(schema: &str) -> Option<String> {
    ::serde_json::from_str::<Value>(schema)
        .ok()?
        .get("typeName")?
        .as_str()
        .map(str::to_string)
}

/// The `description` a provider definition schema carries — prose about the extension the
/// document defines, which is what `DescribeType` reports as the version's `Description`.
///
/// `None` where the document carries none, since the registry holds no description of its own
/// for a version beside the one its schema states.
pub fn declared_description(schema: &str) -> Option<String> {
    ::serde_json::from_str::<Value>(schema)
        .ok()?
        .get("description")?
        .as_str()
        .map(str::to_string)
}

/// The handlers a provider definition schema declares, by name (`create`, `read`, `update`,
/// `delete`, `list`): the keys of the same `handlers` member
/// [`schema_handler_permissions`] reads the permissions out of.
fn declared_handlers(schema: Option<&str>) -> ::std::collections::BTreeSet<String> {
    handlers_object(schema).keys().cloned().collect()
}

/// The provisioning behaviour a REGISTRATION determines for the resource type it registers:
/// "CloudFormation determines the provisioning type during registration, based on the types
/// of handlers in the schema handler package submitted"
/// (`smithy_query(query="doc", shape="DescribeTypeOutput", member="ProvisioningType")`).
///
/// That member states the rule handler by handler, and this is it: a type that does not
/// declare all of `create`, `read` and `delete` "can't actually be provisioned"
/// (`NON_PROVISIONABLE`); one that declares those and an `update` handler "includes an update
/// handler to process updates to the type during stack update operations"
/// (`FULLY_MUTABLE`); one that declares them without an `update` handler "can't be updated
/// and must instead be replaced during stack update operations" (`IMMUTABLE`).
///
/// A package carrying no schema for the extension declares no handler, so it is
/// `NON_PROVISIONABLE` — what a registration can say about a type whose handlers are nowhere
/// to be read.
pub fn declared_provisioning_type(schema: Option<&str>) -> &'static str {
    use super::registry::provisioning_type;

    let handlers = declared_handlers(schema);
    if !PROVISIONING_HANDLERS
        .iter()
        .all(|required| handlers.contains(*required))
    {
        return provisioning_type::NON_PROVISIONABLE;
    }
    if handlers.contains(UPDATE_HANDLER) {
        provisioning_type::FULLY_MUTABLE
    } else {
        provisioning_type::IMMUTABLE
    }
}

/// The handlers a resource type must declare to be provisionable at all: without all of them
/// the type "doesn't include all the following handlers, and therefore can't actually be
/// provisioned: create, read, delete".
const PROVISIONING_HANDLERS: &[&str] = &["create", "read", "delete"];

/// The handler whose presence separates `FULLY_MUTABLE` from `IMMUTABLE`.
const UPDATE_HANDLER: &str = "update";

/// The properties the resource provider schema of `type_name` declares as its
/// `primaryIdentifier`, as far as this emulator RECORDS them — the empty list for a type
/// whose identifier it does not.
///
/// The record itself is [`super::primary_identifier::recorded_identity`]: the parts of a
/// COMPOSITE primary identifier, for a type whose resource IS a binding between others, or
/// the published return value that carries the resource's IDENTITY, read out of each type's
/// own "Return values" section. Both are per-type records rather than conventions, which is
/// what a schema may declare.
///
/// The NAME convention [`super::primary_identifier::properties`] falls back to for a resource
/// it has READ is deliberately NOT a source here. That answers "which property would a client
/// state the resource's name in", which for a schema is a guess: `AWS::RDS::DBInstance` is
/// identified by `DBInstanceIdentifier` and has no `DBInstanceName` at all, so a schema
/// publishing the conventional name would send a client at a property the type does not have —
/// which is why the identifier an IMPORT summary reports is recorded per type
/// ([`super::import_identifiers`]) wherever the convention would answer something else.
fn declared_primary_identifier(type_name: &str) -> Vec<String> {
    // The workspace's own record of the type's `primaryIdentifier`, where it holds one: the
    // same record Cloud Control API resolves a reference against
    // ([`::service_common::cfn_provisioning::declared_identifiers`]), so a client that reads
    // the identifier property off this schema names the property that API takes.
    if let Some(declared) = ::service_common::cfn_provisioning::declared_identifiers(type_name) {
        return declared
            .primary
            .iter()
            .map(|property| (*property).to_string())
            .collect();
    }
    super::primary_identifier::recorded_identity(type_name)
}

/// The properties the resource provider schema of `type_name` declares `required`, as far as
/// this emulator RECORDS them ([`::service_common::cfn_provisioning::declared_required_properties`])
/// — the empty list for a type whose required list it does not.
///
/// That record is the workspace's, shared with the API that holds a resource model to it, so
/// the list a client reads off this schema and the list a create is judged by are one.
fn declared_required_properties(type_name: &str) -> &'static [&'static str] {
    ::service_common::cfn_provisioning::declared_required_properties(type_name).unwrap_or_default()
}

/// The JSON pointer a provider definition schema names one of its own properties by: the
/// path into the document's `properties` object, with a published name that is a PATH
/// through a property pointing through that property's own `properties`
/// ([`define_property`] defines it in the same shape).
fn property_pointer(property: &str) -> String {
    format!(
        "/properties/{}",
        property.split('.').collect::<Vec<_>>().join("/properties/")
    )
}

/// Define one published property under `into`.
///
/// A published name that is a PATH through a property (`Endpoint.Address`, which is the
/// `Address` of the resource's `Endpoint`) defines the property it passes through as an
/// object and recurses into it, so the document's shape is the shape of the value rather
/// than a flat name carrying a dot. A path through a property already defined as a scalar
/// — which no catalogued type has, since a type publishing `X` and `X.Y` would be
/// publishing one name as both — leaves that definition alone rather than overwriting it.
fn define_property(into: &mut Map<String, Value>, path: &str) {
    let Some((property, rest)) = path.split_once('.') else {
        into.entry(path.to_string())
            .or_insert_with(|| json!({"type": "string"}));
        return;
    };
    let nested = into
        .entry(property.to_string())
        .or_insert_with(|| json!({"type": "object", "properties": {}}));
    if let Some(members) = nested.get_mut("properties").and_then(Value::as_object_mut) {
        define_property(members, rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type the registry holds a published record for has a schema, and that schema
    /// is a JSON document naming that type and defining exactly the properties the type
    /// publishes.
    #[test]
    fn every_published_resource_type_has_a_schema_of_its_published_properties() {
        for type_name in super::super::template::IMPLEMENTED_RESOURCE_TYPES {
            let schema = resource_type_schema(type_name).unwrap_or_else(|| {
                panic!("case {type_name:?}: expected a schema, got none")
            });
            let document: Value = ::serde_json::from_str(&schema).unwrap_or_else(|error| {
                panic!("case {type_name:?}: expected JSON, got {schema:?} ({error})")
            });
            assert_eq!(
                document.get("typeName").and_then(Value::as_str),
                Some(*type_name),
                "case {type_name:?}: expected the schema to name its own type, got \
                 {document:?}"
            );
            // Each published name, as a JSON pointer into the document's properties: a
            // name that is a path through a property points through its `properties`.
            for published in super::super::template::published_attribute_names(type_name) {
                let pointer = format!(
                    "/properties/{}",
                    published.split('.').collect::<Vec<_>>().join("/properties/")
                );
                let defined = document.pointer(&pointer);
                assert!(
                    defined.is_some(),
                    "case {type_name:?}: expected {pointer:?} to be defined, got \
                     {document:?}"
                );
            }
        }
    }

    /// Every schema whose type's identifier this emulator records declares it, and every
    /// pointer of it resolves into that schema's own `properties` — which is what lets a
    /// client read the identifier property of such a type off the registry. A type whose
    /// identifier is NOT recorded declares none, rather than one derived from its name.
    #[test]
    fn a_schema_declares_the_primary_identifier_the_registry_records() {
        for type_name in super::super::template::IMPLEMENTED_RESOURCE_TYPES {
            let schema = resource_type_schema(type_name)
                .unwrap_or_else(|| panic!("case {type_name:?}: expected a schema, got none"));
            let document: Value = ::serde_json::from_str(&schema).unwrap_or_else(|error| {
                panic!("case {type_name:?}: expected JSON, got {schema:?} ({error})")
            });
            let declared = declared_primary_identifier(type_name);
            let pointers = document
                .get("primaryIdentifier")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            assert_eq!(
                pointers.len(),
                declared.len(),
                "case {type_name:?}: expected the recorded identifier {declared:?} to be \
                 declared, got {document:?}"
            );
            for pointer in pointers {
                let pointer = pointer.as_str().unwrap_or_else(|| {
                    panic!("case {type_name:?}: expected a pointer, got {pointer:?}")
                });
                let defined = document.pointer(pointer);
                assert!(
                    defined.is_some(),
                    "case {type_name:?}: expected {pointer:?} to be defined, got {document:?}"
                );
            }
        }
    }

    /// The identifier a schema declares is a RECORDED property of the type, never the name
    /// its own last segment would make: a type whose identifier the registry does not record
    /// declares none, so no client is sent at a property the type does not have.
    #[test]
    fn an_unrecorded_identifier_is_declared_as_none_rather_than_guessed() {
        // Each row: a type, and the identifier its schema must declare — the pointers for a
        // type whose identity the return-value catalogue records, and NOTHING for a type
        // identified by a name that catalogue does not carry. Source for the rows: each
        // type's own "Return values" section; `AWS::RDS::DBInstance` is identified by
        // `DBInstanceIdentifier` (not by any `DBInstanceName`), which is exactly why nothing
        // may be published for it.
        let rows: [(&str, &[&str]); 5] = [
            ("AWS::SQS::Queue", &["/properties/QueueUrl"]),
            ("AWS::SNS::Topic", &["/properties/TopicArn"]),
            ("AWS::CloudFront::Distribution", &["/properties/Id"]),
            ("AWS::RDS::DBInstance", &[]),
            ("AWS::S3::Bucket", &[]),
        ];
        for (type_name, expected) in rows {
            let schema = resource_type_schema(type_name)
                .unwrap_or_else(|| panic!("case {type_name:?}: expected a schema, got none"));
            let document: Value = ::serde_json::from_str(&schema).unwrap_or_else(|error| {
                panic!("case {type_name:?}: expected JSON, got {schema:?} ({error})")
            });
            let declared: Vec<String> = document
                .get("primaryIdentifier")
                .and_then(Value::as_array)
                .map(|pointers| {
                    pointers
                        .iter()
                        .map(|pointer| pointer.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                declared, expected,
                "case {type_name:?}: expected the primaryIdentifier {expected:?}, got \
                 {declared:?} in {document:?}"
            );
            // And no property was defined for an identifier that was not published: the
            // document's properties are the ones the type publishes, plus the recorded
            // identifier's.
            if expected.is_empty() {
                let defined = document
                    .get("properties")
                    .and_then(Value::as_object)
                    .map(|properties| properties.len())
                    .unwrap_or_default();
                let published = super::super::template::published_attribute_names(type_name)
                    .iter()
                    .filter_map(|name| name.split('.').next())
                    .collect::<::std::collections::BTreeSet<_>>()
                    .len();
                assert_eq!(
                    defined, published,
                    "case {type_name:?}: expected only the {published} published properties, \
                     got {defined} in {document:?}"
                );
            }
        }
    }

    /// RULE: every record the registry holds for an Amazon-Web-Services-published resource
    /// type is defined by a document — a type the catalogues carry little for is defined by a
    /// document carrying little, never by the absence of one — and that document names the
    /// type and defines every property its `required` list carries, so each name the list
    /// states resolves in the same document.
    ///
    /// Asked of the WHOLE catalogue the registry resolves
    /// ([`super::registry::aws_published_resource_types`]), so no entry of it is exempt.
    #[test]
    fn every_type_the_registry_holds_is_defined_by_a_document() {
        for type_name in super::super::registry::aws_published_resource_types() {
            let schema = resource_type_schema(type_name)
                .unwrap_or_else(|| panic!("case {type_name:?}: expected a schema, got none"));
            let document: Value = ::serde_json::from_str(&schema).unwrap_or_else(|error| {
                panic!("case {type_name:?}: expected JSON, got {schema:?} ({error})")
            });
            assert_eq!(
                document.get("typeName").and_then(Value::as_str),
                Some(type_name),
                "case {type_name:?}: expected the schema to name its own type, got \
                 {document:?}"
            );
            let required: Vec<&str> = document
                .get("required")
                .and_then(Value::as_array)
                .map(|properties| {
                    properties
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<&str>>()
                })
                .unwrap_or_default();
            assert_eq!(
                required,
                declared_required_properties(type_name),
                "case {type_name:?}: expected the recorded required list to be declared, got \
                 {document:?}"
            );
            for property in required {
                let defined = document.pointer(&property_pointer(property));
                assert!(
                    defined.is_some(),
                    "case {type_name:?}: expected the required {property:?} to be defined, \
                     got {document:?}"
                );
            }
        }
    }

    /// A type the registry holds no record for gets no schema at all, rather than a document
    /// defining no property: the document exists because the record does.
    #[test]
    fn an_uncatalogued_type_has_no_schema() {
        let schema = resource_type_schema("AWS::NotAService::NotAType");
        assert!(
            schema.is_none(),
            "case \"a type no catalogue entry carries\": expected no schema, got \
             {schema:?}"
        );
    }

    /// RULE: a type whose schema states a CHOICE at its root is described with that choice —
    /// the keyword it is stated under, one subschema per branch carrying the properties that
    /// branch requires, each of them defined in the same document — and a type that states none
    /// is described without any such member.
    #[test]
    fn a_schema_states_the_root_choices_the_registry_records() {
        // The rows differ along whether the type states a choice at all: one that does, one
        // whose required list is recorded while no choice is, and one neither is recorded for.
        for type_name in super::super::registry::aws_published_resource_types() {
            let schema = resource_type_schema(type_name)
                .unwrap_or_else(|| panic!("case {type_name:?}: expected a schema, got none"));
            let document: Value = ::serde_json::from_str(&schema).unwrap_or_else(|error| {
                panic!("case {type_name:?}: expected JSON, got {schema:?} ({error})")
            });
            let recorded =
                ::service_common::cfn_provisioning::declared_root_compositions(type_name);
            for keyword in ["oneOf", "anyOf"] {
                let stated = recorded
                    .iter()
                    .find(|composition| composition.keyword.member() == keyword);
                let Some(composition) = stated else {
                    assert!(
                        document.get(keyword).is_none(),
                        "case {type_name:?}: expected no {keyword:?}, got {document:?}"
                    );
                    continue;
                };
                let branches = document
                    .get(keyword)
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| {
                        panic!("case {type_name:?}: expected a {keyword:?}, got {document:?}")
                    });
                assert_eq!(
                    branches.len(),
                    composition.subschemas.len(),
                    "case {type_name:?}: expected one subschema per recorded branch, got \
                     {branches:?}"
                );
                for (branch, required) in branches.iter().zip(composition.subschemas) {
                    let stated: Vec<&str> = branch
                        .get("required")
                        .and_then(Value::as_array)
                        .map(|properties| {
                            properties.iter().filter_map(Value::as_str).collect()
                        })
                        .unwrap_or_default();
                    assert_eq!(
                        stated, *required,
                        "case {type_name:?}: expected the branch to require {required:?}, got \
                         {branch:?}"
                    );
                    // Every property a branch requires is a property of the type, defined in
                    // the document that requires it.
                    for property in *required {
                        let defined = document.pointer(&property_pointer(property));
                        assert!(
                            defined.is_some(),
                            "case {type_name:?}: expected {property:?} to be defined, got \
                             {document:?}"
                        );
                    }
                }
            }
        }
    }

    /// A published name that is a path through a property defines that property as an
    /// object carrying the member the path names, so the document's shape is the value's.
    #[test]
    fn a_dotted_published_name_defines_a_nested_property() {
        let document = document(
            "AWS::RDS::DBInstance",
            &["Endpoint.Address", "Endpoint.Port"],
        );
        for (case, pointer, expected) in [
            ("the property the path passes through", "/properties/Endpoint/type", "object"),
            ("the first member", "/properties/Endpoint/properties/Address/type", "string"),
            ("the second member", "/properties/Endpoint/properties/Port/type", "string"),
        ] {
            let actual = document.pointer(pointer).and_then(Value::as_str);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected {pointer:?} to be {expected:?}, got {actual:?} \
                 in {document:?}"
            );
        }
    }
}
