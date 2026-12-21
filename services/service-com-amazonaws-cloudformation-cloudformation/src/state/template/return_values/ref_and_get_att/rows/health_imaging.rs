// SPDX-License-Identifier: CC0-1.0

//! The AWS HealthImaging row's stand-in return values, carried in a file of its own so that
//! family's row lives with its helpers and [`super`] stays inside the line bound this project
//! holds a file to.

use super::*;

/// The stand-in `Ref` and `Fn::GetAtt` values of an `AWS::HealthImaging::Datastore`, computed
/// off the table's own frame so this type's locals do not sit in it.
///
/// "Ref returns the DatastoreId" — the type's primary identifier and the handle every later
/// call of that service on a data store takes — and `Fn::GetAtt` reads that id, the store's
/// ARN, the status it is in and the two instants of that service's clock
/// ([`health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ATTRIBUTES`]).
///
/// That service MINTS the id: `CreateDatastore` takes the store's name and no identifier at
/// all, answering the `datastoreId` it drew — 32 characters of the alphabet its `DatastoreId`
/// pattern fixes (`^[0-9a-z]{32}$`) — so the id here is a STAND-IN of that form, with the ARN
/// built around it under that service's own template (`datastore/{datastoreId}`).
///
/// The STATUS that service settles the store at and the two INSTANTS of its clock are values no
/// naming rule can compute, so each stands here as the document a not-yet-created resource
/// publishes ([`service_assigned_document`]).
///
/// Either way `super::provisioning` re-points what is published here at what the create really
/// answered ([`crate::state::provisioner::Provisioner::HealthImagingDatastore`]).
pub(super) fn datastore_stand_in(
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let datastore_id = derived_digits(
        health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ID_SALT,
        name,
        health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ID_CHARACTERS,
        Alphabet::Lower,
    );
    let datastore_arn = ::emulator_server::emulator_arn(
        health_imaging_datastores::HEALTH_IMAGING_ARN_NAMESPACE,
        region,
        &format!(
            "{}/{datastore_id}",
            health_imaging_datastores::HEALTH_IMAGING_DATASTORE_PATH
        ),
    );
    let computed = [
        (
            health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ARN_ATTRIBUTE,
            datastore_arn,
        ),
        (
            health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ID_ATTRIBUTE,
            datastore_id.clone(),
        ),
    ];
    for attribute in health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ATTRIBUTES
        .iter()
        .filter(|attribute| {
            !computed
                .iter()
                .any(|(computed, _)| computed == *attribute)
        })
    {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    for (attribute, value) in computed {
        attributes.insert(attribute.to_string(), value);
    }
    (datastore_id, attributes)
}
