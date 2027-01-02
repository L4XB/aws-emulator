// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the four API Portal types and what `Fn::GetAtt` reads off it —
//! one concern of [`super`], carried here so that family's rows live together and that file stays
//! inside the line bound this project holds a file to.
//!
//! Each of the three MINTED types publishes the ARN that service builds for the resource — the
//! handle the model names the type by, every one of those ARNs carrying an `@arnReference` to the
//! type it belongs to — so that ARN is the type's primary identifier, what its `Ref` returns, and
//! the resource's physical id, with the id inside it beside it as the type's other published
//! return value. A SHARING POLICY mints nothing at all: it is the policy of the product its own
//! declaration names, so that product is its identity and the one value it publishes.
//!
//! Every one of those identifiers is API Portal's own — `CreateProduct`, `CreateProductPage` and
//! `CreatePortal` each take no identifier and answer the `productId`, `productPageId` or
//! `portalId` that service drew — so the values here are STAND-INS of that form, which the
//! deployment re-points at what the create really answered
//! ([`crate::state::provisioner::apiportal_resources`]). A child's stand-in nests under the
//! product its declaration names, which is why
//! [`crate::state::template::identity_depends_on_another_resource`] names both child types: the
//! product is stated as a reference to the product of the same template, so the child's identity
//! settles only once that product has one.

use super::*;

use crate::state::provisioner::apiportal_resources::{self, Resource};

/// What `Ref` returns for a resource of one of the four types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the one
/// map every row of the table adds to.
pub(super) fn apiportal_return_values(
    resource_type: &str,
    properties: &Value,
    region: &str,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let Some(resource) = apiportal_resources::resource_of(resource_type) else {
        return (name.to_string(), attributes);
    };
    let identifier = derived_digits(
        resource_type,
        name,
        apiportal_resources::APIPORTAL_ID_DIGITS,
        Alphabet::Lower,
    );
    // The product a CHILD is declared under, read the one way every reader of that property
    // reads it: the id itself, or the id inside the ARN the product's own `Ref` returns.
    let mut declared_product = || {
        properties
            .get(apiportal_resources::PRODUCT_ID_ATTRIBUTE)
            .and_then(|value| text(value, scope, 0, budget))
            .map(|stated| apiportal_resources::named_product_id(&stated).to_string())
            .unwrap_or_default()
    };
    let identity = match resource {
        Resource::Product => {
            let arn = apiportal_resources::apiportal_product_arn(region, &identifier);
            publish(
                &mut attributes,
                resource,
                &[
                    (apiportal_resources::PRODUCT_ARN_ATTRIBUTE, arn.clone()),
                    (apiportal_resources::PRODUCT_ID_ATTRIBUTE, identifier),
                ],
            );
            arn
        }
        Resource::ProductPage => {
            let arn = apiportal_resources::apiportal_product_page_arn(
                region,
                &declared_product(),
                &identifier,
            );
            publish(
                &mut attributes,
                resource,
                &[
                    (apiportal_resources::PRODUCT_PAGE_ARN_ATTRIBUTE, arn.clone()),
                    (apiportal_resources::PRODUCT_PAGE_ID_ATTRIBUTE, identifier),
                ],
            );
            arn
        }
        Resource::Portal => {
            let arn = apiportal_resources::apiportal_portal_arn(region, &identifier);
            publish(
                &mut attributes,
                resource,
                &[
                    (apiportal_resources::PORTAL_ARN_ATTRIBUTE, arn.clone()),
                    (apiportal_resources::PORTAL_ID_ATTRIBUTE, identifier),
                ],
            );
            arn
        }
        Resource::ProductSharingPolicy => {
            let product_id = declared_product();
            publish(
                &mut attributes,
                resource,
                &[(
                    apiportal_resources::PRODUCT_ID_ATTRIBUTE,
                    product_id.clone(),
                )],
            );
            product_id
        }
    };
    (identity, attributes)
}

/// Every attribute a resource of `resource` publishes, with the ones a naming rule can compute
/// carrying the value `computed` gives them and every other carrying the EMPTY stand-in.
///
/// The values only the owning service decides — the status it judges a product's membership by,
/// the publish state a portal is in, the domains it serves that portal on — are not values a
/// naming rule could compute, so each stands empty until that service's own answer fills it in
/// ([`crate::state::provisioner::apiportal_resources`]). Publishing the NAME either way is what
/// keeps the type's schema and the attributes a resource answers in step
/// ([`crate::state::template::published_attribute_names`]).
fn publish(
    attributes: &mut BTreeMap<String, String>,
    resource: Resource,
    computed: &[(&str, String)],
) {
    for published in apiportal_resources::published_attributes(resource) {
        let value = computed
            .iter()
            .find(|(attribute, _)| attribute == published)
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        attributes.insert((*published).to_string(), value);
    }
}
