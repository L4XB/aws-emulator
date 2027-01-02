// SPDX-License-Identifier: CC0-1.0

//! @op BatchGetIterableForms
//!
//! Reads the items the request's `ItemIdentifiers` name out of ONE iterable form on ONE
//! asset, so the answer is a projection of what the catalog holds and nothing is written.
//!
//! The request is judged in the order it addresses things:
//!
//! * `ItemIdentifiers` is the SET of items to retrieve — "each identifier can be an item ID
//!   or item name" — so one identifier names one item however many times it is listed, and a
//!   list naming one twice asks for an item it already asked for. That is a property of the
//!   request itself, so it is judged BEFORE anything is resolved, with the modelled
//!   `InvalidInputException` and this surface's one wording for a repeated identifier
//!   ([`crate::state::duplicate_item_identifier_message`]) — exactly where the glossary term
//!   association judges its own request shape before resolving the asset
//!   (`src/ops/associate_glossary_terms.rs`). The member that NAMES the asset is judged there
//!   too where it carries no value at all, because a value-less member names no asset
//!   ([`crate::state::asset_identifier_required_refusal`]).
//! * `AssetIdentifier` is the asset the form lives on, resolved the way every operation of
//!   this surface resolves one ([`crate::state::ComAmazonawsGlueAwsglueState::holds_asset`]):
//!   the asset a put stored under it, or the Data Catalog entity the business catalog indexes
//!   as an asset under its own ARN. An identifier this catalog holds nothing under is refused
//!   with the modelled `EntityNotFoundException`, in the one wording the asset surface words a
//!   miss with ([`crate::state::asset_not_found_message`]).
//! * `IterableFormName` is the form on that asset the items are read from, and it is drawn
//!   from the set this catalog supports ([`crate::state::SUPPORTED_ITERABLE_FORMS`]): a name
//!   outside that set names no iterable form at all, so the request is unservable and is
//!   refused with the modelled `InvalidInputException` naming the set
//!   ([`crate::state::unknown_iterable_form_message`]) — the one way every operation of this
//!   surface that reads the member answers an unsupported name.
//! * `ItemIdentifiers` names the items inside that form. An item identifier addresses no
//!   resource of the request — the asset and the form do — so it never refuses the call: a
//!   BATCH read reports what it retrieved in `Items` and what it could not retrieve in
//!   `Errors`, so every identifier the request named comes back exactly once, in the order the
//!   request listed them — the item the asset's iterable form holds
//!   under it ([`crate::state::AssetEntry::iterable_form_items`]), or a per-item entry carrying
//!   the HTTP-style status of the miss and its fixed sentence
//!   ([`crate::state::ITEM_NOT_FOUND_ERROR_CODE`], [`crate::state::item_not_found_message`]),
//!   with the echoed identifier as the entry's only variable part.
//!   Both collections are reported PRESENT, empty where they carry nothing, the way this
//!   surface reports a collection an asset carries nothing in (`src/ops/get_asset.rs`), so a
//!   client can tell "none" from "not reported".
//!
//! That last point is what separates this read from the operations that TARGET an item inside
//! an iterable form — the attachment write, the attachment delete and the two glossary term
//! operations — which address that item as the resource they act on and so refuse an identifier
//! the form holds no item under: this one is handed a list of identifiers to report on and a
//! member to report each miss in.
//!
//! No asset carries an iterable form yet: the model binds no operation that WRITES one, which
//! is why [`crate::state::AssetEntry::iterable_forms`] is empty for every asset this store
//! holds and why `GetAsset` reports that map empty for all of them. So this read retrieves
//! nothing today. The walk is keyed to none of that — it is over the request's identifiers
//! against the form the asset carries — so an asset that comes to carry one is read.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `BatchGetIterableForms::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `BatchGetIterableForms`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")
//! ```
//!
//! Retrieves multiple items from an iterable form on an asset in Glue Data Catalog in a
//! single request.
//!
//! ## Input
//!
//! * `AssetIdentifier` (AssetId, len 1..1087, pattern ^[a-zA-Z0-9\-\:\/\.\_\*]+$)
//!   **required** — The unique identifier of the asset.
//! * `ItemIdentifiers` (ItemIdentifierList, len 1..100) **required** — The list of item
//!   identifiers to retrieve. Each identifier can be an item ID or item name.
//! * `IterableFormName` (IterableFormName, len 1..256, pattern
//!   ^[a-zA-Z][a-zA-Z0-9_]*(::[a-zA-Z][a-zA-Z0-9_]*)?$) **required** — The name of the
//!   iterable form to retrieve items from.
//!
//! ## Output
//!
//! * `Errors` (ItemErrorList) — The list of errors for items that could not be retrieved.
//! * `Items` (IterableFormItemList) — The list of retrieved iterable form items.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 400) — Access to a resource was denied.
//! * `EntityNotFoundException` (HTTP 400) — A specified entity does not exist
//! * `InternalServiceException` (HTTP 500) — An internal service error occurred.
//! * `InvalidInputException` (HTTP 400) — The input provided was not valid.
//! * `ThrottlingException` (HTTP 400) — The throttling threshhold was exceeded.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `BatchGetIterableFormsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-glue-awsglue.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `BatchGetIterableFormsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.glue#BatchGetIterableForms")]
#[derive(Debug)]
pub enum BatchGetIterableFormsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    EntityNotFoundException(EntityNotFoundException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::batch_get_iterable_forms::BatchGetIterableFormsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type BatchGetIterableFormsError = crate::scaffolded::Scaffolded<BatchGetIterableFormsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<BatchGetIterableFormsErrorModeled> for BatchGetIterableFormsError {
    fn from(modeled: BatchGetIterableFormsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `BatchGetIterableForms` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct BatchGetIterableForms<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> BatchGetIterableForms<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for BatchGetIterableForms<Eng>
{
    type Input = BatchGetIterableFormsInput;
    type Output = BatchGetIterableFormsOutput;
    type Error = BatchGetIterableFormsError;

    const NAME: &'static str = "BatchGetIterableForms";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_GET_ITERABLE_FORMS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::BATCH_GET_ITERABLE_FORMS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            // This operation models a server fault, so an unreachable store is reported
            // as that rather than as a client error the caller could act on.
            return Err(BatchGetIterableFormsErrorModeled::InternalServiceException(
                InternalServiceException {
                    message: Some("the Glue asset store is unavailable".into()),
                },
            )
            .into());
        };

        // "The unique identifier of the asset" is how the request names the resource it
        // addresses, so a member carrying NO VALUE names no asset at all: a property of the
        // request itself, judged here with the modelled `InvalidInputException` stating the
        // parameter's requirement (`crate::state::asset_identifier_required_refusal`) rather
        // than resolved and answered as an asset that does not exist.
        if let Some(message) = crate::state::asset_identifier_required_refusal(
            crate::state::ASSET_IDENTIFIER_MEMBER,
            &input.asset_identifier,
        ) {
            return Err(BatchGetIterableFormsErrorModeled::InvalidInputException(
                InvalidInputException {
                    message: Some(message),
                    from_federation_source: None,
                },
            )
            .into());
        }

        // "The list of item identifiers to retrieve. Each identifier can be an item ID or item
        // name" (`ItemIdentifiers`): one identifier names one item, so a list naming one twice
        // asks twice for the same item and names no second one. That is a property of the
        // REQUEST rather than of anything it addresses, so it is judged before the asset and
        // the form are resolved — the order the glossary term association judges its own
        // request shape in (`src/ops/associate_glossary_terms.rs`) — with the modelled
        // `InvalidInputException` and the one sentence this surface states a repeat with
        // (`crate::state::duplicate_item_identifier_message`).
        if crate::state::repeats_an_item_identifier(&input.item_identifiers) {
            return Err(BatchGetIterableFormsErrorModeled::InvalidInputException(
                InvalidInputException {
                    message: Some(crate::state::duplicate_item_identifier_message()),
                    from_federation_source: None,
                },
            )
            .into());
        }

        // Read-only: the items are projected out of what the catalog holds and nothing is
        // written. Assets live in one per-account namespace, so the Region reaches this read
        // only through the Data Catalog entity an identifier can address
        // (`crate::state::ComAmazonawsGlueAwsglueState::catalog_entity_asset`).
        let region = crate::state::request_region(ctx.parts());
        let store = state.lock();

        // The asset the iterable form lives on is the resource the request ADDRESSES, so it is
        // resolved first: the asset a put stored under the identifier, or the Data Catalog
        // entity the business catalog indexes as one
        // (`crate::state::ComAmazonawsGlueAwsglueState::asset_as_read`), the one resolution
        // every operation that addresses an asset takes. An identifier this catalog holds
        // nothing under is refused with the modelled `EntityNotFoundException`, worded the one
        // way the asset surface words a miss (`crate::state::asset_not_found_message`).
        let Some(asset) = store.asset_as_read(&region, &input.asset_identifier) else {
            return Err(BatchGetIterableFormsErrorModeled::EntityNotFoundException(
                EntityNotFoundException {
                    message: Some(crate::state::asset_not_found_message(
                        &input.asset_identifier,
                    )),
                    from_federation_source: None,
                },
            )
            .into());
        };

        // The form the items are read from has to be one this catalog HAS an iterable form
        // for: `IterableFormName` is drawn from the set this catalog supports
        // (`crate::state::SUPPORTED_ITERABLE_FORMS`), so a name outside it names no iterable
        // form at all — however well it fits the member's own grammar — and makes the request
        // unservable rather than naming a form that could appear later. It is refused with the
        // modelled `InvalidInputException` naming the supported set
        // (`crate::state::unknown_iterable_form_message`), the one way every operation of this
        // surface that reads the member answers an unsupported name (`src/ops/put_attachment.rs`,
        // `src/ops/delete_attachment.rs`). The form is resolved AFTER the asset, because the
        // asset is the resource the request addresses.
        if !crate::state::is_supported_iterable_form(&input.iterable_form_name) {
            return Err(BatchGetIterableFormsErrorModeled::InvalidInputException(
                InvalidInputException {
                    message: Some(crate::state::unknown_iterable_form_message(
                        &input.iterable_form_name,
                    )),
                    from_federation_source: None,
                },
            )
            .into());
        }

        // The items the request named, read out of the iterable form that asset carries under
        // the requested name (`crate::state::AssetEntry::iterable_form_items`): a BATCH read
        // answers with what it RETRIEVED (`Items`) and what it could not retrieve (`Errors`)
        // rather than refusing, so an item identifier the asset holds nothing under does not
        // make the call fail — only the asset it addresses and the form name it asks for do.
        // A SUPPORTED form name the asset carries nothing under is no refusal here either, which
        // is what separates this read from the operations that TARGET an item inside an iterable
        // form — the attachment write, the attachment delete and the two glossary term
        // operations — which address that item as the resource they act on and so refuse an
        // identifier that resolves to no item (`crate::state::item_not_found_refusal_message`):
        // this one is
        // handed a list of identifiers to report on and a member to report each miss in.
        //
        // An identifier that names no item of that form is reported in `Errors` — "the list of
        // errors for items that could not be retrieved"
        // (`BatchGetIterableFormsResponse$Errors`) — as a PER-ITEM outcome rather than as a
        // top-level failure: the entry carries the HTTP-style status of what happened to that
        // one item (`crate::state::ITEM_NOT_FOUND_ERROR_CODE`) and the fixed sentence this
        // surface words that outcome with (`crate::state::item_not_found_message`), and names
        // the item it is about in its own `ItemIdentifier` member, echoed from the request —
        // the entry's only variable part. They come back in the order the request listed them,
        // so every identifier the request named comes back exactly once, in `Items` or in
        // `Errors`.
        //
        // Nothing writes an iterable form onto an asset — the model binds no operation that
        // stores one, so `crate::state::AssetEntry::iterable_forms` is empty for every asset
        // this store holds and `GetAsset` reports that map empty for all of them
        // (`src/ops/get_asset.rs`) — so what this read retrieves today is nothing. The walk is
        // keyed to none of that: it is over the request's identifiers against the form the
        // asset carries, so an asset that comes to carry one is read. Both collections are
        // reported PRESENT, empty where they carry nothing, the way this surface reports every
        // collection of an asset, so a client can tell "none" from "not reported".
        let held = asset.iterable_form_items(&input.iterable_form_name);
        let mut retrieved: Vec<IterableFormItem> = Vec::new();
        let mut failed: Vec<ItemError> = Vec::new();
        for identifier in &input.item_identifiers {
            match held.and_then(|items| items.get(identifier.as_str())) {
                Some(item) => retrieved.push(item.clone()),
                None => failed.push(ItemError {
                    item_identifier: Some(identifier.clone()),
                    code: Some(crate::state::ITEM_NOT_FOUND_ERROR_CODE.to_string()),
                    message: Some(crate::state::item_not_found_message()),
                }),
            }
        }
        ::tracing::info!(
            operation = "BatchGetIterableForms",
            asset = %input.asset_identifier,
            iterable_form = %input.iterable_form_name,
            requested = input.item_identifiers.len(),
            retrieved = retrieved.len(),
            "read Glue iterable form items"
        );

        Ok(BatchGetIterableFormsOutput {
            items: Some(retrieved),
            errors: Some(failed),
        })
    }
}
