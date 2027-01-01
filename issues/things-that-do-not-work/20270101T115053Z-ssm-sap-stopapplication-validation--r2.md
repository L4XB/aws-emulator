Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: db3807ec3bb3e53475b050bf86ccaf2817864f99

# The persisted-enum census omits StopApplication$StopConnectedEntity, the enum value a stop stores on its operation record

_Filed: 2027-01-01T11:50:53Z_
_Operation: StopApplication | Class: validation_

> _Note: this issue was identified against the code base at commit `db3807ec3bb3e53475b050bf86ccaf2817864f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/persisted_enum_catalogues.rs` states a closed census of "the members a call of this service stores an enum value of": its own four rows plus "the two" it says `tests/all/catalogue_refusal_wording.rs` drives end to end. That count is short by one, and the member it drops is `StopApplication$StopConnectedEntity`.

`StopApplication` DOES store that enum value: the handler writes it into the `Properties` of the `STOP_APPLICATION` operation record, which `GetOperation` and `ListOperations` project back as `Operation$Properties`. Both sibling suites say so — `catalogue_refusal_wording.rs` names `StopApplication` (`StopConnectedEntity`) among the operations whose accepted values it drives end to end "read back out of what the call persisted" (three stored members, not two), and `persisted_enum_handler_recheck.rs` names `StopApplication` among the five "handler that does the storing" rows.

So the one census that claims to enumerate the stored-enum members disagrees with the two suites it cross-references, and a reader extending the rule for every persisted enum member has an enumeration that leaves `StopConnectedEntity` out.

## Evidence

The census — `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_catalogues.rs:12-24`:
```
//! The members here are the ones a call of this service stores an enum value of beyond the
//! two whose storing `tests/all/catalogue_refusal_wording.rs` drives END TO END
//! (`RegisterApplication$ApplicationType` and `UpdateApplicationSettings$Backint$BackintMode`)
//! — that suite pins the refusal WORDING for every catalogue of this service, these four
//! included, while the rows here drive what each of them STORES:
//! `ApplicationCredential$CredentialType` ... `ComponentInfo$ComponentType` ...
//! `PutResourcePermission$ActionType` ... and `StartConfigurationChecks$ConfigurationCheckIds`
```

Contradicted by `tests/all/catalogue_refusal_wording.rs:35-41`:
```
//! The accepting side is then driven END TO END through one operation per member —
//! `RegisterApplication` (`ApplicationType`), `StopApplication` (`StopConnectedEntity`),
//! `UpdateApplicationSettings` (`BackintMode`) and `ListApplications` (`Filter$Name` and
//! `Filter$Operator`) — over the real router ... with each accepted value read back out of
//! what the call persisted. The remaining rows are driven end to end by the suites that
//! own those calls: `tests/all/persisted_enum_catalogues.rs` for the members a call stores
//! an enum value of
```
(three of those four operations store the value; `ListApplications`' filters are not stored — so "the two" is three.)

And by `tests/all/persisted_enum_handler_recheck.rs:21-24`:
```
//! The rows span what the rule generalises over: the handler that does the storing
//! (`RegisterApplication`, `UpdateApplicationSettings`, `StopApplication`,
//! `StartConfigurationChecks`, `PutResourcePermission`), the FORM the stored member takes
```

The storing itself — `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:325-330`:
```
// The operation's `Properties` are the parameters of the call that filed it, so
// a client reading the record back learns how the stop was asked for.
let mut properties = ::std::collections::HashMap::new();
if let Some(entity) = input.stop_connected_entity {
    properties.insert("StopConnectedEntity".to_string(), entity);
}
```
with the handler's own catalogue re-check for it at `stop_application.rs:262-274` (`crate::state::value_within_catalogue("StopConnectedEntity", CONNECTED_ENTITY_TYPE_VALUES, entity)`), and `src/state.rs` grep showing exactly five handlers call that helper: `register_application.rs:216`, `update_application_settings.rs:186`, `put_resource_permission.rs:181`, `start_configuration_checks.rs:183` (`values_within_catalogue`) and `stop_application.rs:268`.

Test coverage: the rule is exercised by `tests/all/persisted_enum_catalogues.rs` (the short census), `tests/all/persisted_enum_handler_recheck.rs` (five handlers, StopApplication included) and `tests/all/catalogue_refusal_wording.rs`; none of them asserts the census sentence, so the miscount is not caught.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_catalogues.rs:12-24` — the census names two end-to-end stored members plus its own four rows as "the ones a call of this service stores an enum value of".
2. Read `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/catalogue_refusal_wording.rs:35-41` — it names THREE operations whose stored enum member it drives end to end, `StopApplication` (`StopConnectedEntity`) among them, "read back out of what the call persisted".
3. Read `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/persisted_enum_handler_recheck.rs:21-24` — `StopApplication` is one of the five "handler that does the storing" rows.
4. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/stop_application.rs:325-330` — the handler inserts `StopConnectedEntity` into the operation record's `Properties`, which `GetOperation` projects as `Operation$Properties`.
5. Observe that `StopApplication$StopConnectedEntity` appears in neither half of the persisted-enum census, although every other side of the crate names it as a member a call stores an enum value of.
