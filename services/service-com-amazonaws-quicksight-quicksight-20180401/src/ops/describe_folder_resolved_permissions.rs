// SPDX-License-Identifier: CC0-1.0

//! @op DescribeFolderResolvedPermissions
//! Resolve direct and inherited folder grants before paginating by principal.
//!
//! ## Input
//!
//! * `AwsAccountId` (AwsAccountId, len 12..12, pattern ^[0-9]{12}$) **required** — The ID for
//!   the Amazon Web Services account that contains the folder.
//! * `FolderId` (RestrictiveResourceId, len 1..2048, pattern ^[\w\-]+$) **required** — The ID
//!   of the folder.
//! * `MaxResults` (MaxResults, range 1..100) — The maximum number of results to be returned
//!   per request.
//! * `Namespace` (Namespace, len 0..64, pattern ^[a-zA-Z0-9._-]*$) — The namespace of the
//!   folder whose permissions you want described.
//! * `NextToken` (String) — A pagination token for the next set of results.
//!
//! ## Output
//!
//! * `Arn` (Arn) — The Amazon Resource Name (ARN) of the folder.
//! * `FolderId` (RestrictiveResourceId, len 1..2048, pattern ^[\w\-]+$) — The ID of the
//!   folder.
//! * `NextToken` (String) — A pagination token for the next set of results, or null if there
//!   are no more results.
//! * `Permissions` (ResourcePermissionList, len 1..64) — Information about the permissions
//!   for the folder.
//! * `RequestId` (String) — The Amazon Web Services request ID for this operation.
//! * `Status` (StatusCode, default 0) **required** — The HTTP status of the request.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 401) — You don't have access to this item. The provided
//!   credentials couldn't be validated. You might not be authorized to carry out the request.
//!   Make sure that your account is authorized to use the Amazon Quick Sight service, that
//!   your policies have the correct permissions, and that you are using the correct
//!   credentials.
//! * `InternalFailureException` (HTTP 500) — An internal failure occurred.
//! * `InvalidNextTokenException` (HTTP 400) — The NextToken value isn't valid.
//! * `InvalidParameterValueException` (HTTP 400) — One or more parameters has a value that
//!   isn't valid.
//! * `ResourceNotFoundException` (HTTP 404) — One or more resources can't be found.
//! * `ThrottlingException` (HTTP 429) — Access is throttled.
//! * `UnsupportedUserEditionException` (HTTP 403) — This error indicates that you are calling
//!   an operation on an Amazon Quick Suite subscription where the edition doesn't include
//!   support for that operation. Amazon Quick Suite currently has Standard Edition and
//!   Enterprise Edition. Not every operation and capability is available in every edition.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeFolderResolvedPermissionsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-quicksight-quicksight-20180401.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeFolderResolvedPermissionsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.quicksight#DescribeFolderResolvedPermissions")]
#[derive(Debug)]
pub enum DescribeFolderResolvedPermissionsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalFailureException(InternalFailureException),
    InvalidNextTokenException(InvalidNextTokenException),
    InvalidParameterValueException(InvalidParameterValueException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    UnsupportedUserEditionException(UnsupportedUserEditionException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_folder_resolved_permissions::DescribeFolderResolvedPermissionsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeFolderResolvedPermissionsError =
    crate::scaffolded::Scaffolded<DescribeFolderResolvedPermissionsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeFolderResolvedPermissionsErrorModeled>
    for DescribeFolderResolvedPermissionsError
{
    fn from(modeled: DescribeFolderResolvedPermissionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeFolderResolvedPermissions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeFolderResolvedPermissions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeFolderResolvedPermissions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeFolderResolvedPermissions<Eng>
{
    type Input = DescribeFolderResolvedPermissionsInput;
    type Output = DescribeFolderResolvedPermissionsOutput;
    type Error = DescribeFolderResolvedPermissionsError;

    const NAME: &'static str = "DescribeFolderResolvedPermissions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_FOLDER_RESOLVED_PERMISSIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_FOLDER_RESOLVED_PERMISSIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::GrantReadError;

        let request_id = crate::state::next_request_id();
        let unavailable = || {
            DescribeFolderResolvedPermissionsErrorModeled::InternalFailureException(
                InternalFailureException {
                    message: Some("The QuickSight folder tree is unavailable.".to_string()),
                    request_id: Some(request_id.clone()),
                },
            )
        };
        let state = crate::state::service_state(&*self.engine).ok_or_else(unavailable)?;
        let page = state
            .lock()
            .folder_grants(
                &input.aws_account_id,
                &input.folder_id,
                true,
                input.namespace.as_deref(),
                input.next_token.as_deref(),
                input.max_results,
            )
            .map_err(|error| match error {
                GrantReadError::Missing => {
                    DescribeFolderResolvedPermissionsErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: Some(crate::state::folder_not_found_message(
                                &crate::state::request_region(ctx.parts()),
                                &input.aws_account_id,
                                &input.folder_id,
                            )),
                            resource_type: None,
                            request_id: Some(request_id.clone()),
                        },
                    )
                }
                GrantReadError::BrokenPath => unavailable(),
                GrantReadError::InvalidToken => {
                    DescribeFolderResolvedPermissionsErrorModeled::InvalidNextTokenException(
                        InvalidNextTokenException {
                            message: Some("The NextToken value isn't valid.".to_string()),
                            request_id: Some(request_id.clone()),
                        },
                    )
                }
            })?;
        Ok(DescribeFolderResolvedPermissionsOutput {
            status: 200,
            folder_id: Some(input.folder_id),
            arn: Some(page.arn),
            permissions: Some(page.permissions),
            next_token: page.next_token,
            request_id: Some(request_id),
        })
    }
}
