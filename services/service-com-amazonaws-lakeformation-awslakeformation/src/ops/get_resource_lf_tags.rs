// SPDX-License-Identifier: CC0-1.0

//! @op GetResourceLFTags
//! Supports direct assignments on named local Glue tables.

#[allow(unused_imports)]
use super::types::*;
use crate::state::table_tags::{self, Failure};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-lakeformation-awslakeformation.json");

#[smithy_macros::operation_error("com.amazonaws.lakeformation#GetResourceLFTags")]
#[derive(Debug)]
pub enum GetResourceLFTagsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    EntityNotFoundException(EntityNotFoundException),
    GlueEncryptionException(GlueEncryptionException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
}

pub type GetResourceLFTagsError = crate::scaffolded::Scaffolded<GetResourceLFTagsErrorModeled>;

impl From<GetResourceLFTagsErrorModeled> for GetResourceLFTagsError {
    fn from(modeled: GetResourceLFTagsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct GetResourceLFTags<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetResourceLFTags<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetResourceLFTags<Eng>
{
    type Input = GetResourceLFTagsInput;
    type Output = GetResourceLFTagsOutput;
    type Error = GetResourceLFTagsError;

    const NAME: &'static str = "GetResourceLFTags";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_RESOURCE_LF_TAGS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_RESOURCE_LF_TAGS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let tags = table_tags::get(
            &*self.engine,
            crate::state::request_region(ctx.parts()),
            input.catalog_id.as_deref(),
            &input.resource,
        )?;
        Ok(GetResourceLFTagsOutput {
            lf_tags_on_table: tags,
            lf_tag_on_database: None,
            lf_tags_on_columns: None,
        })
    }
}

impl From<Failure> for GetResourceLFTagsError {
    fn from(error: Failure) -> Self {
        use GetResourceLFTagsErrorModeled as E;
        match error {
            Failure::Invalid(message) => E::InvalidInputException(InvalidInputException {
                message: Some(message),
            })
            .into(),
            Failure::Missing(message) => E::EntityNotFoundException(EntityNotFoundException {
                message: Some(message.into()),
            })
            .into(),
            Failure::Unavailable => E::InternalServiceException(InternalServiceException {
                message: Some("Catalog state unavailable".into()),
            })
            .into(),
            Failure::Unsupported => {
                crate::scaffolded::Scaffolded::not_implemented("GetResourceLFTags")
            }
        }
    }
}
