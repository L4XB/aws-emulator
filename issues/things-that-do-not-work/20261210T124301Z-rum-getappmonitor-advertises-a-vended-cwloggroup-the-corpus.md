Issue-Source: trace-sweep-divergence
Issue-Trace: rum-app-monitor-full-configuration
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-app-monitor-full-configuration rum-basic-app-monitor-lifecycle
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitor|2xx->2xx|$.AppMonitor.DataStorage.CwLog.CwLogGroup
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: 3ec76f63adbd75ba60ca5a40ee34169138219cbd

# rum GetAppMonitor advertises a vended CwLogGroup the corpus's cw_log_group binding never resolves to

> _Note: this issue was identified against the code base at commit `3ec76f63adbd75ba60ca5a40ee34169138219cbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
ONE cause, in service `rum`. It is the only wire divergence in this replay that is not already owned by an open issue (the other cluster, GetAppMonitorData's event metadata, is owned by 20261207T014111Z-rum-rum-event-metadata-reports-a-self-chosen.md and is NOT claimed here).

Cause 1 of 1: the vended CloudWatch Logs group name GetAppMonitor reports as `AppMonitor.DataStorage.CwLog.CwLogGroup` is not a value the corpus's single `cw_log_group` binding for that app monitor resolves to, so every read of a monitor that keeps copies diverges on that one member. Representative fixture rum-app-monitor-full-configuration, step task#2; the same cluster also at rum-basic-app-monitor-lifecycle#task#4 (affected_count 2).

AWS: Smithy (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json) — `GetAppMonitor` (GET /appmonitor/{Name}, 200) -> `AppMonitor$DataStorage` -> `DataStorage$CwLog` -> `CwLog$CwLogGroup`, target `String` with NO @pattern and NO @length, documented only "The name of the log group where the copies are stored"; `CwLog$CwLogEnabled` is "Indicated whether the app monitor stores copies of the data that RUM collects in CloudWatch Logs". Everything beyond that is recorded behavior only: RUM is a vended-logs service, it vends exactly ONE log group per app monitor under the `/aws/vendedlogs/RUMService_` family, and the corpus keeps the whole recorded name as a single normalized binding `{{cw_log_group}}` for that monitor — one value, which every recorded response that surfaces the group for that monitor repeats, and which names the group CloudWatch Logs actually holds. The recorded literal itself is a per-run generated value and is NOT the requirement. The requirements are: (i) the advertised name belongs to the vended-logs family above, (ii) one monitor has exactly one such name, reported identically by every response that surfaces it and equal to the group that exists, and (iii) that name is OBSERVABLE at the point of the session where the corpus captures the binding, which is what lets the recording resolve one value and compare every later read against it. Status, error code and message are not at issue: both sides answer 200 and the rest of the AppMonitor body matches.

Emulator: the replay reports `$.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408f43ec94c1792')`. Two facts about that line: (a) the expected side is still the RAW, UNRESOLVED binding — during this replay nothing the emulator answered ever bound `cw_log_group`, so the corpus obtained no value to compare against, as distinct from obtaining one that differed; (b) the actual side is a name this service mints locally — `CW_LOG_GROUP_PREFIX` + the monitor's own name + twelve lowercase hex characters concatenated with NO separator, a width the code's own comment calls "this emulator's own". The name is stable across reads, held on the record and provisioned in CloudWatch Logs, so this is not a per-run instability on the emulator's side: only the twelve hex characters differ between runs, and the key fails identically on every replay.

Hypothesis (stated by neither the model nor the recording), carried over because this cluster has now failed through several closed fixes: either the FORM is rejected — the service-chosen part is a bare 12-hex run glued straight onto the monitor name, so the name is not a member of the family the corpus's normalizer recognizes and the binding never resolves — or the name is not observable where the corpus captures it: `AppMonitorRecord::cw_log_group()` returns `None` whenever `cw_log_enabled` is false, so the vended name the record already holds for every monitor is invisible until delivery is turned on, and a capture taken from a read while delivery is off binds nothing. Prior rounds of this cluster were filed and closed as 20261030T003813Z-rum-getappmonitor-advertises-a-vended-cwloggroup-derived-only-from.md, 20261031T105414Z-rum-reads-report-emulator-minted-values-instead-of.md, 20261119T125459Z-rum-service-derived-response-fields-diverge-from-aws.md and 20261111T082418Z-rum-app-monitor-reads-diverge-from-the-recorded.md; 20261130T121642Z-rum-getappmonitor-s-vended-cwloggroup-still-fails-the-corpus.md DECLINED the cause rather than implementing it, and the step still diverges, so re-shaping the suffix alone should not be assumed to be the fix. All of those are resolved and none of them covers this failure now.

Why: `CwLogGroup` is the only handle a client has on where its RUM telemetry copies land — it is what a client tails (logs:DescribeLogStreams / GetLogEvents / FilterLogEvents), sets retention on, or attaches a resource policy to. A client that reads the group from `GetAppMonitor` and uses it later must get the one group RUM vended for that monitor; a name of a different family, or a response that omits the name for a monitor whose group the service has already chosen, leaves the monitor's log destination uncorrelatable, and every automated check of "the advertised group is the group that exists" fails against the recorded session even though it passes locally.

Fix: the app monitor's vended-log-group state and the single projection that puts it on the wire — services/service-com-amazonaws-rum-rum/src/state.rs (`CW_LOG_GROUP_PREFIX`, `CW_LOG_GROUP_SUFFIX_LEN`, `ComAmazonawsRumRumState::mint_cw_log_group()` / `cw_log_group_name()`, `AppMonitorRecord::vended_log_group`, `AppMonitorRecord::cw_log_group()` and the DataStorage/CwLog arm of the record's projection) plus the GetAppMonitor handler that reads through it, and the provisioning in services/service-com-amazonaws-rum-rum/src/state/cw_log_delivery.rs that must keep creating the group under exactly the advertised name. Whatever name is settled on must stay the one stored value that is both advertised and provisioned, and must be surfaced wherever the recorded session reads it. Do not hard-code any recorded literal.

Traces: rum-app-monitor-full-configuration#task#2 (representative) and rum-basic-app-monitor-lifecycle#task#4, both GetAppMonitor, both on key `$.AppMonitor.DataStorage.CwLog.CwLogGroup`. Re-replay BOTH before submitting: the cause closes only when the expected side of that key resolves to a value and that value equals what the emulator answers in both fixtures.

NOT part of this cause and deliberately excluded: the same replay's GetAppMonitorData cluster (rum-page-view-event-is-returned-by-get-app-monitor-data#task#3) is owned by the open issue named above; its `event_timestamp` and `batch_id` differences inside `$.Events[0]` are per-run values the probe supplies freshly on each run (the handler echoes `RumEvent$timestamp` and `PutRumEventsRequest$BatchId`) and are not emulator defects.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :33911 data listener accepts"), bootstrap_signal false, 47 fixtures replayed, 283 steps, 280 passed, 3 mismatched, 0 errored, 0 blocked, score_pct 98.9, 2 divergence clusters.

This cause — cluster divergence_key `service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup`, verdict mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty, affected_count 2:
  rum-app-monitor-full-configuration#task#2 (representative)
  rum-basic-app-monitor-lifecycle#task#4
  detail: $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408f43ec94c1792')

Expected side = the corpus's `cw_log_group` binding for that monitor, still unresolved (it bound no value at all during this replay). Actual side = the locally minted name; comparing with the detail recorded in earlier replay runs of the same cluster ('...-d17644086a3d3dbe6c09', '...-d17644086394ef43fb48'), the stable part is the app monitor name `sim2real-probe-rum-rum-fullcfg-d1764408` and the varying part is exactly twelve lowercase hex characters.

Fixed text vs values, for the advertised name: the vended-logs prefix `/aws/vendedlogs/RUMService_` is fixed text; the app monitor name is a value taken from the request (`CreateAppMonitorRequest$Name`); the trailing part is a value the SERVICE chooses for that monitor and is not reconstructible from the request — no recorded instance of it is a requirement.

Code read in this checkout for orientation (file:line, no patch implied):
  services/service-com-amazonaws-rum-rum/src/state.rs:142-162 — CW_LOG_GROUP_PREFIX = "/aws/vendedlogs/RUMService_", CW_LOG_GROUP_SUFFIX_LEN = 12 ("the WIDTH is this emulator's own").
  services/service-com-amazonaws-rum-rum/src/state.rs:915-930 — AppMonitorRecord::vended_log_group, held for every monitor whatever cw_log_enabled says.
  services/service-com-amazonaws-rum-rum/src/state.rs:993-1000 — AppMonitorRecord::cw_log_group(): `self.cw_log_enabled.then(|| self.vended_log_group.clone())`, i.e. None while delivery is off.
  services/service-com-amazonaws-rum-rum/src/state/cw_log_delivery.rs:202-235 — provision_log_group(), which creates the group under that same stored name.

Smithy consulted: GetAppMonitor operation signature (input Name @httpLabel, output AppMonitor, errors AccessDenied/InternalServer/ResourceNotFound/Throttling/Validation, http GET /appmonitor/{Name} 200) and shapes DataStorage / CwLog (CwLog$CwLogGroup: plain String, no constraints).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). Fixture rum-app-monitor-full-configuration, step task#2 and fixture rum-basic-app-monitor-lifecycle, step task#4 both mismatch on $.AppMonitor.DataStorage.CwLog.CwLogGroup.
3. Full-configuration shape, by hand: CreateAppMonitor(Name=<m>, Domain="example.com", CwLogEnabled=true, AppMonitorConfiguration={...}), then GetAppMonitor(Name=<m>) and read AppMonitor.DataStorage.CwLog.CwLogGroup. Observed: `/aws/vendedlogs/RUMService_<m><12 lowercase hex>` — a name the corpus's `cw_log_group` binding for <m> never resolves to (the expected side of the comparison stays the literal '{{cw_log_group}}'). Expected: the vended log-group name RUM advertises for <m> — one value per monitor, of AWS's vended-logs family, identical in every response that surfaces it, and naming a group logs:DescribeLogGroups finds.
4. Lifecycle shape: CreateAppMonitor(Name=<m>, CwLogEnabled=false); GetAppMonitor(Name=<m>) and observe DataStorage.CwLog = {CwLogEnabled:false} with NO CwLogGroup although the record already holds a vended name; UpdateAppMonitor(Name=<m>, CwLogEnabled=true); GetAppMonitor(Name=<m>) again and compare. The session has to be able to learn ONE value for <m> and see it again unchanged, and logs:DescribeLogGroups(logGroupNamePrefix=the advertised name) must find exactly that group.
5. Assert no recorded literal: the service-chosen part is generated per run. The acceptance test is the replay — the step closes only when the expected side of that key resolves to a value and equals the emulator's answer in BOTH fixtures.
