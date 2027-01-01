// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-wafv2-awswaf-20190729` service: how it claims requests and how it words the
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

//! ## This service's other edited seam: the DATA plane a web ACL decides
//!
//! A web ACL is a decision about web requests, and the requests it decides reach the
//! PROTECTED RESOURCE's own endpoint rather than this service's. [`edge`] is that
//! decision — the one evaluation of a web ACL against one request — called by the
//! service that owns the resource (an API Gateway stage, say) when it serves a
//! request. It lives here, with this service, because the semantics are WAFv2's:
//! the rule order, the actions, the labels, the rate counts and the samples.
//! [`sqli`] is the injection detection the SQL and cross-site-scripting statements
//! inspect with. [`metrics`] is what that evaluation REPORTS to CloudWatch about the
//! requests each dimension acted on, which is the other half of a `VisibilityConfig`.
//! [`logs`] is what it DELIVERS about each request to the destination the web ACL's
//! `LoggingConfiguration` names, which is the other channel a web ACL reports on itself
//! through. [`captcha_integration`] is the plane that serves the CAPTCHA and challenge
//! JavaScript integration at the path `ApplicationIntegrationURL` publishes, which is
//! what makes that published address one a client can load the integration from.

//! ## Two things hold for every call this service serves
//!
//! Neither is written per handler, and neither can be forgotten when an operation is
//! edited, because both are properties of SERVING a call rather than of any one operation:
//!
//! - the call is recorded as a management event of the account ([`management_events`]),
//!   where CloudTrail's `LookupEvents` reports it — a call this service served and one it
//!   refused alike, with the members the request carried as `requestParameters` and, for a
//!   mutating call that succeeded, the members it answered as `responseElements`;
//! - the response names the REQUEST it answered, in the response header this protocol
//!   reports that id in. It is a property of the response and of no modelled shape — no
//!   output or error shape of this model declares it, so no handler can set it — and a
//!   client reads it as the id of the call it made, which is what lets that call be quoted
//!   in a support case or joined to the audit record of it: the record carries that same
//!   value as its `requestID`.
//!
//! Both are wired where the operations are built, so no request can be served by a path
//! that skips either:
//!
//! - every operation is served through the AUDITED table
//!   ([`service_common::audited_operation::AuditedTable`], filled below and handed back as
//!   this service's routing table through
//!   [`service_common::audited_operation::AuditedDefinition`]), which records the call and
//!   names the request on whatever any layer of the row answered;
//! - the three framework-level renderers — a routing failure, a transport failure detected
//!   up front and a pre-dispatch refusal, none of which reaches an operation at all — name
//!   the request through
//!   [`service_common::query_error_envelope::RequestIdEnvelopeDefinition::header_only`],
//!   the header-alone report, because `awsJson1_1` has no envelope element for the id and
//!   this service's error bodies carry no member for it.
//!
//! Neither rule is restated here: `service_common` owns both for every emulated service,
//! and this file chooses only the report this protocol takes and what this service
//! contributes to a record.

/// What WAF's API SECURITY analysis makes of the traffic a web ACL inspected: the
/// events and the event actors its own reports answer with.
pub mod api_security;
/// The class WAF's request validator holds a free-text member to, which the `@pattern` the
/// model publishes for it merely generalises.
mod applied_patterns;
/// The base64 TEXT a blob member carries in a JSON body, read the way WAF reads it rather
/// than the way a strict codec does.
mod blob_text;
/// Whether IAM lets the caller put a web ACL in front of a protected resource or take one
/// away: the permission for that is the OWNING service's, on the protected resource itself.
pub mod association_authorization;
/// What IAM lets the CALLER of this service do: the principal a request speaks for, the
/// policies in force on it, and the one decision every permission this service enforces is
/// taken through.
pub mod caller_authorization;
/// The ROUTE that answers at the account's published CAPTCHA application integration URL:
/// the address `ApplicationIntegrationURL` tells a client to load the integration from is
/// served here, so following it loads the integration.
pub mod captcha_integration;
/// The CloudFront distributions a web ACL is in front of, which — alone among the
/// protected resources — are bound in the DISTRIBUTION's own configuration rather than
/// here, so only CloudFront can report them.
pub mod cloudfront_distributions;
/// The halves of a constraint refusal only the REQUEST can state: the collection a clause
/// about a collection member quotes, and the clause a constraint broken by a list's
/// elements earns.
pub mod constraint_gate;
pub mod edge;
/// The log record a web ACL's `LoggingConfiguration` delivers about each request it
/// decided, and the write of that record into the destination it names.
pub mod logs;
/// The record CloudTrail reports for every call this service serves.
pub mod management_events;
/// The `AWS/WAFV2` series the data plane publishes: the per-dimension counters a
/// `VisibilityConfig$CloudWatchMetricsEnabled` asks WAF to send to CloudWatch.
pub mod metrics;
/// The ONE read this service puts to the service that OWNS a resource a request named, as
/// a signed request over the emulator's own in-process transport — written from that
/// service's own model rather than driven through its whole generated client crate.
pub mod owning_service_reads;
/// Whether IAM lets the caller hand WAF a role of the account: the permission for that is
/// IAM's own `iam:PassRole`, on the ROLE a save names rather than on the web ACL.
pub mod pass_role;
/// The resource of ANOTHER service a web ACL is put in front of, resolved with the
/// service that owns it — which is the only place its existence is known.
pub mod protected_resources;
/// Where the RESOURCE a request addresses is resolved: ahead of the request boundary's
/// own report of the member carrying it, which is the order WAF takes the two in.
pub mod reference_gate;
/// The judgement every operation makes about the request itself, before it resolves
/// anything the request names: the `Scope` against the endpoint it was signed for.
pub mod requests;
/// Where the `Scope` precondition is judged: ahead of the request boundary's own
/// refusals, which is the order WAF takes the two in.
pub mod scope_gate;
pub mod sqli;

use constraint_gate::ConstraintGate;
use reference_gate::ReferenceGate;
use scope_gate::ScopeGate;
use service_common::audited_operation::AuditedDefinition;
use service_common::query_error_envelope::RequestIdEnvelopeDefinition;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Operation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The wire error code a member-constraint failure carries, which is the code the
/// framework's own renderer picks for this class too: rewording the message leaves it
/// unchanged, so a client keeps branching on the code it already branches on.
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The `com-amazonaws-wafv2-awswaf-20190729` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, routing through this service's AUDITED operations and with its
    /// framework-level error renderers wrapped so a response NO operation produced still
    /// names the request it answers (see the module docs).
    ///
    /// The audited table's rows are the operations the generated table holds, built from
    /// the same shared engine and filed under the same keys the protocol resolves, each
    /// one wrapped in [`ScopeGate`] and [`ReferenceGate`] where WAF takes a precondition
    /// about the request ahead of the boundary — the namespace its `Scope` RESOLVES in,
    /// and the resource its request ADDRESSES — so those preconditions are judged before
    /// the request boundary refuses anything else about the request.
    entry: RequestIdEnvelopeDefinition<AuditedDefinition<crate::ServiceDefinition<Eng>>>,
}

/// The kind of call one row below states: `reports` for an operation that only REPORTS
/// state, `mutates` for one that CHANGES what the account holds — which is the event's
/// `readOnly`, and what a lookup can filter on.
///
/// The row's token names the shared table's own value for it
/// ([`service_common::audited_operation::CallKind`]), so nothing about what a kind means is
/// restated here.
macro_rules! call_kind {
    (reports) => {
        ::service_common::audited_operation::CallKind::Reporting
    };
    (mutates) => {
        ::service_common::audited_operation::CallKind::Mutating
    };
}

/// Serve one operation of this service AUDITED, as a call of the stated kind, with nothing
/// wrapped around it but the layer every operation carries: for the operations WAF takes
/// no precondition about ahead of the request boundary, whose only gate is the one that
/// states a constraint refusal's collection halves ([`ConstraintGate`]).
macro_rules! audited {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $kind:ident),+ $(,)?) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                call_kind!($kind),
                |audited, _envelope| ConstraintGate::over(audited),
            );
        )+
    };
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`ScopeGate`] over its `Scope` member and keyed by its operation shape name — the
/// routing key `ServerProtocol::routing_key` resolves and the generated table is keyed
/// by.
///
/// For the operations whose model marks `Scope` `@required`, so the input carries it
/// outright.
macro_rules! gate_required_scope {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $kind:ident),+ $(,)?) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                call_kind!($kind),
                |audited, _envelope| ScopeGate::over(audited, |input| Some(input.scope.as_str())),
            );
        )+
    };
}

/// Wire one operation per line into `table`, each wrapped in [`ReferenceGate`] over what
/// WAF judges about its request ahead of the boundary, keyed by its operation shape name —
/// the routing key `ServerProtocol::routing_key` resolves and the generated table is keyed
/// by.
///
/// Each line pairs the operation with the judgement its own input takes
/// (`crate::state::judge_resource_arn` and its siblings), because only this wiring can
/// name that input's members. Used directly for the operations that name no `Scope` at all,
/// or whose handler orders the scope itself, and through the macros below — which compose
/// the scope precondition onto the same judgement — for the rest, so no operation is
/// wrapped twice.
macro_rules! gate_reference {
    (
        $table:expr, $engine:expr,
        $($module:ident :: $operation:ident => $kind:ident => $reference:expr),+ $(,)?
    ) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                call_kind!($kind),
                |audited, _envelope| ReferenceGate::over(audited, $reference),
            );
        )+
    };
}

/// [`gate_reference`] for an operation that also RESOLVES something in the namespace its
/// `Scope` names, so both preconditions apply. ONE gate judges both, in the order WAF takes
/// them: the scope first — it is about the endpoint the request reached rather than about
/// anything the request names — and the reference second, both before the request boundary
/// reports anything else.
///
/// For the operations whose model marks `Scope` `@required`, so the input carries it
/// outright.
macro_rules! gate_required_scope_and_reference {
    (
        $table:expr, $engine:expr,
        $($module:ident :: $operation:ident => $kind:ident => $reference:expr),+ $(,)?
    ) => {
        $(
            gate_reference!($table, $engine, $module::$operation => $kind => |input, ctx| {
                crate::service::requests::scope_served_here(&input.scope, ctx.parts())?;
                let reference: reference_gate::ReferenceOf<
                    <crate::ops::$module::$operation<Eng> as Operation>::Input,
                > = $reference;
                reference(input, ctx)
            });
        )+
    };
}

/// [`gate_required_scope_and_reference`] for an operation whose `Scope` is optional
/// because the request may address its target by ARN instead
/// ([`gate_optional_scope`]): a request that names no scope names no namespace to judge.
macro_rules! gate_optional_scope_and_reference {
    (
        $table:expr, $engine:expr,
        $($module:ident :: $operation:ident => $kind:ident => $reference:expr),+ $(,)?
    ) => {
        $(
            gate_reference!($table, $engine, $module::$operation => $kind => |input, ctx| {
                if let Some(scope) = input.scope.as_deref() {
                    crate::service::requests::scope_served_here(scope, ctx.parts())?;
                }
                let reference: reference_gate::ReferenceOf<
                    <crate::ops::$module::$operation<Eng> as Operation>::Input,
                > = $reference;
                reference(input, ctx)
            });
        )+
    };
}

/// [`gate_required_scope_and_reference`] for an operation whose handler judges the scope
/// VALUE itself — the refusal for the global namespace's own token is WAF's bad-parameter
/// one rather than the request validator's value-set clause
/// ([`crate::service::requests::judge_scope`]), while a token WAF's scope vocabulary does
/// not carry at all is left to the boundary, which states it in the validator's own
/// envelope.
///
/// It is the gate rather than the operation's input declaration that makes this judgement,
/// because the input declaration is rendered from the model and is rewritten by every
/// model update, while this wiring is this file's own.
macro_rules! gate_judged_scope_and_reference {
    (
        $table:expr, $engine:expr,
        $($module:ident :: $operation:ident => $kind:ident => $reference:expr),+ $(,)?
    ) => {
        $(
            gate_reference!($table, $engine, $module::$operation => $kind => |input, ctx| {
                match crate::service::requests::judge_scope(&input.scope, ctx.parts()) {
                    Err(crate::service::requests::ScopeRefusal::Parameter(refusal)) => {
                        return Err(refusal);
                    }
                    Err(crate::service::requests::ScopeRefusal::Constraint(_)) | Ok(()) => {}
                }
                let reference: reference_gate::ReferenceOf<
                    <crate::ops::$module::$operation<Eng> as Operation>::Input,
                > = $reference;
                reference(input, ctx)
            });
        )+
    };
}

/// [`gate_required_scope`] for the operations whose `Scope` is optional because the
/// request may address its target by ARN instead, which carries the namespace itself:
/// a request that names no scope names no namespace for the gate to judge.
macro_rules! gate_optional_scope {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident => $kind:ident),+ $(,)?) => {
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(Arc::clone(&$engine)),
                call_kind!($kind),
                |audited, _envelope| ScopeGate::over(audited, |input| input.scope.as_deref()),
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        // The hosts this account's client application integration is PUBLISHED under
        // (`crate::state::application_integration_url`), recorded on this engine so every
        // resolver of this emulator answers them with the address the integration is served at
        // ([`captcha_integration`]): a member a client FETCHES names a host something here has
        // to answer.
        crate::state::register_published_integration_names(&*engine);
        // The table every request this service serves is routed through: each row records
        // its call as a management event of the account and names the request its answer
        // answered ([`management_events`]), and the kind beside each row — `reports` for an
        // operation that only REPORTS state, `mutates` for one that CHANGES what the
        // account holds — is the one fact a record cannot read off a request.
        let mut audited = management_events::audited_table(&engine);
        // Every operation that RESOLVES something in the namespace its `Scope` names —
        // the whole set, not a family of it, because the precondition is the same
        // judgement about the same member whichever operation was called. The
        // operations that take a `Scope` and are NOT here are named in
        // [`scope_gate`]'s own docs: `CreateWebACL`, which mints into a namespace
        // rather than resolving in one, and `GetEvent`,
        // `GetTopPathStatisticsByTraffic` and `ListEventsByWebACL`, whose targets are
        // ARNs judged against the scope ahead of this precondition.
        //
        // The ones that also address their target by a reference WAF resolves ahead of
        // the request boundary are wired with that judgement beside the scope, below.
        gate_required_scope!(
            audited,
            engine,
            check_capacity::CheckCapacity => reports,
            create_api_key::CreateAPIKey => mutates,
            create_ip_set::CreateIPSet => mutates,
            create_regex_pattern_set::CreateRegexPatternSet => mutates,
            create_rule_group::CreateRuleGroup => mutates,
            delete_api_key::DeleteAPIKey => mutates,
            describe_all_managed_products::DescribeAllManagedProducts => reports,
            describe_managed_products_by_vendor::DescribeManagedProductsByVendor => reports,
            describe_managed_rule_group::DescribeManagedRuleGroup => reports,
            get_decrypted_api_key::GetDecryptedAPIKey => reports,
            get_event_actor::GetEventActor => reports,
            get_revenue_statistics_summary::GetRevenueStatisticsSummary => reports,
            get_revenue_statistics_time_series::GetRevenueStatisticsTimeSeries => reports,
            list_api_keys::ListAPIKeys => reports,
            list_available_managed_rule_group_versions::ListAvailableManagedRuleGroupVersions
                => reports,
            list_available_managed_rule_groups::ListAvailableManagedRuleGroups => reports,
            list_event_actors::ListEventActors => reports,
            list_events::ListEvents => reports,
            list_ip_sets::ListIPSets => reports,
            list_logging_configurations::ListLoggingConfigurations => reports,
            list_managed_rule_sets::ListManagedRuleSets => reports,
            list_regex_pattern_sets::ListRegexPatternSets => reports,
            list_rule_groups::ListRuleGroups => reports,
            list_settlement_records::ListSettlementRecords => reports,
        );
        // Every scoped operation that ADDRESSES one stored resource: by the ARN member
        // its request carries, or by the name and id its ARN is composed from. Both are
        // the one judgement WAF makes before the request boundary reports the member
        // carrying the reference ([`reference_gate`]).
        gate_required_scope_and_reference!(
            audited,
            engine,
            delete_ip_set::DeleteIPSet => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            delete_regex_pattern_set::DeleteRegexPatternSet => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            delete_rule_group::DeleteRuleGroup => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            delete_web_acl::DeleteWebACL => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_ip_set::GetIPSet => reports =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_managed_rule_set::GetManagedRuleSet => reports =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_rate_based_statement_managed_keys::GetRateBasedStatementManagedKeys
                => reports =>
                |input, _ctx| crate::state::judge_composed_reference(
                    &input.web_acl_name,
                    &input.web_acl_id,
                ),
            get_regex_pattern_set::GetRegexPatternSet => reports =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            get_sampled_requests::GetSampledRequests => reports =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            put_managed_rule_set_versions::PutManagedRuleSetVersions => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_ip_set::UpdateIPSet => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_managed_rule_set_version_expiry_date::UpdateManagedRuleSetVersionExpiryDate
                => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_regex_pattern_set::UpdateRegexPatternSet => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
            update_rule_group::UpdateRuleGroup => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
        );
        // `UpdateWebACL` judges the scope VALUE as well: the global namespace's own token
        // is WAF's own bad-parameter refusal there, which the handler words from
        // `Field`/`Parameter`/`Reason`, so it must be answered ahead of the boundary's
        // generic enum clause. The two sibling web ACL operations that answer the same
        // way (`GetWebACL`, `ListWebACLs`) take the scope optionally and are wired below.
        gate_judged_scope_and_reference!(
            audited,
            engine,
            update_web_acl::UpdateWebACL => mutates =>
                |input, _ctx| crate::state::judge_composed_reference(&input.name, &input.id),
        );
        // The operations that address a resource with NO namespace to judge beside it:
        // an ARN carries its own namespace, so the reference is the whole precondition.
        // `GetEvent`, `GetTopPathStatisticsByTraffic` and `ListEventsByWebACL` are here
        // although they name a `Scope`, because each handler judges the ARN against that
        // scope itself and then the scope against the endpoint — an order this gate leaves
        // untouched by taking only the ARN's form.
        gate_reference!(
            audited,
            engine,
            associate_web_acl::AssociateWebACL => mutates => |input, _ctx| {
                // The web ACL first, as the handler judges the pair: the ARN of the web
                // ACL being put in front of the resource, then the PROTECTED resource's
                // own ARN, which names a resource of another service and so is judged
                // against the forms a web ACL can front.
                crate::state::judge_resource_arn(&input.web_acl_arn)?;
                crate::state::judge_protected_resource_arn(&input.resource_arn)
            },
            delete_firewall_manager_rule_groups::DeleteFirewallManagerRuleGroups => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            delete_logging_configuration::DeleteLoggingConfiguration => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            delete_permission_policy::DeletePermissionPolicy => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            disassociate_web_acl::DisassociateWebACL => mutates =>
                |input, _ctx| crate::state::judge_protected_resource_arn(&input.resource_arn),
            get_event::GetEvent => reports =>
                |input, _ctx| crate::state::judge_optional_resource_arn(
                    input.web_acl_arn.as_deref(),
                ),
            get_logging_configuration::GetLoggingConfiguration => reports =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            get_permission_policy::GetPermissionPolicy => reports =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            get_top_path_statistics_by_traffic::GetTopPathStatisticsByTraffic => reports =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            get_web_acl_for_resource::GetWebACLForResource => reports =>
                |input, _ctx| crate::state::judge_protected_resource_arn(&input.resource_arn),
            list_events_by_web_acl::ListEventsByWebACL => reports =>
                |input, _ctx| crate::state::judge_optional_resource_arn(
                    input.web_acl_arn.as_deref(),
                ),
            list_resources_for_web_acl::ListResourcesForWebACL => reports =>
                |input, _ctx| crate::state::judge_resource_arn(&input.web_acl_arn),
            list_tags_for_resource::ListTagsForResource => reports =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            put_logging_configuration::PutLoggingConfiguration => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(
                    &input.logging_configuration.resource_arn,
                ),
            put_permission_policy::PutPermissionPolicy => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            tag_resource::TagResource => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
            untag_resource::UntagResource => mutates =>
                |input, _ctx| crate::state::judge_resource_arn(&input.resource_arn),
        );
        // `ListWebACLs` is gated here rather than above although its model marks `Scope`
        // `@required`: it reads its input through `ListWebACLsWireInput`, which keeps an
        // absent scope as the absence it is so the handler can report the omission against
        // the request itself (`crate::state::critical_information_missing`) instead of the
        // request validator's member envelope. A request that names no scope names no
        // namespace for this gate to judge, which is exactly what the optional form says.
        gate_optional_scope!(audited, engine, list_web_ac_ls::ListWebACLs => reports);
        // The two operations that address their target EITHER by ARN or by the triple,
        // so both the namespace and the reference are optional: a request carrying no ARN
        // carries nothing for this gate to judge, and an incomplete triple is reported
        // against the request itself by the handler.
        gate_optional_scope_and_reference!(
            audited,
            engine,
            get_rule_group::GetRuleGroup => reports =>
                |input, _ctx| crate::state::judge_optional_resource_arn(input.arn.as_deref()),
            get_web_acl::GetWebACL => reports =>
                |input, _ctx| crate::state::judge_optional_resource_arn(input.arn.as_deref()),
        );
        // The operations WAF takes no precondition about ahead of the request boundary, so
        // the audit recorder is the whole of what they are served behind: `CreateWebACL`,
        // which MINTS into the namespace its `Scope` names rather than resolving in one
        // (its handler judges that value itself,
        // [`crate::service::requests::validate_minted_scope`]), the three operations of the
        // mobile SDK releases, which address a release by its platform and version and name
        // no scope at all, and the account-wide revenue report.
        audited!(
            audited,
            engine,
            create_web_acl::CreateWebACL => mutates,
            generate_mobile_sdk_release_url::GenerateMobileSdkReleaseUrl => reports,
            get_mobile_sdk_release::GetMobileSdkRelease => reports,
            get_revenue_statistics::GetRevenueStatistics => reports,
            list_mobile_sdk_releases::ListMobileSdkReleases => reports,
        );
        Self {
            entry: RequestIdEnvelopeDefinition::header_only(AuditedDefinition::new(
                crate::ServiceDefinition::new(engine),
                audited.finish(),
            )),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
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
        let routed_here = match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        };
        if routed_here {
            return true;
        }
        // A fetch of the account's CAPTCHA application integration is this service's too:
        // that path is the one `ApplicationIntegrationURL` told a client to load the
        // integration from, it carries no credential and names no modelled operation, so
        // nothing else would claim it. The path is the one this service publishes, under a
        // segment that is the ACCOUNT's own integration id, claimed at whatever authority
        // the fetch arrived at — the address the published URL was composed on, or any
        // other address this emulator answers on — and only a read of it is claimed. See
        // [`captcha_integration`].
        captcha_integration::claimed(parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Nothing to re-route: the routing table this service's definition answers with is
        // the AUDITED one, whose keys are the modelled operation names the generated
        // table's are and whose operations are the generated ones — each recorded as a
        // management event of the account, each naming the request its answer answered, and
        // each wrapped in [`ScopeGate`] and [`ReferenceGate`] where WAF takes a
        // precondition about the request ahead of the boundary, so the namespace the
        // request asks about and the resource it addresses are judged before the request
        // boundary refuses anything else about it. So the router resolves every request
        // through that table, and a key the model does not name stays its routing failure
        // (the CAPTCHA application integration path is one of those, answered from
        // `override_routing_error` below).
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // A value outside a declared bound is stated in WAF's own clause order and
        // with its `@pattern` reported as the full-match expression WAF advertises
        // (`crate::state::constraint_envelope`) — the SAME reporter a handler's
        // self-applied check goes through, so a member refused at the boundary reads
        // exactly like one refused by an operation. The code stays the one the
        // protocol chose for this class: `ValidationException` is what WAF answers a
        // member-constraint failure with, which is why only the message is reworded.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION_CODE.to_string(),
                message: crate::state::constraint_envelope(violations),
            }),
            // An authentication refusal is the framework's: this service neither
            // signs nor verifies a request.
            _ => None,
        }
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
        //
        // A fetch of the account's CAPTCHA application integration is exactly that case by
        // construction — the model binds no operation to that path — so this is where the
        // integration `ApplicationIntegrationURL` publishes is served. Anything else keeps
        // the framework's default.
        captcha_integration::answer(req)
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

#[cfg(test)]
mod tests {
    //! That the SURFACE this service serves audited is the model's own.

    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-wafv2-awswaf-20190729.json";

    /// RULE applied to the whole surface: every operation the model declares is served
    /// through this service's AUDITED table, under the same key the protocol resolves — so
    /// every call of this service is recorded in the account's event history and every
    /// response names the request it answered, whichever operation was called.
    ///
    /// The names come from the MODEL rather than from a second hand-written list, so an
    /// operation added to the model and not to the wiring in `new` fails here instead of
    /// being served unrecorded — or, since that table is the one this service's definition
    /// routes from, not being served at all.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            operations.len() > 60,
            "case the model's surface: expected this service's operations, got {}",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: every modelled operation is served through the audited \
                 table, keyed by the name the protocol resolves; this one resolved to \
                 nothing, so it is missing from the wiring in `new` (or keyed differently)"
            );
        }
    }
}
