Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 5caf38386b0a27cd66db303a2ca8f92c35a93678

# Deregistration destroys in-flight configuration check runs, contradicting the crate's own "subject gone" outcome

_Filed: 2026-12-09T04:26:10Z_
_Operation: DeregisterApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5caf38386b0a27cd66db303a2ca8f92c35a93678`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states two mutually exclusive rules for what happens to a configuration check run whose application is deregistered before the run finishes.

One side (`RegionState::settle_configuration_check` and the message it builds) says the run SURVIVES the deregistration and settles into the model's failure status explaining that its subject is gone: `None => Err(configuration_check_subject_gone_message(&application_id))`, whose doc comment states the scenario in so many words — "the application it was started against stopped being registered before the run finished".

The other side (`RegionState::deregister_application` -> `forget_configuration_checks_for`, which `DeregisterApplication`'s handler calls) DROPS every configuration check operation filed against that application id, including runs that are still `INPROGRESS`. Because the run is removed, `settle_configuration_check` can never reach its `None` arm: the only way `self.applications.get(&application_id)` returns `None` for a run that is still in the map is for a run to outlive its application, which the deregistration makes impossible.

So the documented ERROR outcome is unreachable, and what a caller actually observes is the opposite: `StartConfigurationChecks` hands back one `ConfigurationCheckOperation$Id` per started check (`start_configuration_checks.rs:252-263`), and if the application is deregistered inside the `TRANSITION_SPAN` window before those runs settle, `GetConfigurationCheckOperation` refuses an id this service itself handed out with `ValidationException` "No configuration check operation with ID <id> exists in this account and Region" (`get_configuration_check_operation.rs:156-169`) — never the ERROR record carrying "Application <id> is no longer registered, ..." that the state module says a run in that situation ends in. `ListSubCheckResults` answers the same id the same way.

One of the two rules has to go; as written the crate ships a dead error path and a documented outcome no caller can ever receive.

## Evidence

Side A — the run is supposed to survive and settle into the failure status, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2223-2228`:
```
        let evaluated = match self.applications.get(&application_id) {
            Some(application) => configuration_check_entry(&check_id)
                .map(|entry| entry.evaluate(application, arn_region(&application.arn)))
                .ok_or_else(|| uncatalogued_configuration_check_message(&check_id)),
            None => Err(configuration_check_subject_gone_message(&application_id)),
        };
```
and the message's own doc, `src/state.rs:4009-4016`:
```
/// Why a configuration check run ended in the model's failure status instead of
/// `SUCCESS`: the application it was started against stopped being registered before the
/// run finished, so the configuration its rules are about no longer exists.
pub fn configuration_check_subject_gone_message(application_id: &str) -> String {
    format!(
        "Application {application_id} is no longer registered, so the rules of this \
         configuration check were not evaluated"
    )
}
```

Side B — the deregistration removes the run, so that arm cannot be reached, `src/state.rs:2262-2267`:
```
    pub fn deregister_application(&mut self, application_id: &str) -> Option<StoredApplication> {
        let application = self.applications.remove(application_id)?;
        let destroyed = application.resource_arns(arn_region(&application.arn));
        self.forget_configuration_checks_for(application_id);
```
and `src/state.rs:3003-3006`:
```
    pub fn forget_configuration_checks_for(&mut self, application_id: &str) {
        self.configuration_check_operations
            .retain(|_, record| record.application_id != application_id);
    }
```
reached from the handler, `src/ops/deregister_application.rs:193-195`:
```
        state
            .region_entry(&region)
            .deregister_application(&input.application_id);
```

What the caller gets instead, `src/ops/get_configuration_check_operation.rs:156-169`:
```
        let Some(check) = state
            .region(&region)
            .configuration_check_operations
            .get(&input.operation_id)
        else {
            return Err(
                GetConfigurationCheckOperationErrorModeled::ValidationException(
                    crate::state::validation(
                        crate::state::no_configuration_check_operation_message(&input.operation_id),
                    ),
                )
```

Test coverage: no test in this crate exercises the contradiction. `grep -r configuration_check_subject_gone_message services/service-com-amazonaws-ssmsap-ssmsap` matches only `src/state.rs:2227` and `src/state.rs:4012` — no test file; and `tests/all/configuration_checks_in_flight.rs` contains no match for `deregister`, so the in-flight-plus-deregistration window is untested. `tests/all/configuration_checks.rs` and `tests/all/configuration_check_reads.rs` cover started/settled runs for a live application only.

## Steps to Reproduce

1. RegisterApplication an application (e.g. type HANA) and poll GetApplication until Status is ACTIVATED, so its registration has completed.
2. Call StartConfigurationChecks for that ApplicationId and keep one of the `ConfigurationCheckOperations[].Id` values it returns.
3. Immediately (within `crate::state::TRANSITION_SPAN`, 500 ms, so the runs are still INPROGRESS) call DeregisterApplication for the same ApplicationId.
4. Call GetConfigurationCheckOperation with the id kept in step 2.
5. Observed: HTTP 400 ValidationException "No configuration check operation with ID <id> exists in this account and Region" — the record `forget_configuration_checks_for` (src/state.rs:3003-3006) deleted.
6. Expected per the crate's own rule at src/state.rs:2227 and src/state.rs:4009-4016: the run settles and reports the model's failure status with StatusMessage "Application <id> is no longer registered, so the rules of this configuration check were not evaluated".
7. Equivalently: observe that the `None` arm at src/state.rs:2227 is unreachable, since the only run that could take it is deleted by src/state.rs:2265 before any settle sees it.
