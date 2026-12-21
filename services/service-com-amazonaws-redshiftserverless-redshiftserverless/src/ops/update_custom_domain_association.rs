// SPDX-License-Identifier: CC0-1.0

//! @op UpdateCustomDomainAssociation
//! IMPLEMENTED: bind the workgroup to an ACM certificate verified through the local service.
//! See [the API reference](https://docs.aws.amazon.com/redshift-serverless/latest/APIReference/API_UpdateCustomDomainAssociation.html).
//!
//! # Modeled contract for `UpdateCustomDomainAssociation`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")
//! ```
//!
//! Updates an Amazon Redshift Serverless certificate associated with a custom domain.
//!
//! ## Input
//!
//! * `customDomainCertificateArn` (CustomDomainCertificateArnString, len 20..2048, pattern
//!   arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*) **required** — The
//!   custom domain name’s certificate Amazon resource name (ARN). This is optional.
//! * `customDomainName` (CustomDomainName, len 1..253, pattern
//!   ^(((?!-)[A-Za-z0-9-]{0,62}[A-Za-z0-9])\.)+((?!-)[A-Za-z0-9-]{1,62}[A-Za-z0-9])$)
//!   **required** — The custom domain name associated with the workgroup.
//! * `workgroupName` (WorkgroupName, len 3..64, pattern ^[a-z0-9-]+$) **required** — The name
//!   of the workgroup associated with the database.
//!
//! ## Output
//!
//! * `customDomainCertificateArn` (CustomDomainCertificateArnString, len 20..2048, pattern
//!   arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*) — The custom domain
//!   name’s certificate Amazon resource name (ARN).
//! * `customDomainCertificateExpiryTime` (Timestamp) — The expiration time for the
//!   certificate.
//! * `customDomainName` (CustomDomainName, len 1..253, pattern
//!   ^(((?!-)[A-Za-z0-9-]{0,62}[A-Za-z0-9])\.)+((?!-)[A-Za-z0-9-]{1,62}[A-Za-z0-9])$) — The
//!   custom domain name associated with the workgroup.
//! * `workgroupName` (WorkgroupName, len 3..64, pattern ^[a-z0-9-]+$) — The name of the
//!   workgroup associated with the database.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The submitted action has conflicts.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception or failure.
//! * `ResourceNotFoundException` (HTTP 404) — The resource could not be found.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//! * `ValidationException` (HTTP 400) — The input failed to satisfy the constraints specified
//!   by an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateCustomDomainAssociationError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateCustomDomainAssociationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.redshiftserverless#UpdateCustomDomainAssociation")]
#[derive(Debug)]
pub enum UpdateCustomDomainAssociationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_custom_domain_association::UpdateCustomDomainAssociationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateCustomDomainAssociationError =
    crate::scaffolded::Scaffolded<UpdateCustomDomainAssociationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateCustomDomainAssociationErrorModeled> for UpdateCustomDomainAssociationError {
    fn from(modeled: UpdateCustomDomainAssociationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateCustomDomainAssociation` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateCustomDomainAssociation<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateCustomDomainAssociation<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateCustomDomainAssociation<Eng>
{
    type Input = UpdateCustomDomainAssociationInput;
    type Output = UpdateCustomDomainAssociationOutput;
    type Error = UpdateCustomDomainAssociationError;

    const NAME: &'static str = "UpdateCustomDomainAssociation";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_CUSTOM_DOMAIN_ASSOCIATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_CUSTOM_DOMAIN_ASSOCIATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::custom_domains::{change, Change, Problem};
        use UpdateCustomDomainAssociationErrorModeled as Failure;
        let group = change(
            &*self.engine,
            ctx,
            &input.workgroup_name,
            &input.custom_domain_name,
            Change::Rotate(&input.custom_domain_certificate_arn),
        )
        .await
        .map_err(|error| match error {
            Problem::MissingGroup => Failure::ResourceNotFoundException(
                crate::state::workgroup_not_found_error(&input.workgroup_name),
            ),
            Problem::MissingAssociation => {
                Failure::ResourceNotFoundException(ResourceNotFoundException {
                    message: "This workgroup does not serve the specified custom domain.".into(),
                    resource_name: Some(input.custom_domain_name.clone()),
                })
            }
            Problem::Conflict => Failure::ConflictException(ConflictException {
                message: "The requested workgroup or custom domain is already associated.".into(),
            }),
            Problem::Invalid(message) => {
                Failure::ValidationException(ValidationException { message })
            }
            Problem::Unavailable => Failure::InternalServerException(InternalServerException {
                message: "The workgroup or certificate service is unavailable.".into(),
            }),
        })?;
        Ok(UpdateCustomDomainAssociationOutput {
            workgroup_name: group.workgroup_name,
            custom_domain_name: group.custom_domain_name,
            custom_domain_certificate_arn: group.custom_domain_certificate_arn,
            custom_domain_certificate_expiry_time: group.custom_domain_certificate_expiry_time,
        })
    }
}
