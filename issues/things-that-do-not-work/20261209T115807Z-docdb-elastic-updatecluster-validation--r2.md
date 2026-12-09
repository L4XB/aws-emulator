Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 8838471dcfd601f6cb1660b491736a8a16a29bf4

# adminUserPassword's documented printable-ASCII character domain is unenforced: a control-character or non-ASCII password is accepted, stored and turned into the cluster's SCRAM credential

_Filed: 2026-12-09T11:58:07Z_
_Operation: UpdateCluster | Class: validation_

> _Note: this issue was identified against the code base at commit `8838471dcfd601f6cb1660b491736a8a16a29bf4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateClusterInput$adminUserPassword` documents the character domain of the member in one sentence — the password may contain any printable ASCII character except `/`, `"` and `@` — and then a length constraint. `crate::state::validate_admin_user_password` is introduced as "Refuse an `adminUserPassword` outside the documented length or character rules" and enforces only two of the three rules that sentence and the Constraints list state: (a) the 8..100 length bound and (b) the three excepted characters. It never asks whether every character is a PRINTABLE ASCII character, so a password carrying a control character (TAB, BEL, NUL, a newline) or a non-ASCII character (`Contraseña1`) is accepted with HTTP 200 where the documented domain admits neither.

The gap is in the validator that already exists for this very member and that already derives one half of its rule from the same documented sentence (`PASSWORD_FORBIDDEN`), not in a rule the crate never attempts. The accepted value is then persisted on the record (`ClusterRecord::admin_user_password`) and is what the cluster's data plane derives its SCRAM credential from (`state::cluster_data_plane::credentials_for`), so the cluster ends up authenticating a credential built from a password outside the documented domain.

`UpdateCluster` is named because its own modelled sentence states the domain most explicitly and its handler calls the validator at update_cluster.rs:224-227; `CreateCluster` shares the same validator (create_cluster.rs:210-211) and the same gap. This issue does not propose a new bound — "printable ASCII" is the domain the model itself names.

## Evidence

Smithy, `smithy_query(query="doc", shape="UpdateClusterInput", member="adminUserPassword")`:

  "The password associated with the elastic cluster administrator. This password can contain any printable ASCII character except forward slash (/), double quote (\"), or the \"at\" symbol (@). Constraints: Must contain from 8 to 100 characters."

The handler's own generated contract header repeats it verbatim — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/update_cluster.rs:61-64:

  "//! * `adminUserPassword` (Password) — The password associated with the elastic cluster
   //!   administrator. This password can contain any printable ASCII character except forward
   //!   slash (/), double quote (\"), or the \"at\" symbol (@). Constraints: Must contain from 8 to
   //!   100 characters."

The only validator for the member, services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs:1007-1032:

  "/// Refuse an `adminUserPassword` outside the documented length or character rules.
   ...
   pub fn validate_admin_user_password(member: &str, value: &str) -> Result<(), ValidationException> {
       let (min, max) = PASSWORD_LEN;
       let label = member_label(member);
       if !(min..=max).contains(&value.chars().count()) { ... }
       if value.chars().any(|c| PASSWORD_FORBIDDEN.contains(&c)) { ... }
       Ok(())
   }"

There is no printable-ASCII branch. Its constants quote only the Constraints half of the same doc sentence as their source — state.rs:827-834:

  "/// The inclusive length bounds of `adminUserPassword`, and the characters it may not
   /// contain.
   ///
   /// Source: `CreateClusterInput$adminUserPassword` doc — \"Must contain from 8 to 100
   /// characters. Cannot contain a forward slash (/), double quote (\"), or the \"at\"
   /// symbol (@)\".
   pub const PASSWORD_LEN: (usize, usize) = (8, 100);
   pub const PASSWORD_FORBIDDEN: &[char] = &['/', '\"', '@'];"

Call sites: update_cluster.rs:224-227 ("state::validate_admin_user_password(\"adminUserPassword\", password)") and create_cluster.rs:210-211.

Downstream use of the accepted value, src/state/cluster_data_plane.rs:167-181: `credentials_for(..., admin_user_password)` — "The password is used only here: what the storage keeps is the salted, digested form".

Test coverage: tests/all/refusal_wording.rs:267-276 pins the too-short password and the forward-slash refusal; tests/all/cluster_lifecycle.rs:461-464 pins one-character-short, `/`, `"` and `@`; the accepted rows (cluster_lifecycle.rs:480 "the shortest allowed password", tests/all/cluster_credential_in_force.rs:138-153) are all printable ASCII. No test sends a control-character or non-ASCII password, and no comment in the crate admits or justifies the omission.

## Steps to Reproduce

1. Start the emulator with this service registered (see tests/all/cluster_lifecycle.rs::emulator for the harness).
2. POST /cluster with {"clusterName":"demo","authType":"PLAIN_TEXT","adminUserName":"admin","adminUserPassword":"Contraseña1","shardCapacity":2,"shardCount":1} — observe HTTP 200.
3. PUT /cluster/{clusterArn} with {"adminUserPassword":"Secret1\u0007"} (8 characters, one of them a BEL control character) — observe HTTP 200 and the cluster reported UPDATING, instead of the HTTP 400 ValidationException the documented character domain calls for.
4. Read src/state.rs:1007-1032 and confirm the function checks only the length bound and the three excepted characters, with no branch asking that every character be printable ASCII.
