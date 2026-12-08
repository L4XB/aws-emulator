// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the two Amazon IVS Chat types and what `Fn::GetAtt` reads off
//! it — one concern of [`super`], carried here so that family's rows live together and that
//! file stays inside the line bound this project holds a file to.
//!
//! Either type's `Ref` returns the ARN that service minted for the resource, and `Fn::GetAtt`
//! reads that ARN as `Arn` with the identifier inside it as `Id`. Both are that service's own
//! — neither `CreateRoom` nor `CreateLoggingConfiguration` takes an identifier, and each
//! answers the ARN and the id it drew — so the values here are STAND-INS of those forms, which
//! the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::ivschat_resources`]). A logging configuration's `State` is
//! read-only and that service's alone, so it carries the service-assigned stand-in until its
//! own report of the configuration fills it.

use super::*;

/// What `Ref` returns for a resource of either type, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn ivschat_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let (salt, path, service_assigned): (&str, &str, &[&str]) = match resource_type {
        IVSCHAT_ROOM => (IVSCHAT_ROOM_ID_SALT, IVSCHAT_ROOM_PATH, &[]),
        IVSCHAT_LOGGING_CONFIGURATION => (
            IVSCHAT_LOGGING_CONFIGURATION_ID_SALT,
            IVSCHAT_LOGGING_CONFIGURATION_PATH,
            &["State"],
        ),
        // A type this family holds no row for takes neither row's values: it is named by the
        // declaration, which is what every type with no entry in the table gets, so a type
        // added under this namespace later cannot quietly inherit a logging configuration's
        // ARN path and its `State`.
        _ => return (name.to_string(), attributes),
    };
    let resource_id = derived_digits(salt, name, IVSCHAT_ID_CHARACTERS, Alphabet::Lower);
    let arn = ::emulator_server::emulator_arn(
        IVSCHAT_ARN_NAMESPACE,
        region,
        &format!("{path}/{resource_id}"),
    );
    attributes.insert("Arn".to_string(), arn.clone());
    attributes.insert("Id".to_string(), resource_id);
    for attribute in service_assigned {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (arn, attributes)
}
