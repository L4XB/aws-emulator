Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-describe-maintenance-windows-page-size-and-filter-count-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-describe-maintenance-windows-page-size-and-filter-count-edges ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count ssm-describe-patch-properties-page-size-edge ssm-maintenance-window-targets-window-id-and-filters-length
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeMaintenanceWindows|2xx->4xx|$.WindowIdentities
Issue-Key: ssm|DescribeMaintenanceWindows|2xx->4xx|status
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTasks|2xx->4xx|$.WindowExecutionTaskIdentities
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTasks|2xx->4xx|status
Issue-Key: ssm|DescribePatchProperties|2xx->4xx|$.Properties
Issue-Key: ssm|DescribePatchProperties|2xx->4xx|status
Issue-Key: ssm|DescribeMaintenanceWindowTargets|2xx->4xx|$.Targets
Issue-Key: ssm|DescribeMaintenanceWindowTargets|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a2498ad83e7e296b1b2bd956eddf10c0ddb7eb0b

# ssm maintenance-window and patch-property list reads answer 400 where AWS serves the page (4 causes)

> _Note: this issue was identified against the code base at commit `a2498ad83e7e296b1b2bd956eddf10c0ddb7eb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindows

## Description
Four paginated SSM list reads refuse a request that sits at the EDGE of a documented input bound (page size, filter count, identifier length) with HTTP 400, where AWS accepts it and serves the page. All four share one fault: the handlers re-enforce page-size / filter-key / next-token rules as a local 'backstop' after the modeled boundary walk has already accepted the request, and that backstop refuses inputs the model permits. Three of the four reads shown below return a non-empty or empty-but-valid page on AWS; the emulator serves none of the output members at all.

Cause 1 of 4 — DescribeMaintenanceWindows (fixture ssm-describe-maintenance-windows-page-size-and-filter-count-edges, step task#4).
AWS: Smithy: DescribeMaintenanceWindows.Filters -> MaintenanceWindowFilterList @length(min 0, max 5); MaxResults -> MaintenanceWindowMaxResults @range(min 10, max 100); the operation models exactly ONE error, InternalServerError (HTTP 500). There is no modeled client error at all, so for any request whose Filters count and MaxResults sit inside those bounds AWS cannot answer 4xx — it answers HTTP 200 with WindowIdentities. The recording confirms it: status 200 with one MaintenanceWindowIdentity (Cutoff/Duration/Enabled/Name/NextExecutionTime/Schedule/StartDate/WindowId).
Emulator: HTTP 400 and WindowIdentities absent from the body ('$.WindowIdentities: missing (expected [...], got None)'). The handler refuses through crate::scaffolded::Scaffolded::validation — a ValidationException widened in on top of the modeled error set — from its filter-key check or its page-size/next-token backstop, although its own comment states 'The filter list's length (0..5) and MaxResults's range (10..100) are MODELLED constraints the centralized walk has already refused anything outside of'.
Why: a client paging maintenance windows at the documented maximum filter count or at a boundary MaxResults gets a hard 400 instead of its page, so an inventory/pagination walk aborts and the account looks as though it holds no windows.
Fix: the DescribeMaintenanceWindows handler's pre-read validation (filter-key check and window_page_size backstop) must accept every Filters length 0..5 and every MaxResults 10..100 and fall through to the store read.
Traces: ssm-describe-maintenance-windows-page-size-and-filter-count-edges#task#4; handler at services/service-com-amazonaws-ssm-amazonssm/src/ops/describe_maintenance_windows.rs:170-202.

Cause 2 of 4 — DescribeMaintenanceWindowExecutionTasks (fixture ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count, step task#3).
AWS: Smithy: WindowExecutionId @length(36,36) @pattern ^[0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12}$ (required); Filters @length(0,5); MaxResults @range(10,100); modeled errors DoesNotExistException (400) and InternalServerError (500). Recorded behavior: for an execution id at the exact 36-character length edge together with the maximum filter count, AWS answers HTTP 200 with WindowExecutionTaskIdentities = [] — an empty page, not a refusal.
Emulator: HTTP 400 with WindowExecutionTaskIdentities absent ('$.WindowExecutionTaskIdentities: missing (expected [], got None)').
Why: the client cannot distinguish 'this window execution ran no tasks' from 'the request was rejected'; a poller that treats 400 as fatal stops instead of reporting an empty task list.
Fix: the DescribeMaintenanceWindowExecutionTasks handler's identifier/filter/page-size validation — an in-pattern execution id that matches nothing must yield an empty WindowExecutionTaskIdentities page, not a refusal.
Traces: ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count#task#3.

Cause 3 of 4 — DescribePatchProperties (fixture ssm-describe-patch-properties-page-size-edge, step task#2).
AWS: Smithy: DescribePatchProperties.MaxResults -> MaxResults @range(min 1, max 50); OperatingSystem and Property required modeled enums; the operation models exactly one error, InternalServerError (HTTP 500) — no client error. Recorded: HTTP 200 with Properties = [{'Name':'Critical'},{'Name':'Important'},{'Name':'Low'},{'Name':'Medium'},{'Name':'None'}].
Emulator: HTTP 400 with Properties absent ('$.Properties: missing (expected [...], got None)').
Why: a caller enumerating the patch-property values it must use in CreatePatchBaseline/DescribeAvailablePatches filters gets a refusal at a legal page size and can never read the severity list.
Fix: the DescribePatchProperties handler's page-size backstop and next-token resolution (the token it issues is the value a page stopped on, so a resumed page must be served rather than refused as INVALID_NEXT_TOKEN).
Traces: ssm-describe-patch-properties-page-size-edge#task#2; handler at services/service-com-amazonaws-ssm-amazonssm/src/ops/describe_patch_properties.rs:190-236; bounds at services/service-com-amazonaws-ssm-amazonssm/src/state/patch_properties.rs:93-112.

Cause 4 of 4 — DescribeMaintenanceWindowTargets (fixture ssm-maintenance-window-targets-window-id-and-filters-length, step task#5).
AWS: Smithy: WindowId @length(20,20) @pattern ^mw-[0-9a-f]{17}$ (required); Filters @length(0,5); MaxResults @range(10,100); modeled errors DoesNotExistException (400) and InternalServerError (500). Recorded: HTTP 200 with Targets carrying one MaintenanceWindowTarget (Name, OwnerInformation, ResourceType INSTANCE, Targets [{Key: 'tag:<key>', Values: [...]}], WindowId, WindowTargetId).
Emulator: HTTP 400 with Targets absent ('$.Targets: missing (expected [...], got None)').
Why: targets registered on an existing window become unreadable at the documented filter-count/page-size edge, so a client cannot verify or reconcile what it registered.
Fix: the DescribeMaintenanceWindowTargets handler's window-id/filter/page-size validation must accept the modeled ranges and read the registered targets.
Traces: ssm-maintenance-window-targets-window-id-and-filters-length#task#5.

Related but NOT covering these: open issues '20261209T123728Z-ssm-refuses-requests-aws-serves-valid-automation-parameter.md' and '20261219T095403Z-ssm-accept-refuse-verdicts-invert-on-parameter-and.md' describe the same class on other operations; the replay reports these four clusters as unowned by any open issue, so they are net-new and are filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 2730/2874 steps passed):

1. fixture ssm-describe-maintenance-windows-page-size-and-filter-count-edges step task#4 — DescribeMaintenanceWindows: expected_status 200, actual_status 400. detail: 'status: expected 200, got 400; $.WindowIdentities: missing (expected [{Cutoff, Description, Duration, Enabled, Name, NextExecutionTime, Schedule, StartDate, WindowId}], got None)'.
2. fixture ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count step task#3 — DescribeMaintenanceWindowExecutionTasks: expected_status 200, actual_status 400. detail: 'status: expected 200, got 400; $.WindowExecutionTaskIdentities: missing (expected [], got None)'.
3. fixture ssm-describe-patch-properties-page-size-edge step task#2 — DescribePatchProperties: expected_status 200, actual_status 400. detail: "status: expected 200, got 400; $.Properties: missing (expected [{'Name': 'Critical'}, {'Name': 'Important'}, {'Name': 'Low'}, {'Name': 'Medium'}, {'Name': 'None'}], got None)".
4. fixture ssm-maintenance-window-targets-window-id-and-filters-length step task#5 — DescribeMaintenanceWindowTargets: expected_status 200, actual_status 400. detail: 'status: expected 200, got 400; $.Targets: missing (expected [{Name, OwnerInformation, ResourceType: INSTANCE, Targets: [{Key: tag:<k>, Values: [...]}] , WindowId, WindowTargetId}], got None)'.

Model evidence: DescribeMaintenanceWindows and DescribePatchProperties declare InternalServerError (500) as their ONLY error, so no 400 is a response AWS can give for an input inside the modeled Filters/MaxResults bounds. DescribeMaintenanceWindowTargets and DescribeMaintenanceWindowExecutionTasks additionally declare only DoesNotExistException (400), which is not what the recordings show for these in-bound requests.

The cluster detail records only the status and the absent output members, so the error code carried by the emulator's 400 body is not captured; what is certain is that the body carried none of the expected output members.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Observe these steps diverge:
   - ssm-describe-maintenance-windows-page-size-and-filter-count-edges step task#4 (DescribeMaintenanceWindows)
   - ssm-describe-maintenance-window-execution-tasks-id-length-and-filter-count step task#3 (DescribeMaintenanceWindowExecutionTasks)
   - ssm-describe-patch-properties-page-size-edge step task#2 (DescribePatchProperties)
   - ssm-maintenance-window-targets-window-id-and-filters-length step task#5 (DescribeMaintenanceWindowTargets)
4. Each replays the recorded request verbatim after its fixture's setup steps and expects HTTP 200 with the listed output member; the emulator answers HTTP 400 with that member absent.
5. Re-replay all four fixture steps after the fix; all four must answer 200 with the recorded output members.
