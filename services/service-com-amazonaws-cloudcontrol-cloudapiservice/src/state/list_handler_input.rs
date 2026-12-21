// SPDX-License-Identifier: CC0-1.0

//! What a resource type's LIST handler requires of the `ResourceModel` a listing carries.
//!
//! ## The rule this module implements
//!
//! A listing is the resource type's `list` handler being called, and a provider declares what
//! that handler needs to be called at all: the `handlerSchema` its provider definition schema
//! states under `handlers.list`, whose `required` names the properties the handler cannot
//! enumerate without — AT EVERY LEVEL that schema defines, since the properties it requires are
//! themselves objects with requirements of their own. A type whose resources are enumerated
//! THROUGH something else — the resource the association is on, the parent the children live
//! under — has no inventory of its own to walk, so its list handler is called with that something
//! named in the request's `ResourceModel` ("the resource model to use to select the resources to
//! return"), and a request that names none, or names one too partially to address anything, is
//! refused rather than answered with a page.
//!
//! The refusal is Cloud Control API's own, stated SYNCHRONOUSLY: a listing starts no resource
//! operation request, so there is nothing for a caller to poll, and "the resource handler has
//! returned that invalid input from the user has generated a generic exception"
//! (`InvalidRequestException`) is the verdict a handler that could not be called reports. Its
//! message names the type, the handler input the property is missing from, and the property —
//! the model validator's own clause for a key it looked for and did not find, at the JSON pointer
//! of the object it looked in, which is the same clause the validation of a resource model states
//! ([`super::required_key_clause_at`]), so one rendering answers for both.
//!
//! An empty page is the WRONG answer: "this type cannot be enumerated without naming a resource"
//! and "the account holds none of this type" are different facts, and inventory tooling that
//! reads the second acts on a false negative.
//!
//! ## What a row carries, and where it comes from
//!
//! Catalog source: the `required` of the `handlerSchema` each type's resource provider
//! definition schema states under `handlers.list`, as CloudFormation publishes it
//! (`DescribeType`), and — for the objects that schema's properties are — the members the OWNING
//! service's own model declares `@required` on the shape the handler is called with, since the
//! handler reaches that service's API with exactly this object
//! (`smithy_query(query="shape",shape="DatabaseResource,TableResource,\
//! TableWithColumnsResource,DataLocationResource,LFTagKeyResource,LFTagPolicyResource")` on the
//! Lake Formation model). The catalogue is deliberately PARTIAL and fail-open, as every schema
//! catalogue in this crate is: a type with no row states no requirement, so its listing is
//! served exactly as it was, and so is a property no row describes.

use ::serde_json::Value;

use super::registry_schema::ROOT;

/// What one OBJECT of a list handler's input schema requires: the keys it cannot be called
/// without, in the order that schema lists them, and the schema of each of its properties whose
/// own definition states requirements of its value.
///
/// Recursive, because a handler schema is: `required` holds at the level it is written at, and
/// the object a required property names has its own.
struct HandlerSchema {
    /// The keys this object must carry, in the order the schema lists them.
    required: &'static [&'static str],
    /// The schema of the properties of this object that have one, by property name. A property
    /// absent from this list carries no requirement, which is the fail-open position every
    /// catalogue of this crate takes about what it does not state.
    properties: &'static [(&'static str, &'static HandlerSchema)],
}

/// An object that requires `required` of itself and nothing of the values of its properties.
const fn requiring(required: &'static [&'static str]) -> HandlerSchema {
    HandlerSchema {
        required,
        properties: &[],
    }
}

/// The database a grant or an association is on: addressed BY NAME, so the name is the one member
/// the owning service's `DatabaseResource` declares `@required` (its catalog id defaults to "the
/// account ID of the caller").
const DATABASE_RESOURCE: HandlerSchema = requiring(&["Name"]);

/// The table a grant or an association is on: addressed within its database, whose name is the
/// one member `TableResource` declares `@required` — the table's own name is not, because "at
/// least one of `TableResource$Name` or `TableResource$TableWildcard` is required", which is a
/// choice between two keys rather than a key the object cannot be without.
const TABLE_RESOURCE: HandlerSchema = requiring(&["DatabaseName"]);

/// The columns of a table a grant is on: `TableWithColumnsResource` declares both the database
/// and the table name `@required`, and leaves the column SELECTION to the same either-or.
const TABLE_WITH_COLUMNS_RESOURCE: HandlerSchema = requiring(&["DatabaseName", "Name"]);

/// The registered Amazon S3 location a grant is on: `DataLocationResource` declares its ARN
/// `@required`, which is what identifies the location.
const DATA_LOCATION_RESOURCE: HandlerSchema = requiring(&["ResourceArn"]);

/// One LF-tag a grant is on: `LFTagKeyResource` declares the key and its values `@required`.
const LF_TAG_KEY_RESOURCE: HandlerSchema = requiring(&["TagKey", "TagValues"]);

/// The LF-tag policy a grant is on: `LFTagPolicyResource` declares the resource type the policy
/// applies to `@required`, and defaults its expression.
const LF_TAG_POLICY_RESOURCE: HandlerSchema = requiring(&["ResourceType"]);

/// The Data Catalog resource a Lake Formation grant or tag association is ON: one of the kinds of
/// resource the owning service's `Resource` structure names, each with its own requirements.
///
/// The structure itself requires no key — which kind of resource is named is the caller's choice —
/// but the kind it names must be named completely enough to address something, which is what the
/// rows above state. A kind this list does not name (the catalog itself, a data cells filter)
/// declares no `@required` member, so there is nothing to state about it.
const DATA_CATALOG_RESOURCE: HandlerSchema = HandlerSchema {
    required: &[],
    properties: &[
        ("Database", &DATABASE_RESOURCE),
        ("Table", &TABLE_RESOURCE),
        ("TableWithColumns", &TABLE_WITH_COLUMNS_RESOURCE),
        ("DataLocation", &DATA_LOCATION_RESOURCE),
        ("LFTag", &LF_TAG_KEY_RESOURCE),
        ("LFTagPolicy", &LF_TAG_POLICY_RESOURCE),
    ],
};

/// The input of a list handler that enumerates what is held ON a Data Catalog resource: the
/// handler schema requires `Resource`, and the resource it names is the one above.
const RESOURCE_SCOPED_LIST_HANDLER: HandlerSchema = HandlerSchema {
    required: &["Resource"],
    properties: &[("Resource", &DATA_CATALOG_RESOURCE)],
};

/// The input schema each type's LIST handler is called with, keyed by `TypeName`.
const LIST_HANDLER_SCHEMAS: &[(&str, &HandlerSchema)] = &[
    // `AWS::LakeFormation::PrincipalPermissions` is a grant of Data Catalog permissions ON ONE
    // resource, and the owning service enumerates the grants of a resource rather than every
    // grant an account holds (`lakeformation:ListPermissions` takes the resource), so the type's
    // list handler schema requires the resource whose grants are to be listed.
    (
        "AWS::LakeFormation::PrincipalPermissions",
        &RESOURCE_SCOPED_LIST_HANDLER,
    ),
    // `AWS::LakeFormation::TagAssociation` is the association of Lake Formation tags with ONE
    // Data Catalog resource, and the owning service reports the tags of a resource rather than
    // every association an account holds (`lakeformation:GetResourceLFTags` takes the resource),
    // so the type's list handler schema requires the resource the associations are on.
    (
        "AWS::LakeFormation::TagAssociation",
        &RESOURCE_SCOPED_LIST_HANDLER,
    ),
];

/// The input schema `type_name`'s list handler is called with, or `None` for a type whose list
/// handler schema this emulator does not record.
fn list_handler_schema(type_name: &str) -> Option<&'static HandlerSchema> {
    LIST_HANDLER_SCHEMAS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, schema)| *schema)
}

/// The properties `type_name`'s list handler requires in the model a listing carries, or `None`
/// for a type whose list handler schema this emulator does not record.
///
/// The requirements of the ROOT of that model — what the request has to NAME. What each named
/// property must itself carry is a level further down, and is stated by the walk below.
pub fn list_handler_required_properties(type_name: &str) -> Option<&'static [&'static str]> {
    list_handler_schema(type_name).map(|schema| schema.required)
}

impl HandlerSchema {
    /// The first requirement of this object that `value` — the value the model carries at
    /// `location`, or `None` where it carries none — does not meet, as the JSON pointer of the
    /// object the key is missing from and the key itself.
    ///
    /// The keys this object must carry are judged BEFORE the values of its properties, and within
    /// each the order the schema lists them is kept, so a model missing several is always refused
    /// for the same one.
    fn unmet_requirement(&self, value: Option<&Value>, location: &str) -> Option<(String, String)> {
        let object = value.and_then(Value::as_object);
        if let Some(missing) = self
            .required
            .iter()
            .copied()
            .find(|property| object.is_none_or(|object| !object.contains_key(*property)))
        {
            return Some((location.to_string(), missing.to_string()));
        }
        // A value that is not an object meets whatever this level requires of nothing: there are
        // no properties to walk into, so the handler is called with it exactly as it was.
        let object = object?;
        self.properties.iter().find_map(|(property, schema)| {
            object.get(*property).and_then(|nested| {
                schema.unmet_requirement(Some(nested), &format!("{location}/{property}"))
            })
        })
    }
}

/// Why `type_name`'s LIST handler could not be called with `resource_model` — the model the
/// request carried, or `None` for a request that carried none — and `None` where the handler
/// takes it.
///
/// The FIRST requirement the handler's schema states that the model does not meet is the one
/// reported, so a request missing several is always refused for the same one.
pub fn list_handler_input_failure(
    type_name: &str,
    resource_model: Option<&Value>,
) -> Option<String> {
    let schema = list_handler_schema(type_name)?;
    let (location, property) = schema.unmet_requirement(resource_model, ROOT)?;
    Some(missing_list_handler_input_message(
        type_name, &location, &property,
    ))
}

/// How Cloud Control API words a `ResourceModel` the type's list handler cannot be called with:
/// its own fixed text naming the type and that handler's input, then the model validator's own
/// clause for the key it looked for and did not find, at the location it looked in.
///
/// The TWO spaces before that clause are the recorded wording's own: the fixed text is
/// "Missing or invalid ResourceModel property in " + " list handler request input.Required
/// property:  (" around the type the request named and the validator's clause, and a message
/// that spaces it differently is a different message.
pub fn missing_list_handler_input_message(
    type_name: &str,
    location: &str,
    property: &str,
) -> String {
    format!(
        "Missing or invalid ResourceModel property in {type_name} list handler request \
         input.Required property:  {}",
        super::required_key_clause_at(location, property)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal's own wording, written out rather than composed, so the rows below pin the
    /// text and not the function that renders it — the two spaces before the validator's clause
    /// included.
    fn refusal(type_name: &str, location: &str, property: &str) -> String {
        format!(
            "Missing or invalid ResourceModel property in {type_name} list handler request \
             input.Required property:  ({location}: required key [{property}] not found)"
        )
    }

    /// RULE: a type whose list handler schema requires a property is refused a listing whose
    /// `ResourceModel` does not carry it — carrying none at all, carrying another property, or
    /// carrying a model that is not an object — and is served one that does; a type the
    /// catalogue does not record requires nothing of either.
    #[test]
    fn a_list_handler_is_refused_a_model_it_cannot_be_called_with() {
        let association = "AWS::LakeFormation::TagAssociation";
        let grant = "AWS::LakeFormation::PrincipalPermissions";
        // The rows differ along what the request carried: nothing, an empty model, a model of
        // another property, a model that is not an object, the required property itself, and
        // the required property beside another — and along the type, since two record the same
        // requirement.
        let rows: &[(&str, &str, Option<Value>, bool)] = &[
            ("no resource model at all", association, None, false),
            (
                "an empty resource model",
                association,
                Some(::serde_json::json!({})),
                false,
            ),
            (
                "a model naming another property",
                association,
                Some(::serde_json::json!({ "LFTags": [] })),
                false,
            ),
            (
                "a model that is not an object",
                association,
                Some(::serde_json::json!("Resource")),
                false,
            ),
            ("a grant listing naming no resource", grant, None, false),
            (
                "a grant listing naming only the principal",
                grant,
                Some(::serde_json::json!({ "Principal": { "DataLakePrincipalIdentifier": "a" } })),
                false,
            ),
            (
                "a model naming the resource the associations are on",
                association,
                Some(::serde_json::json!({ "Resource": { "Database": { "Name": "sales" } } })),
                true,
            ),
            (
                "that resource beside another property",
                association,
                Some(::serde_json::json!({
                    "Resource": { "Table": { "DatabaseName": "sales", "Name": "orders" } },
                    "LFTags": [],
                })),
                true,
            ),
            (
                "a grant listing naming the resource",
                grant,
                Some(::serde_json::json!({ "Resource": { "Database": { "Name": "sales" } } })),
                true,
            ),
            // A type whose list handler schema is not recorded: nothing is required of it, so a
            // listing carrying no model at all is served.
            (
                "a type the catalogue does not record",
                "AWS::SQS::Queue",
                None,
                true,
            ),
            (
                "a log group listing, which requires no model",
                "AWS::Logs::LogGroup",
                Some(::serde_json::json!({})),
                true,
            ),
        ];
        for (case, type_name, model, served) in rows {
            let failure = list_handler_input_failure(type_name, model.as_ref());
            if *served {
                assert!(
                    failure.is_none(),
                    "case {case:?}: expected the listing to be served, got {failure:?}"
                );
            } else {
                let expected = refusal(type_name, "#", "Resource");
                assert_eq!(
                    failure.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {failure:?}"
                );
            }
        }
    }

    /// RULE: the handler schema's requirements hold at EVERY level it defines, so a model that
    /// names the kind of resource the handler is called with but not the keys that kind is
    /// addressed by is refused for the key missing from THAT object, named by its JSON pointer.
    ///
    /// The rows span the kinds of Data Catalog resource the catalogue records, each on the key it
    /// is addressed by, and the controls are the same kinds named completely.
    #[test]
    fn a_named_resource_too_partial_to_address_anything_is_refused_where_it_is_partial() {
        let grant = "AWS::LakeFormation::PrincipalPermissions";
        let association = "AWS::LakeFormation::TagAssociation";
        // (case, the type, the resource the model named, the pointer and key the refusal names)
        let refused: &[(&str, &str, Value, &str, &str)] = &[
            (
                "a database named by its catalog alone",
                grant,
                ::serde_json::json!({ "Database": { "CatalogId": "000000000000" } }),
                "#/Resource/Database",
                "Name",
            ),
            (
                "an empty database",
                association,
                ::serde_json::json!({ "Database": {} }),
                "#/Resource/Database",
                "Name",
            ),
            (
                "a table named without its database",
                grant,
                ::serde_json::json!({ "Table": { "Name": "orders" } }),
                "#/Resource/Table",
                "DatabaseName",
            ),
            (
                "a table with columns named without its own name",
                grant,
                ::serde_json::json!({
                    "TableWithColumns": { "DatabaseName": "sales", "ColumnWildcard": {} }
                }),
                "#/Resource/TableWithColumns",
                "Name",
            ),
            (
                "a data location named by its catalog alone",
                grant,
                ::serde_json::json!({ "DataLocation": { "CatalogId": "000000000000" } }),
                "#/Resource/DataLocation",
                "ResourceArn",
            ),
            (
                "an LF-tag named by its key alone",
                grant,
                ::serde_json::json!({ "LFTag": { "TagKey": "classification" } }),
                "#/Resource/LFTag",
                "TagValues",
            ),
            (
                "an LF-tag policy named by its expression alone",
                grant,
                ::serde_json::json!({ "LFTagPolicy": { "Expression": [] } }),
                "#/Resource/LFTagPolicy",
                "ResourceType",
            ),
        ];
        for (case, type_name, resource, location, property) in refused {
            let model = ::serde_json::json!({ "Resource": resource });
            let failure = list_handler_input_failure(type_name, Some(&model));
            let expected = refusal(type_name, location, property);
            assert_eq!(
                failure.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {failure:?}"
            );
        }

        // The controls: each kind named the way the owning service addresses it is SERVED, and so
        // is a kind whose definition declares no required member at all.
        let served: &[(&str, Value)] = &[
            (
                "a database named by its name",
                ::serde_json::json!({ "Database": { "Name": "sales" } }),
            ),
            (
                "a table named by its database and a wildcard",
                ::serde_json::json!({ "Table": { "DatabaseName": "sales", "TableWildcard": {} } }),
            ),
            (
                "a table named by its database and its name",
                ::serde_json::json!({ "Table": { "DatabaseName": "sales", "Name": "orders" } }),
            ),
            (
                "a table with its columns",
                ::serde_json::json!({
                    "TableWithColumns": {
                        "DatabaseName": "sales",
                        "Name": "orders",
                        "ColumnNames": ["total"],
                    }
                }),
            ),
            (
                "a data location named by its ARN",
                ::serde_json::json!({
                    "DataLocation": { "ResourceArn": "arn:aws:s3:::sales-lake/warehouse" }
                }),
            ),
            (
                "an LF-tag named by its key and values",
                ::serde_json::json!({
                    "LFTag": { "TagKey": "classification", "TagValues": ["public"] }
                }),
            ),
            (
                "an LF-tag policy named by the type it applies to",
                ::serde_json::json!({ "LFTagPolicy": { "ResourceType": "DATABASE" } }),
            ),
            (
                "the catalog itself, which is addressed by nothing",
                ::serde_json::json!({ "Catalog": {} }),
            ),
            (
                "a data cells filter, whose definition requires no member",
                ::serde_json::json!({ "DataCellsFilter": { "Name": "pii" } }),
            ),
        ];
        for (case, resource) in served {
            let model = ::serde_json::json!({ "Resource": resource });
            let failure = list_handler_input_failure(grant, Some(&model));
            assert!(
                failure.is_none(),
                "case {case:?}: expected the listing to be served, got {failure:?}"
            );
        }
    }

    /// The catalogue names each type once and every row names at least one property, so no
    /// lookup depends on which entry comes first and no row states a requirement of nothing.
    #[test]
    fn the_catalogue_is_a_set_of_types_each_requiring_something() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, schema) in LIST_HANDLER_SCHEMAS {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the catalogue carries it twice"
            );
            seen.push(type_name);
            assert!(
                !schema.required.is_empty(),
                "case {type_name:?}: expected a row to require at least one property"
            );
        }
    }
}
