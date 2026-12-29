// SPDX-License-Identifier: CC0-1.0

//! @op ResetEbsDefaultKmsKeyId
//! Regional EBS preference backed by the local KMS service.
//!
//! # Modeled contract for `ResetEbsDefaultKmsKeyId`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")
//! ```
//!
//! Resets the default KMS key for EBS encryption for your account in this Region to the
//! Amazon Web Services managed KMS key for EBS. After resetting the default KMS key to the
//! Amazon Web Services managed KMS key, you can continue to encrypt by a customer managed
//! KMS key by specifying it when you create the volume. For more information, see Amazon
//! EBS encryption in the Amazon EBS User Guide.
//!
//! ## Input
//!
//! * `DryRun` (Boolean) — Checks whether you have the required permissions for the action,
//!   without actually making the request, and provides an error response. If you have the
//!   required permissions, the error response is DryRunOperation. Otherwise, it is
//!   UnauthorizedOperation.
//!
//! ## Output
//!
//! * `KmsKeyId` (String) — The Amazon Resource Name (ARN) of the default KMS key for EBS
//!   encryption by default.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ResetEbsDefaultKmsKeyIdError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ResetEbsDefaultKmsKeyIdError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ec2#ResetEbsDefaultKmsKeyId")]
#[derive(Debug)]
pub enum ResetEbsDefaultKmsKeyIdErrorModeled {}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::reset_ebs_default_kms_key_id::ResetEbsDefaultKmsKeyIdError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ResetEbsDefaultKmsKeyIdError =
    crate::scaffolded::Scaffolded<ResetEbsDefaultKmsKeyIdErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ResetEbsDefaultKmsKeyIdErrorModeled> for ResetEbsDefaultKmsKeyIdError {
    fn from(modeled: ResetEbsDefaultKmsKeyIdErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ResetEbsDefaultKmsKeyId` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ResetEbsDefaultKmsKeyId<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ResetEbsDefaultKmsKeyId<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ResetEbsDefaultKmsKeyId<Eng>
{
    type Input = ResetEbsDefaultKmsKeyIdInput;
    type Output = ResetEbsDefaultKmsKeyIdOutput;
    type Error = ResetEbsDefaultKmsKeyIdError;

    const NAME: &'static str = "ResetEbsDefaultKmsKeyId";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::RESET_EBS_DEFAULT_KMS_KEY_ID_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::RESET_EBS_DEFAULT_KMS_KEY_ID_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state;
        if input.dry_run.unwrap_or(false) {
            return Err(state::dry_run_operation());
        }
        let region = state::request_region(ctx.parts());
        // Obtain the managed key before clearing an existing override, outside EC2's lock.
        let arn = state::ebs_managed_key(ctx, &region).await.ok_or_else(|| {
            crate::scaffolded::Scaffolded::internal_error("The regional EBS key is unavailable")
        })?;
        let state = state::require_service_state(&*self.engine)?;
        state.lock().set_ebs_key_override(region, None);
        Ok(ResetEbsDefaultKmsKeyIdOutput {
            kms_key_id: Some(arn),
        })
    }
}
