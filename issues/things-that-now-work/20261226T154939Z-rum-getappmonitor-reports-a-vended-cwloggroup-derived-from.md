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
Issue-Commit: 4e18f28e67722d64f998c429e22526fc573021b2

# rum GetAppMonitor reports a vended CwLogGroup derived from the app monitor Id

> _Note: this issue was identified against the code base at commit `4e18f28e67722d64f998c429e22526fc573021b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
One cause, seen on two fixtures.

Cause 1 of 1: GetAppMonitor answers 200 but the vended CloudWatch Logs group name it reports in $.AppMonitor.DataStorage.CwLog.CwLogGroup is not the name the recording carries for that step; the emulator composes the name itself out of the app monitor's AppMonitorId.

AWS: Smithy (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json) — GetAppMonitor -> AppMonitor.DataStorage (DataStorage) -> CwLog.CwLogGroup (String), documented only as "The name of the log group where the copies are stored"; CwLogGroup carries no length, pattern or other constraint, so HOW the name is composed is recorded behavior only. What the recording shows for a monitor with CwLogEnabled true: HTTP 200 whose CwLogGroup is the one vended log group RUM actually provisioned for that monitor, carried in the fixture as the bound value `{{cw_log_group}}` — the name RUM chose when it provisioned the group, in the vended-logs namespace `/aws/vendedlogs/RUMService_<AppMonitorName><service-chosen part>`. The recording binds that name as a value produced by the service, not as a value a client can compute from the monitor's other fields.

Emulator: answers 200 and returns a CwLogGroup it computes as the `/aws/vendedlogs/RUMService_` prefix + the monitor's Name + the LAST 12 hex characters of the monitor's own AppMonitorId (crate::state::cw_log_group_name / crate::state::cw_log_group_suffix, with CW_LOG_GROUP_PREFIX and CW_LOG_GROUP_SUFFIX_LEN = 12), stored on the record as vended_log_group by CreateAppMonitor and projected straight back by GetAppMonitor. Replay reports: `$.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d176440885fb0ccc634d')`. In that string the fixed text is the `/aws/vendedlogs/RUMService_` prefix and, after it, the app monitor Name taken from the request; the trailing 12 hex characters are the per-monitor part, and the emulator takes them from the monitor's Id instead of from the group RUM vended — so the replay cannot reconcile the reported name with the vended-group name the trace binds at this step. (The recorded monitor name and hex tail quoted above are one run's values, not part of the requirement.)

Why: a client uses CwLogGroup as the handle for its own telemetry copies — to tail, query, subscribe to or set retention on that log group, and to correlate the group it finds in CloudWatch Logs with the monitor that owns it. Against AWS that name is whatever the service vended and must be read back from the monitor; here it is a deterministic function of AppMonitorId, so any flow that carries the vended group's name from where the service produced it (a prior recorded step, a CloudWatch Logs lookup, a stored value) and compares it with what GetAppMonitor reports resolves two different strings and the lookup keyed on the recorded name misses. Hypothesis: because the suffix is the tail of the monitor Id, the name is also guessable from values GetAppMonitor already publishes, which the recorded naming is not.

Fix: the app-monitor state's vended-log-group naming and the GetAppMonitor projection that reports it — crate::state::cw_log_group_name / cw_log_group_suffix and AppMonitorRecord::cw_log_group in services/service-com-amazonaws-rum-rum/src/state.rs, together with the two call sites that provision the group under that name (crate::state::cw_log_delivery::provision_log_group, invoked from ops/create_app_monitor.rs and the UpdateAppMonitor delivery-enable path). The name the record holds must be the name the vending step produced (so the advertised and provisioned group stay one value) rather than a value composed from the monitor's Id.

Not covered by the one open rum issue, 20261226T082940Z-rum-getappmonitordata-returns-server-ingestion-time-instead-of.md, which is about GetAppMonitorData event timestamps and carries a different replay key.

Traces (examples of the one cause): rum-app-monitor-full-configuration#task#2 (GetAppMonitor after a create with the full configuration) and rum-basic-app-monitor-lifecycle#task#4 (GetAppMonitor in the basic lifecycle); both are the same divergence key `service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup`.

## Evidence
Replay cluster (verdict=mismatch, expected_status 200, actual_status 200, divergence_key service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup):

  detail: $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d176440885fb0ccc634d')
  affected (2): rum-app-monitor-full-configuration#task#2, rum-basic-app-monitor-lifecycle#task#4

Expected: HTTP 200 whose $.AppMonitor.DataStorage.CwLog.CwLogGroup is the vended log-group name RUM produced for the monitor (the fixture's bound `{{cw_log_group}}`), in the form `/aws/vendedlogs/RUMService_<AppMonitorName><service-chosen part>`.
Actual: HTTP 200 whose CwLogGroup is `/aws/vendedlogs/RUMService_` + Name + the last 12 hex characters of the monitor's AppMonitorId, which does not equal the bound vended-group name.

Code: services/service-com-amazonaws-rum-rum/src/state.rs lines 142-166 (CW_LOG_GROUP_PREFIX, CW_LOG_GROUP_SUFFIX_LEN = 12) and lines 2816-2851 (cw_log_group_name, cw_log_group_suffix); composed and stored at services/service-com-amazonaws-rum-rum/src/ops/create_app_monitor.rs lines 339-344 and 462.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Fixture rum-app-monitor-full-configuration, step task#2: CreateAppMonitor with CwLogEnabled true, then GET /appmonitor/{Name} (GetAppMonitor).
3. Compare $.AppMonitor.DataStorage.CwLog.CwLogGroup in the 200 body with the fixture's bound vended-log-group value: the emulator returns the prefix + Name + the last 12 hex characters of the AppMonitorId returned by the create, not the vended group name the trace binds.
4. Same comparison in fixture rum-basic-app-monitor-lifecycle, step task#4 (GetAppMonitor after CloudWatch Logs delivery is turned on).
