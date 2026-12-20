// SPDX-License-Identifier: CC0-1.0

//! What a resource type's LIST handler requires of the `ResourceModel` a listing carries.
//!
//! ## The rule this module implements
//!
//! A listing is the resource type's `list` handler being called, and a provider declares what
//! that handler needs to be called at all: the `handlerSchema` its provider definition schema
//! states under `handlers.list`, whose `required` names the properties the handler cannot
//! enumerate without. A type whose resources are enumerated THROUGH something else — the
//! resource the association is on, the parent the children live under — has no inventory of its
//! own to walk, so its list handler is called with that something named in the request's
//! `ResourceModel` ("the resource model to use to select the resources to return") and a request
//! that names none is refused rather than answered with a page.
//!
//! The refusal is Cloud Control API's own, stated SYNCHRONOUSLY: a listing starts no resource
//! operation request, so there is nothing for a caller to poll, and "the resource handler has
//! returned that invalid input from the user has generated a generic exception"
//! (`InvalidRequestException`) is the verdict a handler that could not be called reports. Its
//! message names the type, the handler input the property is missing from, and the property —
//! the model validator's own clause for a key it looked for and did not find, which is the same
//! clause the validation of a resource model states ([`super::required_key_clause`]), so one
//! rendering answers for both.
//!
//! An empty page is the WRONG answer: "this type cannot be enumerated without naming a resource"
//! and "the account holds none of this type" are different facts, and inventory tooling that
//! reads the second acts on a false negative.
//!
//! ## What a row carries, and where it comes from
//!
//! Catalog source: the `required` of the `handlerSchema` each type's resource provider
//! definition schema states under `handlers.list`, as CloudFormation publishes it
//! (`DescribeType`). The catalogue is deliberately PARTIAL and fail-open, as every schema
//! catalogue in this crate is: a type with no row states no requirement, so its listing is
//! served exactly as it was.

use ::serde_json::Value;

/// The properties a resource type's LIST handler requires the request's `ResourceModel` to
/// carry, keyed by `TypeName`, in the order the handler schema lists them.
const LIST_HANDLER_REQUIRED_PROPERTIES: &[(&str, &[&str])] = &[
    // `AWS::LakeFormation::PrincipalPermissions` is a grant of Data Catalog permissions ON ONE
    // resource, and the owning service enumerates the grants of a resource rather than every
    // grant an account holds (`lakeformation:ListPermissions` takes the resource), so the type's
    // list handler schema requires the resource whose grants are to be listed.
    ("AWS::LakeFormation::PrincipalPermissions", &["Resource"]),
    // `AWS::LakeFormation::TagAssociation` is the association of Lake Formation tags with ONE
    // Data Catalog resource, and the owning service reports the tags of a resource rather than
    // every association an account holds (`lakeformation:GetResourceLFTags` takes the resource),
    // so the type's list handler schema requires the resource the associations are on.
    ("AWS::LakeFormation::TagAssociation", &["Resource"]),
];

/// The properties `type_name`'s list handler requires in the model a listing carries, or `None`
/// for a type whose list handler schema this emulator does not record.
pub fn list_handler_required_properties(type_name: &str) -> Option<&'static [&'static str]> {
    LIST_HANDLER_REQUIRED_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, properties)| *properties)
}

/// Why `type_name`'s LIST handler could not be called with `resource_model` — the model the
/// request carried, or `None` for a request that carried none — and `None` where the handler
/// takes it.
///
/// The FIRST property the handler's schema requires that the model does not carry is the one
/// reported, in the order that schema lists them, so a request missing several is always
/// refused for the same one.
pub fn list_handler_input_failure(type_name: &str, resource_model: Option<&Value>) -> Option<String> {
    let required = list_handler_required_properties(type_name)?;
    let model = resource_model.and_then(Value::as_object);
    let missing = required
        .iter()
        .copied()
        .find(|property| model.is_none_or(|model| !model.contains_key(*property)))?;
    Some(missing_list_handler_input_message(type_name, missing))
}

/// How Cloud Control API words a `ResourceModel` the type's list handler cannot be called with:
/// its own fixed text naming the type and that handler's input, then the model validator's own
/// clause for the key it looked for and did not find.
///
/// The TWO spaces before that clause are the recorded wording's own: the fixed text is
/// "Missing or invalid ResourceModel property in " + " list handler request input.Required
/// property:  (" around the type the request named and the validator's clause, and a message
/// that spaces it differently is a different message.
pub fn missing_list_handler_input_message(type_name: &str, property: &str) -> String {
    format!(
        "Missing or invalid ResourceModel property in {type_name} list handler request \
         input.Required property:  {}",
        super::required_key_clause(property)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a type whose list handler schema requires a property is refused a listing whose
    /// `ResourceModel` does not carry it — carrying none at all, carrying another property, or
    /// carrying a model that is not an object — and is served one that does; a type the
    /// catalogue does not record requires nothing of either.
    #[test]
    fn a_list_handler_is_refused_a_model_it_cannot_be_called_with() {
        let association = "AWS::LakeFormation::TagAssociation";
        let grant = "AWS::LakeFormation::PrincipalPermissions";
        // The refusal's own wording, written out rather than composed, so the rows pin the text
        // and not the function that renders it — the two spaces before the validator's clause
        // included.
        let refusal = |type_name: &str| {
            format!(
                "Missing or invalid ResourceModel property in {type_name} list handler request \
                 input.Required property:  (#: required key [Resource] not found)"
            )
        };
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
            ("a type the catalogue does not record", "AWS::SQS::Queue", None, true),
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
                let expected = refusal(type_name);
                assert_eq!(
                    failure.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {failure:?}"
                );
            }
        }
    }

    /// The catalogue names each type once and every row names at least one property, so no
    /// lookup depends on which entry comes first and no row states a requirement of nothing.
    #[test]
    fn the_catalogue_is_a_set_of_types_each_requiring_something() {
        let mut seen: Vec<&str> = Vec::new();
        for (type_name, required) in LIST_HANDLER_REQUIRED_PROPERTIES {
            assert!(
                !seen.contains(type_name),
                "case {type_name:?}: the catalogue carries it twice"
            );
            seen.push(type_name);
            assert!(
                !required.is_empty(),
                "case {type_name:?}: expected a row to require at least one property"
            );
        }
    }
}
