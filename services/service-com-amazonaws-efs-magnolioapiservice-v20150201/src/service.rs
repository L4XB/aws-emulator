// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-efs-magnolioapiservice-v20150201` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! `override_protocol` is the seam this service DOES take, for one thing the generic
//! renderer cannot express: an error document whose `Message` member is present and
//! `null` for an error class that carries no sentence. See [`wire`].
//!
//! `override_operation` is the other seam it takes, and the key and the handler stay the
//! generated ones: every modelled operation is served behind
//! [`service_common::quoted_refusals::QuotedRefusals`], so a request refused before any
//! handler ran states the value the REQUEST carried. See [`MAX_QUOTED_VALUE`].

use service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

pub mod wire;

/// The largest `@length` maximum any member of this service's model declares: `Policy`, the
/// `FileSystemPolicy` document a file system carries
/// (`smithy_query(query="shape",shape="Policy")` gives `@length` 1..20000, and
/// `PutFileSystemPolicy`'s own documentation states the same bound twice — "EFS file system
/// policies have a 20,000 character limit").
const LARGEST_DECLARED_LENGTH: usize = 20_000;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request
/// carried it — `Value '<the submitted value>' at '<member>' failed to satisfy constraint:
/// …` — and a value that BREAKS a declared maximum is longer than that maximum, so a
/// ceiling able to quote the refusal of this model's largest member has to sit above
/// [`LARGEST_DECLARED_LENGTH`]. Twice it: a value some way past that member's bound is still
/// quoted whole while one clause can never carry request-sized content, which makes this a
/// MODEL constant rather than a request-sized one. Past it the framework's own bounded
/// rendering stands, which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(QuotedRefusals::quoting_up_to::<MAX_QUOTED_VALUE, _>(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// The `com-amazonaws-efs-magnolioapiservice-v20150201` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol: the model's own `restJson1`, with the error
    /// document of [`wire`]. Built once here because [`Service::override_protocol`]
    /// hands back a borrow of it.
    protocol: wire::MessagePresentRestJson,
    /// The same modelled operations the generated table holds, each served behind
    /// [`QuotedRefusals`] so a constraint refusal quotes the value the request carried.
    /// Keyed by the routing key the protocol resolves — the key the generated table uses —
    /// and built from the SAME shared engine, so a wrapped operation reads and writes the
    /// one store.
    quoting_submitted_values: OperationRoutingTable,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            quoting_submitted_values: Self::quoting_submitted_values(Arc::clone(&engine)),
            entry: crate::ServiceDefinition::new(engine),
            protocol: wire::MessagePresentRestJson::new(),
        }
    }

    /// Every modelled operation of this service, served behind [`QuotedRefusals`].
    ///
    /// One line per operation of the model, so an operation added to the model and left out
    /// here keeps the generated table's own refusal wording rather than silently losing its
    /// handler: [`Service::override_operation`] falls back to that table for a key this one
    /// does not hold.
    fn quoting_submitted_values(engine: Arc<Eng>) -> OperationRoutingTable {
        let mut table = OperationRoutingTable::new();
        quoting_submitted_values!(
            table,
            engine,
            create_access_point::CreateAccessPoint,
            create_file_system::CreateFileSystem,
            create_mount_session::CreateMountSession,
            create_mount_target::CreateMountTarget,
            create_replication_configuration::CreateReplicationConfiguration,
            create_tags::CreateTags,
            delete_access_point::DeleteAccessPoint,
            delete_file_system::DeleteFileSystem,
            delete_file_system_policy::DeleteFileSystemPolicy,
            delete_mount_target::DeleteMountTarget,
            delete_replication_configuration::DeleteReplicationConfiguration,
            delete_tags::DeleteTags,
            describe_access_points::DescribeAccessPoints,
            describe_account_preferences::DescribeAccountPreferences,
            describe_backup_policy::DescribeBackupPolicy,
            describe_file_system_policy::DescribeFileSystemPolicy,
            describe_file_systems::DescribeFileSystems,
            describe_lifecycle_configuration::DescribeLifecycleConfiguration,
            describe_mount_target_security_groups::DescribeMountTargetSecurityGroups,
            describe_mount_targets::DescribeMountTargets,
            describe_replication_configurations::DescribeReplicationConfigurations,
            describe_tags::DescribeTags,
            list_tags_for_resource::ListTagsForResource,
            modify_mount_target_security_groups::ModifyMountTargetSecurityGroups,
            put_account_preferences::PutAccountPreferences,
            put_backup_policy::PutBackupPolicy,
            put_file_system_policy::PutFileSystemPolicy,
            put_lifecycle_configuration::PutLifecycleConfiguration,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_file_system::UpdateFileSystem,
            update_file_system_protection::UpdateFileSystemProtection,
        );
        table
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The key and the handler stay the generated ones: this seam hands back the SAME
        // modelled operation the routing table would, wrapped so that a request refused
        // before the handler ran states the value the request carried rather than the
        // framework's bounded rendering of it (`MAX_QUOTED_VALUE`). A key this table does
        // not hold falls back to the generated one.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.quoting_submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording. To state a refusal the way the emulated service states it,
        // replace this body with a `match refusal { .. }` that returns
        // `Some(Refused { code, message })` for the cases you reword and `None`
        // for the rest. Replace BOTH the code and the message: a client branches
        // on the code, so a message without its matching code is worse than
        // leaving both alone.
        let _ = refusal;
        None
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own restJson1 codec, with the ONE difference the generic renderer
        // cannot express: a modelled error's `Message` member is present in the error
        // document even when the class carries no sentence, as JSON `null` rather than
        // dropped (see `wire`). Borrowed from the field built in `new`, never
        // constructed per request.
        //
        // This seam drives the MODELLED sequence only. A framework-level refusal (a
        // `FileSystemId` outside the model's pattern, say) still renders in the
        // generated entry's envelope, which is correct: that message is built from the
        // request and is never absent.
        Some(&self.protocol)
    }
}
