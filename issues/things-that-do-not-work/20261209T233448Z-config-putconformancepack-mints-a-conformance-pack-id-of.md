Issue-Source: trace-sweep-divergence
Issue-Trace: config-conformance-pack-compliance-score-listing
Issue-Step: setup#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-conformance-pack-compliance-score-listing
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|PutConformancePack|2xx->2xx|$.ConformancePackArn
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 7a2865170797c6f6da349aaf788d2c89c7bc3768

# config PutConformancePack mints a conformance-pack id of the wrong shape, so the returned ConformancePackArn diverges

> _Note: this issue was identified against the code base at commit `7a2865170797c6f6da349aaf788d2c89c7bc3768`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConformancePack

## Description
This issue carries 1 cause, in the AWS Config (`config`) surface. It is net-new: the cluster carries no `stub_path` (PutConformancePack is implemented) and no `owned_by` (no open issue holds its replay key). A fixer must close this one cause and re-replay its representative step before submitting.

Cause 1 of 1 — `PutConformancePack` answers 200 with a `ConformancePackArn` whose trailing conformance-pack-id segment is a token of the wrong WIDTH, so the ARN the create hands back is not shaped like the one AWS hands back (fixture `config-conformance-pack-compliance-score-listing`, step `setup#4`; cluster affected_count 1).

  AWS: Smithy (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): `PutConformancePack` -> `PutConformancePackResponse` whose ONLY member is `ConformancePackArn` (target `ConformancePackArn`, @length 1..2048, documented "ARN of the conformance pack"); the id that ARN ends in is `ConformancePackId`, a plain string with @length 1..1024 and NO @pattern (`ConformancePackDetail$ConformancePackId`, required, "ID of the conformance pack"). The operation's own doc states "Creates or updates a conformance pack" and "`PutConformancePack` is an idempotent API. Subsequent requests won't create a duplicate resource if one was already created." Because the model fixes no pattern, the id's text is RECORDED BEHAVIOR ONLY: the recorded 200 response for a create carries `arn:aws:config:<region>:<account>:conformance-pack/<ConformancePackName>/conformance-pack-<id>`, where the Region and account are the caller's, the pack-name segment is taken verbatim from the request's `ConformancePackName`, and `<id>` is a token DRAWN per pack of NINE lowercase alphanumeric characters. The particular literal from one run (recorded `conformance-pack-x0tfqm7cw`) is a per-run value and is NOT the requirement — the requirement is the ARN template and the shape class of that drawn id (nine lowercase alphanumerics), which is what the replay asserts here.

  Emulator: answers 200 with the right ARN template, the right partition/service/Region/account fields and the request's pack name, but the trailing id segment is a drawn token of EIGHT lowercase alphanumeric characters — one character short. Replay reports `$.ConformancePackArn: value_mismatch`, expected `arn:aws:config:us-west-2:000000000000:conformance-pack/<pack-name>/conformance-pack-x0tfqm7cw`, got `.../conformance-pack-pgqdbl26`. The width is systematic, not a single draw: the sibling fixture `config-conformance-pack-create-inspect-delete` shows the emulator's pack ids as `conformance-pack-pmtz941i` in this replay and `conformance-pack-tz44gp63` in an earlier one — eight characters every time, where the recorded AWS id is nine. Nothing else about the identity diverges: the id is drawn per pack rather than derived from the request, it is reused (not re-minted) when an existing pack is re-put, and every later read of the pack echoes it character for character.

  Why: the ARN and the id inside it are the pack's one externally visible handle. A client that validates, stores or re-derives that handle — a regex or format check on the id, a fixed-width column, a recorded test fixture, an ARN split into segments whose last segment is asserted or re-assembled, or an id copied into a CloudFormation/IAM resource expression — diverges from AWS on the very first call of every conformance-pack flow, even though the handle resolves correctly inside the emulator. Only the spelling of the identifier is wrong; its semantics (per-pack uniqueness, stability across re-puts, echo on reads) are right.

  Fix: the identifier-minting seam for this resource — the conformance-pack id mint in state, `crate::state::mint_conformance_pack_id()`, whose value is then fed into `crate::state::conformance_pack_arn(&region, &name, &id)`. Not the handler's logic and not the serializer: the 200 status, the single output member, the ARN template and the idempotent reuse of an existing pack's id are all already correct. Hypothesis: the id is drawn from this crate's generic short-token mint, whose width is eight, where the recorded wire's conformance-pack id is nine characters wide.

  Traces: `config-conformance-pack-compliance-score-listing#setup#4` (representative, the cluster's only member). Code: services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/put_conformance_pack.rs line 1574 (`let id = crate::state::mint_conformance_pack_id();`) and line 1577 (`crate::state::conformance_pack_arn(&region, &name, &id)`), reached only on the create branch — lines 1517-1555 are the re-put branch that correctly keeps an existing pack's id, ARN and stack.

Not covered by the open `config` issues: `20261209T115207Z-config-10-causes-refusals-aws-raises-are-answered.md`, `20261209T115207Z-config-9-causes-timestamp-members-are-serialized-with.md` and `20261209T115207Z-config-9-causes-validation-and-not-found-refusal.md` are refusal-status, timestamp-precision and refusal-wording bundles; `20261207T164252Z-config-2-net-new-causes-a-custom-conformance.md` is about `DescribeConformancePackStatus` reporting CREATE_COMPLETE where AWS reports CREATE_FAILED and about `StartResourceEvaluation`'s id shape; `20261209T093457Z-config-2-net-new-causes-the-unissued-nexttoken.md` is about NextToken and time-window refusals. None of them carries a replay key for any `PutConformancePack` step, which is why this cluster's `owned_by` is empty.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (`/__admin/health` answered 200 and the :40207 data listener accepts), bootstrap_signal false, 104 fixtures replayed, 526 steps total, 471 passed, 55 mismatched, 0 errored, 0 blocked, score 89.5%, divergence_count 32 (31 of which carry an `owned_by` naming an open issue that already holds their replay key).

The one net-new cluster, verbatim from the replay output:
  fixture_id: config-conformance-pack-compliance-score-listing
  step_key: setup#4
  service: config, operation: PutConformancePack, verdict: mismatch
  expected_status 200 / actual_status 200
  detail: $.ConformancePackArn: value_mismatch (expected 'arn:aws:config:us-west-2:000000000000:conformance-pack/sim2real-probe-config-score-pack-1c6138d3/conformance-pack-x0tfqm7cw', got 'arn:aws:config:us-west-2:000000000000:conformance-pack/sim2real-probe-config-score-pack-1c6138d3/conformance-pack-pgqdbl26')
  divergence_key: service=config|PutConformancePack|status=200->200|keys=$.ConformancePackArn
  affected: config-conformance-pack-compliance-score-listing#setup#4 (affected_count 1)
  stub_path: empty, owned_by: empty

Expected vs actual stated as requirements, with per-run values stripped: expected `arn:aws:config:<region>:<account>:conformance-pack/<ConformancePackName from the request>/conformance-pack-<nine lowercase alphanumeric characters, drawn per pack>`; actual the same ARN template with the final segment eight lowercase alphanumeric characters wide. The Region `us-west-2`, the account `000000000000`, the probe pack name `sim2real-probe-config-score-pack-1c6138d3` and both id literals (`x0tfqm7cw`, `pgqdbl26`) are environment/per-run values and are NOT the requirement; the ARN template and the id's width/alphabet are. No HTTP status, error code or error message is involved — both sides answer 200 with a well-formed body.

Corroboration that the width is systematic rather than one unlucky draw: in this same replay, fixture `config-conformance-pack-create-inspect-delete` shows the emulator's pack id as `conformance-pack-pmtz941i` (8 chars), and the previously filed issue 20261207T164252Z records it as `conformance-pack-tz44gp63` (8 chars) from an earlier replay — the emulator's mint is eight wide on every run, while the recorded AWS id in this cluster is nine.

Nothing in this cluster is a runner failure, a TLS/name-resolution problem, or an assertion on an account-specific live value: the emulator served the diverging ARN itself.

Model grounding used: smithy_query(query="operation", operation="PutConformancePack"), smithy_query(query="shape", shape="ConformancePackId,ConformancePackArn,ConformancePackDetail"), smithy_query(query="doc", shape="PutConformancePack") and smithy_query(query="doc", shape="PutConformancePackResponse", member="ConformancePackArn") on services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator from it.
2. Replay the `simparity-wire-aws-v1` wire corpus against it (104 fixtures, 526 steps).
3. Replay fixture `config-conformance-pack-compliance-score-listing`. Step `setup#4` is a `PutConformancePack` creating the custom pack named in that fixture. The response is 200, but `$.ConformancePackArn` is reported value_mismatch: its trailing `conformance-pack-<id>` segment is eight characters wide where the recording's is nine.
4. Equivalently by hand: call `PutConformancePack` with any new `ConformancePackName` and a TemplateBody, and inspect the returned `ConformancePackArn` — the segment after the pack name is always `conformance-pack-` plus exactly eight lowercase alphanumeric characters, and `DescribeConformancePacks`/`DescribeConformancePackStatus` echo that same eight-character `ConformancePackId`.
5. Confirm the mint is the seam and not the re-put path: call `PutConformancePack` again with the SAME name — the ARN and id are correctly unchanged (idempotent reuse), so only the width of a freshly drawn id diverges.
6. After fixing, re-replay `config-conformance-pack-compliance-score-listing#setup#4` (the representative and only member of this cluster).
