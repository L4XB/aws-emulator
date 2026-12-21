Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# State the "ARN must name a SAP HANA database of this Region" refusal once instead of in all three resource-permission handlers

_Filed: 2026-12-19T09:37:01Z_
_Operation: PutResourcePermission | Class: maintainability_

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, in `state.rs` itself, the convention it resolves a reference by: ONE place in `crate::state` decides whether a reference names a resource of this Region AND words the refusal, while the error channel stays the handler's — which is why `RegionState::listed_applications` returns `Result<_, ResourceNotFoundException>` and `RegionState::registered_application` returns `Result<_, ValidationException>`, each handler only lifting the refusal into its own modelled variant.

The database-scoped rule the three resource-permission calls share is NOT stated that way. `RegionState::holds_database` answers only a `bool`, so the branch AND the refusal construction (`invalid_database_arn`) are written out a third time in each of `DeleteResourcePermission`, `GetResourcePermission` and `PutResourcePermission`. Three copies of one rule can drift: one of them can come to resolve a target through a different predicate, or to word the refusal with a different member attribution, while the other two keep the old reading — which is exactly the drift the sibling convention exists to prevent, and which this crate's own doc on `holds_database` claims cannot happen ("the same resolution the grant and the read run, so what resolves for one resolves for all").

The fix is the shape the crate already uses for the application rule: a `RegionState::permission_target(region, arn, member_name) -> Result<(), ValidationException>` (or equivalent) in `state.rs` that performs the `holds_database` test and returns the `invalid_database_arn` refusal already worded there, with each handler calling it and lifting the result into its own `ValidationException` variant. Because `invalid_database_arn` already takes the member name as a parameter, the differing attribution (`Some(RESOURCE_ARN_MEMBER)` for the write, `None` for the two others) is carried by the argument, so every response byte and every existing test stays exactly as it is.

## Evidence

The convention this crate states for the same kind of rule — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2467-2478 (`RegionState::registered_application`):

    /// The application of this Region an `ApplicationId` names, or the modelled
    /// `ValidationException` (HTTP 400, [`no_registered_application`]) when the id is
    /// registered in this Region for no application.
    ///
    /// The same convention [`Self::listed_applications`] holds for the 404 family: ONE
    /// rule decides whether an `ApplicationId` names an application registered here and
    /// ONE place words the refusal, while the error channel stays the handler's — each
    /// call that models no `ResourceNotFoundException` lifts what comes back into its own
    /// modelled variant (`DeregisterApplication`, `GetComponent`, `GetDatabase`).

The helper that answers only a bool — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2668-2671:

    pub fn holds_database(&self, region: &str, arn: &str) -> bool {
        self.resolve_database(region, None, None, None, Some(arn))
            .is_some()
    }

Copy 1 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_resource_permission.rs:171-177:

        let region_state = state.region(&region);
        if !region_state.holds_database(&region, &input.resource_arn) {
            return Err(GetResourcePermissionErrorModeled::ValidationException(
                crate::state::invalid_database_arn(None, &input.resource_arn),
            )
            .into());
        }

Copy 2 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/put_resource_permission.rs:204-215:

        if !state
            .region(&region)
            .holds_database(&region, &input.resource_arn)
        {
            return Err(PutResourcePermissionErrorModeled::ValidationException(
                crate::state::invalid_database_arn(
                    Some(RESOURCE_ARN_MEMBER),
                    &input.resource_arn,
                ),
            )
            .into());
        }

Copy 3 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/delete_resource_permission.rs:196-206:

        if !state
            .region(&region)
            .holds_database(&region, &input.resource_arn)
        {
            return Err(
                DeleteResourcePermissionErrorModeled::ValidationException(
                    crate::state::invalid_database_arn(None, &input.resource_arn),
                )
                .into(),
            );
        }

The one place the refusal is already worded — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4159-4165:

    pub fn invalid_database_arn(member_name: Option<&str>, resource_arn: &str) -> ValidationException {
        let stated = format!("Database ARN '{resource_arn}' is not valid");
        validation(match member_name {
            Some(member) => format!("{member}: {stated}"),
            None => stated,
        })
    }

Test coverage that must stay green and unchanged: services/service-com-amazonaws-ssmsap-ssmsap/tests/all/permission_target_scope.rs — `permission_targets_are_the_databases_among_a_registrations_resources` (line 285), whose module doc (lines 6-14) states the rule all three share: "a permission target is one of the SAP HANA databases of this Region's registrations alone ... and every other one is refused by all three with the modelled `ValidationException` (HTTP 400) stating that the ARN is not a valid database ARN"; plus tests/all/resource_permissions.rs, tests/all/resource_permission_reads.rs and tests/all/delete_resource_permission.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs at line 2467 and read the `registered_application` doc: the crate states that ONE place decides the rule and words the refusal, while the error channel stays the handler's.
2. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs at line 2668: `holds_database` answers only a `bool`, so it decides the rule but words no refusal.
3. Open services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_resource_permission.rs:171, src/ops/put_resource_permission.rs:204 and src/ops/delete_resource_permission.rs:196: the same `if !holds_database(...) { return Err(... invalid_database_arn(...)) }` branch is written out three times, once per handler.
4. Note that the only difference between the three copies is the member name passed to `invalid_database_arn`, a parameter that function already takes — so one shared `Result`-returning helper in `state.rs` reproduces all three refusals byte for byte.
5. Run the tests that pin the rule (tests/all/permission_target_scope.rs, tests/all/resource_permissions.rs, tests/all/resource_permission_reads.rs, tests/all/delete_resource_permission.rs): they assert only the wire status, code and message, so collapsing the three copies leaves every one of them passing unchanged.
