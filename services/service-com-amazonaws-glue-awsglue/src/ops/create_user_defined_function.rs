// SPDX-License-Identifier: CC0-1.0

//! @op CreateUserDefinedFunction
//! Create a persistent Hive function in its owning database.
//!
//! # Modeled contract for `CreateUserDefinedFunction`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")
//! ```
//!
//! Creates a new function definition in the Data Catalog.
//!
//! ## Input
//!
//! * `CatalogId` (CatalogIdString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) — The ID of the Data Catalog
//!   in which to create the function. If none is provided, the Amazon Web Services account ID
//!   is used by default.
//! * `DatabaseName` (NameString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) **required** — The name of
//!   the catalog database in which to create the function.
//! * `FunctionInput` (UserDefinedFunctionInput) **required** — A FunctionInput object that
//!   defines the function to create in the Data Catalog.
//!
//! ## Errors
//!
//! * `AlreadyExistsException` (HTTP 400) — A resource to be created or added already exists.
//! * `EntityNotFoundException` (HTTP 400) — A specified entity does not exist
//! * `GlueEncryptionException` (HTTP 400) — An encryption operation failed.
//! * `InternalServiceException` (HTTP 500) — An internal service error occurred.
//! * `InvalidInputException` (HTTP 400) — The input provided was not valid.
//! * `OperationTimeoutException` (HTTP 400) — The operation timed out.
//! * `ResourceNumberLimitExceededException` (HTTP 400) — A resource numerical limit was
//!   exceeded.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateUserDefinedFunctionError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-glue-awsglue.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateUserDefinedFunctionError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.glue#CreateUserDefinedFunction", extra_errors = ["AccessDeniedException"])]
#[derive(Debug)]
pub enum CreateUserDefinedFunctionErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AlreadyExistsException(AlreadyExistsException),
    EntityNotFoundException(EntityNotFoundException),
    GlueEncryptionException(GlueEncryptionException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
    ResourceNumberLimitExceededException(ResourceNumberLimitExceededException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_user_defined_function::CreateUserDefinedFunctionError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateUserDefinedFunctionError =
    crate::scaffolded::Scaffolded<CreateUserDefinedFunctionErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateUserDefinedFunctionErrorModeled> for CreateUserDefinedFunctionError {
    fn from(modeled: CreateUserDefinedFunctionErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

crate::state::functions::function_errors!(
    CreateUserDefinedFunctionError,
    CreateUserDefinedFunctionErrorModeled
);

/// The `CreateUserDefinedFunction` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateUserDefinedFunction<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateUserDefinedFunction<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateUserDefinedFunction<Eng>
{
    type Input = CreateUserDefinedFunctionInput;
    type Output = CreateUserDefinedFunctionOutput;
    type Error = CreateUserDefinedFunctionError;

    const NAME: &'static str = "CreateUserDefinedFunction";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_USER_DEFINED_FUNCTION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_USER_DEFINED_FUNCTION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{self, functions as udf};
        let db = &input.database_name;
        let name = state::fold_name(
            input
                .function_input
                .function_name
                .as_deref()
                .unwrap_or_default(),
        );
        let scope = udf::Scope::open(
            &*self.engine,
            ctx,
            Self::NAME,
            input.catalog_id.as_ref(),
            Some(db),
            Some(&name),
        )
        .await?;
        let mut definition = udf::definition(input.function_input, None, db, &scope.catalog)?;
        let encryption = scope.seal(ctx).await.map_err(|message| {
            CreateUserDefinedFunctionErrorModeled::GlueEncryptionException(
                GlueEncryptionException {
                    message: Some(message),
                },
            )
        })?;
        let mut store = scope.state.lock();
        let full = udf::full(&store);
        let entry = store
            .database_mut(&scope.region, &scope.catalog, db)
            .ok_or_else(|| udf::missing_database(db))?;
        if entry.functions.contains_key(&name) {
            return Err(
                CreateUserDefinedFunctionErrorModeled::AlreadyExistsException(
                    AlreadyExistsException {
                        message: Some(format!("Function {name} already exists.")),
                    },
                )
                .into(),
            );
        }
        if full {
            return Err(
                CreateUserDefinedFunctionErrorModeled::ResourceNumberLimitExceededException(
                    ResourceNumberLimitExceededException {
                        message: Some("The local function limit has been reached".into()),
                    },
                )
                .into(),
            );
        }
        definition.create_time = Some(state::to_date_time(std::time::SystemTime::now()));
        entry.functions.insert(
            name,
            udf::Entry {
                definition,
                encryption,
            },
        );
        Ok(CreateUserDefinedFunctionOutput {})
    }
}
