// SPDX-License-Identifier: CC0-1.0

//! What a container-recipe LISTING asks for, which member one of its filters selects on, and
//! what one of its entries reports.
//!
//! `ListContainerRecipes` is one of this service's paginated, filtered listings, so it needs
//! the same facts every other one of them does: which operation a page token belongs to
//! ([`LIST_CONTAINER_RECIPES_OPERATION`]), how large one page may be
//! ([`super::MAX_LIST_PAGE_SIZE`]), which of its own members the listing filters on
//! ([`CONTAINER_RECIPE_FILTER_NAMES`]) — a filter naming any other member is refused rather
//! than ignored, which is what keeps a listing from answering with recipes the caller did not
//! ask for — and what one listed entry carries ([`ContainerRecipeRecord::summary`]).

use crate::ops::types::{ContainerRecipeSummary, Filter};

use super::{reported_tags, ContainerRecipeRecord};

/// The operation a container-recipe listing's page token is issued for. See
/// [`super::LIST_IMAGE_RECIPES_OPERATION`].
pub const LIST_CONTAINER_RECIPES_OPERATION: &str = "ListContainerRecipes";

/// The members `ListContainerRecipes` filters on, as its own `filters` member documents them
/// (`smithy_query(query="doc",shape="ListContainerRecipesRequest",member="filters")`: "Use the
/// following filters to streamline results: containerType, name, parentImage, platform").
///
/// Held in the order a refusal STATES them, which is the order AWS's own recorded
/// unsupported-filter refusal of this operation lists them in rather than the alphabetical
/// order the member's documentation happens to use — the same split the component listing's
/// own set carries ([`super::COMPONENT_FILTER_NAMES`]); membership is what every other reader
/// asks of this set, and order does not change it.
pub const CONTAINER_RECIPE_FILTER_NAMES: &[&str] =
    &["name", "platform", "parentImage", "containerType"];

impl ContainerRecipeRecord {
    /// This record as the modelled `ContainerRecipeSummary` one listed page entry carries: the
    /// members that shape names, read off the same stored record [`Self::view`] reports, so a
    /// listing and a read never disagree about one recipe.
    #[must_use]
    pub fn summary(&self) -> ContainerRecipeSummary {
        ContainerRecipeSummary {
            arn: Some(self.arn.clone()),
            container_type: Some(self.container_type.clone()),
            name: Some(self.name.clone()),
            platform: Some(self.platform.clone()),
            owner: Some(self.owner.clone()),
            parent_image: Some(self.parent_image.clone()),
            date_created: Some(self.date_created.clone()),
            // "The base image for a container build and test instance" (the modelled
            // `instanceImage` member), which is the image the recipe's own instance
            // configuration names — absent on a recipe whose create named none, where "Image
            // Builder uses the appropriate ECS-optimized AMI as a base image" and this store
            // holds no such choice.
            instance_image: self
                .instance_configuration
                .as_ref()
                .and_then(|configuration| configuration.image.clone()),
            tags: Some(reported_tags(self.tags.as_ref())),
        }
    }

    /// The value of the member `filter_name` filters on, or `None` when this record reports
    /// none. See [`CONTAINER_RECIPE_FILTER_NAMES`].
    #[must_use]
    pub fn filterable(&self, filter_name: &str) -> Option<&str> {
        match filter_name {
            "containerType" => Some(self.container_type.as_str()),
            "name" => Some(self.name.as_str()),
            "parentImage" => Some(self.parent_image.as_str()),
            "platform" => Some(self.platform.as_str()),
            _ => None,
        }
    }

    /// Whether the filter `filter_name` carrying `values` admits this record: one of its values
    /// IS the value the record reports for the member the filter names — "Filter values are
    /// case-sensitive" (the modelled `values`).
    #[must_use]
    pub fn admits_filter(&self, filter_name: &str, values: &[String]) -> bool {
        self.filterable(filter_name)
            .is_some_and(|reported| values.iter().any(|value| value == reported))
    }
}

/// A deterministic rendering of which recipes one `ListContainerRecipes` request asked for, so
/// a token issued for one query is refused for another.
///
/// `maxResults` is deliberately NOT part of it, for the reason
/// [`super::image_recipe_query_fingerprint`] states.
#[must_use]
pub fn container_recipe_query_fingerprint(
    owner: Option<&str>,
    filters: Option<&[Filter]>,
) -> String {
    format!(
        "owner={};filters={};",
        super::text(Some(owner.unwrap_or(super::OWNERSHIP_SELF))),
        super::filter_list(filters)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored recipe carrying the members these cases read.
    fn record() -> ContainerRecipeRecord {
        ContainerRecipeRecord {
            arn: "arn:aws:imagebuilder:us-west-2:000000000000:container-recipe/hello/1.0.0"
                .to_string(),
            region: "us-west-2".to_string(),
            name: "hello".to_string(),
            version: "1.0.0".to_string(),
            description: None,
            container_type: "DOCKER".to_string(),
            platform: "Linux".to_string(),
            owner: "000000000000".to_string(),
            components: Vec::new(),
            instance_configuration: None,
            dockerfile_template_data: "FROM scratch".to_string(),
            kms_key_id: None,
            parent_image: "public.ecr.aws/amazonlinux/amazonlinux:2023".to_string(),
            working_directory: None,
            target_repository: crate::ops::types::TargetContainerRepository {
                service: "ECR".to_string(),
                repository_name: "team-a/my-repo".to_string(),
            },
            tags: None,
            date_created: "2026-01-01T00:00:00.000Z".to_string(),
        }
    }

    /// RULE: a filter selects on the member it names, case-sensitively, and a name the listing
    /// does not filter on selects nothing at all.
    #[test]
    fn a_filter_selects_on_the_member_it_names() {
        let record = record();
        // (case, the filter name, the values, whether the record is admitted)
        let rows: &[(&str, &str, &[&str], bool)] = &[
            ("the recipe's own name", "name", &["hello"], true),
            ("another name", "name", &["goodbye"], false),
            (
                "one of several values",
                "name",
                &["goodbye", "hello"],
                true,
            ),
            ("the container type", "containerType", &["DOCKER"], true),
            ("the platform", "platform", &["Linux"], true),
            ("the other platform", "platform", &["Windows"], false),
            (
                "the base image",
                "parentImage",
                &["public.ecr.aws/amazonlinux/amazonlinux:2023"],
                true,
            ),
            // "Filter values are case-sensitive."
            ("the name in another case", "name", &["HELLO"], false),
            ("no value at all", "name", &[], false),
            (
                "a member this listing does not filter on",
                "description",
                &["hello"],
                false,
            ),
        ];
        for (case, name, values, expected) in rows {
            let values: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
            let actual = record.admits_filter(name, &values);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} for {name:?}={values:?}, got {actual}"
            );
        }
    }

    /// RULE: a listed entry reports the SAME stored record a read reports, so the two never
    /// disagree about one recipe.
    #[test]
    fn a_listed_entry_agrees_with_the_read_of_the_same_recipe() {
        let record = record();
        let summary = record.summary();
        let view = record.view();
        // (case, what the entry reports, what the read reports)
        let rows: &[(&str, Option<String>, Option<String>)] = &[
            ("the ARN", summary.arn.clone(), view.arn.clone()),
            ("the name", summary.name.clone(), view.name.clone()),
            (
                "the container type",
                summary.container_type.clone(),
                view.container_type.clone(),
            ),
            (
                "the platform",
                summary.platform.clone(),
                view.platform.clone(),
            ),
            ("the owner", summary.owner.clone(), view.owner.clone()),
            (
                "the base image",
                summary.parent_image.clone(),
                view.parent_image.clone(),
            ),
            (
                "the creation time",
                summary.date_created.clone(),
                view.date_created.clone(),
            ),
        ];
        for (case, listed, read) in rows {
            assert_eq!(
                listed, read,
                "case {case:?}: expected the listing to report {read:?}, got {listed:?}"
            );
        }
        assert!(
            summary.instance_image.is_none(),
            "case \"a recipe with no instance configuration\": expected no instanceImage, got \
             {:?}",
            summary.instance_image
        );
    }
}
