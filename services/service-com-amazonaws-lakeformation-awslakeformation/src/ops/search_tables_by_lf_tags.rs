// SPDX-License-Identifier: CC0-1.0

//! @op SearchTablesByLFTags
//! Supports direct assignments on named local Glue tables.

#[allow(unused_imports)]
use super::types::*;
use crate::state::table_tags::{self, Failure};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-lakeformation-awslakeformation.json");

#[smithy_macros::operation_error("com.amazonaws.lakeformation#SearchTablesByLFTags")]
#[derive(Debug)]
pub enum SearchTablesByLFTagsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    EntityNotFoundException(EntityNotFoundException),
    GlueEncryptionException(GlueEncryptionException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
}

pub type SearchTablesByLFTagsError =
    crate::scaffolded::Scaffolded<SearchTablesByLFTagsErrorModeled>;

impl From<SearchTablesByLFTagsErrorModeled> for SearchTablesByLFTagsError {
    fn from(modeled: SearchTablesByLFTagsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct SearchTablesByLFTags<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> SearchTablesByLFTags<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for SearchTablesByLFTags<Eng>
{
    type Input = SearchTablesByLFTagsInput;
    type Output = SearchTablesByLFTagsOutput;
    type Error = SearchTablesByLFTagsError;

    const NAME: &'static str = "SearchTablesByLFTags";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::SEARCH_TABLES_BY_LF_TAGS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::SEARCH_TABLES_BY_LF_TAGS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let page = table_tags::search(
            &*self.engine,
            crate::state::request_region(ctx.parts()),
            input.catalog_id.as_deref(),
            input.expression,
            input.max_results,
            input.next_token,
        )?;
        Ok(SearchTablesByLFTagsOutput {
            next_token: page.next,
            table_list: Some(page.tables),
        })
    }
}

impl From<Failure> for SearchTablesByLFTagsError {
    fn from(error: Failure) -> Self {
        use SearchTablesByLFTagsErrorModeled as E;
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
                crate::scaffolded::Scaffolded::not_implemented("SearchTablesByLFTags")
            }
        }
    }
}
