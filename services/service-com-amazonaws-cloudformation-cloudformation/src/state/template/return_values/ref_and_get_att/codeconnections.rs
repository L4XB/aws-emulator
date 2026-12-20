// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for an AWS CodeConnections CONNECTION or HOST and what `Fn::GetAtt` reads
//! off either — one concern of [`super`], carried here so that family's rows live together and
//! that file stays inside the line bound this project holds a file to.
//!
//! Each resource's identity is the ARN AWS CodeConnections MINTS: `CreateConnection` takes the
//! connection's `ConnectionName` and `CreateHost` the host's `Name`, neither taking an
//! identifier, and each answers the ARN it drew — `connection/<id>` or `host/<id>`, the id being
//! a uuid of that service's own (`ConnectionArn`:
//! `^arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+$`,
//! and `HostArn` the same under `host/`). That ARN is what either type's `Ref` returns, what its
//! own ARN attribute carries and the handle every later call of that service takes, so the value
//! here is a STAND-IN of that form which the deployment re-points at the ARN the create really
//! answered ([`crate::state::provisioner::codeconnections_resources`]).
//!
//! Everything else either type publishes is a value only that service can produce — the status it
//! holds the resource in and the account that owns a connection — so each is a stand-in
//! ([`service_assigned_document`]) until that service's own report of the created resource
//! re-points it. The one exception is a host's `HostId`, which IS the id its own ARN carries, so
//! the two cannot disagree.

use super::*;

use crate::state::provisioner::codeconnections_resources as codeconnections;

/// The resource path each type's ARN carries before the id that service minted.
const CONNECTION_PATH: &str = "connection";
const HOST_PATH: &str = "host";

/// What `Ref` returns for a connection or a host before the create has answered, and what
/// `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn codeconnections_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let id = generated_uuid(resource_type, name);
    match resource_type {
        codeconnections::CODECONNECTIONS_CONNECTION => {
            let arn = codeconnections_arn(region, CONNECTION_PATH, &id);
            attributes.insert(
                codeconnections::CONNECTION_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            // The status the connection is held in and the account that owns it are both that
            // service's own to report, so neither is computed here.
            for attribute in [
                codeconnections::CONNECTION_STATUS_ATTRIBUTE,
                codeconnections::CONNECTION_OWNER_ACCOUNT_ID_ATTRIBUTE,
            ] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        codeconnections::CODECONNECTIONS_HOST => {
            let arn = codeconnections_arn(region, HOST_PATH, &id);
            attributes.insert(codeconnections::HOST_ARN_ATTRIBUTE.to_string(), arn.clone());
            // The `HostId` is the id the ARN above carries, which is the one place either value
            // comes from.
            attributes.insert(codeconnections::HOST_ID_ATTRIBUTE.to_string(), id);
            attributes.insert(
                codeconnections::HOST_STATUS_ATTRIBUTE.to_string(),
                service_assigned_document(name, codeconnections::HOST_STATUS_ATTRIBUTE),
            );
            (arn, attributes)
        }
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets — so a type added under this namespace
        // later cannot quietly inherit a connection's ARN path.
        _ => (name.to_string(), attributes),
    }
}

/// One ARN of that service: its own namespace (that model's `awsService.arnNamespace`, which is
/// also its `sigv4Name`), the resource path the type's ARNs carry and the identity under it.
fn codeconnections_arn(region: &str, path: &str, resource: &str) -> String {
    ::emulator_server::emulator_arn(
        codeconnections::CODECONNECTIONS_SIGNING_NAME,
        region,
        &format!("{path}/{resource}"),
    )
}
