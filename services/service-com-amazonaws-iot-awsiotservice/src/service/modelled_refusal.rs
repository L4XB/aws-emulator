// SPDX-License-Identifier: CC0-1.0

//! The error SHAPE a constraint refusal of this service names, for the operations whose
//! model declares another one than the classic surface's — and the COLLECTION such a
//! refusal quotes.
//!
//! # The rule
//!
//! A request outside the constraints its model declares is refused before any handler runs,
//! with the error shape the OPERATION answers for an invalid request. AWS IoT has two such
//! shapes: the classic surface's legacy `InvalidRequestException`, which
//! [`super::validation`] states, and `ValidationException` — modelled by the operations of
//! the software-package catalog and the commands plane
//! (`smithy_query(query="operation",operation="CreateCommand")` lists it among
//! `CreateCommand`'s errors, as every operation named in [`stated_refusals`] from its model
//! does) — which is what those operations answer. Which of the two an operation answers is
//! a property of THAT operation and is read off its model where the model names it, and off
//! the operation's own recorded refusals where it does not: the read of one mitigation-action
//! run over an audit's findings answers the generic validation shape although its own errors
//! list only the legacy one, which is the one operation [`stated_refusals`] names from a
//! recording rather than from the model. A refusal naming a shape the operation answers for
//! nothing is one a client cannot branch on: it reads the shape name and finds no such error
//! in the API it called.
//!
//! The clause is the same sentence either way, and so is the half of it that states the
//! rejected value: where that value is a COLLECTION, AWS quotes the collection the request
//! submitted — a list as `[<element>, …]`, a map as `{<key>=<value>, …}` — while the
//! framework's walk, which length-checks a collection member before it descends into the
//! entries, has only a summary of its SIZE and so quotes a value no caller sent; and where it
//! is a long STRING, AWS quotes every character the request carried while that walk elides it
//! past a ceiling of its own. The same
//! list is what a clause about a constraint the collection's ELEMENTS broke quotes, which
//! AWS states ONCE at the collection member over the element shape's whole constraint set
//! ([`super::validation`] owns that statement).
//!
//! # Why a per-operation layer
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone — neither the operation they were found in nor the request they came
//! from — so neither fact can be recovered there. This layer is where both are:
//! [`StatingModelledRefusal`] wraps ONE operation, so the shape is that operation's and the
//! input schema a collection's element set is read off is that operation's own, and it holds
//! the request, so the submitted collection can be read back out of it. An operation is
//! served through it to have EITHER stated — the shape its model declares, or a clause only
//! the request can fill — and every other operation is refused by the seam behind it, which
//! states the same envelope and clauses without those two halves.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations come
//! from this tree's shared collecting walk
//! ([`::service_common::validation::refusing_violations_with_mapped_echoes`], which runs the
//! protocol's own deserializer and the framework's own constraint walk and owns every bound
//! on what one clause may quote), the restoring rules are
//! [`::service_common::quoted_refusals::restored_keeping_withheld`] and
//! [`::service_common::validation_message::quoting_the_submitted_collection`], the envelope
//! and the clauses are [`super::validation`]'s — the same ones every other operation of this
//! service is refused with — and the wire rendering is the framework's own refusal channel.
//! A request this layer does not refuse is handed to the wrapped operation untouched, which
//! still owns the whole deserialize -> validate -> handle -> serialize sequence.

use std::collections::HashSet;
use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Service, Violation,
};

/// The error shape the software-package and commands planes of this service model for an
/// invalid request, named bare on the wire: it is declared in this service's own namespace,
/// and only the two legacy shapes carry the API doc namespace
/// ([`super::NAMESPACED_ERROR_SHAPES`]).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One modelled operation, served so that a constraint refusal of it names the error shape
/// the operation MODELS and quotes the collection the request submitted.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared
/// engine, so what a request that satisfies the model is answered is unchanged.
pub struct StatingModelledRefusal<Op> {
    operation: Op,
    /// The error shape this operation's model declares for an invalid request.
    code: &'static str,
}

impl<Op> StatingModelledRefusal<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: Op, code: &'static str) -> Self {
        Self { operation, code }
    }
}

impl<Op> ErasedOperation for StatingModelledRefusal<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r WireRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, WireResponse> {
        // The whole refusal is decided — and the borrow of the definition it is
        // rendered through taken and dropped — as the run is ENTERED, before any future
        // exists: `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across an
        // await would make a future non-`Send`. Deciding it here rather than inside an
        // async block of this layer's own is also what keeps the layer ONE compiled state
        // machine for every operation it wraps rather than one per operation
        // (`::service_common::served_future`), which is what a binary linking every
        // service of this workspace is made of.
        if let Some(refused) = stated_refusal::<Op>(svc, req, self.code) {
            return ::service_common::served_future::answered(refused);
        }
        self.operation.run(svc, req, ctx)
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The refusal `req` earns from `Op`'s own modelled constraints, worded as this service
/// words one and under the shape `code`, or `None` for a request that breaks none of them —
/// which is every request the wrapped operation then serves.
fn stated_refusal<Op: Operation>(
    svc: &dyn Service,
    req: &WireRequest,
    code: &str,
) -> Option<WireResponse> {
    let (refusing, _submitted_lists) =
        ::service_common::validation::refusing_violations_with_mapped_echoes::<Op>(
            svc.definition().protocol(),
            req,
        );
    // The values this service's validator refuses for a CLASS its published expression merely
    // generalises, which no reading of the walk's own violations can recover
    // ([`super::applied_patterns`]): they are stated in the same envelope, beside the
    // violations the walk did find, so a request breaking one of each is ONE counted refusal
    // with a clause for each.
    let outside = super::applied_patterns::violations_outside_the_applied_class::<Op>(
        svc.definition().protocol(),
        req,
    );
    if refusing.is_empty() && outside.is_empty() {
        return None;
    }
    // A clause states the value the request carried. Two things the framework's walk stored
    // in its place are restored from the echo that travels with each violation: its own
    // ELISION of a long value, which AWS never emits, and — at a COLLECTION member, which the
    // walk length-checks before it descends into the entries — its summary of that
    // collection's SIZE. Which member paths the latter happened at travels with the
    // violations, so the statement below states those clauses WITH their collection and
    // every other length clause by its own class.
    let mut quoting_a_collection: HashSet<String> = HashSet::new();
    let violations: Vec<Violation> = refusing
        .into_iter()
        .map(|(violation, echo)| {
            let path = violation.path.clone();
            // A value the framework's walk ELIDED is restored from the echo, and a value it
            // WITHHELD stays withheld: both are the shared rule
            // ([`::service_common::quoted_refusals::restored_keeping_withheld`]), called
            // rather than restated, so this layer and the classic surface's own wrapper
            // cannot word one value half two ways.
            let whole = ::service_common::quoted_refusals::restored_keeping_withheld(
                violation, &echo,
            );
            let summarised = whole.value.clone();
            let quoted =
                ::service_common::validation_message::quoting_the_submitted_collection(
                    whole, echo,
                );
            if quoted.value != summarised {
                quoting_a_collection.insert(path);
            }
            quoted
        })
        .collect();
    let violations =
        super::applied_patterns::stated_together(Op::INPUT_SCHEMA, violations, outside);
    // The LIST a clause stated AT a collection member quotes is the value that member held,
    // which no violation carries: it is read off the request those violations were found in,
    // and only for a refusal that HAS such a clause — a constraint reported at an element —
    // so a request refused for anything else pays nothing for it.
    let quoted_lists = if violations
        .iter()
        .any(|violation| ::service_common::validation::list_of_element(&violation.path).is_some())
    {
        ::service_common::validation::submitted_request_rendered_lists::<Op>(
            svc.definition().protocol(),
            req,
        )
    } else {
        ::std::collections::HashMap::new()
    };
    let stated = super::validation::refused_under(
        &Refusal::Invalid(violations.clone()),
        code,
        &quoting_a_collection,
        &[Op::INPUT_SCHEMA],
        &|collection| quoted_lists.get(collection).cloned(),
    )?;
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
        Some(stated),
        req,
    ))
}

/// Serve `$operation` through this layer, each built from the shared engine: one
/// `crate::ops::<module>::<Operation>` per line, filed under its own modelled name.
macro_rules! serve {
    ($table:expr, $engine:expr, $code:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(StatingModelledRefusal::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                    $code,
                )),
            );
        )+
    };
}

/// Serve `$operation` behind the SHARED wrapper that restores a value the framework's walk
/// elided, under the wording [`super::validation`] already gives every classic-surface
/// refusal: one `crate::ops::<module>::<Operation>` per line.
///
/// The operation itself is served behind one more layer, the innermost of the three: the CLASS
/// this service's validator holds a member to where the published expression describes a wider
/// set ([`super::applied_patterns`]), asked of a request the wrapper in front of it admitted.
macro_rules! serve_quoting_the_whole_value {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    ::service_common::quoted_refusals::QuotedRefusals
                        ::over_restoring_elided_values_keeping_withheld::<
                            crate::ops::$module::$operation<Eng>,
                        >(::std::boxed::Box::new(
                            super::applied_patterns::ApplyingTheDeclaredClass::over::<
                                crate::ops::$module::$operation<Eng>,
                            >(
                                ::std::boxed::Box::new(
                                    crate::ops::$module::$operation::new(
                                        ::std::sync::Arc::clone($engine),
                                    ),
                                ),
                                super::INVALID_REQUEST_EXCEPTION,
                            ),
                        )),
                ),
            );
        )+
    };
}

/// The same wrapper under this service's OWN per-value ceiling [`MAX_QUOTED_VALUE`], for the
/// operations binding a member the model admits above the shared one — over the same innermost
/// layer.
macro_rules! serve_quoting_a_large_value {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    ::service_common::quoted_refusals::QuotedRefusals
                        ::over_restoring_elided_values_keeping_withheld_quoting_up_to::<
                            MAX_QUOTED_VALUE,
                            crate::ops::$module::$operation<Eng>,
                        >(::std::boxed::Box::new(
                            super::applied_patterns::ApplyingTheDeclaredClass::over::<
                                crate::ops::$module::$operation<Eng>,
                            >(
                                ::std::boxed::Box::new(
                                    crate::ops::$module::$operation::new(
                                        ::std::sync::Arc::clone($engine),
                                    ),
                                ),
                                super::INVALID_REQUEST_EXCEPTION,
                            ),
                        )),
                ),
            );
        )+
    };
}

/// The largest single value a clause of this service quotes, for the operations whose model
/// declares a member above the shared ceiling: `com.amazonaws.iot#PolicyDocument`'s own
/// declared maximum (`smithy_query(query="shape",shape="PolicyDocument")`), the largest
/// `@length` maximum any string shape of this model carries.
///
/// A MODEL constant and not a figure the request shapes, which is the discipline
/// [`::service_common::quoted_refusals::QuotedRefusals::over_restoring_elided_values_keeping_withheld_quoting_up_to`]
/// states: one clause may quote one such value, and the shared per-message total is raised to
/// the same constant, so what a refusal carries is bounded by the model rather than by what
/// was sent.
const MAX_QUOTED_VALUE: usize = 404_600;

/// The operations of this service and how each is served: the first two lists through this
/// layer, so the refusal names the shape the operation models and its clause can quote a
/// COLLECTION; every other operation behind the shared wrapper that restores a value the
/// framework's walk ELIDED. Each is built from the SAME shared engine, so a wrapped operation
/// reads and writes the one store.
///
/// The first list is the model's: these are the operations of the software-package catalog
/// and the commands plane, the two planes whose errors include that shape
/// (`smithy_query(query="operation",operation="<name>")` for any of them), beside the one
/// operation whose own refusals are RECORDED naming it where its model does not declare it —
/// the read of one mitigation-action run over an audit's findings, whose recorded refusal of a
/// task id outside its member's bounds names the generic validation shape while
/// `smithy_query(query="operation",operation="DescribeAuditMitigationActionsTask")` lists only
/// the legacy one; the sibling operations of that plane are not named here, because their own
/// recorded refusals name the legacy shape this service's classic surface answers. The second
/// is the
/// classic surface's `GetPercentiles`, whose `percents` is the list of constrained elements
/// this service's recorded refusals state at the collection member with the submitted list
/// quoted (`smithy_query(query="shape",shape="PercentList")`: a list whose `Percent` element
/// carries `@range min 0, max 100`) — a clause only a layer holding the request can fill. An
/// operation of the classic surface is added to that list by naming it beside this one.
///
/// The remaining lists serve EVERY other operation the model binds, because the thing they
/// restore is not a property of any operation: the framework's constraint walk stores a value
/// longer than its own echo ceiling into the clause as a bounded prefix plus
/// `... [<n> bytes]`, which AWS never emits — an AWS constraint clause quotes the value the
/// request carried however long it was. Restoring it needs the REQUEST, which
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is not
/// handed, so it is done per operation; naming every operation rather than the ones whose
/// members happen to be long is what keeps the rule from being read off a recording. The
/// restoration is a no-op where the walk elided nothing, the wording is
/// [`super::validation`]'s own, and the wrapper is ONE type whose per-operation cost is the
/// read of that operation's input
/// ([`::service_common::quoted_refusals::QuotedRefusals`], whose docs carry that derivation).
/// The last list differs only in the per-value ceiling it states ([`MAX_QUOTED_VALUE`]).
pub(super) fn stated_refusals<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve!(
        table,
        engine,
        VALIDATION_EXCEPTION,
        associate_sbom_with_package_version::AssociateSbomWithPackageVersion,
        create_command::CreateCommand,
        create_package::CreatePackage,
        create_package_version::CreatePackageVersion,
        delete_command::DeleteCommand,
        delete_command_execution::DeleteCommandExecution,
        delete_package::DeletePackage,
        delete_package_version::DeletePackageVersion,
        // The one row read off a RECORDING rather than off the model (see this function's
        // docs): this operation's own refusals name the generic validation shape.
        describe_audit_mitigation_actions_task::DescribeAuditMitigationActionsTask,
        disassociate_sbom_from_package_version::DisassociateSbomFromPackageVersion,
        get_command::GetCommand,
        get_command_execution::GetCommandExecution,
        get_package::GetPackage,
        get_package_version::GetPackageVersion,
        list_command_executions::ListCommandExecutions,
        list_commands::ListCommands,
        list_package_versions::ListPackageVersions,
        list_packages::ListPackages,
        list_sbom_validation_results::ListSbomValidationResults,
        update_command::UpdateCommand,
        update_package::UpdatePackage,
        update_package_configuration::UpdatePackageConfiguration,
        update_package_version::UpdatePackageVersion,
    );
    serve!(
        table,
        engine,
        super::INVALID_REQUEST_EXCEPTION,
        get_percentiles::GetPercentiles,
    );
    // EVERY other operation this service models, so the rule holds for the whole surface
    // rather than for the operations some recording happens to exercise. The two lists above
    // are the exceptions, and the four below state their own ceiling; together the three
    // calls name all 272 operations the model binds
    // (`smithy_query(query="list_operations")`), which is what makes this exhaustive by
    // construction rather than by a criterion that can go stale.
    serve_quoting_the_whole_value!(
        table,
        engine,
        accept_certificate_transfer::AcceptCertificateTransfer,
        add_thing_to_billing_group::AddThingToBillingGroup,
        add_thing_to_thing_group::AddThingToThingGroup,
        associate_targets_with_job::AssociateTargetsWithJob,
        attach_policy::AttachPolicy,
        attach_principal_policy::AttachPrincipalPolicy,
        attach_security_profile::AttachSecurityProfile,
        attach_thing_principal::AttachThingPrincipal,
        cancel_audit_mitigation_actions_task::CancelAuditMitigationActionsTask,
        cancel_audit_task::CancelAuditTask,
        cancel_certificate_transfer::CancelCertificateTransfer,
        cancel_detect_mitigation_actions_task::CancelDetectMitigationActionsTask,
        cancel_job::CancelJob,
        cancel_job_execution::CancelJobExecution,
        clear_default_authorizer::ClearDefaultAuthorizer,
        confirm_topic_rule_destination::ConfirmTopicRuleDestination,
        create_audit_suppression::CreateAuditSuppression,
        create_authorizer::CreateAuthorizer,
        create_billing_group::CreateBillingGroup,
        create_certificate_from_csr::CreateCertificateFromCsr,
        create_certificate_provider::CreateCertificateProvider,
        create_custom_metric::CreateCustomMetric,
        create_dimension::CreateDimension,
        create_domain_configuration::CreateDomainConfiguration,
        create_dynamic_thing_group::CreateDynamicThingGroup,
        create_fleet_metric::CreateFleetMetric,
        create_keys_and_certificate::CreateKeysAndCertificate,
        create_mitigation_action::CreateMitigationAction,
        create_ota_update::CreateOTAUpdate,
        create_provisioning_claim::CreateProvisioningClaim,
        create_provisioning_template::CreateProvisioningTemplate,
        create_provisioning_template_version::CreateProvisioningTemplateVersion,
        create_role_alias::CreateRoleAlias,
        create_scheduled_audit::CreateScheduledAudit,
        create_security_profile::CreateSecurityProfile,
        create_stream::CreateStream,
        create_thing::CreateThing,
        create_thing_group::CreateThingGroup,
        create_thing_type::CreateThingType,
        create_topic_rule::CreateTopicRule,
        create_topic_rule_destination::CreateTopicRuleDestination,
        delete_account_audit_configuration::DeleteAccountAuditConfiguration,
        delete_audit_suppression::DeleteAuditSuppression,
        delete_authorizer::DeleteAuthorizer,
        delete_billing_group::DeleteBillingGroup,
        delete_ca_certificate::DeleteCACertificate,
        delete_certificate::DeleteCertificate,
        delete_certificate_provider::DeleteCertificateProvider,
        delete_custom_metric::DeleteCustomMetric,
        delete_dimension::DeleteDimension,
        delete_domain_configuration::DeleteDomainConfiguration,
        delete_dynamic_thing_group::DeleteDynamicThingGroup,
        delete_fleet_metric::DeleteFleetMetric,
        delete_job::DeleteJob,
        delete_job_execution::DeleteJobExecution,
        delete_job_template::DeleteJobTemplate,
        delete_mitigation_action::DeleteMitigationAction,
        delete_ota_update::DeleteOTAUpdate,
        delete_policy::DeletePolicy,
        delete_policy_version::DeletePolicyVersion,
        delete_provisioning_template::DeleteProvisioningTemplate,
        delete_provisioning_template_version::DeleteProvisioningTemplateVersion,
        delete_registration_code::DeleteRegistrationCode,
        delete_role_alias::DeleteRoleAlias,
        delete_scheduled_audit::DeleteScheduledAudit,
        delete_security_profile::DeleteSecurityProfile,
        delete_stream::DeleteStream,
        delete_thing::DeleteThing,
        delete_thing_group::DeleteThingGroup,
        delete_thing_type::DeleteThingType,
        delete_topic_rule::DeleteTopicRule,
        delete_topic_rule_destination::DeleteTopicRuleDestination,
        delete_v2_logging_level::DeleteV2LoggingLevel,
        deprecate_thing_type::DeprecateThingType,
        describe_account_audit_configuration::DescribeAccountAuditConfiguration,
        describe_audit_finding::DescribeAuditFinding,
        describe_audit_suppression::DescribeAuditSuppression,
        describe_audit_task::DescribeAuditTask,
        describe_authorizer::DescribeAuthorizer,
        describe_billing_group::DescribeBillingGroup,
        describe_ca_certificate::DescribeCACertificate,
        describe_certificate::DescribeCertificate,
        describe_certificate_provider::DescribeCertificateProvider,
        describe_custom_metric::DescribeCustomMetric,
        describe_default_authorizer::DescribeDefaultAuthorizer,
        describe_detect_mitigation_actions_task::DescribeDetectMitigationActionsTask,
        describe_dimension::DescribeDimension,
        describe_domain_configuration::DescribeDomainConfiguration,
        describe_encryption_configuration::DescribeEncryptionConfiguration,
        describe_endpoint::DescribeEndpoint,
        describe_event_configurations::DescribeEventConfigurations,
        describe_fleet_metric::DescribeFleetMetric,
        describe_index::DescribeIndex,
        describe_job::DescribeJob,
        describe_job_execution::DescribeJobExecution,
        describe_job_template::DescribeJobTemplate,
        describe_managed_job_template::DescribeManagedJobTemplate,
        describe_mitigation_action::DescribeMitigationAction,
        describe_provisioning_template::DescribeProvisioningTemplate,
        describe_provisioning_template_version::DescribeProvisioningTemplateVersion,
        describe_role_alias::DescribeRoleAlias,
        describe_scheduled_audit::DescribeScheduledAudit,
        describe_security_profile::DescribeSecurityProfile,
        describe_stream::DescribeStream,
        describe_thing::DescribeThing,
        describe_thing_group::DescribeThingGroup,
        describe_thing_registration_task::DescribeThingRegistrationTask,
        describe_thing_type::DescribeThingType,
        detach_policy::DetachPolicy,
        detach_principal_policy::DetachPrincipalPolicy,
        detach_security_profile::DetachSecurityProfile,
        detach_thing_principal::DetachThingPrincipal,
        disable_topic_rule::DisableTopicRule,
        enable_topic_rule::EnableTopicRule,
        get_behavior_model_training_summaries::GetBehaviorModelTrainingSummaries,
        get_buckets_aggregation::GetBucketsAggregation,
        get_cardinality::GetCardinality,
        get_effective_policies::GetEffectivePolicies,
        get_indexing_configuration::GetIndexingConfiguration,
        get_job_document::GetJobDocument,
        get_logging_options::GetLoggingOptions,
        get_ota_update::GetOTAUpdate,
        get_package_configuration::GetPackageConfiguration,
        get_policy::GetPolicy,
        get_policy_version::GetPolicyVersion,
        get_registration_code::GetRegistrationCode,
        get_statistics::GetStatistics,
        get_thing_connectivity_data::GetThingConnectivityData,
        get_topic_rule::GetTopicRule,
        get_topic_rule_destination::GetTopicRuleDestination,
        get_v2_logging_options::GetV2LoggingOptions,
        list_active_violations::ListActiveViolations,
        list_attached_policies::ListAttachedPolicies,
        list_audit_findings::ListAuditFindings,
        list_audit_mitigation_actions_executions::ListAuditMitigationActionsExecutions,
        list_audit_mitigation_actions_tasks::ListAuditMitigationActionsTasks,
        list_audit_suppressions::ListAuditSuppressions,
        list_audit_tasks::ListAuditTasks,
        list_authorizers::ListAuthorizers,
        list_billing_groups::ListBillingGroups,
        list_ca_certificates::ListCACertificates,
        list_certificate_providers::ListCertificateProviders,
        list_certificates::ListCertificates,
        list_certificates_by_ca::ListCertificatesByCA,
        list_custom_metrics::ListCustomMetrics,
        list_detect_mitigation_actions_executions::ListDetectMitigationActionsExecutions,
        list_detect_mitigation_actions_tasks::ListDetectMitigationActionsTasks,
        list_dimensions::ListDimensions,
        list_domain_configurations::ListDomainConfigurations,
        list_fleet_metrics::ListFleetMetrics,
        list_indices::ListIndices,
        list_job_executions_for_job::ListJobExecutionsForJob,
        list_job_executions_for_thing::ListJobExecutionsForThing,
        list_job_templates::ListJobTemplates,
        list_jobs::ListJobs,
        list_managed_job_templates::ListManagedJobTemplates,
        list_metric_values::ListMetricValues,
        list_mitigation_actions::ListMitigationActions,
        list_ota_updates::ListOTAUpdates,
        list_outgoing_certificates::ListOutgoingCertificates,
        list_policies::ListPolicies,
        list_policy_principals::ListPolicyPrincipals,
        list_policy_versions::ListPolicyVersions,
        list_principal_policies::ListPrincipalPolicies,
        list_principal_things::ListPrincipalThings,
        list_principal_things_v2::ListPrincipalThingsV2,
        list_provisioning_template_versions::ListProvisioningTemplateVersions,
        list_provisioning_templates::ListProvisioningTemplates,
        list_related_resources_for_audit_finding::ListRelatedResourcesForAuditFinding,
        list_role_aliases::ListRoleAliases,
        list_scheduled_audits::ListScheduledAudits,
        list_security_profiles::ListSecurityProfiles,
        list_security_profiles_for_target::ListSecurityProfilesForTarget,
        list_streams::ListStreams,
        list_tags_for_resource::ListTagsForResource,
        list_targets_for_policy::ListTargetsForPolicy,
        list_targets_for_security_profile::ListTargetsForSecurityProfile,
        list_thing_groups::ListThingGroups,
        list_thing_groups_for_thing::ListThingGroupsForThing,
        list_thing_principals::ListThingPrincipals,
        list_thing_principals_v2::ListThingPrincipalsV2,
        list_thing_registration_task_reports::ListThingRegistrationTaskReports,
        list_thing_registration_tasks::ListThingRegistrationTasks,
        list_thing_types::ListThingTypes,
        list_things::ListThings,
        list_things_in_billing_group::ListThingsInBillingGroup,
        list_things_in_thing_group::ListThingsInThingGroup,
        list_topic_rule_destinations::ListTopicRuleDestinations,
        list_topic_rules::ListTopicRules,
        list_v2_logging_levels::ListV2LoggingLevels,
        list_violation_events::ListViolationEvents,
        put_verification_state_on_violation::PutVerificationStateOnViolation,
        register_ca_certificate::RegisterCACertificate,
        register_certificate::RegisterCertificate,
        register_certificate_without_ca::RegisterCertificateWithoutCA,
        register_thing::RegisterThing,
        reject_certificate_transfer::RejectCertificateTransfer,
        remove_thing_from_billing_group::RemoveThingFromBillingGroup,
        remove_thing_from_thing_group::RemoveThingFromThingGroup,
        replace_topic_rule::ReplaceTopicRule,
        search_index::SearchIndex,
        set_default_authorizer::SetDefaultAuthorizer,
        set_default_policy_version::SetDefaultPolicyVersion,
        set_logging_options::SetLoggingOptions,
        set_v2_logging_level::SetV2LoggingLevel,
        set_v2_logging_options::SetV2LoggingOptions,
        start_audit_mitigation_actions_task::StartAuditMitigationActionsTask,
        start_detect_mitigation_actions_task::StartDetectMitigationActionsTask,
        start_on_demand_audit_task::StartOnDemandAuditTask,
        start_thing_registration_task::StartThingRegistrationTask,
        stop_thing_registration_task::StopThingRegistrationTask,
        tag_resource::TagResource,
        test_authorization::TestAuthorization,
        test_invoke_authorizer::TestInvokeAuthorizer,
        transfer_certificate::TransferCertificate,
        untag_resource::UntagResource,
        update_account_audit_configuration::UpdateAccountAuditConfiguration,
        update_audit_suppression::UpdateAuditSuppression,
        update_authorizer::UpdateAuthorizer,
        update_billing_group::UpdateBillingGroup,
        update_ca_certificate::UpdateCACertificate,
        update_certificate::UpdateCertificate,
        update_certificate_provider::UpdateCertificateProvider,
        update_custom_metric::UpdateCustomMetric,
        update_dimension::UpdateDimension,
        update_domain_configuration::UpdateDomainConfiguration,
        update_dynamic_thing_group::UpdateDynamicThingGroup,
        update_encryption_configuration::UpdateEncryptionConfiguration,
        update_event_configurations::UpdateEventConfigurations,
        update_fleet_metric::UpdateFleetMetric,
        update_indexing_configuration::UpdateIndexingConfiguration,
        update_job::UpdateJob,
        update_mitigation_action::UpdateMitigationAction,
        update_provisioning_template::UpdateProvisioningTemplate,
        update_role_alias::UpdateRoleAlias,
        update_scheduled_audit::UpdateScheduledAudit,
        update_security_profile::UpdateSecurityProfile,
        update_stream::UpdateStream,
        update_thing::UpdateThing,
        update_thing_group::UpdateThingGroup,
        update_thing_groups_for_thing::UpdateThingGroupsForThing,
        update_thing_type::UpdateThingType,
        update_topic_rule_destination::UpdateTopicRuleDestination,
        validate_security_profile_behaviors::ValidateSecurityProfileBehaviors,
    );
    // The operations binding a member the model admits ABOVE the shared per-value ceiling
    // ([`::service_common::validation::MAX_RESTORED_ECHO`], 16 KiB): `CreatePolicy$policyDocument`
    // and `CreatePolicyVersion$policyDocument` target `PolicyDocument`, `length 0..404600`,
    // and `CreateJob$document` and `CreateJobTemplate$document` target `JobDocument`,
    // `length 0..32768` (`smithy_query(query="shape",shape="PolicyDocument,JobDocument")`;
    // those two are the only string shapes of this model declaring a maximum above that
    // ceiling). They state [`MAX_QUOTED_VALUE`] instead, so a clause about such a member
    // quotes the whole of what the request sent rather than the shared ceiling's prefix.
    serve_quoting_a_large_value!(
        table,
        engine,
        create_job::CreateJob,
        create_job_template::CreateJobTemplate,
        create_policy::CreatePolicy,
        create_policy_version::CreatePolicyVersion,
    );
    table
}
