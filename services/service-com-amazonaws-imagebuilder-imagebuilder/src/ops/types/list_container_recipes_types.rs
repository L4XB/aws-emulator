// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_container_recipes` operation.
//!
//! This listing's `maxResults` is held to the page size the published snapshot states for
//! `RestrictedInteger` (`@range(min: 1, max: 100)`), which is the range its own recorded
//! refusal names, so the input is declared from the snapshot rather than from this crate's
//! overlay model (see `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-imagebuilder-imagebuilder.json");

#[smithy_macros::smithy(shape = "com.amazonaws.imagebuilder#ListContainerRecipesRequest")]
#[derive(Debug, Clone, Default)]
pub struct ListContainerRecipesInput {
    pub owner: Option<String>,
    pub filters: Option<Vec<Filter>>,
    pub max_results: Option<i32>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.imagebuilder#ListContainerRecipesResponse")]
#[derive(Debug, Clone, Default)]
pub struct ListContainerRecipesOutput {
    pub request_id: Option<String>,
    pub container_recipe_summary_list: Option<Vec<ContainerRecipeSummary>>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.imagebuilder#ContainerRecipeSummary")]
#[derive(Debug, Clone, Default)]
pub struct ContainerRecipeSummary {
    pub arn: Option<String>,
    pub container_type: Option<String>,
    pub name: Option<String>,
    pub platform: Option<String>,
    pub owner: Option<String>,
    pub parent_image: Option<String>,
    pub date_created: Option<String>,
    pub instance_image: Option<String>,
    pub tags: Option<std::collections::HashMap<String, String>>,
}

