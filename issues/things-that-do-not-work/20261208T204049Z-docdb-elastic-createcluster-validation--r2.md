Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 621ec1363ab4abd3d540505f001147654c25a88c

# CreateCluster accepts an adminUserName that is a reserved word, a constraint the model and the handler's own doc state

_Filed: 2026-12-08T20:40:49Z_
_Operation: CreateCluster | Class: validation_

> _Note: this issue was identified against the code base at commit `621ec1363ab4abd3d540505f001147654c25a88c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateClusterInput$adminUserName` documents a three-bullet constraint list, and the crate implements only the first two of them. `crate::state::validate_admin_user_name` is introduced as "Refuse an `adminUserName` outside the documented form" and enforces (a) the 1..63 length bound and (b) "begin with a letter and contain only letters or numbers" — but it never applies the third documented bullet, "Cannot be a reserved word." No other code path checks it either: `grep -i reserved` over the whole crate matches the constraint ONLY inside the generated doc header of `src/ops/create_cluster.rs` (line 57) and nowhere in `src/state.rs`, in any handler body, or in any test. So a `CreateCluster` whose `adminUserName` is a reserved administrator name is accepted and persisted as the cluster's administrator (and is then the SCRAM username the cluster's data plane authenticates against, `state::cluster_data_plane::credentials_for`), where the documented constraint says the request is not a valid one. The gap is in the validator that already exists for this very member, not in a rule the crate never attempts: the same function enforces the sibling bullets of the same list, so the documented form it claims to refuse outside of is only partly enforced. The defect is the unenforced bullet; this issue does not propose which words the service reserves.

## Evidence

Smithy, `smithy_query(query="doc", shape="CreateClusterInput", member="adminUserName")`:

  "The name of the Amazon DocumentDB elastic clusters administrator. Constraints: * Must be from 1 to 63 letters or numbers. * The first character must be a letter. * Cannot be a reserved word."

The handler's own generated contract header repeats it verbatim — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/create_cluster.rs:55-57:

  "//! * `adminUserName` (String) **required** — The name of the Amazon DocumentDB elastic
   //!   clusters administrator. Constraints: Must be from 1 to 63 letters or numbers. The first
   //!   character must be a letter. Cannot be a reserved word."

The only validator for the member, services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs:1069-1089:

  "/// Refuse an `adminUserName` outside the documented form.
   pub fn validate_admin_user_name(member: &str, value: &str) -> Result<(), ValidationException> {
       let (min, max) = NAME_LEN;
       let label = member_label(member);
       if !(min..=max).contains(&value.chars().count()) { ... }
       let well_formed = value.chars().all(|c| c.is_ascii_alphanumeric())
           && value.starts_with(|c: char| c.is_ascii_alphabetic());
       if well_formed { Ok(()) } else { Err(invalid_input(... "must begin with a letter and contain only letters or numbers.")) }
   }"

There is no reserved-word branch, and no third refusal sentence. The single call site is services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/create_cluster.rs:208-209:

  "state::validate_admin_user_name(\"adminUserName\", &input.admin_user_name)
       .map_err(CreateClusterErrorModeled::ValidationException)?;"

Test coverage: services/.../tests/all/create_cluster_service_rules.rs asserts the documented rules for `clusterName`, `shardCount` and `preferredMaintenanceWindow`; `adminUserName` appears there only as the fixed happy-path value `"admin"` (line 125), so no test pins or justifies accepting a reserved word, and no comment in the crate admits the omission.

## Steps to Reproduce

1. Start the emulator with this service registered (see tests/all/create_cluster_service_rules.rs::emulator for the harness).
2. POST /cluster with {"clusterName":"demo","authType":"PLAIN_TEXT","adminUserName":"<a reserved administrator word>","adminUserPassword":"Secret123","shardCapacity":2,"shardCount":1}.
3. Observe HTTP 200 and a persisted cluster whose `adminUserName` is that word, instead of the HTTP 400 ValidationException the documented constraint "Cannot be a reserved word" calls for.
4. Read src/state.rs:1069-1089 and confirm the function has no branch for the third documented bullet, while enforcing the first two.
