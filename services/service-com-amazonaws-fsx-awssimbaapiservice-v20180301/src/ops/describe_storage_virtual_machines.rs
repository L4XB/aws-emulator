// SPDX-License-Identifier: CC0-1.0

//! @op DescribeStorageVirtualMachines
//! Lists storage virtual machines by file system and identifier, using scoped pagination.

use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeStorageVirtualMachinesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeStorageVirtualMachinesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.fsx#DescribeStorageVirtualMachines")]
#[derive(Debug)]
pub enum DescribeStorageVirtualMachinesErrorModeled {
    BadRequest(BadRequest),
    InternalServerError(InternalServerError),
    StorageVirtualMachineNotFound(StorageVirtualMachineNotFound),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_storage_virtual_machines::DescribeStorageVirtualMachinesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeStorageVirtualMachinesError =
    crate::scaffolded::Scaffolded<DescribeStorageVirtualMachinesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeStorageVirtualMachinesErrorModeled> for DescribeStorageVirtualMachinesError {
    fn from(modeled: DescribeStorageVirtualMachinesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeStorageVirtualMachines` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeStorageVirtualMachines<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeStorageVirtualMachines<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeStorageVirtualMachines<Eng>
{
    type Input = DescribeStorageVirtualMachinesInput;
    type Output = DescribeStorageVirtualMachinesOutput;
    type Error = DescribeStorageVirtualMachinesError;

    const NAME: &'static str = "DescribeStorageVirtualMachines";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_STORAGE_VIRTUAL_MACHINES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_STORAGE_VIRTUAL_MACHINES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{self, SvmRecord};
        use std::{collections::BTreeMap, time::Instant};
        use DescribeStorageVirtualMachinesErrorModeled as E;

        let svc = state::service_state(&*self.engine).ok_or_else(|| {
            E::InternalServerError(InternalServerError {
                message: Some("The FSx store is unavailable.".into()),
            })
        })?;
        let mut store = svc.lock();
        store.settle_due_transitions();
        let region = state::request_region(&ctx.parts().headers);
        let mut selected = input.storage_virtual_machine_ids.unwrap_or_default();
        selected.sort();
        selected.dedup();
        let filters = state::normalised_filters(
            input
                .filters
                .unwrap_or_default()
                .into_iter()
                .map(|f| (f.name, f.values)),
        );
        if filters
            .iter()
            .any(|(name, values)| name != state::ONTAP_FILTER_FILE_SYSTEM_ID || values.is_empty())
        {
            return Err(E::BadRequest(BadRequest {
                message: Some("Specify a file-system-id filter with values.".into()),
            })
            .into());
        }
        let visible: BTreeMap<String, SvmRecord> = store
            .svms
            .iter()
            .filter(|(_, r)| {
                r.arn
                    == state::fsx_arn(
                        &region,
                        state::SVM_RESOURCE_TYPE,
                        &format!("{}/{}", r.fs, r.id),
                    )
            })
            .map(|(id, r)| (id.clone(), r.clone()))
            .collect();
        let keys = state::described_keys(&visible, &selected, &filters).map_err(|id| {
            E::StorageVirtualMachineNotFound(StorageVirtualMachineNotFound {
                message: Some(state::storage_virtual_machine_not_found_message(&id)),
            })
        })?;
        // Include the region inside the fixed-length selection digest. The hex-encoded
        // pagination envelope and cursor together must fit the 255-character shape.
        let mut scope_filters = filters;
        scope_filters.push(("region".into(), vec![region]));
        let scope = state::filtered_page_scope("svm", &selected, &scope_filters);
        let after = input
            .next_token
            .as_deref()
            .map(|t| {
                state::decode_page_token(&scope, t).ok_or_else(|| {
                    E::BadRequest(BadRequest {
                        message: Some("Invalid NextToken for this selection.".into()),
                    })
                })
            })
            .transpose()?;
        let (page, next_token) = state::paginate(
            &scope,
            &keys,
            after.as_deref(),
            state::page_size(input.max_results, 50),
        );
        let now = Instant::now();
        Ok(DescribeStorageVirtualMachinesOutput {
            storage_virtual_machines: Some(page.iter().map(|id| visible[id].to_svm(now)).collect()),
            next_token,
        })
    }
}
