// SPDX-License-Identifier: CC0-1.0

//! @op GetRestoreTestingInferredMetadata
//! For S3, derive isolated restore-test settings from a complete, visible point.
//! Other protected resource types still report unsupported inference.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/restore-testing-inferred-metadata.html
//!
//! # Modeled contract for `GetRestoreTestingInferredMetadata`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json")
//! ```
//!
//! This request returns the minimal required set of metadata needed to start a restore job
//! with secure default settings. BackupVaultName and RecoveryPointArn are required
//! parameters. BackupVaultAccountId is an optional parameter.
//!
//! ## Input
//!
//! * `BackupVaultAccountId` (String) — The account ID of the specified backup vault.
//! * `BackupVaultName` (String) **required** — The name of a logical container where backups
//!   are stored. Backup vaults are identified by names that are unique to the account used to
//!   create them and the Amazon Web ServicesRegion where they are created. They consist of
//!   letters, numbers, and hyphens.
//! * `RecoveryPointArn` (String) **required** — An Amazon Resource Name (ARN) that uniquely
//!   identifies a recovery point; for example,
//!   arn:aws:backup:us-east-1:123456789012:recovery-point:1EB3B5E7-9EB0-435A-A80B-108B488B0D45.
//!
//! ## Output
//!
//! * `InferredMetadata` (stringMap) **required** — This is a string map of the metadata
//!   inferred from the request.
//!
//! ## Errors
//!
//! * `InvalidParameterValueException` (HTTP 400) — Indicates that something is wrong with a
//!   parameter's value. For example, the value is out of range.
//! * `MissingParameterValueException` (HTTP 400) — Indicates that a required parameter is
//!   missing.
//! * `ResourceNotFoundException` (HTTP 400) — A resource that is required for the action
//!   doesn't exist.
//! * `ServiceUnavailableException` (HTTP 500) — The request failed due to a temporary failure
//!   of the server.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetRestoreTestingInferredMetadataError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetRestoreTestingInferredMetadataError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.backup#GetRestoreTestingInferredMetadata")]
#[derive(Debug)]
pub enum GetRestoreTestingInferredMetadataErrorModeled {
    InvalidParameterValueException(InvalidParameterValueException),
    MissingParameterValueException(MissingParameterValueException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceUnavailableException(ServiceUnavailableException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_restore_testing_inferred_metadata::GetRestoreTestingInferredMetadataError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetRestoreTestingInferredMetadataError =
    crate::scaffolded::Scaffolded<GetRestoreTestingInferredMetadataErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetRestoreTestingInferredMetadataErrorModeled>
    for GetRestoreTestingInferredMetadataError
{
    fn from(modeled: GetRestoreTestingInferredMetadataErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetRestoreTestingInferredMetadata` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetRestoreTestingInferredMetadata<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetRestoreTestingInferredMetadata<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetRestoreTestingInferredMetadata<Eng>
{
    type Input = GetRestoreTestingInferredMetadataInput;
    type Output = GetRestoreTestingInferredMetadataOutput;
    type Error = GetRestoreTestingInferredMetadataError;

    const NAME: &'static str = "GetRestoreTestingInferredMetadata";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_RESTORE_TESTING_INFERRED_METADATA_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_RESTORE_TESTING_INFERRED_METADATA_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use GetRestoreTestingInferredMetadataErrorModeled as Error;
        let region = crate::state::request_region(ctx);
        let account = input.backup_vault_account_id.as_deref();
        if let Some(refusal) =
            crate::state::rejected_arn("RecoveryPointArn", &input.recovery_point_arn)
        {
            return Err(Error::InvalidParameterValueException(refusal).into());
        }
        crate::state::ComAmazonawsBackupCryocontrollerusermanagerState::authorized_vault_account(
            account,
        )?;
        crate::state::authorized_recovery_point(
            &*self.engine,
            ctx,
            Self::NAME,
            &input.recovery_point_arn,
        )?;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            Error::ServiceUnavailableException(ServiceUnavailableException {
                message: Some("the backup vault store is unavailable".to_string()),
                ..Default::default()
            })
        })?;
        let mut store = state.lock();
        store.visible_vault(&region, &input.backup_vault_name, account)?;
        let now = ::std::time::SystemTime::now();
        store.settle_recovery_points_in(&region, &input.backup_vault_name, now);
        let point = store
            .stored_recovery_point(&region, &input.backup_vault_name, &input.recovery_point_arn)
            .map_err(Error::ResourceNotFoundException)?;
        if point.resource_type.as_deref() != Some("S3") {
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "GetRestoreTestingInferredMetadata",
            ));
        }
        if point.status != crate::state::RECOVERY_POINT_STATUS_COMPLETED
            || point.captured_contents.s3.is_none()
        {
            return Err(
                Error::InvalidParameterValueException(InvalidParameterValueException {
                    message: Some("The recovery point has no complete S3 snapshot".to_owned()),
                    ..Default::default()
                })
                .into(),
            );
        }
        let acls = store
            .backup_jobs
            .get(&point.created_by_job_id)
            .and_then(|job| job.backup_options.get("BackupACLs"))
            .is_none_or(|value| {
                !matches!(value.to_ascii_lowercase().as_str(), "disabled" | "false")
            });
        let target = format!("awsbackup-restore-test-{}", uuid::Uuid::new_v4().simple());
        Ok(GetRestoreTestingInferredMetadataOutput {
            inferred_metadata: [
                ("destinationBucketName".to_owned(), target),
                ("newBucket".to_owned(), "true".to_owned()),
                ("encrypted".to_owned(), "true".to_owned()),
                ("encryptionType".to_owned(), "SSE-S3".to_owned()),
                ("restoreACLs".to_owned(), acls.to_string()),
            ]
            .into_iter()
            .collect(),
        })
    }
}
