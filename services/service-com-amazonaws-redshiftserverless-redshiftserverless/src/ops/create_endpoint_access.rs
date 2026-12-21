// SPDX-License-Identifier: CC0-1.0

//! @op CreateEndpointAccess
//! Same-account client endpoints backed by Amazon EC2 interface endpoints.
//!
//! # Modeled contract for `CreateEndpointAccess`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")
//! ```
//!
//! Creates an Amazon Redshift Serverless managed VPC endpoint.
//!
//! ## Input
//!
//! * `endpointName` (String) **required** — The name of the VPC endpoint. An endpoint name
//!   must contain 1-30 characters. Valid characters are A-Z, a-z, 0-9, and hyphen(-). The
//!   first character must be a letter. The name can't contain two consecutive hyphens or end
//!   with a hyphen.
//! * `ownerAccount` (OwnerAccount, len 1..12, pattern (\d{12})) — The owner Amazon Web
//!   Services account for the Amazon Redshift Serverless workgroup.
//! * `subnetIds` (SubnetIdList) **required** — The unique identifers of subnets from which
//!   Amazon Redshift Serverless chooses one to deploy a VPC endpoint.
//! * `vpcSecurityGroupIds` (VpcSecurityGroupIdList) — The unique identifiers of the security
//!   group that defines the ports, protocols, and sources for inbound traffic that you are
//!   authorizing into your endpoint.
//! * `workgroupName` (String) **required** — The name of the workgroup to associate with the
//!   VPC endpoint.
//!
//! ## Output
//!
//! * `endpoint` (EndpointAccess) — The created VPC endpoint.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The submitted action has conflicts.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception or failure.
//! * `ResourceNotFoundException` (HTTP 404) — The resource could not be found.
//! * `ServiceQuotaExceededException` (HTTP 402) — The service limit was exceeded.
//! * `ValidationException` (HTTP 400) — The input failed to satisfy the constraints specified
//!   by an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateEndpointAccessError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateEndpointAccessError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.redshiftserverless#CreateEndpointAccess")]
#[derive(Debug)]
pub enum CreateEndpointAccessErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_endpoint_access::CreateEndpointAccessError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateEndpointAccessError =
    crate::scaffolded::Scaffolded<CreateEndpointAccessErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateEndpointAccessErrorModeled> for CreateEndpointAccessError {
    fn from(modeled: CreateEndpointAccessErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateEndpointAccess` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateEndpointAccess<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateEndpointAccess<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateEndpointAccess<Eng>
{
    type Input = CreateEndpointAccessInput;
    type Output = CreateEndpointAccessOutput;
    type Error = CreateEndpointAccessError;

    const NAME: &'static str = "CreateEndpointAccess";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_ENDPOINT_ACCESS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_ENDPOINT_ACCESS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use CreateEndpointAccessErrorModeled as Error;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            Error::InternalServerException(InternalServerException {
                message: "The redshift-serverless store is unreachable.".into(),
            })
        })?;
        let region = crate::state::request_region(ctx);
        let writer = state.lock().endpoint_writer.clone();
        let _guard = writer.lock().await;
        let name = &input.endpoint_name;
        if name.len() > 30
            || !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || name.ends_with('-')
            || name.contains("--")
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err(crate::scaffolded::Scaffolded::validation(
                "Invalid endpoint name",
            ));
        }
        let wg = {
            let mut store = state.lock();
            store.settle_due_transitions();
            let wg = store
                .workgroups
                .get(&input.workgroup_name)
                .filter(|_| {
                    input
                        .owner_account
                        .as_deref()
                        .is_none_or(|a| a == ::engine::emulator_account_id())
                })
                .ok_or_else(|| {
                    Error::ResourceNotFoundException(crate::state::workgroup_not_found_error(
                        &input.workgroup_name,
                    ))
                })?;
            if store.endpoints.contains_key(name) {
                return Err(Error::ConflictException(ConflictException {
                    message: format!("Endpoint {name} already exists."),
                })
                .into());
            }
            // Bound the in-memory collection independently from the workgroup quota.
            if store.endpoints.len() >= 1024 {
                return Err(
                    Error::ServiceQuotaExceededException(ServiceQuotaExceededException {
                        message: "Client endpoint storage limit exceeded.".into(),
                    })
                    .into(),
                );
            }
            wg.workgroup.clone()
        };
        let (vpc, groups) = crate::state::managed_vpc_endpoint::provision_access(
            ctx,
            &region,
            &input.subnet_ids,
            input.vpc_security_group_ids.as_deref().unwrap_or_default(),
            crate::state::held_vpc_endpoint_id(&wg),
        )
        .await
        .ok_or_else(|| {
            Error::ValidationException(ValidationException {
                message:
                    "Could not place this endpoint in the requested subnets and security groups."
                        .into(),
            })
        })?;
        let id = crate::state::new_resource_id();
        let endpoint = EndpointAccess {
            endpoint_name: Some(name.clone()),
            endpoint_status: Some("available".into()),
            workgroup_name: Some(input.workgroup_name),
            endpoint_create_time: Some(crate::state::now_timestamp()),
            port: wg.endpoint.and_then(|e| e.port),
            // Preserve a distinct service address. No DNS or TCP forwarding is implied.
            address: Some(format!(
                "{name}.{}.{region}.redshift-serverless.amazonaws.com",
                ::engine::emulator_account_id()
            )),
            subnet_ids: Some(input.subnet_ids),
            vpc_security_groups: Some(crate::state::endpoint_memberships(&groups)),
            vpc_endpoint: Some(vpc),
            endpoint_arn: Some(::engine::emulator_arn(
                "redshift-serverless",
                &region,
                &format!("managedvpcendpoint/{id}"),
            )),
        };
        state
            .lock()
            .endpoints
            .insert(name.clone(), endpoint.clone());
        Ok(CreateEndpointAccessOutput {
            endpoint: Some(endpoint),
        })
    }
}
