// SPDX-License-Identifier: CC0-1.0

//! The CONTROL CONDITION a practice run configuration names an alarm with, as the service
//! admits it.
//!
//! `ControlCondition.type` names the source of the alarm ARC watches, and the published
//! model snapshot declares ONE value for it (`ControlConditionType`: `CLOUDWATCH`, "You can
//! only specify Amazon CloudWatch alarms for practice runs, so the only valid value is
//! `CLOUDWATCH`"). The service's own validator admits a second token, which is why a
//! refusal it words for a value outside the set states that wider set
//! (`crate::service`): a request carrying the extra token therefore passes the boundary's
//! enum check and is refused where the condition is RESOLVED — the identifier beside a type
//! no alarm source answers to resolves to no alarm at all
//! ([`crate::state::alarm_conditions`]).
//!
//! The snapshot is kept exactly as shipped (see `smithy-model/LOCAL-ADDITIONS.md`), so the
//! shape is generated, like every other modelled shape, from a small overlay model beside
//! it — `smithy-model/control-condition.json`, which restates the two members the snapshot
//! declares with their own targets (so the identifier's length and pattern are captured as
//! the snapshot spells them) and declares the type's value set as the one the service
//! admits. Nothing about the wire is hand-written.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/control-condition.json");

/// One alarm a practice run configuration watches: the source the alarm belongs to, and the
/// identifier that names it there.
#[smithy_macros::smithy(shape = "com.amazonaws.arczonalshift#ControlCondition")]
#[derive(Debug, Clone, Default)]
pub struct ControlCondition {
    pub r#type: String,
    pub alarm_identifier: String,
}
