// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_permissions` operation.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path: the published model snapshot beside it is kept EXACTLY as shipped, and
//! the one member whose published constraint is not the one the service enforces —
//! `ListPermissionsRequest$permissionType`, whose own documentation names `AWS`, `LOCAL`
//! and `ALL` where the snapshot's `PermissionTypeFilter` declares `ALL`, `AWS_MANAGED` and
//! `CUSTOMER_MANAGED`, and whose invalid values the service refuses in its own words — is
//! declared from the small overlay model `smithy-model/local-additions.json` instead (see
//! `smithy-model/LOCAL-ADDITIONS.md`). The overlay restates that structure against the
//! snapshot's own target shapes, so every other constraint of the request — the page-size
//! range, the owner and status value sets — is captured exactly as the snapshot spells it,
//! and only that one member is left for the handler to check. Nothing about the wire is
//! hand-written: the member names, the shape ids and the constraints all come from a model
//! file.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-ram-amazonresourcesharing.json");

/// The permission listing's input, declared from the overlay model — the one shape of this
/// service whose published constraint and enforced constraint differ (see the module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.ram#ListPermissionsRequest",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct ListPermissionsInput {
    pub resource_type: Option<String>,
    pub resource_owner: Option<String>,
    pub next_token: Option<String>,
    pub max_results: Option<i32>,
    pub permission_type: Option<String>,
    pub permission_status: Option<String>,
}

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `#[smithy]` reads that file during macro expansion, and a file a proc macro reads is
/// invisible to cargo's change detection: without this, an edit to the overlay would leave
/// the already-compiled declaration in place. `include_str!` is the read cargo does see.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(shape = "com.amazonaws.ram#ListPermissionsResponse")]
#[derive(Debug, Clone, Default)]
pub struct ListPermissionsOutput {
    pub permissions: Option<Vec<ResourceSharePermissionSummary>>,
    pub next_token: Option<String>,
}
