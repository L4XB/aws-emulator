// SPDX-License-Identifier: CC0-1.0

//! @op AddLFTagsToResource
//! Supports direct assignments on named local Glue tables.

#[allow(unused_imports)]
use super::types::*;
use crate::state::table_tags::{self, Failure};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-lakeformation-awslakeformation.json");

#[smithy_macros::operation_error("com.amazonaws.lakeformation#AddLFTagsToResource")]
#[derive(Debug)]
pub enum AddLFTagsToResourceErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConcurrentModificationException(ConcurrentModificationException),
    EntityNotFoundException(EntityNotFoundException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
}

pub type AddLFTagsToResourceError = crate::scaffolded::Scaffolded<AddLFTagsToResourceErrorModeled>;

impl From<AddLFTagsToResourceErrorModeled> for AddLFTagsToResourceError {
    fn from(modeled: AddLFTagsToResourceErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct AddLFTagsToResource<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> AddLFTagsToResource<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for AddLFTagsToResource<Eng>
{
    type Input = AddLFTagsToResourceInput;
    type Output = AddLFTagsToResourceOutput;
    type Error = AddLFTagsToResourceError;

    const NAME: &'static str = "AddLFTagsToResource";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::ADD_LF_TAGS_TO_RESOURCE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::ADD_LF_TAGS_TO_RESOURCE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let failures = table_tags::change(
            &*self.engine,
            crate::state::request_region(ctx.parts()),
            input.catalog_id.as_deref(),
            &input.resource,
            input.lf_tags,
            table_tags::Change::Add,
        )?;
        Ok(AddLFTagsToResourceOutput {
            failures: Some(failures),
        })
    }
}

impl From<Failure> for AddLFTagsToResourceError {
    fn from(error: Failure) -> Self {
        use AddLFTagsToResourceErrorModeled as E;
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
                crate::scaffolded::Scaffolded::not_implemented("AddLFTagsToResource")
            }
        }
    }
}
