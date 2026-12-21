// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the Amazon SageMaker AI types a stack provisions and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and that file stays inside the line bound this project holds a file to.
//!
//! Two groups, each with its own rule.
//!
//! The five types [`crate::state::provisioner::sagemaker_resources`] creates in SageMaker's own
//! control plane publish the same pair: "Ref returns the Amazon Resource Name (ARN)" of the
//! resource, and ONE `Fn::GetAtt` attribute carrying the resource's own NAME — `ModelName`
//! ("the name of the model"), `EndpointConfigName`, `EndpointName`, `NotebookInstanceName` and
//! `NotebookInstanceLifecycleConfigName`. So the identity is the ARN and the name travels
//! beside it in that attribute: the NAME is what every SageMaker operation addresses one of
//! these resources by (`DescribeModel` and `DeleteModel` take a `ModelName`, `CreateEndpoint` an
//! `EndpointConfigName`, `DescribeEndpoint` and `CreateInferenceComponent` an `EndpointName`,
//! `DescribeNotebookInstance` a `NotebookInstanceName`, and a notebook instance's
//! `LifecycleConfigName` names a configuration by name), which is why a template feeds those
//! properties from the attribute, while the ARN is the identity a policy resource, a tagging
//! call or any cross-service reference takes. The ARN computed here is the one SageMaker mints —
//! both are built from the one account id this emulator mints and the resource's name, which is
//! how that service keys each of them (`resource_arn` in its own state module) — and each create
//! re-points it at the ARN that service really answered. This is the position
//! [`SAGEMAKER_MODEL_PACKAGE_GROUP`] is NOT in: that type publishes no documented `Ref` at all,
//! so its identifier stays the name a client can resolve.
//!
//! The three STUDIO types [`crate::state::provisioning::sagemaker_studio`] creates in that
//! control plane publish the handle their own create answers with, and none of those is
//! computable from a template: a domain's `DomainId` is the `d-…` id SageMaker mints, its
//! `DomainArn` and its `Url` are built around that id, and a member's ARN and address carry it
//! too — so each of those stands in ([`service_assigned_document`]) until the create has
//! answered and `super::super::provisioning` re-points it at what that service really reported.
//!
//! The custom IMAGE [`crate::state::provisioning::sagemaker_image`] creates is in the FIRST
//! group's position — its identity is the ARN of the image of that name, which that service
//! mints from the same account and name — with the one difference that the attribute it
//! publishes carries that ARN rather than a name: "Ref returns the image ARN", and `ImageArn` is
//! the one `Fn::GetAtt` its type publishes.

use super::*;
use crate::state::provisioning::sagemaker_ai_entities::Identity;

// The custom IMAGE's own type name, published attribute and ARN builder, which live beside the
// arms that provision it, for the reason the module docs give: the identity this catalogue
// computes before the create and the one those arms address the image by are built in one place.
use crate::state::provisioning::sagemaker_image;

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of that table adds to.
pub(super) fn sagemaker_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    // The five types whose identity is their ARN and whose name is their one attribute: the
    // pair is the same for each, so the row is the attribute's name beside the resource kind
    // that ARN carries.
    let published: Option<(&str, &str)> = match resource_type {
        sagemaker::SAGEMAKER_MODEL => Some(("ModelName", sagemaker::MODEL_ARN_SEGMENT)),
        sagemaker::SAGEMAKER_ENDPOINT_CONFIG => Some((
            "EndpointConfigName",
            sagemaker::ENDPOINT_CONFIG_ARN_SEGMENT,
        )),
        sagemaker::SAGEMAKER_ENDPOINT => Some(("EndpointName", sagemaker::ENDPOINT_ARN_SEGMENT)),
        sagemaker::SAGEMAKER_NOTEBOOK_INSTANCE => Some((
            "NotebookInstanceName",
            sagemaker::NOTEBOOK_INSTANCE_ARN_SEGMENT,
        )),
        sagemaker::SAGEMAKER_NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG => Some((
            "NotebookInstanceLifecycleConfigName",
            sagemaker::NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG_ARN_SEGMENT,
        )),
        _ => None,
    };
    if let Some((name_attribute, arn_segment)) = published {
        attributes.insert(name_attribute.to_string(), name.to_string());
        return (
            sagemaker::sagemaker_resource_arn(region, arn_segment, name),
            attributes,
        );
    }
    // A custom IMAGE is in the same position with ONE difference: the attribute it publishes
    // carries the ARN rather than the name ("Ref returns the image ARN", and `Fn::GetAtt`
    // reads `ImageArn`), so the one value it answers is the identity itself. The ARN is the
    // one SageMaker mints for the image of that name, built where the whole family's are.
    if resource_type == sagemaker_image::SAGEMAKER_IMAGE {
        let arn = sagemaker_image::image_arn(region, name);
        attributes.insert(
            sagemaker_image::IMAGE_ARN_ATTRIBUTE.to_string(),
            arn.clone(),
        );
        return (arn, attributes);
    }
    match resource_type {
        // A STUDIO DOMAIN's `DomainId` is the exception among the three, and it is the
        // resource's own IDENTITY: `Ref` returns the domain id, so before the create it carries
        // the identifier the naming rules computed — exactly as it does for every other type
        // whose id its owning service assigns — and adopting the minted id brings `Ref` and
        // this attribute over together ([`crate::state::template::adopt_identity`]).
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN => {
            attributes.insert(
                "DomainArn".to_string(),
                service_assigned_document(name, "DomainArn"),
            );
            attributes.insert("DomainId".to_string(), name.to_string());
            attributes.insert("Url".to_string(), service_assigned_document(name, "Url"));
            (name.to_string(), attributes)
        }
        // A USER PROFILE publishes the one ARN `CreateUserProfile` answers with, which carries
        // the domain the profile belongs to. Its identity is the PAIR its own API addresses it
        // by, composed from the resolved declaration
        // ([`crate::state::template::composite_identity_properties`]), so the identifier this
        // row answers is only what the naming rules computed until that composition runs.
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_USER_PROFILE => {
            attributes.insert(
                "UserProfileArn".to_string(),
                service_assigned_document(name, "UserProfileArn"),
            );
            (name.to_string(), attributes)
        }
        // A SPACE publishes the ARN `CreateSpace` answers with and the address that service
        // serves the space at, which `DescribeSpace` reports once the space is up. Its identity
        // is a pair for the same reason the user profile's is.
        _ => {
            attributes.insert(
                "SpaceArn".to_string(),
                service_assigned_document(name, "SpaceArn"),
            );
            attributes.insert("Url".to_string(), service_assigned_document(name, "Url"));
            (name.to_string(), attributes)
        }
    }
}

/// Whether `resource_type` is one of the ENTITIES of that control plane
/// ([`crate::state::provisioning::sagemaker_ai_entities`]), whose rows are the one below.
pub(super) fn names_an_entity(resource_type: &str) -> bool {
    crate::state::provisioning::sagemaker_ai_entities::published_identity(resource_type).is_some()
}

/// What `Ref` returns for one of those fourteen entities and what `Fn::GetAtt` reads off it.
///
/// Each publishes the same pair the five resources above do: "Ref returns the Amazon Resource
/// Name (ARN)" of the resource, and ONE attribute carrying the resource's own NAME — which is the
/// identifier every call of that service on it takes (`DescribeExperiment` an `ExperimentName`,
/// `DescribeFeatureGroup` a `FeatureGroupName`, `DeleteCodeRepository` a `CodeRepositoryName`), so
/// a template feeds those properties from the attribute while the ARN is what a policy resource,
/// a tagging call or any cross-service reference takes.
///
/// The ARN computed here is the one SageMaker mints — both are built from the one account id this
/// emulator mints and the resource's name, which is how that service keys each of them
/// (`resource_arn` in its own state module) — and each create re-points it at the ARN that service
/// really answered. The two whose ARN that service MINTS something into are the exception: an
/// artifact's carries the opaque id it assigned and a model package's the version it allocated, so
/// neither is a value a template can state and both stand in
/// ([`service_assigned_document`]) until the create has answered.
pub(super) fn sagemaker_entity_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(published) =
        crate::state::provisioning::sagemaker_ai_entities::published_identity(resource_type)
    else {
        return (name.to_string(), attributes);
    };
    attributes.insert(published.name_attribute.to_string(), name.to_string());
    if published.identity == Identity::MintedArn {
        attributes.insert(
            published.arn_attribute.to_string(),
            service_assigned_document(name, published.arn_attribute),
        );
        return (name.to_string(), attributes);
    }
    let arn = sagemaker::sagemaker_resource_arn(region, published.arn_segment, name);
    // The ARN travels in the attribute the create answers it in as well as being the identity:
    // that attribute is one of the two each of these types publishes, so an output over it
    // resolves rather than being reported with a key and no value.
    attributes.insert(published.arn_attribute.to_string(), arn.clone());
    match published.identity {
        // "Ref returns the name" for the one whose registry schema states the resource's own name
        // as its primary identifier: the ARN travels beside it in the attribute above.
        Identity::Name => (name.to_string(), attributes),
        Identity::Arn | Identity::MintedArn => (arn, attributes),
    }
}
