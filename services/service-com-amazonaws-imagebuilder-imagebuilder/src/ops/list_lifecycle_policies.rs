// SPDX-License-Identifier: CC0-1.0

//! @op ListLifecyclePolicies
//! Combine name, resource type and status filters over a stable regional ARN ordering.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListLifecyclePoliciesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-imagebuilder-imagebuilder.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListLifecyclePoliciesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.imagebuilder#ListLifecyclePolicies")]
#[derive(Debug)]
pub enum ListLifecyclePoliciesErrorModeled {
    CallRateLimitExceededException(CallRateLimitExceededException),
    ClientException(ClientException),
    ForbiddenException(ForbiddenException),
    InvalidPaginationTokenException(InvalidPaginationTokenException),
    InvalidRequestException(InvalidRequestException),
    ServiceException(ServiceException),
    ServiceUnavailableException(ServiceUnavailableException),
}

/// Modeled responses for this operation.
pub type ListLifecyclePoliciesError =
    crate::scaffolded::Scaffolded<ListLifecyclePoliciesErrorModeled>;

impl From<ListLifecyclePoliciesErrorModeled> for ListLifecyclePoliciesError {
    fn from(modeled: ListLifecyclePoliciesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListLifecyclePolicies` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListLifecyclePolicies<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListLifecyclePolicies<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListLifecyclePolicies<Eng>
{
    type Input = ListLifecyclePoliciesInput;
    type Output = ListLifecyclePoliciesOutput;
    type Error = ListLifecyclePoliciesError;

    const NAME: &'static str = "ListLifecyclePolicies";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_LIFECYCLE_POLICIES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_LIFECYCLE_POLICIES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state as s;
        use ListLifecyclePoliciesErrorModeled as E;
        let state = s::service_state(&*self.engine).ok_or_else(|| {
            E::ServiceException(ServiceException {
                message: Some(s::store_unavailable_message()),
            })
        })?;
        let region = s::request_region(ctx.parts());
        let filters = input.filters.as_deref().unwrap_or_default();
        for f in filters {
            if !matches!(f.name.as_deref(), Some("name" | "resourceType" | "status"))
                || f.values.as_ref().is_none_or(Vec::is_empty)
            {
                return Err(E::InvalidRequestException(InvalidRequestException {
                    message: Some("Supply a supported lifecycle policy filter with values.".into()),
                })
                .into());
            }
        }
        let mut cursor = s::PageCursor {
            operation: Self::NAME.to_owned(),
            region: region.clone(),
            query: s::distribution_configuration_query_fingerprint(input.filters.as_deref()),
            after: String::new(),
        };
        let store = state.lock();
        if let Some(token) = input.next_token {
            cursor.after = s::decode_page_token(&store.page_token_key, &token, &cursor)
                .ok_or_else(|| {
                    E::InvalidPaginationTokenException(InvalidPaginationTokenException {
                        message: Some(s::invalid_pagination_token_message()),
                    })
                })?;
        }
        let limit = input.max_results.unwrap_or(25).clamp(1, 100) as usize;
        let mut records = store.lifecycle_policies.values().filter(|r| {
            r.region == region && r.arn > cursor.after && filters.iter().all(|f| r.matches(f))
        });
        let mut page = Vec::new();
        let mut last = String::new();
        for record in records.by_ref().take(limit) {
            last.clone_from(&record.arn);
            page.push(record.summary());
        }
        let next_token = if records.next().is_some() {
            cursor.after = last;
            Some(s::encode_page_token(&store.page_token_key, &cursor))
        } else {
            None
        };
        Ok(ListLifecyclePoliciesOutput {
            lifecycle_policy_summary_list: Some(page),
            next_token,
        })
    }
}
