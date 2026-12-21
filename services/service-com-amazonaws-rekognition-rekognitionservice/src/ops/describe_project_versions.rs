// SPDX-License-Identifier: CC0-1.0

//! @op DescribeProjectVersions
//! List the stored versions of a live regional project. The store records
//! version identity and creation time, but no training metrics or status.
//! Bind page cursors to the parent and the normalized version-name filter.

use super::types::*;
use sha2::{Digest, Sha256};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-rekognition-rekognitionservice.json");

#[smithy_macros::operation_error("com.amazonaws.rekognition#DescribeProjectVersions")]
#[derive(Debug)]
pub enum DescribeProjectVersionsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerError(InternalServerError),
    InvalidPaginationTokenException(InvalidPaginationTokenException),
    InvalidParameterException(InvalidParameterException),
    ProvisionedThroughputExceededException(ProvisionedThroughputExceededException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

pub type DescribeProjectVersionsError =
    crate::scaffolded::Scaffolded<DescribeProjectVersionsErrorModeled>;

impl From<DescribeProjectVersionsErrorModeled> for DescribeProjectVersionsError {
    fn from(modeled: DescribeProjectVersionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeProjectVersions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeProjectVersions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeProjectVersions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeProjectVersions<Eng>
{
    type Input = DescribeProjectVersionsInput;
    type Output = DescribeProjectVersionsOutput;
    type Error = DescribeProjectVersionsError;

    const NAME: &'static str = "DescribeProjectVersions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_PROJECT_VERSIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_PROJECT_VERSIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{self, modeled_error};
        use DescribeProjectVersionsErrorModeled as Error;
        let store = state::service_state(&*self.engine)
            .ok_or_else(|| Error::InternalServerError(modeled_error::store_unavailable()))?;
        let mut store = store.lock();
        store.forget_deleted_projects(std::time::SystemTime::now());
        let region = state::request_region(ctx.parts());
        let project = store
            .project_by_arn(&input.project_arn)
            .filter(|p| p.arn.split(':').nth(3) == Some(region.as_str()))
            .ok_or_else(|| {
                Error::ResourceNotFoundException(modeled_error::project_arn_not_found(
                    &input.project_arn,
                ))
            })?;

        let mut names = input.version_names.unwrap_or_default();
        names.sort();
        names.dedup();
        let selection = format!("{}\0{}", project.arn, names.join("\0"));
        let scope = format!(
            "project-versions-{:x}",
            Sha256::digest(selection.as_bytes())
        );
        let invalid =
            || Error::InvalidPaginationTokenException(modeled_error::invalid_pagination_token());
        let first = input
            .next_token
            .as_deref()
            .map(|token| state::decode_cursor(&scope, token).ok_or_else(invalid))
            .transpose()?;
        // The API returns the newest version first, with a deterministic
        // tie-break for records captured at the same instant.
        let mut versions: Vec<_> = project
            .versions
            .values()
            .filter(|v| names.is_empty() || names.binary_search(&v.name).is_ok())
            .collect();
        versions.sort_unstable_by_key(|v| (std::cmp::Reverse(v.creation_timestamp), &v.name));
        let offset = match first {
            None => 0,
            Some(key) => versions
                .iter()
                .position(|v| v.name == key)
                .ok_or_else(invalid)?,
        };
        let limit = state::projects_page_size(input.max_results);
        let mut selected = versions.into_iter().skip(offset);
        let descriptions = selected
            .by_ref()
            .take(limit)
            .map(|version| ProjectVersionDescription {
                project_version_arn: Some(version.arn.clone()),
                creation_timestamp: Some(version.creation_timestamp.into()),
                feature: Some(project.feature.clone()),
                ..Default::default()
            })
            .collect();
        let next_token = selected
            .next()
            .map(|v| state::encode_cursor(&scope, &v.name));
        Ok(DescribeProjectVersionsOutput {
            project_version_descriptions: Some(descriptions),
            next_token,
        })
    }
}
