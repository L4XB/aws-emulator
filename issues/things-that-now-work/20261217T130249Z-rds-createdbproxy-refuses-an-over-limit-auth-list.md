Issue-Source: trace-sweep-divergence
Issue-Trace: rds-create-db-proxy-name-and-auth-limits
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-create-db-proxy-name-and-auth-limits
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBProxy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 24b785de9dc0cb5269cf653433b606e95f9a178d

# rds: CreateDBProxy refuses an over-limit Auth list with the emulator's own bound sentence instead of AWS's constraint-validation message

> _Note: this issue was identified against the code base at commit `24b785de9dc0cb5269cf653433b606e95f9a178d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBProxy

## Description
Cause 1 of 1: CreateDBProxy refuses a request whose `Auth` list breaks the member's published bound with the right HTTP status but the wrong message text (fixture rds-create-db-proxy-name-and-auth-limits, step task#3; the same cluster also covers step task#4).
  AWS: `CreateDBProxy$Auth` targets `UserAuthConfigList`, which carries `@length(min: 0, max: 200)` (Smithy: operation CreateDBProxy, input member Auth -> UserAuthConfigList, length 0..200; modelled errors are only DBProxyAlreadyExistsFault 400, DBProxyQuotaExceededFault 400, InvalidSubnet 400, so a broken input CONSTRAINT is not one of them). A constraint stated in the model is enforced by AWS's front-end validator, which answers HTTP 400 with the standard constraint-validation envelope rather than a service fault. The recording shows that envelope: expected `$.ErrorResponse.Error.Message` begins `1 validation error detected: Value '[UserAuthConfig(description=null, userName=null, authScheme=SECRETS, secretArn=<the request's secret ARN>, iAMAuth=DISABLED, clientPasswordAuthType=null), UserAuthConfig(...), …]'` and continues with the ` at '<member path>' failed to satisfy constraint: <clause>` tail. Fixed text of that message: `1 validation error detected: Value '`, the `' at '` separator, ` failed to satisfy constraint: ` and the clause naming the bound. Variable parts, all taken from the REQUEST and from the model: the rendered `Auth` list (one `UserAuthConfig(description=…, userName=…, authScheme=…, secretArn=…, iAMAuth=…, clientPasswordAuthType=…)` term per entry, each field rendered as `null` where the request set it to nothing and as the request's value where it set one — the `secretArn` values here are the Secrets Manager ARN the fixture's own probe secret has), the lowercased member path, and the limit from the model. Hypothesis (the replay detail clips the message's tail at ~2 KB, so the exact clause wording and member path are not visible in the replay output): the tail is AWS's usual `at 'auth' failed to satisfy constraint: Member must have length less than or equal to 200`. The fixer must read the recorded message out of the fixture for the exact tail rather than take it from this issue.
  Emulator: it refuses the request with its OWN generic bound sentence. `CreateDBProxy::handle` calls `crate::state::check_user_auth_config(&auth)` and maps the failure to `CreateDBProxyError::invalid_parameter_value`; `check_user_auth_config` delegates the COUNT to `check_request_list_len("Auth", entries.len(), MAX_USER_AUTH_CONFIGS /* = 200 */)`, whose message template is literally `"{member} carries {len} entries: this emulator serves at most {max}"` — i.e. `Auth carries <N> entries: this emulator serves at most 200`. Per-entry strings go through `check_free_form`, whose sibling template is `"{member} carries {length} characters: this emulator stores at most {max}"`. Both are the emulator's own prose ("this emulator serves at most" is not AWS wording at all) and neither is the AWS constraint-validation envelope. The step's HTTP status matches — the replay reports expected_status 400 and actual_status 400 — and the ONLY diverging key is `$.ErrorResponse.Error.Message`, so the status and the error code are already right and the message text alone is wrong.
  Why: an error MESSAGE is part of the contract. A client that parses or asserts on the refusal — an SDK test, a validation-error reporter, or any code that extracts the offending member name from AWS's `at '<member>'` clause to tell the user which parameter was bad — gets a sentence in a different grammar with no member path at all, and cannot tell WHICH input it must fix. Worse, the message leaks the word "emulator" to the caller, so a recorded refusal cannot be replayed as the real service's.
  Fix: the shared request-check wording in this service's state, not the handler — `check_request_list_len` / `check_free_form` in `state/request_checks.rs` (and the `check_user_auth_config` caller in `state/db_proxies.rs` that chooses the error class) must produce AWS's constraint-validation envelope for a member whose bound the MODEL publishes, naming the member path and the modelled limit, rather than the emulator's own bound sentence. These helpers are shared across this front door, so the fix must keep every other member that publishes a modelled bound on the same rule.
  Traces: rds-create-db-proxy-name-and-auth-limits#task#3 (representative) and #task#4 — 2 members of the one cluster. Source: services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_proxy.rs:216-218; services/service-com-amazonaws-rds-amazonrdsv19/src/state/db_proxies.rs:429 (`MAX_USER_AUTH_CONFIGS = 200`), :434-454 (`check_user_auth_config`); services/service-com-amazonaws-rds-amazonrdsv19/src/state/request_checks.rs:532-542 (`check_request_list_len`, the diverging template), :544-551 (`check_stored_text`, the sibling template).

No open issue covers this refusal. The nearest open rds issue, '20261120T080154Z-rds-4-net-new-behavioral-causes-the-db.md', is about the DB proxy ARN and other behavioral facts of a SUCCESSFUL proxy create, not about the wording of an input-constraint refusal, and carries no replay key for these steps; the replay report lists this cluster with an empty `owned_by` and an empty `stub_path`.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 151 fixtures replayed, 1545 steps, 1244 passed, 289 mismatched, 10 blocked, 2 errored, score 80.5%, 59 divergence clusters. Exactly 4 of the 59 carry an empty `stub_path` AND an empty `owned_by`; this is one of them (the other three are filed together for the Oracle CDB path).

Cause 1 — fixture `rds-create-db-proxy-name-and-auth-limits`, step `task#3`, operation CreateDBProxy, verdict mismatch:
  expected_status 400, actual_status 400
  diverging key: $.ErrorResponse.Error.Message (value_mismatch) — the ONLY key in the cluster, so status and error code already match.
  divergence_key: service=rds|CreateDBProxy|status=400->400|keys=$.ErrorResponse.Error.Message
  affected_count: 2 (['rds-create-db-proxy-name-and-auth-limits#task#3', 'rds-create-db-proxy-name-and-auth-limits#task#4'])

Expected ($.ErrorResponse.Error.Message), as the replay reports it before the detail is clipped:
  1 validation error detected: Value '[UserAuthConfig(description=null, userName=null, authScheme=SECRETS, secretArn=arn:aws:secretsmanager:us-west-2:000000000000:secret:sim2real-probe-rds-pxsec-e1790d70, iAMAuth=DISABLED, clientPasswordAuthType=null), UserAuthConfig(description=null, userName=null, authScheme=SECRETS, secretArn=…, iAMAuth=DISABLED, clientPasswordAuthType=null), … ]' …
  Fixed text (the requirement): `1 validation error detected: Value '`, the `' at '` separator, ` failed to satisfy constraint: ` and the clause naming the modelled bound. Variable parts (from the request and the model, never part of the requirement): the rendered `UserAuthConfig(...)` terms — one per `Auth` entry the request carried, each member rendered as `null` where the request set nothing — the `secretArn` value `arn:aws:secretsmanager:us-west-2:000000000000:secret:sim2real-probe-rds-pxsec-e1790d70` (this run's probe secret, a per-run value), the lowercased member path and the limit 200.

Actual: the emulator's own bound sentence from `check_request_list_len`, template `"{member} carries {len} entries: this emulator serves at most {max}"` -> `Auth carries <N> entries: this emulator serves at most 200`, raised as `InvalidParameterValue` (status 400, which matches). The per-entry string path produces the sibling `"{member} carries {length} characters: this emulator stores at most {max}"`.

Model evidence (smithy_query, model_path services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  query=operation operation=CreateDBProxy -> input Auth {"target": "UserAuthConfigList", "length": {"min": 0, "max": 200}, "type": "list"}; DBProxyName {required, length 1..63, pattern ^[a-zA-Z](?:-?[a-zA-Z0-9]+)*$}; errors DBProxyAlreadyExistsFault(400, awsQueryError DBProxyAlreadyExistsFault), DBProxyQuotaExceededFault(400), InvalidSubnet(400) — none of which is an input-constraint fault, which is why the refusal is the front-end validator's envelope and not a service fault.

Source evidence:
  services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_proxy.rs:216-218 — `let auth = input.auth.unwrap_or_default(); crate::state::check_user_auth_config(&auth).map_err(CreateDBProxyError::invalid_parameter_value)?;`
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/db_proxies.rs:423-429 — `MAX_USER_AUTH_CONFIGS: usize = 200`, doc-commented against the model's `len 0..200`.
  :434-454 — `check_user_auth_config` calls `super::check_request_list_len("Auth", entries.len(), MAX_USER_AUTH_CONFIGS)` and then `check_free_form` per entry string.
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/request_checks.rs:532-542 — `check_request_list_len` returns `Err(format!("{member} carries {len} entries: this emulator serves at most {max}"))`. This is the diverging message.
  :544-551 — `check_stored_text` returns `Err(format!("{member} carries {length} characters: this emulator stores at most {max}"))`, the sibling wording on the per-entry path.

## Steps to Reproduce
1. git_clone the repo and build/boot the emulator from the checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). The cause lives in fixture `rds-create-db-proxy-name-and-auth-limits`, which probes CreateDBProxy's `DBProxyName` and `Auth` bounds.
3. Step `task#3` (and `task#4`, the same cluster): CreateDBProxy is called with an `Auth` list longer than `UserAuthConfigList`'s modelled maximum of 200 entries, each entry naming the fixture's probe Secrets Manager secret with authScheme SECRETS and iAMAuth DISABLED. The emulator answers HTTP 400 — the recorded status — but `$.ErrorResponse.Error.Message` carries `Auth carries <N> entries: this emulator serves at most 200` instead of AWS's `1 validation error detected: Value '[UserAuthConfig(...)…]' at '<member>' failed to satisfy constraint: <clause>`.
4. Read the recorded message for step `task#3` out of the fixture to get the exact member path and constraint clause of the tail (the replay detail clips the message at ~2 KB).
5. To confirm a fix, re-replay `rds-create-db-proxy-name-and-auth-limits#task#3` AND `#task#4`; both must pass. Re-replay the rest of the fixture too, since the same `check_request_list_len` / `check_free_form` helpers word the refusals of the proxy NAME bound in the same fixture and of every other bounded member of this front door.
