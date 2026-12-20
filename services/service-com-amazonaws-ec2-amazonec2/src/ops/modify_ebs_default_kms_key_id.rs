// SPDX-License-Identifier: CC0-1.0

//! @op ModifyEbsDefaultKmsKeyId
//! Regional EBS preference backed by the local KMS service.
//!
//! # Modeled contract for `ModifyEbsDefaultKmsKeyId`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")
//! ```
//!
//! Changes the default KMS key for EBS encryption by default for your account in this
//! Region. Amazon Web Services creates a unique Amazon Web Services managed KMS key in each
//! Region for use with encryption by default. If you change the default KMS key to a
//! symmetric customer managed KMS key, it is used instead of the Amazon Web Services
//! managed KMS key. Amazon EBS does not support asymmetric KMS keys. If you delete or
//! disable the customer managed KMS key that you specified for use with encryption by
//! default, your instances will fail to launch. For more information, see Amazon EBS
//! encryption in the Amazon EBS User Guide.
//!
//! ## Input
//!
//! * `DryRun` (Boolean) — Checks whether you have the required permissions for the action,
//!   without actually making the request, and provides an error response. If you have the
//!   required permissions, the error response is DryRunOperation. Otherwise, it is
//!   UnauthorizedOperation.
//! * `KmsKeyId` (KmsKeyId) **required** — The identifier of the KMS key to use for Amazon EBS
//!   encryption. If this parameter is not specified, your KMS key for Amazon EBS is used. If
//!   KmsKeyId is specified, the encrypted state must be true. You can specify the KMS key
//!   using any of the following: Key ID. For example, 1234abcd-12ab-34cd-56ef-1234567890ab.
//!   Key alias. For example, alias/ExampleAlias. Key ARN. For example,
//!   arn:aws:kms:us-east-1:012345678910:key/1234abcd-12ab-34cd-56ef-1234567890ab. Alias ARN.
//!   For example, arn:aws:kms:us-east-1:012345678910:alias/ExampleAlias. Amazon Web Services
//!   authenticates the KMS key asynchronously. Therefore, if you specify an ID, alias, or ARN
//!   that is not valid, the action can appear to complete, …
//!
//! ## Output
//!
//! * `KmsKeyId` (String) — The Amazon Resource Name (ARN) of the default KMS key for
//!   encryption by default.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ModifyEbsDefaultKmsKeyIdError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ModifyEbsDefaultKmsKeyIdError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ec2#ModifyEbsDefaultKmsKeyId")]
#[derive(Debug)]
pub enum ModifyEbsDefaultKmsKeyIdErrorModeled {}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::modify_ebs_default_kms_key_id::ModifyEbsDefaultKmsKeyIdError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ModifyEbsDefaultKmsKeyIdError =
    crate::scaffolded::Scaffolded<ModifyEbsDefaultKmsKeyIdErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ModifyEbsDefaultKmsKeyIdErrorModeled> for ModifyEbsDefaultKmsKeyIdError {
    fn from(modeled: ModifyEbsDefaultKmsKeyIdErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ModifyEbsDefaultKmsKeyId` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ModifyEbsDefaultKmsKeyId<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ModifyEbsDefaultKmsKeyId<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ModifyEbsDefaultKmsKeyId<Eng>
{
    type Input = ModifyEbsDefaultKmsKeyIdInput;
    type Output = ModifyEbsDefaultKmsKeyIdOutput;
    type Error = ModifyEbsDefaultKmsKeyIdError;

    const NAME: &'static str = "ModifyEbsDefaultKmsKeyId";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::MODIFY_EBS_DEFAULT_KMS_KEY_ID_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::MODIFY_EBS_DEFAULT_KMS_KEY_ID_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::scaffolded::Scaffolded;
        use crate::state;
        let region = state::request_region(ctx.parts());
        if input.kms_key_id.is_empty()
            || input.kms_key_id.chars().count() > state::MAX_KMS_KEY_ID_CHARS
        {
            return Err(Scaffolded::invalid_parameter_value(
                "Invalid EBS key identifier",
            ));
        }
        if input.dry_run.unwrap_or(false) {
            return Err(state::dry_run_operation());
        }
        let arn = state::ebs_default_candidate(ctx, &region, &input.kms_key_id)
            .await
            .ok_or_else(|| {
                Scaffolded::invalid_parameter_value(
                    "Expected an enabled symmetric customer key in this Region",
                )
            })?;
        let state = state::require_service_state(&*self.engine)?;
        let mut store = state.lock();
        if !store.has_ebs_key_slot(&region) {
            return Err(Scaffolded::request_limit_exceeded(
                "Too many regional EBS key defaults".to_string(),
            ));
        }
        store.set_ebs_key_override(region, Some(arn.clone()));
        Ok(ModifyEbsDefaultKmsKeyIdOutput {
            kms_key_id: Some(arn),
        })
    }
}
