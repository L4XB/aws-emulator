// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused BEFORE any handler ran:
//! a `@required` member the request omitted, and a value the model's own constraints
//! refuse.
//!
//! Both are found while the request is read and walked, so the framework answers
//! them in its own refusal body — an error code and a `message` member — under the
//! code `ValidationException`.
//!
//! This service answers a REFUSED VALUE differently: whatever the operation, a value
//! a modelled constraint will not admit is answered in the operation's own
//! `InvalidParameterValueException` ("One or more parameter values are not valid.",
//! `@httpError` 400), whose one member is `Message`. The request's STRUCTURE is
//! answered before its values — a `@required` member the request omitted keeps the
//! `ValidationException` the operation's model declares, and is restated here only
//! for the operations whose model declares none, where `InvalidParameterValueException`
//! is the one client error the model leaves them
//! (`smithy_query(query="digest")` lists each operation's errors).
//!
//! A COLLECTION outside the `@length` the model publishes for it is answered the same
//! way even on an operation whose model declares no `InvalidParameterValueException` at
//! all: that refusal is a caller-supplied parameter value outside a published bound,
//! which is the class this service reports as one. Its clause is the model's own
//! constraint report over the collection the REQUEST carried, because a `@length` on a
//! collection is checked ON THE MEMBER, before the walk descends into the elements, so
//! the only value that walk itself has for the clause is a summary of the collection's
//! SIZE — a value no caller sent ([`RefusalScope::QuotedCollections`]).
//!
//! The sentence states which parameter was refused, in the words of the layer that
//! judges that parameter:
//!
//! * a member the request omitted — `Required parameter <member> must not be null.`
//! * an ARN at a parameter that identifies a resource — `Invalid <resource> ARN
//!   <value>.`, the sentence that parameter's resource is named by
//!   ([`crate::state::arn_parameter_message`])
//! * a value outside the `@pattern` or the `@length` the member's own shape
//!   publishes — the model's own constraint report, `1 validation error detected:
//!   Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>`,
//!   whose requirement is the pattern source or the length bound the value broke
//! * any other parameter of the request — `Invalid parameter value <value> for
//!   <member>`, whatever the DEPTH the refused value sits at: a member inside a
//!   structure, a list element or a map entry the request carried is named by the
//!   full path the framework's walk spells for it (a list index plus the collection
//!   step plus the member name), and the sentence is the same one
//! * a COLLECTION outside its published `@length` — the model's own constraint
//!   report, `1 validation error detected: Value '<value>' at '<member path>'
//!   failed to satisfy constraint: <requirement>`, over the collection the request
//!   carried, rendered as `[<element>, …]` for a list and `{<key>=<value>, …}` for
//!   a map
//!
//! Each is fixed text around the member's own wire name and the value the request
//! carried.
//!
//! The refusal hook ([`crate::service::EmulatedService::override_refusal`]) can
//! reword such a refusal but not RESHAPE it: it chooses a code and a sentence, and
//! the framework writes them into its own body, whose prose member is `message`
//! rather than the `Message` the model declares. So the refusal is made HERE
//! instead, where the modelled shape itself is serialized through the model's own
//! schema — the same path a handler-raised `InvalidParameterValueException` takes,
//! and therefore the same body.
//!
//! Everything else about the request is left exactly as it was: one that breaks no
//! modelled rule is handed to the generated operation, which runs the whole
//! framework sequence (deserialize, validate, handle, serialize) over the same
//! bytes, and a failure that is not a refusal at all — a body the codec cannot read,
//! a member whose JSON type the modelled one cannot be read from — keeps the
//! framework's own answer, because no modelled rule was broken by it.

use std::collections::HashMap;
use std::marker::PhantomData;

/// Keeps the table below keyed to the model: which code each operation answers a
/// pre-handler refusal under, driven through the router.
#[cfg(test)]
mod scope_tests;

/// The clause a collection outside its published `@length` earns, driven through the
/// router: the collection the request carried rather than a summary of its size.
#[cfg(test)]
mod quoted_collection_tests;

/// The report a value outside the `@pattern` or the `@length` its member publishes
/// earns, driven through the router, beside the refusals this service words itself.
#[cfg(test)]
mod published_bound_tests;

use ::aws_smithy_schema::{Schema, ShapeType};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
    Violation, ViolationKind,
};

use crate::ops::types::InvalidParameterValueException;

/// The wire error code a refused value is answered with, whatever the operation, and
/// the code an omitted member is answered with on an operation that models no
/// `ValidationException`.
const INVALID_PARAMETER_VALUE_EXCEPTION: &str = "InvalidParameterValueException";

/// `InvalidParameterValueException`'s modelled `@httpError`
/// (`smithy_query(query="shape",shape="InvalidParameterValueException")`).
const INVALID_PARAMETER_VALUE_STATUS: u16 = 400;

/// Which refusals an operation's own model lets this service state.
#[derive(Clone, Copy, Debug)]
enum RefusalScope {
    /// The model declares no `ValidationException`, so
    /// `InvalidParameterValueException` is the only client error the operation can
    /// answer a bad request with: every refusal found before the handler ran — an
    /// omitted `@required` member included — is stated here.
    EveryRefusal,
    /// The model declares both. The request's structure is answered before its
    /// values, so an omitted `@required` member keeps the framework's
    /// `ValidationException` — which this operation declares — and only a value a
    /// modelled constraint refuses is stated here.
    RefusedValues,
    /// The model declares `ValidationException` and no
    /// `InvalidParameterValueException`, so every refusal keeps the framework's own
    /// answer EXCEPT the one class this service reports as a parameter value outside
    /// a published bound whatever the operation: a COLLECTION outside the `@length`
    /// the model publishes for it. The request's structure is answered before its
    /// values here too.
    QuotedCollections,
}

/// The sentence for a `@required` member the request omitted: fixed text around the
/// one variable part, the member's own wire name. The one the handlers' own guards
/// state too ([`crate::state::absent_parameter_message`]).
fn absent_member_message(member: &str) -> String {
    crate::state::absent_parameter_message(member)
}

/// The sentence for a value a modelled constraint refuses: fixed text around the
/// value the request carried and the member that carried it. The one the handlers'
/// own catalog guards state too ([`crate::state::invalid_parameter_value_message`]).
fn invalid_value_message(member: &str, value: &str) -> String {
    crate::state::invalid_parameter_value_message(member, value)
}

/// The model's own constraint report over one refused value: the clause the
/// framework's walk wrote for it, in the envelope AWS reports a constraint in.
///
/// Both halves come from outside this file — the clause from the framework's own walk
/// (the member path, the value and the requirement), the envelope from
/// [`::service_common::validation_message::envelope_over`] — so a report this service
/// states cannot drift from the one any other service states.
fn constraint_report(violation: &Violation) -> String {
    let clause = violation.message();
    ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause))
        .unwrap_or(clause)
}

/// Whether `path` names a member the operation's input declares as a COLLECTION, read
/// off that input's own schema — the member list the framework's path speller spells
/// the clause's path from — so no clause is classified by the text of its value.
///
/// Every collection this service's model BOUNDS is a member of an operation's input
/// itself (`smithy_query(query="shape",shape="AllowedOperationList,MaxSize3StringList")`,
/// the model's two `@length`-bearing collections), so reading the input's own members
/// places every clause a collection's own `@length` can raise.
fn collection_member(input_schema: &Schema, path: &str) -> bool {
    input_schema.members().iter().any(|member| {
        member.member_name().is_some_and(|name| {
            ::aws_smithy_schema_server::constraints::path::member(name) == path
        }) && matches!(member.shape_type(), ShapeType::List | ShapeType::Map)
    })
}

/// `violation` with the COLLECTION the request carried in the value half of its
/// clause, or `None` when it is not a clause about a collection member's own
/// `@length`.
///
/// A `@length` on a collection is checked ON THE MEMBER, before the walk descends into
/// the elements, so the only value that walk has for the clause is a summary of the
/// collection's SIZE (`<n> items`) — a value no caller sent, where AWS states the
/// collection itself. The collection the request carried is restored by the walk that
/// collected the violation
/// ([`::service_common::validation::refusing_violations`], which rebuilds it from the
/// elements it recorded), and an EMPTY one — which has no element to rebuild from, and
/// whose rendering the summary determines on its own — by
/// [`::service_common::validation_message::quoting_an_empty_submitted_collection`]. The
/// rendering and every bound on what one clause may quote are theirs, so this service
/// cannot quote one collection differently from any other.
fn quoted_collection(violation: &Violation, input_schema: &Schema) -> Option<Violation> {
    if !matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) || !collection_member(input_schema, &violation.path)
    {
        return None;
    }
    Some(
        ::service_common::validation_message::quoting_an_empty_submitted_collection(
            violation.clone(),
        ),
    )
}

/// How this service states the first violation of `violations` it has words for, or
/// `None` when it has words for none of them and the framework answers the request.
///
/// The shape carries ONE `Message`, so one violation is stated: the parameter the
/// walk refused first, which the request has to be fixed at before any later one can
/// be reached. An omitted `@required` member found anywhere in the request leaves the
/// WHOLE refusal to the framework under [`RefusalScope::RefusedValues`] and
/// [`RefusalScope::QuotedCollections`]: the structure of a request is answered before
/// its values, so a request missing a member is never answered as a refused value.
///
/// `input_schema` is the operation's own input schema, which is what says whether the
/// member a clause names is a collection.
fn stated(
    violations: &[Violation],
    input_schema: &Schema,
    scope: RefusalScope,
) -> Option<String> {
    let omitted =
        |violation: &Violation| matches!(violation.kind, ViolationKind::MissingRequiredMember);
    if matches!(
        scope,
        RefusalScope::RefusedValues | RefusalScope::QuotedCollections
    ) && violations.iter().any(omitted)
    {
        return None;
    }
    violations
        .iter()
        .find_map(|violation| stated_violation(violation, input_schema, scope))
}

/// How this service states `violation`, or `None` when it carries nothing to state
/// it with.
///
/// `violation.path` is the member's lowerCamel wire name, spelled by the framework's
/// own path speller (`aws_smithy_schema_server::constraints::path`) and prefixed by
/// an enclosing member for one nested inside a request structure; `violation.value`
/// is the value the request carried at that member, restored to the submitted bytes
/// by [`::service_common::validation::refusing_violations`].
///
/// A violation of a `@sensitive` member is left to the framework, whose own wording
/// states the requirement without echoing the value: this service's sentence for a
/// refused value is built AROUND that value, so there is no way to state it here
/// without disclosing one.
fn stated_violation(
    violation: &Violation,
    input_schema: &Schema,
    scope: RefusalScope,
) -> Option<String> {
    if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
        return matches!(scope, RefusalScope::EveryRefusal)
            .then(|| absent_member_message(&violation.path));
    }
    if violation.sensitive {
        return None;
    }
    // A collection outside its published `@length` is a caller-supplied value outside
    // a bound the model publishes, which is what this service reports as a refused
    // parameter value — whatever the operation, and so whatever its own error list.
    // The clause is the model's own report, because the collection it quotes is no
    // scalar the per-parameter sentence could name.
    if let Some(quoted) = quoted_collection(violation, input_schema) {
        return Some(constraint_report(&quoted));
    }
    // Every OTHER refusal of an operation whose model declares no
    // `InvalidParameterValueException` keeps the framework's own answer, under the
    // `ValidationException` that operation does declare.
    if matches!(scope, RefusalScope::QuotedCollections) {
        return None;
    }
    let value = violation.value.as_deref()?;
    // An ARN at a parameter that identifies a resource: the sentence the handlers
    // state for one that resolves to nothing, because both say the ARN names no such
    // resource.
    if let Some(sentence) = crate::state::arn_parameter_message(&violation.path, value) {
        return Some(sentence);
    }
    // A value outside the `@length` or the `@pattern` the member's own shape
    // publishes is reported as the model's own constraint report: the count
    // envelope, the value quoted, the member path, and the requirement the value
    // broke — the pattern source or the length bound. The classes this service
    // judges ITSELF keep the per-parameter sentence below, because nothing
    // published states them: an enumerated value set, a numeric range, and an ARN
    // at a parameter that names a resource (answered above).
    if published_bound(violation) {
        return Some(constraint_report(violation));
    }
    // Every other refused value is stated as the parameter it arrived at, at whatever
    // depth: the path the walk spelled for it names that member in full — nested
    // steps, list index and collection step included — and the sentence is the same
    // whether the member sits at the request's own surface or inside a structure,
    // list or map it carried.
    Some(invalid_value_message(&violation.path, value))
}

/// Whether `violation` is a value outside a bound the MODEL publishes for the member
/// that carried it: its `@pattern` or either end of its `@length`.
///
/// Those two constraint classes state a requirement the model itself publishes — the
/// expression the value had to match, the length it had to keep — so the refusal can
/// report WHICH requirement was broken, which is what the constraint report carries.
/// The remaining classes ([`ViolationKind`]'s enumerated value set and its numeric
/// bounds) are the ones this service judges as a parameter value of its own.
fn published_bound(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::Pattern(_) | ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    )
}

/// One wrapper per operation this service states a pre-handler refusal of, keyed by
/// the name the model names that operation by ([`Operation::NAME`], the same key the
/// generated routing table uses), and carrying which refusals that operation's own
/// error list lets this service state ([`RefusalScope`]).
///
/// Built once when the service is constructed, never per request; each entry is one
/// discriminant, so this is a table of NAMES rather than a second set of operations —
/// the operation that serves a request is still the one the generated table built
/// from the shared engine.
///
/// An operation absent from the table is one whose model declares no
/// `InvalidParameterValueException` and no collection the model bounds, so there is no
/// refusal of it for this service to state: it keeps the framework's own answer.
pub(crate) fn modelled_refusal_table<Eng: Send + Sync + 'static>(
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut wrappers: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();

    // The operations whose model declares no `ValidationException`: every refusal
    // found before the handler ran is stated as this service's own.
    let every = RefusalScope::EveryRefusal;
    register::<crate::ops::create_license_configuration::CreateLicenseConfiguration<Eng>>(
        &mut wrappers,
        every,
    );
    register::<crate::ops::delete_license_configuration::DeleteLicenseConfiguration<Eng>>(
        &mut wrappers,
        every,
    );
    register::<crate::ops::get_license_configuration::GetLicenseConfiguration<Eng>>(
        &mut wrappers,
        every,
    );
    register::<crate::ops::get_license_conversion_task::GetLicenseConversionTask<Eng>>(
        &mut wrappers,
        every,
    );
    register::<
        crate::ops::list_associations_for_license_configuration::ListAssociationsForLicenseConfiguration<Eng>,
    >(&mut wrappers, every);
    register::<
        crate::ops::list_failures_for_license_configuration_operations::ListFailuresForLicenseConfigurationOperations<Eng>,
    >(&mut wrappers, every);
    register::<crate::ops::list_license_configurations::ListLicenseConfigurations<Eng>>(
        &mut wrappers,
        every,
    );
    register::<
        crate::ops::list_license_configurations_for_organization::ListLicenseConfigurationsForOrganization<Eng>,
    >(&mut wrappers, every);
    register::<crate::ops::list_license_conversion_tasks::ListLicenseConversionTasks<Eng>>(
        &mut wrappers,
        every,
    );
    register::<
        crate::ops::list_license_specifications_for_resource::ListLicenseSpecificationsForResource<Eng>,
    >(&mut wrappers, every);
    register::<crate::ops::list_license_versions::ListLicenseVersions<Eng>>(&mut wrappers, every);
    register::<crate::ops::list_resource_inventory::ListResourceInventory<Eng>>(
        &mut wrappers,
        every,
    );
    register::<crate::ops::list_usage_for_license_configuration::ListUsageForLicenseConfiguration<Eng>>(
        &mut wrappers,
        every,
    );
    register::<crate::ops::update_license_configuration::UpdateLicenseConfiguration<Eng>>(
        &mut wrappers,
        every,
    );
    register::<
        crate::ops::update_license_specifications_for_resource::UpdateLicenseSpecificationsForResource<Eng>,
    >(&mut wrappers, every);

    // Every other operation that declares `InvalidParameterValueException` declares
    // `ValidationException` beside it: a refused VALUE is stated as this service's
    // own, and an omitted member keeps the framework's.
    let values = RefusalScope::RefusedValues;
    register::<crate::ops::accept_grant::AcceptGrant<Eng>>(&mut wrappers, values);
    register::<crate::ops::check_in_license::CheckInLicense<Eng>>(&mut wrappers, values);
    register::<crate::ops::checkout_borrow_license::CheckoutBorrowLicense<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::checkout_license::CheckoutLicense<Eng>>(&mut wrappers, values);
    register::<crate::ops::create_grant::CreateGrant<Eng>>(&mut wrappers, values);
    register::<crate::ops::create_grant_version::CreateGrantVersion<Eng>>(&mut wrappers, values);
    register::<crate::ops::create_license::CreateLicense<Eng>>(&mut wrappers, values);
    register::<crate::ops::create_license_asset_group::CreateLicenseAssetGroup<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::create_license_asset_ruleset::CreateLicenseAssetRuleset<Eng>>(
        &mut wrappers,
        values,
    );
    register::<
        crate::ops::create_license_conversion_task_for_resource::CreateLicenseConversionTaskForResource<Eng>,
    >(&mut wrappers, values);
    register::<
        crate::ops::create_license_manager_report_generator::CreateLicenseManagerReportGenerator<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::delete_grant::DeleteGrant<Eng>>(&mut wrappers, values);
    register::<crate::ops::delete_license::DeleteLicense<Eng>>(&mut wrappers, values);
    register::<crate::ops::delete_license_asset_group::DeleteLicenseAssetGroup<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::delete_license_asset_ruleset::DeleteLicenseAssetRuleset<Eng>>(
        &mut wrappers,
        values,
    );
    register::<
        crate::ops::delete_license_manager_report_generator::DeleteLicenseManagerReportGenerator<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::extend_license_consumption::ExtendLicenseConsumption<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::get_grant::GetGrant<Eng>>(&mut wrappers, values);
    register::<crate::ops::get_license::GetLicense<Eng>>(&mut wrappers, values);
    register::<crate::ops::get_license_asset_group::GetLicenseAssetGroup<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::get_license_asset_ruleset::GetLicenseAssetRuleset<Eng>>(
        &mut wrappers,
        values,
    );
    register::<
        crate::ops::get_license_manager_report_generator::GetLicenseManagerReportGenerator<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::get_license_usage::GetLicenseUsage<Eng>>(&mut wrappers, values);
    register::<
        crate::ops::list_assets_for_license_asset_group::ListAssetsForLicenseAssetGroup<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::list_distributed_grants::ListDistributedGrants<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::list_license_asset_groups::ListLicenseAssetGroups<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::list_license_asset_rulesets::ListLicenseAssetRulesets<Eng>>(
        &mut wrappers,
        values,
    );
    register::<
        crate::ops::list_license_manager_report_generators::ListLicenseManagerReportGenerators<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::list_licenses::ListLicenses<Eng>>(&mut wrappers, values);
    register::<crate::ops::list_received_grants::ListReceivedGrants<Eng>>(&mut wrappers, values);
    register::<
        crate::ops::list_received_grants_for_organization::ListReceivedGrantsForOrganization<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::list_received_licenses::ListReceivedLicenses<Eng>>(
        &mut wrappers,
        values,
    );
    register::<
        crate::ops::list_received_licenses_for_organization::ListReceivedLicensesForOrganization<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::list_tags_for_resource::ListTagsForResource<Eng>>(&mut wrappers, values);
    register::<crate::ops::reject_grant::RejectGrant<Eng>>(&mut wrappers, values);
    register::<crate::ops::tag_resource::TagResource<Eng>>(&mut wrappers, values);
    register::<crate::ops::untag_resource::UntagResource<Eng>>(&mut wrappers, values);
    register::<crate::ops::update_license_asset_group::UpdateLicenseAssetGroup<Eng>>(
        &mut wrappers,
        values,
    );
    register::<crate::ops::update_license_asset_ruleset::UpdateLicenseAssetRuleset<Eng>>(
        &mut wrappers,
        values,
    );
    register::<
        crate::ops::update_license_manager_report_generator::UpdateLicenseManagerReportGenerator<Eng>,
    >(&mut wrappers, values);
    register::<crate::ops::update_service_settings::UpdateServiceSettings<Eng>>(
        &mut wrappers,
        values,
    );

    // The operations whose model declares NO `InvalidParameterValueException` but
    // whose input declares a collection the model bounds: `CreateToken` and
    // `GetAccessToken` each carry `TokenProperties`, targeting `MaxSize3StringList`
    // (`@length` 0..3), the only bounded collection either of them declares
    // (`smithy_query(query="operation",operation="CreateToken,GetAccessToken")`). A
    // collection outside that bound is the one refusal of theirs this service states;
    // every other one keeps the `ValidationException` their model declares.
    let collections = RefusalScope::QuotedCollections;
    register::<crate::ops::create_token::CreateToken<Eng>>(&mut wrappers, collections);
    register::<crate::ops::get_access_token::GetAccessToken<Eng>>(&mut wrappers, collections);
    wrappers
}

/// Register one operation's wrapper under the key the model names that operation by,
/// read off the operation itself so the table cannot be keyed by a hand-typed name
/// that drifts from the model.
fn register<Op: Operation>(
    wrappers: &mut HashMap<&'static str, Box<dyn ErasedOperation>>,
    scope: RefusalScope,
) {
    wrappers.insert(Op::NAME, Box::new(ModelledRefusal::<Op>::new(scope)));
}

/// One modelled operation, served so that a request refused before its handler ran
/// is answered in the operation's own modelled `InvalidParameterValueException`
/// rather than under a code the operation does not declare.
///
/// Holds no engine and no operation instance. It carries the operation TYPE, which is
/// almost all it needs — the input shape to read the request into and the input
/// `Schema` to walk it against — and hands every request it does not refuse to the
/// one operation instance the generated routing table built from the shared engine.
/// There is therefore no second instance of any operation and no second store.
///
/// A request this wrapper does not refuse is READ TWICE, once here and once in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation. That cost is deliberate and bounded by the body limits the framework
/// already enforces; it is what buys the refusal a shape only the handler side could
/// otherwise have.
struct ModelledRefusal<Op> {
    /// Which refusals this operation's own model lets this service state.
    scope: RefusalScope,
    operation: PhantomData<fn() -> Op>,
}

impl<Op> ModelledRefusal<Op> {
    const fn new(scope: RefusalScope) -> Self {
        Self {
            scope,
            operation: PhantomData,
        }
    }
}

impl<Op: Operation> ErasedOperation for ModelledRefusal<Op> {
    /// Everything this wrapper needs the operation TYPE for is decided HERE, before
    /// the future is built, and the future itself is the one [`answered`] returns.
    ///
    /// That split is deliberate: one of these wrappers is registered per operation, so
    /// an `async` body in this position is an async state machine compiled once per
    /// operation of this service. The part that depends on `Op` — reading the request
    /// against that operation's own input shape and schema — is a handful of calls; the
    /// part that does not is the whole answer-or-delegate walk. The walk therefore lives
    /// in one non-generic place and this generic body hands it values.
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        let started = std::time::Instant::now();
        // The protocol is read, used and dropped inside this one block:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the
        // await in [`answered`] would make that future non-`Send`.
        let refused = {
            let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
            // The violations of this request, from the framework's OWN machinery
            // — the protocol's deserializer and the constraint walk over the
            // built input — so this wrapper cannot find a different set from the
            // sequence that follows it, and only the SHAPE and the WORDING of the
            // answer are this service's.
            //
            // The shape carries ONE `Message`, so one violation is stated; which
            // one, and whether this service states it at all, is [`stated`]'s to
            // decide from this operation's own scope and its own input schema.
            let violations = ::service_common::validation::refusing_violations::<Op>(protocol, req);
            stated(&violations, Op::INPUT_SCHEMA, self.scope)
                .and_then(|message| refusal_response(protocol, message, Op::NAME))
        };
        answered(svc, req, ctx, Op::NAME, started, refused)
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the
    /// request's routing key names (the generated table's instance), which is what
    /// the model bakes them on, so wrapping an operation cannot change which schemes
    /// sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// The answer to a request this wrapper has already judged: the refusal it found, or
/// the generated operation's own answer.
///
/// Non-generic on purpose — see [`ModelledRefusal::run`]: this is the whole walk, and
/// it is compiled once for the service rather than once per operation. `operation` is
/// the name the model gives the operation the request named, which is the routing key
/// and the telemetry handle both.
fn answered<'r>(
    svc: &'r dyn Service,
    req: &'r aws_smithy_runtime_api::http::Request,
    ctx: &'r OperationContext<'r>,
    operation: &'static str,
    started: std::time::Instant,
    refused: Option<aws_smithy_runtime_api::http::Response>,
) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
    Box::pin(async move {
        if let Some(response) = refused {
            // The row the framework sequence would have recorded for this
            // request, so a refused one is not a hole in the telemetry series.
            record_refusal(
                ctx,
                operation,
                started.elapsed(),
                INVALID_PARAMETER_VALUE_STATUS,
                INVALID_PARAMETER_VALUE_EXCEPTION,
            );
            return response;
        }
        // Nothing to state: the request is served by the generated operation,
        // which runs the whole framework sequence over the same bytes. Reached
        // through the routing table rather than through `override_operation`,
        // which would route straight back here.
        match svc.definition().routing_table().get(operation) {
            Some(served) => served.run(svc, req, ctx).await,
            // Unreachable in practice: this wrapper is only reachable under the
            // key the generated table registered. Answer the framework's own
            // no-such-operation response rather than inventing one.
            None => svc.definition().routing_error_response(req),
        }
    })
}

/// `message` as this service answers it: the modelled client error, serialized
/// through the model's own schema in the envelope of the protocol the request is
/// served in — the same path a handler-raised `InvalidParameterValueException`
/// takes.
fn refusal_response(
    protocol: &dyn ServerHttpProtocol,
    message: String,
    operation: &'static str,
) -> Option<aws_smithy_runtime_api::http::Response> {
    let refusal = InvalidParameterValueException {
        message: Some(message),
    };
    protocol
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_INVALID_PARAMETER_VALUE_EXCEPTION,
            INVALID_PARAMETER_VALUE_EXCEPTION,
            INVALID_PARAMETER_VALUE_STATUS,
        )
        .map_err(|error| {
            // A refusal that will not serialize leaves the request to the framework,
            // which refuses it in its own envelope — the very divergence this wrapper
            // removes, so it is logged rather than passed over silently.
            ::tracing::warn!(
                operation,
                %error,
                "this service's modelled refusal would not serialize; it falls back \
                 to the framework's own envelope"
            );
        })
        .ok()
}

/// Record the refusal answered above as the operation row the framework sequence
/// would have recorded, so a request refused by the wrapper is not a hole in the
/// telemetry series: the same classification (from the refusal's status and error
/// shape), the same folded handle (this service's signing name and the operation's
/// own name), and the same already-sanitized request metadata. Everything is gated on
/// a client collecting, exactly as the framework gates it.
fn record_refusal(
    ctx: &OperationContext<'_>,
    operation: &'static str,
    latency: std::time::Duration,
    status: u16,
    code: &str,
) {
    if !::emulator_telemetry::recording_active() {
        return;
    }
    let handle = ::emulator_telemetry::OperationHandle::folded(
        ctx.identity().signing_name_static(),
        operation,
    );
    ::emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(::emulator_telemetry::OperationFailure::classify(
            status, code,
        )),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}
