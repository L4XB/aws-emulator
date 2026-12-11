// SPDX-License-Identifier: CC0-1.0

//! The `WorkGroupSummary` shape as the WIRE carries it, and the upgrade-agent shape its last
//! member points at.
//!
//! A listing of workgroups reports, on every summary, how the workgroup's query-engine upgrade
//! agent is configured — but the on-disk model declares no such member on `WorkGroupSummary`,
//! and no such configuration shape at all, so neither can be declared through
//! `#[smithy_macros::smithy(shape = ...)]` (see `types::recorded_member_wire` for why, and for
//! what the macros below emit in the derive's place).
//!
//! Both shapes live HERE, in a file no model refresh writes, rather than in the operation's own
//! `list_work_groups_types` (which is rendered from the model and rewritten whenever the model
//! is refreshed): a declaration that has to carry a member the model does not have cannot
//! survive in a generated file. `types/mod.rs` re-exports this module like every other, so
//! `WorkGroupSummary` resolves unchanged wherever it is named.
//!
//! Neither shape is an operation INPUT — a summary is only ever REPORTED
//! ([`crate::state::WorkGroupRecord::to_summary`]) — so no member here names a constraint trait
//! map: there is no request value for the validating walk to measure. The recorded member is
//! declared `out` for the same reason: the service derives it
//! ([`crate::state::reported_upgrade_agent_configuration`]) and never reads it off a request.
#![allow(unused_imports)]

use super::*;

/// One workgroup as a listing reports it: the modelled members, plus
/// `UpgradeAgentConfiguration`.
///
/// Member set, order and requiredness from
/// `smithy_query(query="shape", shape="com.amazonaws.athena#WorkGroupSummary")`, plus the
/// trailing member, which is RECORDED BEHAVIOUR rather than modelled.
#[derive(Debug, Clone, Default)]
pub struct WorkGroupSummary {
    pub name: Option<String>,
    pub state: Option<String>,
    pub description: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub engine_version: Option<EngineVersion>,
    pub identity_center_application_arn: Option<String>,
    pub upgrade_agent_configuration: Option<UpgradeAgentConfiguration>,
}

ath_schema_and_codec!(
    WorkGroupSummary,
    WORK_GROUP_SUMMARY_SCHEMA,
    "com.amazonaws.athena#WorkGroupSummary",
    "com.amazonaws.athena",
    "WorkGroupSummary",
    (M_NAME, name, "Name", 0, opt, string),
    (M_STATE, state, "State", 1, opt, string),
    (M_DESCRIPTION, description, "Description", 2, opt, string),
    (
        M_CREATION_TIME,
        creation_time,
        "CreationTime",
        3,
        opt,
        date_time
    ),
    (
        M_ENGINE_VERSION,
        engine_version,
        "EngineVersion",
        4,
        opt,
        struct_of(EngineVersion)
    ),
    (
        M_IDENTITY_CENTER_APPLICATION_ARN,
        identity_center_application_arn,
        "IdentityCenterApplicationArn",
        5,
        opt,
        string
    ),
    (
        M_UPGRADE_AGENT_CONFIGURATION,
        upgrade_agent_configuration,
        "UpgradeAgentConfiguration",
        6,
        out,
        recorded(struct_of(UpgradeAgentConfiguration))
    ),
);

/// How a workgroup's query-engine upgrade agent is configured, as a listing reports it: the
/// agent's status, and nothing else.
///
/// Wholly RECORDED behaviour — the on-disk model declares no such shape — so it and every
/// member of it sit in the recorded namespace; see `types::recorded_member_wire`. What the
/// status CARRIES is decided by the service
/// ([`crate::state::reported_upgrade_agent_configuration`]).
#[derive(Debug, Clone, Default)]
pub struct UpgradeAgentConfiguration {
    pub status: Option<String>,
}

ath_schema_and_codec!(
    UpgradeAgentConfiguration,
    UPGRADE_AGENT_CONFIGURATION_SCHEMA,
    "com.amazonaws.athena.recorded#UpgradeAgentConfiguration",
    "com.amazonaws.athena.recorded",
    "UpgradeAgentConfiguration",
    (M_STATUS, status, "Status", 0, opt, string),
);
