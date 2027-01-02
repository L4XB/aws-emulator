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
Issue-Commit: 3f84fe5475ee8d24aed312cb9e4803e1858e4b97

# rum GetAppMonitor reports a vended CwLogGroup whose service-chosen suffix is random hex unrelated to the monitor

> _Note: this issue was identified against the code base at commit `3f84fe5475ee8d24aed312cb9e4803e1858e4b97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
Cause 1 of 1: For an app monitor with CloudWatch Logs delivery on, GetAppMonitor reports a `DataStorage.CwLog.CwLogGroup` whose service-chosen part is 12 lowercase hex characters drawn from the emulator's own counter, so the reported group name is not the name AWS vends for that monitor and the corpus' `cw_log_group` binding for that step cannot be satisfied by it.

AWS: Smithy (com.amazonaws.rum): GetAppMonitor GET /appmonitor/{Name} -> 200, output AppMonitor; AppMonitor.DataStorage -> DataStorage.CwLog -> CwLog{CwLogEnabled: Boolean, CwLogGroup: String}, CwLogGroup documented as "The name of the log group where the copies are stored" (smithy_query doc CwLog$CwLogGroup). The model puts neither @length nor @pattern on CwLogGroup, so the NAME's composition is recorded behavior only. The recording shows a vended-logs group under the fixed prefix `/aws/vendedlogs/RUMService_` followed by the app monitor's own `Name` and then a service-chosen part, and the recorded value for this member is parameterised in the fixture as the binding `{{cw_log_group}}` — i.e. the recorded name is a value the fixture resolves for the monitor under test, not an opaque per-run token: the step asserts the group RUM advertises is that resolvable name. Hypothesis: AWS composes the service-chosen part from the monitor's own creation instant in epoch milliseconds (a 13-digit decimal run immediately after the monitor name), which is what makes the name resolvable from what a read of the monitor already reports; the recording states only that the name resolves to the fixture's `cw_log_group` binding.

Emulator: replay answers 200 with `$.AppMonitor.DataStorage.CwLog.CwLogGroup` = `/aws/vendedlogs/RUMService_<AppMonitorName><12 lowercase hex chars>` — for the replayed monitor, `/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408163806af5471`, whose trailing 12 characters (`163806af5471`) are the emulator's drawn part. The suffix is the first 12 hex characters of a SHA-256 digest of the state's clock seed and its monotonic counter, deliberately drawn from no published property of the monitor (services/service-com-amazonaws-rum-rum/src/state.rs, `mint_vended_log_group`, `CW_LOG_GROUP_SUFFIX_LEN`, `cw_log_group_name`), so it cannot equal — or be derived as — the name the recorded step binds. Everything else in the response matches (status 200 on both sides; the divergence is confined to this one member). The name is at least internally consistent: it is minted once at create, held on the record and also the name actually provisioned in CloudWatch Logs, so this is a composition defect, not an instability across reads.

Why: a client reads `CwLogGroup` and then works with that group in CloudWatch Logs — tailing it (DescribeLogStreams/GetLogEvents/FilterLogEvents), setting retention, attaching a subscription filter, or asserting in a test that RUM vended the group it expected for a monitor it just created. Infrastructure and test code that predicts or asserts the group name for an app monitor (the only way to address it before the first read, and the way a recorded probe asserts it) matches nothing against the emulator, while code that merely echoes the value back works — so the gap surfaces as a test that passes against AWS and fails against the emulator for a monitor that otherwise looks correct.

Fix: the app-monitor state's vended-log-group naming in the RUM service state (the minting helper that composes the prefix, the monitor name and the service-chosen part, and which CreateAppMonitor calls once per monitor) — the composed part must follow AWS's recorded form rather than a draw from the state's counter; GetAppMonitor's projection of the stored record needs no change once the stored name is right, since it already reports the one stored value.

Traces: rum-app-monitor-full-configuration#task#2 (GetAppMonitor on a monitor created with the full configuration and CwLogEnabled on) and rum-basic-app-monitor-lifecycle#task#4 (GetAppMonitor later in the create/update lifecycle). Code: services/service-com-amazonaws-rum-rum/src/state.rs lines 142-164 (CW_LOG_GROUP_PREFIX, CW_LOG_GROUP_SUFFIX_LEN), 1471-1497 (mint_vended_log_group), 2892-2905 (cw_log_group_name), 995-1002 and 1057-1062 (the record's cw_log_group() and its projection into DataStorage.CwLog); services/service-com-amazonaws-rum-rum/src/ops/get_app_monitor.rs lines 217-221.

Not covered by the one open rum issue (20261229T012211Z-rum-getappmonitordata-overwrites-the-client-supplied-rumevent-timestamp.md), which is about GetAppMonitorData event timestamps and carries a different replay key.

## Evidence
Fixture rum-app-monitor-full-configuration, step task#2, operation GetAppMonitor, verdict mismatch, expected status 200 / actual status 200. Cluster key: service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup; affected_count 2 (also rum-basic-app-monitor-lifecycle#task#4).

Divergence detail, verbatim:
  $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408163806af5471')

Reading of the actual value: fixed text `/aws/vendedlogs/RUMService_` (the vended-logs prefix AWS uses for RUM, and the one the emulator also uses), then the request's own app monitor name `sim2real-probe-rum-rum-fullcfg-d1764408` (a value from the request), then `163806af5471` — 12 lowercase hex characters the emulator DREW (state.rs CW_LOG_GROUP_SUFFIX_LEN = 12, hex of a SHA-256 over domain `rum/vendedloggroup`, the state seed and its counter). The expected side is the fixture's `cw_log_group` binding for this monitor, i.e. the name AWS vended; the drawn part is by construction unrelated to the monitor's Name, Id, ARN or Created instant, so it cannot resolve to that binding.

No other member of the response diverged: Name, Id, Created, LastModified, State, Platform, Tags, AppMonitorConfiguration, CustomEvents, DeobfuscationConfiguration and CwLog.CwLogEnabled all matched, and the same member is the sole divergence in the second affected fixture.

Smithy citations: GetAppMonitor (GET /appmonitor/{Name} -> 200, @readonly, output AppMonitor); AppMonitor.DataStorage: DataStorage; DataStorage.CwLog: CwLog; CwLog.CwLogGroup: String, no length/pattern constraint, documented "The name of the log group where the copies are stored".

## Steps to Reproduce
1. CreateAppMonitor with a Name, a Domain and CwLogEnabled=true (the full-configuration shape: AppMonitorConfiguration, CustomEvents and DeobfuscationConfiguration set).
2. GetAppMonitor on that Name and read $.AppMonitor.DataStorage.CwLog.CwLogGroup.
3. Expected: the group name AWS vends for that monitor — `/aws/vendedlogs/RUMService_` + the monitor's Name + the service-chosen part in AWS's recorded form, i.e. the value the fixture resolves as `cw_log_group` for this monitor. Actual: `/aws/vendedlogs/RUMService_<Name>` followed by 12 lowercase hex characters drawn from the emulator's state counter.
4. Same check in the lifecycle order: create the monitor with delivery off, UpdateAppMonitor with CwLogEnabled=true, then GetAppMonitor — the advertised name has the same drawn 12-hex tail.

Replay: replay_wire_corpus, fixture rum-app-monitor-full-configuration step task#2, and fixture rum-basic-app-monitor-lifecycle step task#4.
