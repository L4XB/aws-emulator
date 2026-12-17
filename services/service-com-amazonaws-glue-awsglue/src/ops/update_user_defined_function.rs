// SPDX-License-Identifier: CC0-1.0

//! @op UpdateUserDefinedFunction
//! Replace a Hive definition without changing its creation timestamp.
//!
//! # Modeled contract for `UpdateUserDefinedFunction`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")
//! ```
//!
//! Updates an existing function definition in the Data Catalog.
//!
//! ## Input
//!
//! * `CatalogId` (CatalogIdString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) — The ID of the Data Catalog
//!   where the function to be updated is located. If none is provided, the Amazon Web
//!   Services account ID is used by default.
//! * `DatabaseName` (NameString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) **required** — The name of
//!   the catalog database where the function to be updated is located.
//! * `FunctionInput` (UserDefinedFunctionInput) **required** — A FunctionInput object that
//!   redefines the function in the Data Catalog.
//! * `FunctionName` (NameString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) **required** — The name of
//!   the function.
//!
//! ## Errors
//!
//! * `EntityNotFoundException` (HTTP 400) — A specified entity does not exist
//! * `GlueEncryptionException` (HTTP 400) — An encryption operation failed.
//! * `InternalServiceException` (HTTP 500) — An internal service error occurred.
//! * `InvalidInputException` (HTTP 400) — The input provided was not valid.
//! * `OperationTimeoutException` (HTTP 400) — The operation timed out.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateUserDefinedFunctionError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-glue-awsglue.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateUserDefinedFunctionError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.glue#UpdateUserDefinedFunction", extra_errors = ["AccessDeniedException"])]
#[derive(Debug)]
pub enum UpdateUserDefinedFunctionErrorModeled {
    AccessDeniedException(AccessDeniedException),
    EntityNotFoundException(EntityNotFoundException),
    GlueEncryptionException(GlueEncryptionException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_user_defined_function::UpdateUserDefinedFunctionError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateUserDefinedFunctionError =
    crate::scaffolded::Scaffolded<UpdateUserDefinedFunctionErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateUserDefinedFunctionErrorModeled> for UpdateUserDefinedFunctionError {
    fn from(modeled: UpdateUserDefinedFunctionErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

crate::state::functions::function_errors!(
    UpdateUserDefinedFunctionError,
    UpdateUserDefinedFunctionErrorModeled
);

/// The `UpdateUserDefinedFunction` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateUserDefinedFunction<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateUserDefinedFunction<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateUserDefinedFunction<Eng>
{
    type Input = UpdateUserDefinedFunctionInput;
    type Output = UpdateUserDefinedFunctionOutput;
    type Error = UpdateUserDefinedFunctionError;

    const NAME: &'static str = "UpdateUserDefinedFunction";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_USER_DEFINED_FUNCTION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_USER_DEFINED_FUNCTION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{self, functions as udf};
        let db = &input.database_name;
        let name = state::fold_name(&input.function_name);
        let scope = udf::Scope::open(
            &*self.engine,
            ctx,
            Self::NAME,
            input.catalog_id.as_ref(),
            Some(db),
            Some(&name),
        )
        .await?;
        let mut definition =
            udf::definition(input.function_input, Some(&name), db, &scope.catalog)?;
        let encryption = scope.seal(ctx).await.map_err(|message| {
            UpdateUserDefinedFunctionErrorModeled::GlueEncryptionException(
                GlueEncryptionException {
                    message: Some(message),
                },
            )
        })?;
        let mut store = scope.state.lock();
        let entry = store
            .database_mut(&scope.region, &scope.catalog, db)
            .ok_or_else(|| udf::missing_database(db))?;
        let old = entry
            .functions
            .get_mut(&name)
            .ok_or_else(|| udf::missing_function(&name))?;
        definition.create_time = old.definition.create_time;
        *old = udf::Entry {
            definition,
            encryption,
        };
        Ok(UpdateUserDefinedFunctionOutput {})
    }
}
