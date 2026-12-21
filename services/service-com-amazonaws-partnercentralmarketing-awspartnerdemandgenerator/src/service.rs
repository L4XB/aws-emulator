// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator` service: how it claims requests and how it words the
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

use smithy_server_runtime::{
    http, ErasedOperation, Operation, Refusal, Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

/// How this service words a request a modelled constraint refused before any handler ran.
pub mod validation;

/// Serves the ZIP archive `GetCampaignAssetExportTask` hands out a presigned address for,
/// at the path that address leads back to. The model binds no operation to that path
/// space, so the route is claimed in [`Service::can_handle`] and
/// [`Service::override_operation`] below rather than through the generated routing table.
pub(crate) mod campaign_asset_export_archive;

/// The `com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// One [`validation::ModelledValidation`] per operation this service declares, keyed
    /// by the routing key the model names the operation by, so a refused input is answered
    /// in the modelled `ValidationException` whichever operation it was sent to.
    validation_front: HashMap<&'static str, Box<dyn ErasedOperation>>,
    /// The download plane of a campaign asset export's archive, held as a field because
    /// [`Service::override_operation`] hands back a borrow of it (see
    /// [`campaign_asset_export_archive`]).
    export_archive: campaign_asset_export_archive::CampaignAssetExportArchiveRoute<Eng>,
}

/// Put one [`validation::ModelledValidation`] per operation into the front, keyed by that
/// operation's own modelled `NAME`.
///
/// A macro so the list is one line per operation and every entry is built the same way: the
/// key is read off the operation's `impl Operation`, never spelled out, so an operation
/// cannot be registered under a key the router will not resolve.
macro_rules! validation_front {
    ($($op:ty),+ $(,)?) => {{
        let mut front: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
        $(
            front.insert(
                <$op as Operation>::NAME,
                Box::new(validation::ModelledValidation::<$op>(
                    ::std::marker::PhantomData,
                )) as Box<dyn ErasedOperation>,
            );
        )+
        front
    }};
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            export_archive:
                campaign_asset_export_archive::CampaignAssetExportArchiveRoute::new(engine),
            // EVERY operation the model binds: an input constraint is a shape fact, so
            // the operation a refused request happened to name changes nothing about how
            // the refusal is stated.
            validation_front: validation_front![
                crate::ops::batch_create_campaign_asset::BatchCreateCampaignAsset<Eng>,
                crate::ops::create_campaign::CreateCampaign<Eng>,
                crate::ops::create_social_connection_authorization_url::CreateSocialConnectionAuthorizationUrl<Eng>,
                crate::ops::deactivate_campaign_asset::DeactivateCampaignAsset<Eng>,
                crate::ops::delete_campaign::DeleteCampaign<Eng>,
                crate::ops::delete_campaign_asset::DeleteCampaignAsset<Eng>,
                crate::ops::delete_social_connection::DeleteSocialConnection<Eng>,
                crate::ops::get_campaign::GetCampaign<Eng>,
                crate::ops::get_campaign_asset::GetCampaignAsset<Eng>,
                crate::ops::get_campaign_asset_activation_task::GetCampaignAssetActivationTask<Eng>,
                crate::ops::get_campaign_asset_export_task::GetCampaignAssetExportTask<Eng>,
                crate::ops::get_campaign_template::GetCampaignTemplate<Eng>,
                crate::ops::list_campaign_assets::ListCampaignAssets<Eng>,
                crate::ops::list_campaigns::ListCampaigns<Eng>,
                crate::ops::list_social_connections::ListSocialConnections<Eng>,
                crate::ops::list_tags_for_resource::ListTagsForResource<Eng>,
                crate::ops::search_campaign_templates::SearchCampaignTemplates<Eng>,
                crate::ops::start_campaign_asset_activation_task::StartCampaignAssetActivationTask<Eng>,
                crate::ops::start_campaign_asset_export_task::StartCampaignAssetExportTask<Eng>,
                crate::ops::tag_resource::TagResource<Eng>,
                crate::ops::untag_resource::UntagResource<Eng>,
                crate::ops::update_campaign::UpdateCampaign<Eng>,
                crate::ops::update_campaign_asset::UpdateCampaignAsset<Eng>,
            ],
        }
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
        let claims_api = match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        };
        // Or a request addressed to the path space the archive of a campaign asset export
        // is served from, which no modelled operation of this service binds: without this a
        // URL `GetCampaignAssetExportTask` handed out could be answered as a request naming
        // no operation.
        claims_api || self.export_archive.claims_path(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The download of an export task's archive, which is not an API call at all: it is
        // the artifact `GetCampaignAssetExportTask` hands out a presigned URL for, served by
        // the route that owns it (see [`campaign_asset_export_archive`]). Claimed first,
        // because such a request names no modelled operation for the routing table below to
        // resolve.
        if self.export_archive.claims(req).is_some() {
            return Some(&self.export_archive as &dyn ErasedOperation);
        }
        // Every modelled operation is served through its `ModelledValidation` front, so a
        // request whose input violates a modelled constraint is refused in this service's
        // own `ValidationException` — with the `Reason` and `FieldList` that shape carries
        // beside `Message` — instead of the framework's generic refusal body, which can
        // carry neither. A request with no violation falls through the front to the
        // generated walk unchanged; a routing key this service does not model resolves
        // here to `None`, as it must, so the routing error is still the entry's.
        let routing_key = self.entry.wire_protocol(req).protocol().routing_key(req).ok()?;
        self.validation_front
            .get(routing_key)
            .map(::std::convert::AsRef::as_ref)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // This service states such a refusal in the modelled `ValidationException`
        // (HTTP 400, which is the code the framework would have answered too —
        // only the wording changes) and names the member the way the REQUEST names
        // it, states what it had to satisfy, and echoes none of the value that
        // failed. `validation` owns those words, so the boundary's refusal and a
        // handler's read alike.
        //
        // This is the second line of defence, not the main one: a violation on a
        // request the model names an operation for is answered by
        // `validation::ModelledValidation` in the modelled shape before the walk
        // gets here, because `Refused` is a code and a message and so cannot carry
        // the `Reason` and `FieldList` that shape also declares. What still reaches
        // here is a refusal that front declined, so the wording stays single-homed
        // either way.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        validation::constraint_refusal(refusal)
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
}
