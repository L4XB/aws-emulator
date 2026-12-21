// SPDX-License-Identifier: CC0-1.0

//! @op ListCustomDomainAssociations
//! IMPLEMENTED: page associations directly from the workgroups that own them.
//! See [the API reference](https://docs.aws.amazon.com/redshift-serverless/latest/APIReference/API_ListCustomDomainAssociations.html).
//!
//! # Modeled contract for `ListCustomDomainAssociations`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")
//! ```
//!
//! Lists custom domain associations for Amazon Redshift Serverless.
//!
//! ## Input
//!
//! * `customDomainCertificateArn` (CustomDomainCertificateArnString, len 20..2048, pattern
//!   arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*) — The custom domain
//!   name’s certificate Amazon resource name (ARN).
//! * `customDomainName` (CustomDomainName, len 1..253, pattern
//!   ^(((?!-)[A-Za-z0-9-]{0,62}[A-Za-z0-9])\.)+((?!-)[A-Za-z0-9-]{1,62}[A-Za-z0-9])$) — The
//!   custom domain name associated with the workgroup.
//! * `maxResults` (Integer) — An optional parameter that specifies the maximum number of
//!   results to return. You can use nextToken to display the next page of results.
//! * `nextToken` (PaginationToken, len 8..1024) — When nextToken is returned, there are more
//!   results available. The value of nextToken is a unique pagination token for each page.
//!   Make the call again using the returned token to retrieve the next page.
//!
//! ## Output
//!
//! * `associations` (AssociationList) — A list of Association objects.
//! * `nextToken` (PaginationToken, len 8..1024) — When nextToken is returned, there are more
//!   results available. The value of nextToken is a unique pagination token for each page.
//!   Make the call again using the returned token to retrieve the next page.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception or failure.
//! * `InvalidPaginationException` (HTTP 400) — The provided pagination token is invalid.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//! * `ValidationException` (HTTP 400) — The input failed to satisfy the constraints specified
//!   by an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListCustomDomainAssociationsError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListCustomDomainAssociationsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.redshiftserverless#ListCustomDomainAssociations")]
#[derive(Debug)]
pub enum ListCustomDomainAssociationsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    InvalidPaginationException(InvalidPaginationException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_custom_domain_associations::ListCustomDomainAssociationsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListCustomDomainAssociationsError =
    crate::scaffolded::Scaffolded<ListCustomDomainAssociationsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListCustomDomainAssociationsErrorModeled> for ListCustomDomainAssociationsError {
    fn from(modeled: ListCustomDomainAssociationsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListCustomDomainAssociations` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListCustomDomainAssociations<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListCustomDomainAssociations<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListCustomDomainAssociations<Eng>
{
    type Input = ListCustomDomainAssociationsInput;
    type Output = ListCustomDomainAssociationsOutput;
    type Error = ListCustomDomainAssociationsError;

    const NAME: &'static str = "ListCustomDomainAssociations";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_CUSTOM_DOMAIN_ASSOCIATIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_CUSTOM_DOMAIN_ASSOCIATIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::custom_domains::{validate_domain, Problem};
        use ListCustomDomainAssociationsErrorModeled as Failure;
        if let Some(domain) = input.custom_domain_name.as_deref() {
            if let Err(Problem::Invalid(message)) = validate_domain(domain) {
                return Err(Failure::ValidationException(ValidationException { message }).into());
            }
        }
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            Failure::InternalServerException(InternalServerException {
                message: "The workgroup store is unavailable.".into(),
            })
        })?;
        let mut state = state.lock();
        state.settle_due_transitions();
        let page = crate::state::page_matching(
            &state.workgroups,
            |record| {
                let w = &record.workgroup;
                w.custom_domain_name.as_deref().is_some_and(|domain| {
                    input
                        .custom_domain_name
                        .as_deref()
                        .is_none_or(|name| domain.eq_ignore_ascii_case(name))
                }) && input
                    .custom_domain_certificate_arn
                    .as_ref()
                    .is_none_or(|arn| w.custom_domain_certificate_arn.as_ref() == Some(arn))
            },
            input.next_token.as_deref(),
            input.max_results,
        )
        .map_err(|message| {
            Failure::InvalidPaginationException(InvalidPaginationException { message })
        })?;
        let associations = page
            .items
            .iter()
            .map(|record| {
                let w = &record.workgroup;
                Association {
                    workgroup_name: w.workgroup_name.clone(),
                    custom_domain_name: w.custom_domain_name.clone(),
                    custom_domain_certificate_arn: w.custom_domain_certificate_arn.clone(),
                    custom_domain_certificate_expiry_time: w.custom_domain_certificate_expiry_time,
                }
            })
            .collect();
        Ok(ListCustomDomainAssociationsOutput {
            associations: Some(associations),
            next_token: page.next_token,
        })
    }
}
