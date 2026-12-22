// SPDX-License-Identifier: CC0-1.0

//! @op RemoveLFTagsFromResource
//! Supports direct assignments on named local Glue tables.

#[allow(unused_imports)]
use super::types::*;
use crate::state::table_tags::{self, Failure};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-lakeformation-awslakeformation.json");

#[smithy_macros::operation_error("com.amazonaws.lakeformation#RemoveLFTagsFromResource")]
#[derive(Debug)]
pub enum RemoveLFTagsFromResourceErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConcurrentModificationException(ConcurrentModificationException),
    EntityNotFoundException(EntityNotFoundException),
    GlueEncryptionException(GlueEncryptionException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
}

pub type RemoveLFTagsFromResourceError =
    crate::scaffolded::Scaffolded<RemoveLFTagsFromResourceErrorModeled>;

impl From<RemoveLFTagsFromResourceErrorModeled> for RemoveLFTagsFromResourceError {
    fn from(modeled: RemoveLFTagsFromResourceErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct RemoveLFTagsFromResource<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> RemoveLFTagsFromResource<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for RemoveLFTagsFromResource<Eng>
{
    type Input = RemoveLFTagsFromResourceInput;
    type Output = RemoveLFTagsFromResourceOutput;
    type Error = RemoveLFTagsFromResourceError;

    const NAME: &'static str = "RemoveLFTagsFromResource";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::REMOVE_LF_TAGS_FROM_RESOURCE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::REMOVE_LF_TAGS_FROM_RESOURCE_OUTPUT_SCHEMA;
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
            table_tags::Change::Remove,
        )?;
        Ok(RemoveLFTagsFromResourceOutput {
            failures: Some(failures),
        })
    }
}

impl From<Failure> for RemoveLFTagsFromResourceError {
    fn from(error: Failure) -> Self {
        use RemoveLFTagsFromResourceErrorModeled as E;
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
                crate::scaffolded::Scaffolded::not_implemented("RemoveLFTagsFromResource")
            }
        }
    }
}
