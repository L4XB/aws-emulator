// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the four Amazon DataZone types and what `Fn::GetAtt` reads
//! off it — one concern of [`super`], carried here so that family's rows live together and
//! that file stays inside the line bound this project holds a file to.
//!
//! A governance DOMAIN is identified by the `DomainId` that control plane MINTS for it
//! (`^dzd[-_][a-zA-Z0-9_-]{1,36}$`), which is also what the type's `Ref` returns, and it
//! publishes the ARN that service builds around that identifier beside it. Each resource a
//! domain HOLDS is addressed by the domain the declaration states and the identifier that
//! service minted for the resource itself, so its `Ref` is the two joined
//! ([`crate::state::template::composite_identity_pair`]) — the domain as the declaration
//! states it, which a `Ref` to a domain of the same stack has already resolved to that
//! domain's own identifier — and its `Id` attribute is the bare minted identifier.
//!
//! Every identifier here is that service's to mint, so the values are STAND-INS of the forms
//! its own model fixes, which the deployment re-points at what the create really answered
//! ([`crate::state::provisioner::datazone_resources`]). The instants a resource carries are
//! that service's clock, which no naming rule can compute, so each is the stand-in a value
//! only the owning service can produce resolves to until it has.

use super::*;

use crate::state::provisioner::datazone_resources as dz;

/// The prefix and the shape of the `DomainId` that service mints: `dzd` followed by the
/// separator its own pattern admits and the identifier itself, drawn from the lower-case
/// alphanumerics the pattern allows.
const DATAZONE_DOMAIN_ID_PREFIX: &str = "dzd_";
const DATAZONE_ID_CHARS: usize = 16;
const DATAZONE_ID_ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn datazone_return_values(
    resource_type: &str,
    properties: &Value,
    region: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource_kind) = dz::resource_of(resource_type) else {
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets.
        return (name.to_string(), attributes);
    };
    let minted = minted_identifier(resource_kind, resource_type, name);
    match resource_kind {
        // A domain's own identifier IS its `Ref`, and the ARN that service builds around it is
        // the one other value the type publishes.
        dz::Resource::Domain => {
            attributes.insert(
                dz::DATAZONE_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    dz::DATAZONE_ARN_NAMESPACE,
                    region,
                    &format!("{}/{minted}", dz::DATAZONE_DOMAIN_PATH),
                ),
            );
            attributes.insert(dz::DATAZONE_ID_ATTRIBUTE.to_string(), minted.clone());
            (minted, attributes)
        }
        // Each resource a domain HOLDS: the domain its declaration states beside the
        // identifier that service minted for it.
        _ => {
            let domain = declared_or(
                properties,
                dz::DATAZONE_DOMAIN_IDENTIFIER_PROPERTY,
                name,
                scope,
                budget,
            );
            attributes.insert(dz::DATAZONE_ID_ATTRIBUTE.to_string(), minted.clone());
            attributes.insert(
                dz::DATAZONE_DOMAIN_ID_ATTRIBUTE.to_string(),
                domain.clone(),
            );
            // The instant that service recorded the resource at is its own clock, and so are
            // the identifiers of the project and the blueprint an environment profile reports
            // back: each is read off that service's own answer, so until it has answered the
            // attribute carries the stand-in a service-assigned value resolves to.
            for attribute in published_attribute_names(resource_type) {
                attributes
                    .entry((*attribute).to_string())
                    .or_insert_with(|| service_assigned_document(name, attribute));
            }
            (
                crate::state::template::composite_identity_pair(&domain, &minted),
                attributes,
            )
        }
    }
}

/// A stand-in for the identifier that service mints for a resource of this type, in the
/// alphabet and the width its own patterns admit — derived from the resource's own name, so
/// it is stable across reads and no two resources of one stack collide.
///
/// A domain's carries the `dzd` prefix and separator its `DomainId` pattern requires; the
/// identifier of a resource a domain holds carries none, its own pattern being the bare
/// alphanumerics.
fn minted_identifier(resource_kind: dz::Resource, salt: &str, name: &str) -> String {
    let drawn = derived_over(salt, name, DATAZONE_ID_CHARS, DATAZONE_ID_ALPHABET);
    match resource_kind {
        dz::Resource::Domain => format!("{DATAZONE_DOMAIN_ID_PREFIX}{drawn}"),
        _ => drawn,
    }
}
