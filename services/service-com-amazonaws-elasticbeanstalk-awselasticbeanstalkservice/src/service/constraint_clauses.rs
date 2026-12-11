// SPDX-License-Identifier: CC0-1.0

//! The CLAUSES this service states when it refuses a request's arguments: what each one
//! QUOTES, and the one requirement it applies that the model does not declare.
//!
//! # The rule
//!
//! An AWS constraint-validation message is a strict template built from the REQUEST and
//! the MODEL — `N validation error(s) detected: Value '<value>' at '<member path>' failed
//! to satisfy constraint: <requirement>`, the clauses joined by `; ` — and everything but
//! the value, the member path and the limit is fixed text. Two things about it are not
//! what the framework's own constraint walk produces, and each is applied here:
//!
//! * the value a clause quotes is the caller's own bytes, IN FULL. The walk renders a
//!   value longer than a ceiling of its own as a byte-bounded prefix followed by
//!   `... [<n> bytes]` (`vendor/smithy-schema-server/src/constraints.rs`), which is wire
//!   text AWS never emits: the clause is the one place the server reports the offending
//!   input back, so a caller comparing the echo against what it sent has to find its own
//!   value there, and a value cut short with a synthesized byte count is not one anybody
//!   submitted. A member one character past its `@length` maximum is exactly such a
//!   value.
//! * a request's APPLICATION NAME has to match an expression the model declares no
//!   `@pattern` for ([`APPLICATION_NAME_PATTERN`]), so a name carrying a path separator
//!   is refused — and a name that breaks that expression AND a bound of the same member
//!   is refused for BOTH, the expression first, with the clause count in the envelope's
//!   prefix.
//!
//! The renderings themselves are not this service's own invention: the restored value
//! ([`quoting_the_whole_submitted_value`]) and the order a member's expression is stated
//! in before its other requirements ([`in_pattern_first_order`]) both live in
//! `service_common`, shared with every other emulated service whose recordings show them,
//! so the envelope, the member paths and every requirement sentence cannot drift per
//! crate. What is this service's own is the expression above and the wording of the
//! envelope, which stays where it already is
//! ([`crate::service::EmulatedService::override_refusal`]).
//!
//! # Why a per-operation wrapper
//!
//! Both need the REQUEST, and
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
//! handed the violations ALONE: by then the value the walk elided is gone, and a value
//! that breaks only the unmodelled expression carries no violation at all, so there is
//! nothing in that seam to restate. [`StatedConstraintClauses`] is the layer that has the
//! request: a per-operation wrapper, which re-reads it through the framework's OWN
//! deserializer and constraint walk
//! ([`service_common::validation::refusing_violations_with_echoes`], which owns every
//! bound on what one clause may quote), so it cannot find a different set of violations
//! from the walk behind it. A request it does not refuse is handed to the operation
//! untouched, so the framework still owns the whole deserialize -> validate -> handle ->
//! serialize sequence and every status, code and message it answers with — and the
//! refusal it does state is rendered through this service's own refusal channel, exactly
//! as that walk would have rendered it.
//!
//! # Which operations are served through it
//!
//! EVERY modelled operation. The quoting rule reaches a clause wherever a request can
//! carry a value past the walk's ceiling, and this model's constrained strings are spread
//! across the whole surface — an application name, a version label, a template name, an
//! environment name, a configuration option's `ResourceName`, a tag key or value. An
//! operation whose request breaks no constraint pays nothing for the row: the walk finds
//! no violation and the wrapper hands the request straight to the operation behind it.
//! The expression is applied only by the operations whose input shape carries an
//! application name, which is read off that shape rather than listed here.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::{
    list_of_element, refusing_violations_with_echoes, submitted_request_leaves, SubmittedEcho,
};
use service_common::validation_message::{
    in_pattern_first_order, quoting_the_whole_submitted_value,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    ServerHttpProtocol, Service, Violation, ViolationKind,
};

/// The expression every APPLICATION NAME this service is handed has to match, which the
/// model declares no `@pattern` for.
///
/// OBSERVED: the requirement a refusal of an application name states beside that member's
/// `@length` bounds. An application name is a path segment of the names this service
/// builds from it, so the separator is the one character it cannot carry; the model
/// carries the length bounds alone, which is why the expression is stated here.
pub const APPLICATION_NAME_PATTERN: &str = "[^/]+";

/// The members an application name reaches this service on, as the MODEL spells them: the
/// scalar member every operation that names one application takes, and the list the
/// operation that names several takes, whose ELEMENTS carry the same shape.
///
/// Keyed by the member name rather than by the operation, so the expression is applied
/// wherever that member is carried — in any operation, and at an element of the list as
/// well as at the scalar, exactly as the member's modelled `@length` bounds are.
const APPLICATION_NAME_MEMBERS: [&str; 2] = ["ApplicationName", "ApplicationNames"];

/// [`APPLICATION_NAME_PATTERN`] as a WHOLE-VALUE match, which is how the expression is
/// applied to a name: a value satisfies it only if all of it does, so a name carrying a
/// separator anywhere is outside it.
static APPLICATION_NAME_EXPRESSION: std::sync::LazyLock<::regex::Regex> =
    std::sync::LazyLock::new(|| {
        ::regex::Regex::new(&format!("^(?:{APPLICATION_NAME_PATTERN})$"))
            .expect("the application-name expression is a constant of this crate")
    });

/// Whether `value` is a name the expression above admits.
fn satisfies_the_application_name_pattern(value: &str) -> bool {
    APPLICATION_NAME_EXPRESSION.is_match(value)
}

/// The member paths a clause about an application name is stated at: the member itself,
/// in the spelling the framework's walk builds ([`path::member`]).
fn application_name_paths() -> Vec<String> {
    APPLICATION_NAME_MEMBERS
        .iter()
        .map(|member| path::member(member))
        .collect()
}

/// Whether a clause stated at `path` is about a value carrying an application name: the
/// member itself, or one ELEMENT of the list member, which carries the same shape.
fn carries_an_application_name(paths: &[String], path: &str) -> bool {
    let member = list_of_element(path).unwrap_or(path);
    paths.iter().any(|carried| carried == member)
}

/// Whether `input_schema` declares a member an application name arrives on, which is what
/// decides whether the expression above is applied to a request of that operation at all.
fn reads_an_application_name(input_schema: &Schema) -> bool {
    input_schema.members().iter().any(|member| {
        member
            .member_name()
            .is_some_and(|name| APPLICATION_NAME_MEMBERS.contains(&name))
    })
}

/// One violation per application name of `leaves` outside [`APPLICATION_NAME_PATTERN`],
/// skipping a member whose refusal already states an expression.
///
/// ADDED to what the framework's walk found rather than replacing it: a name outside both
/// the expression and one of its member's bounds broke both requirements, and AWS states
/// every requirement a value broke. The order the clauses are then stated in belongs to
/// [`refusal`].
fn unmodelled_application_name_violations(
    leaves: &[(String, String)],
    stated: &[Violation],
) -> Vec<Violation> {
    let paths = application_name_paths();
    leaves
        .iter()
        .filter(|(path, value)| {
            carries_an_application_name(&paths, path)
                && !satisfies_the_application_name_pattern(value)
        })
        // A member the walk itself reported an expression for states it once: the
        // requirement is the member's, not this layer's, wherever it comes from.
        .filter(|(path, _)| {
            !stated.iter().any(|violation| {
                violation.path == *path && matches!(violation.kind, ViolationKind::Pattern(_))
            })
        })
        .map(|(path, value)| Violation {
            path: path.clone(),
            kind: ViolationKind::Pattern(APPLICATION_NAME_PATTERN.to_string()),
            value: Some(value.clone()),
            sensitive: false,
        })
        .collect()
}

/// How this layer reads one request: the shared collecting walk, bound to ONE operation's
/// input schema.
///
/// Held as a function POINTER rather than reached through a type parameter, exactly as the
/// shared quoting wrapper holds its own
/// ([`service_common::quoted_refusals::QuotedRefusals`]): everything else about stating a
/// refusal is the same work for every operation, so the body below is compiled ONCE
/// instead of once per operation this service serves — which is what keeps the test binary
/// that links every service inside the size an x86-64 release can link.
type Collect = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(Violation, SubmittedEcho)>;

/// How it reads the values a request SUBMITTED, for the one requirement the walk reports
/// nothing about: a value that breaks the unmodelled expression alone carries no
/// violation, so the value is read off the request's own leaves. A function pointer for
/// the reason [`Collect`] is one.
type Read = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(String, String)>;

/// What one operation this layer serves contributes to stating its own refusals: the walk
/// bound to its input schema, and — only where that shape declares a member an
/// application name arrives on — the reading of the request's own leaves.
///
/// Both are read off the operation's own [`Operation`] impl when it is filed ([`serve`]),
/// so neither can drift from the operation behind the wrapper.
#[derive(Debug, Clone, Copy)]
struct ServedOperation {
    collect: Collect,
    /// `None` for an operation whose input carries no application name, which is what
    /// keeps a request of one from being read a second time for a requirement that
    /// cannot apply to it.
    read: Option<Read>,
}

impl ServedOperation {
    /// The two facts about `O`.
    fn of<O: Operation>() -> Self {
        Self {
            collect: refusing_violations_with_echoes::<O>,
            read: reads_an_application_name(O::INPUT_SCHEMA)
                .then_some(submitted_request_leaves::<O> as Read),
        }
    }
}

/// The refusal `req` earns from `served`'s own constraints, with the clauses this module
/// states — or `None` when the request breaks none of them, which leaves it to the
/// operation behind this wrapper.
fn refusal(svc: &dyn Service, req: &RtRequest, served: &ServedOperation) -> Option<RtResponse> {
    let definition = svc.definition();
    let protocol = definition.protocol();
    let mut violations: Vec<Violation> = (served.collect)(protocol, req)
        .into_iter()
        .map(|(violation, echo)| quoting_the_whole_submitted_value(violation, &echo))
        .collect();
    if let Some(read) = served.read {
        let leaves = read(protocol, req);
        let added = unmodelled_application_name_violations(&leaves, &violations);
        violations.extend(added);
    }
    if violations.is_empty() {
        return None;
    }
    // One member's EXPRESSION is stated before that member's bounds, with the members
    // themselves left where the walk found them.
    let ordered: Vec<Violation> = in_pattern_first_order(&violations)
        .into_iter()
        .cloned()
        .collect();
    // The service's own wording, asked exactly as the framework's walk asks it, so a
    // refusal this wrapper renders and one the walk renders cannot differ in anything but
    // the clauses above.
    let chosen = svc.override_refusal(&Refusal::Invalid(ordered.clone()));
    // The status and the wire envelope stay with the framework's own refusal channel,
    // which is what the walk behind this wrapper would have answered through.
    Some(definition.refusal_response(ProtocolError::Invalid(ordered), chosen, req))
}

/// One modelled operation, served with every constraint clause of its refusals stated the
/// way AWS states one.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is
/// the one the generated routing table names for the same key, built from the SAME shared
/// engine.
///
/// The cost is DELIBERATE: a refused request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation. A request that satisfies the model is read once more here and then served
/// untouched.
///
/// The operation behind it is held ERASED, for the reason [`ServedOperation`] holds
/// function pointers: nothing this wrapper does is about which type carried the request,
/// so it is ONE type and its body is compiled once rather than once for each of this
/// service's operations.
struct StatedConstraintClauses {
    operation: Box<dyn ErasedOperation>,
    served: ServedOperation,
}

impl StatedConstraintClauses {
    /// Wrap one operation, already constructed from the shared engine.
    fn new<Op: Operation + ErasedOperation + 'static>(operation: Op) -> Self {
        Self {
            operation: Box::new(operation),
            served: ServedOperation::of::<Op>(),
        }
    }
}

impl ErasedOperation for StatedConstraintClauses {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is
            // rendered through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that
            // await would make this future non-`Send`.
            if let Some(response) = refusal(svc, req, &self.served) {
                return response;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Serve one already-constructed operation behind the wrapper, filed under the operation's
/// own [`Operation::NAME`] — the model-derived key the generated routing table uses, so a
/// wrapped operation cannot land under a key the protocol never resolves.
fn serve<O: Operation + ErasedOperation + 'static>(table: &mut OperationRoutingTable, operation: O) {
    table.add_operation(O::NAME, Box::new(StatedConstraintClauses::new(operation)));
}

/// File each named operation, constructed from the shared engine, through [`serve`].
macro_rules! stating_constraint_clauses {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            serve(
                $table,
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the wrapper above.
///
/// A COMPLETE table: the generated routing table stays the fallback (see
/// [`crate::service::query_error_envelope`]), so an operation this list does not name is
/// still served — unwrapped — rather than unreachable.
pub fn table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    stating_constraint_clauses!(
        &mut table, engine,
        abort_environment_update::AbortEnvironmentUpdate,
        apply_environment_managed_action::ApplyEnvironmentManagedAction,
        associate_environment_operations_role::AssociateEnvironmentOperationsRole,
        check_dns_availability::CheckDNSAvailability,
        compose_environments::ComposeEnvironments,
        create_application::CreateApplication,
        create_application_version::CreateApplicationVersion,
        create_configuration_template::CreateConfigurationTemplate,
        create_environment::CreateEnvironment,
        create_platform_version::CreatePlatformVersion,
        create_storage_location::CreateStorageLocation,
        delete_application::DeleteApplication,
        delete_application_version::DeleteApplicationVersion,
        delete_configuration_template::DeleteConfigurationTemplate,
        delete_environment_configuration::DeleteEnvironmentConfiguration,
        delete_platform_version::DeletePlatformVersion,
        describe_account_attributes::DescribeAccountAttributes,
        describe_application_versions::DescribeApplicationVersions,
        describe_applications::DescribeApplications,
        describe_configuration_options::DescribeConfigurationOptions,
        describe_configuration_settings::DescribeConfigurationSettings,
        describe_environment_health::DescribeEnvironmentHealth,
        describe_environment_managed_action_history::DescribeEnvironmentManagedActionHistory,
        describe_environment_managed_actions::DescribeEnvironmentManagedActions,
        describe_environment_resources::DescribeEnvironmentResources,
        describe_environments::DescribeEnvironments,
        describe_events::DescribeEvents,
        describe_instances_health::DescribeInstancesHealth,
        describe_platform_version::DescribePlatformVersion,
        disassociate_environment_operations_role::DisassociateEnvironmentOperationsRole,
        list_available_solution_stacks::ListAvailableSolutionStacks,
        list_platform_branches::ListPlatformBranches,
        list_platform_versions::ListPlatformVersions,
        list_tags_for_resource::ListTagsForResource,
        rebuild_environment::RebuildEnvironment,
        request_environment_info::RequestEnvironmentInfo,
        restart_app_server::RestartAppServer,
        retrieve_environment_info::RetrieveEnvironmentInfo,
        swap_environment_cnam_es::SwapEnvironmentCNAMEs,
        terminate_environment::TerminateEnvironment,
        update_application::UpdateApplication,
        update_application_resource_lifecycle::UpdateApplicationResourceLifecycle,
        update_application_version::UpdateApplicationVersion,
        update_configuration_template::UpdateConfigurationTemplate,
        update_environment::UpdateEnvironment,
        update_tags_for_resource::UpdateTagsForResource,
        validate_configuration_settings::ValidateConfigurationSettings,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// This service's own Smithy model, as the shape map a member's target is read from.
    fn model() -> ::serde_json::Value {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        ::serde_json::from_str(&text).expect("a Smithy JSON AST model")
    }

    /// The shape id of the string shape an application name is modelled as.
    const APPLICATION_NAME_SHAPE: &str = "com.amazonaws.elasticbeanstalk#ApplicationName";

    /// Every operation the service shape BINDS, read off the model rather than written
    /// out here, so the table above cannot drift from it: an operation left out of the
    /// table fails this test instead of silently falling back to the generated one.
    #[test]
    fn every_modelled_operation_is_served_behind_the_wrapper() {
        let model = model();
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        let service = shapes
            .values()
            .find(|shape| shape["type"] == "service")
            .expect("the model's service shape");
        let modelled: Vec<String> = service["operations"]
            .as_array()
            .expect("the operations the service binds")
            .iter()
            .filter_map(|bound| bound["target"].as_str())
            // The routing key the protocol resolves is the operation's shape NAME, the
            // last segment of its shape id.
            .filter_map(|target| target.split('#').next_back())
            .map(::std::string::ToString::to_string)
            .collect();
        let table = table(&Arc::new(()));
        assert!(
            modelled.len() > 40,
            "expected the model to bind this service's whole surface, got {} operation(s)",
            modelled.len()
        );
        for name in &modelled {
            assert!(
                table.get(name).is_some(),
                "case {name:?}: expected the operation to be served behind the wrapper"
            );
        }
        for name in ["Nonesuch", "DescribeApplication", "CreateEnvironments"] {
            assert!(
                table.get(name).is_none(),
                "case {name:?}: expected no row for a name this service does not model"
            );
        }
    }

    /// RULE: the expression is applied wherever the application-name SHAPE is carried, so
    /// the members named above are exactly the members of this model that target it —
    /// directly, or through the list whose elements do.
    #[test]
    fn the_named_members_are_the_ones_that_carry_the_modelled_shape() {
        let model = model();
        let shapes = model["shapes"].as_object().expect("the model's shapes");
        // The list shapes whose ELEMENTS are application names: a member targeting one of
        // these carries the shape as much as a member targeting it directly does.
        let lists: Vec<&String> = shapes
            .iter()
            .filter(|(_, shape)| {
                shape["type"] == "list" && shape["member"]["target"] == APPLICATION_NAME_SHAPE
            })
            .map(|(id, _)| id)
            .collect();
        let mut carrying: Vec<String> = Vec::new();
        for shape in shapes.values() {
            let Some(members) = shape["members"].as_object() else {
                continue;
            };
            for (name, member) in members {
                let target = member["target"].as_str().unwrap_or_default();
                if target == APPLICATION_NAME_SHAPE || lists.iter().any(|list| *list == target) {
                    carrying.push(name.clone());
                }
            }
        }
        assert!(
            !carrying.is_empty(),
            "expected the model to declare members carrying {APPLICATION_NAME_SHAPE:?}"
        );
        for name in &carrying {
            assert!(
                APPLICATION_NAME_MEMBERS.contains(&name.as_str()),
                "case {name:?}: a member carrying the application-name shape must be one the \
                 expression is applied to, which are {APPLICATION_NAME_MEMBERS:?}"
            );
        }
        for named in APPLICATION_NAME_MEMBERS {
            assert!(
                carrying.iter().any(|name| name == named),
                "case {named:?}: expected the named member to carry the application-name shape, \
                 the model's carriers are {carrying:?}"
            );
        }
    }

    /// RULE: a value satisfies the expression only if ALL of it does, and the clause is
    /// stated at the member the value arrived on — the scalar or one element of the list.
    ///
    /// The rows span what the rule generalises over: where the separator sits in the
    /// value, the empty value, names made only of the characters the expression admits,
    /// and the two positions an application name is carried at.
    #[test]
    fn an_application_name_is_held_to_the_whole_value_expression() {
        // (case, the value, whether the expression admits it)
        let values: [(&str, &str, bool); 8] = [
            ("an ordinary name", "my-app", true),
            ("a name of one character", "a", true),
            ("a name carrying dots and underscores", "teardown_app.v2", true),
            ("a name of the longest modelled length", LONG_NAME.as_str(), true),
            ("the empty name", "", false),
            ("a separator between two segments", "a/b", false),
            ("a leading separator", "/app", false),
            ("a trailing separator", "app/", false),
        ];
        for (case, value, admitted) in values {
            let actual = satisfies_the_application_name_pattern(value);
            assert_eq!(
                actual, admitted,
                "case {case:?}: expected the expression to admit {value:?} == {admitted}, got \
                 {actual}"
            );
        }

        let paths = application_name_paths();
        // (case, the member path a clause is stated at, whether it carries a name)
        let positions: [(&str, &str, bool); 5] = [
            ("the scalar member", "applicationName", true),
            ("one element of the list member", "applicationNames.1.member", true),
            ("a later element of the list member", "applicationNames.7.member", true),
            ("another member of the same request", "versionLabel", false),
            ("a member inside another list's element", "options.1.member.resourceName", false),
        ];
        for (case, path, carried) in positions {
            let actual = carries_an_application_name(&paths, path);
            assert_eq!(
                actual, carried,
                "case {case:?}: expected {path:?} to carry an application name == {carried}, got \
                 {actual}"
            );
        }
    }

    /// 100 characters, the modelled maximum of the application-name shape.
    static LONG_NAME: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| "n".repeat(100));

    /// RULE: the expression adds one clause per application name outside it, and none for
    /// a member whose refusal already states an expression.
    #[test]
    fn one_member_states_its_expression_once() {
        let length = Violation {
            path: "applicationName".to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        };
        let pattern = Violation {
            kind: ViolationKind::Pattern(APPLICATION_NAME_PATTERN.to_string()),
            ..length.clone()
        };
        /// One row: the leaves the request carried, the violations already stated, and
        /// how many clauses the expression adds.
        struct AddedCase {
            case: &'static str,
            leaves: Vec<(String, String)>,
            stated: Vec<Violation>,
            added: usize,
        }

        let rows: [AddedCase; 5] = [
            AddedCase {
                case: "a name outside the expression and its length floor",
                leaves: vec![("applicationName".to_string(), String::new())],
                stated: vec![length.clone()],
                added: 1,
            },
            AddedCase {
                case: "a name whose expression is stated already",
                leaves: vec![("applicationName".to_string(), String::new())],
                stated: vec![length.clone(), pattern],
                added: 0,
            },
            AddedCase {
                case: "a name the expression admits",
                leaves: vec![("applicationName".to_string(), "my-app".to_string())],
                stated: Vec::new(),
                added: 0,
            },
            AddedCase {
                case: "two elements of the list outside the expression",
                leaves: vec![
                    ("applicationNames.1.member".to_string(), "a/b".to_string()),
                    ("applicationNames.2.member".to_string(), "ok".to_string()),
                    ("applicationNames.3.member".to_string(), "/c".to_string()),
                ],
                stated: Vec::new(),
                added: 2,
            },
            AddedCase {
                case: "another member carrying a separator",
                leaves: vec![("versionLabel".to_string(), "v/1".to_string())],
                stated: Vec::new(),
                added: 0,
            },
        ];
        for AddedCase {
            case,
            leaves,
            stated,
            added: expected,
        } in rows
        {
            let added = unmodelled_application_name_violations(&leaves, &stated);
            assert_eq!(
                added.len(),
                expected,
                "case {case:?}: expected {expected} added clause(s), got {added:?}"
            );
            for violation in &added {
                assert_eq!(
                    violation.kind,
                    ViolationKind::Pattern(APPLICATION_NAME_PATTERN.to_string()),
                    "case {case:?}: expected the added clause to state the expression, got {:?}",
                    violation.kind
                );
            }
        }
    }

    /// RULE: the expression is applied by the operations whose input shape carries an
    /// application name, and by no others, which is read off the shape.
    #[test]
    fn only_an_input_that_carries_a_name_reads_the_requests_leaves() {
        // (case, the input schema, whether the expression can apply to it)
        let rows: [(&str, &Schema, bool); 5] = [
            (
                "an input naming one application",
                crate::ops::types::COMPOSE_ENVIRONMENTS_INPUT_SCHEMA,
                true,
            ),
            (
                "an input naming several applications",
                crate::ops::types::DESCRIBE_APPLICATIONS_INPUT_SCHEMA,
                true,
            ),
            (
                "an input naming an application beside other members",
                crate::ops::types::DESCRIBE_CONFIGURATION_OPTIONS_INPUT_SCHEMA,
                true,
            ),
            (
                "an input that names no application",
                crate::ops::types::LIST_PLATFORM_VERSIONS_INPUT_SCHEMA,
                false,
            ),
            (
                "an input that names an environment alone",
                crate::ops::types::DESCRIBE_ENVIRONMENT_MANAGED_ACTIONS_INPUT_SCHEMA,
                false,
            ),
        ];
        for (case, schema, expected) in rows {
            let actual = reads_an_application_name(schema);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected reads_an_application_name == {expected}, got {actual}"
            );
        }
    }
}
