// SPDX-License-Identifier: CC0-1.0

//! @op CreateStorageVirtualMachine
//! Creates an ONTAP SVM and its root volume together. Directory joins and logins are out of scope.

use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateStorageVirtualMachineError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateStorageVirtualMachineError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.fsx#CreateStorageVirtualMachine")]
#[derive(Debug)]
pub enum CreateStorageVirtualMachineErrorModeled {
    ActiveDirectoryError(ActiveDirectoryError),
    BadRequest(BadRequest),
    FileSystemNotFound(FileSystemNotFound),
    IncompatibleParameterError(IncompatibleParameterError),
    InternalServerError(InternalServerError),
    ServiceLimitExceeded(ServiceLimitExceeded),
    UnsupportedOperation(UnsupportedOperation),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_storage_virtual_machine::CreateStorageVirtualMachineError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateStorageVirtualMachineError =
    crate::scaffolded::Scaffolded<CreateStorageVirtualMachineErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateStorageVirtualMachineErrorModeled> for CreateStorageVirtualMachineError {
    fn from(modeled: CreateStorageVirtualMachineErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateStorageVirtualMachine` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateStorageVirtualMachine<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateStorageVirtualMachine<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateStorageVirtualMachine<Eng>
{
    type Input = CreateStorageVirtualMachineInput;
    type Output = CreateStorageVirtualMachineOutput;
    type Error = CreateStorageVirtualMachineError;

    const NAME: &'static str = "CreateStorageVirtualMachine";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_STORAGE_VIRTUAL_MACHINE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_STORAGE_VIRTUAL_MACHINE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{self, CreatedByToken, PendingTransition, SvmRecord, TransitionTarget};
        use std::{
            collections::BTreeMap,
            time::{Instant, SystemTime},
        };
        use CreateStorageVirtualMachineErrorModeled as E;

        let bad = |msg: &str| {
            E::BadRequest(BadRequest {
                message: Some(msg.into()),
            })
        };
        if input.active_directory_configuration.is_some() || input.svm_admin_password.is_some() {
            // The local service does not provision an AD join or an SVM login.
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "CreateStorageVirtualMachine",
            ));
        }
        let region = state::request_region(&ctx.parts().headers);
        let tags: BTreeMap<_, _> = input
            .tags
            .iter()
            .flatten()
            .map(|t| (t.key.clone(), t.value.clone()))
            .collect();
        if tags.len() != input.tags.as_ref().map_or(0, Vec::len) {
            return Err(bad("Storage virtual machine tag keys must be unique.").into());
        }
        let fields = format!(
            "{:?}",
            (
                &region,
                &input.file_system_id,
                &input.name,
                &input.root_volume_security_style,
                &tags
            )
        );
        let fingerprint = ::hex::encode(<::sha2::Sha256 as ::sha2::Digest>::digest(
            fields.as_bytes(),
        ));
        let service = state::service_state(&*self.engine).ok_or_else(|| {
            E::InternalServerError(InternalServerError {
                message: Some("The FSx store is unavailable.".into()),
            })
        })?;
        let mut store = service.lock();
        store.settle_due_transitions();
        if let Some(token) = input.client_request_token.as_deref() {
            if let Some(previous) = store.svm_tokens.get(token) {
                if let Some(svm) = store.svms.get(&previous.resource_id) {
                    if previous.fingerprint != fingerprint {
                        return Err(E::IncompatibleParameterError(IncompatibleParameterError {
                            parameter: "ClientRequestToken".into(),
                            message: Some("Different SVM request for this token.".into()),
                        })
                        .into());
                    }
                    return Ok(CreateStorageVirtualMachineOutput {
                        storage_virtual_machine: Some(svm.to_svm(Instant::now())),
                    });
                }
                store.svm_tokens.forget(token);
            }
        }
        let fsid = input.file_system_id;
        let fs = store
            .file_systems
            .get(&fsid)
            .filter(|fs| {
                fs.resource_arn == state::fsx_arn(&region, state::FILE_SYSTEM_RESOURCE_TYPE, &fsid)
            })
            .ok_or_else(|| {
                E::FileSystemNotFound(FileSystemNotFound {
                    message: Some(state::file_system_not_found_message(&fsid)),
                })
            })?;
        if fs.file_system_type != "ONTAP" || fs.lifecycle != state::LIFECYCLE_AVAILABLE {
            return Err(bad("An available ONTAP file system is required.").into());
        }
        if store
            .svms
            .values()
            .any(|svm| svm.fs == fsid && svm.name == input.name)
        {
            return Err(bad("The file system already has an SVM with this name.").into());
        }
        let next = store.next_svm_id + 1;
        let id = format!("svm-{next:017x}");
        let record = SvmRecord {
            id: id.clone(),
            name: input.name,
            tags,
            arn: state::fsx_arn(&region, state::SVM_RESOURCE_TYPE, &format!("{fsid}/{id}")),
            fs: fsid,
            style: input
                .root_volume_security_style
                .unwrap_or_else(|| "UNIX".into()),
            ready: PendingTransition::due_now_plus_span(TransitionTarget::Available).due,
            created: SystemTime::now(),
        };
        // Inserting the root first enforces both store and file system quotas atomically.
        let root = record.root(&region, store.mint_volume_id());
        store.insert_volume(root).map_err(|limit| {
            E::ServiceLimitExceeded(ServiceLimitExceeded {
                limit: state::SERVICE_LIMIT_VOLUMES_PER_FILE_SYSTEM.into(),
                message: Some(state::volume_count_limit_message(limit)),
            })
        })?;
        let response = record.to_svm(Instant::now());
        store.next_svm_id = next;
        store.svms.insert(id.clone(), record);
        if let Some(token) = input.client_request_token {
            store.svm_tokens.remember(
                token,
                CreatedByToken {
                    resource_id: id,
                    fingerprint,
                },
            );
        }
        Ok(CreateStorageVirtualMachineOutput {
            storage_virtual_machine: Some(response),
        })
    }
}
