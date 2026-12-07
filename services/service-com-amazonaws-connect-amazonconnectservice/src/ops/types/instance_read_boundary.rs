// SPDX-License-Identifier: CC0-1.0

//! The instance READ request as the request boundary reads it: the modelled shape, with
//! the instance identifier's modelled `@length` withheld from the constraint walk so the
//! handler is the layer that judges that label.
//!
//! WHY this declaration exists. Every operation whose addressed resource IS an instance
//! classifies its `InstanceId` path label itself, before resolving any state
//! ([`crate::state::instance_label_refusal`]): a label carrying no identifier at all, and
//! one longer than the identifier's modelled maximum, are both answered as the
//! `InvalidRequestException` the operation models, in the sentence Connect states for each.
//! A member whose `@length` the boundary walk can still see never reaches the handler: the
//! walk refuses it first, with a framework `ValidationException` — an error shape this
//! operation models nowhere, and whose prose quotes the rejected label back to the caller.
//! So the label carries `skip_validation` here, and the handler applies the bound.
//!
//! WHY it is declared HERE rather than taken from `types/describe_instance_types.rs`. The
//! generated copy of this shape is rendered from the model and rewritten by every model
//! update, which takes `skip_validation` back off and silently puts the framework's
//! envelope back in front of the handler. This module is hand-written, so an update
//! neither overwrites nor deletes it. Its `mod` line lives in `src/ops/types_local/mod.rs`
//! for the same reason — `types/mod.rs` carries `@generated`.
//!
//! Everything else about the shape is the MODEL's, captured by the same derive the
//! generated copy uses: the shape id, the member name and its HTTP binding, checked
//! against the model at compile time. Only the one member's constraint traits are
//! withheld, and nothing about the wire is hand-written. The shape converts to the
//! modelled input every other layer already speaks, so the handler holds the modelled
//! request from its first line on.

use crate::ops::types::DescribeInstanceInput;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-connect-amazonconnectservice.json");

/// `DescribeInstanceRequest` as the boundary reads it: the modelled shape with
/// `InstanceId`'s modelled `@length` withheld from the constraint walk, so the label
/// reaches the handler that words this plane's refusals.
#[smithy_macros::smithy(
    shape = "com.amazonaws.connect#DescribeInstanceRequest",
    skip_validation = ["InstanceId"]
)]
#[derive(Debug, Clone, Default)]
pub struct BoundaryDescribeInstanceInput {
    pub instance_id: String,
}

impl BoundaryDescribeInstanceInput {
    /// This request as the modelled input the handler serves.
    pub fn into_modelled(self) -> DescribeInstanceInput {
        DescribeInstanceInput {
            instance_id: self.instance_id,
        }
    }
}
