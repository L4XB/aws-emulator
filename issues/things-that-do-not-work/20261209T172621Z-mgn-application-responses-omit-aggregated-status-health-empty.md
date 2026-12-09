Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-archive-and-delete
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-archive-and-delete mgn-associate-source-servers-unknown-server-rejected mgn-disassociate-source-servers-unknown-server-rejected mgn-application-unarchive-returns-to-active-listing mgn-application-create-update-archive-delete mgn-inventory-import-of-own-application-succeeds mgn-application-wave-associate-disassociate mgn-list-applications-archive-filter-and-paging mgn-source-servers-of-new-application-none
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateApplication|2xx->2xx|$.applicationAggregatedStatus.healthStatus
Issue-Key: mgn|CreateApplication|2xx->2xx|$.isArchived
Issue-Key: mgn|ArchiveApplication|2xx->2xx|$.applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ArchiveApplication|2xx->2xx|$.applicationAggregatedStatus.progressStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[*].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[*].applicationAggregatedStatus.progressStatus
Issue-Key: mgn|CreateApplication|2xx->2xx|$.tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[*].tags
Issue-Key: mgn|UpdateApplication|2xx->2xx|$.applicationAggregatedStatus.healthStatus
Issue-Key: mgn|UpdateApplication|2xx->2xx|$.tags
Issue-Key: mgn|ArchiveApplication|2xx->2xx|$.tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e2ca484fc993f4680"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e2ca484fc993f4680"].tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e82e5d634c0f2a880"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e82e5d634c0f2a880"].tags
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn application responses omit aggregated status health, empty tags map and misreport archived progress

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
The mgn Application projection the emulator serializes is incomplete: the aggregated-status health enum is never set, an empty tag set is dropped instead of being serialized as an empty map, `isArchived` is emitted on create where AWS omits it, and the aggregated progress status never advances when an application is archived. The same three defects recur on every operation whose output shape is `Application` (CreateApplication, UpdateApplication, ArchiveApplication) and on the `ApplicationsList` items of ListApplications, so they are filed here as ONE bundle of 10 causes. ALL TEN must be closed before this issue is submitted.

Cause 1 of 10 — CreateApplication: applicationAggregatedStatus.healthStatus omitted and isArchived emitted.
AWS: Smithy: CreateApplication -> output shape `Application`, @http POST /CreateApplication code 201; `applicationAggregatedStatus` targets `ApplicationAggregatedStatus`, whose `healthStatus` member targets `ApplicationHealthStatus` (values HEALTHY, LAGGING, ERROR). The recorded response for a freshly created application with no source servers carries healthStatus = HEALTHY, and does NOT carry `isArchived` at all (`isArchived` targets smithy.api#Boolean with no @default, so an unset value is omitted from the body).
Emulator: `$.applicationAggregatedStatus.healthStatus` is absent, and `$.isArchived` is present with the value false.
Why: a client that reads application health off the create response sees no health at all and must treat a healthy application as unknown; a client that distinguishes "server did not report archival" from "explicitly not archived" sees the wrong one of the two.
Fix: the CreateApplication handler's Application serializer — populate ApplicationAggregatedStatus.healthStatus and stop serializing an unset isArchived.
Traces: mgn-application-archive-and-delete#setup#1.

Cause 2 of 10 — ArchiveApplication: healthStatus omitted and progressStatus stuck at NOT_STARTED.
AWS: Smithy: ArchiveApplication -> output shape `Application`, @http POST /ArchiveApplication code 200; `progressStatus` targets `ApplicationProgressStatus` (values NOT_STARTED, IN_PROGRESS, COMPLETED). Recorded behavior: once an application is archived its applicationAggregatedStatus reports progressStatus = COMPLETED and healthStatus = HEALTHY; while it is active with zero source servers it reports NOT_STARTED.
Emulator: healthStatus absent and progressStatus remains 'NOT_STARTED' after the archive succeeds.
Why: a client that polls ArchiveApplication's aggregated progress to decide the archive finished never observes COMPLETED and waits forever.
Fix: the ArchiveApplication handler's application state transition plus the Application serializer.
Traces: mgn-application-archive-and-delete#task#2.

Cause 3 of 10 — ListApplications items carry neither healthStatus nor the archived progressStatus.
AWS: Smithy: ListApplications -> output `ListApplicationsResponse.items` of `ApplicationsList` (element shape `Application`); every listed item carries the same aggregated status the single-resource operations return — healthStatus HEALTHY, progressStatus COMPLETED for an archived application (recorded behavior).
Emulator: `$.items[0].applicationAggregatedStatus.healthStatus` absent and `$.items[0].applicationAggregatedStatus.progressStatus` = 'NOT_STARTED'.
Why: list and get disagree on nothing, because both are wrong the same way — a console-style client that renders health from the list view renders blank health for every application.
Fix: the shared Application serializer used by ListApplications.
Traces: mgn-application-archive-and-delete#task#3.

Cause 4 of 10 — CreateApplication drops an empty tags map (in addition to causes 1's two fields).
AWS: Smithy: `Application.tags` targets `TagsMap` (@length 0..50, @sensitive). Recorded behavior: when the request carries no tags the response still carries `tags` as an empty JSON object {}.
Emulator: `$.tags` is absent entirely (and healthStatus/isArchived as in cause 1).
Why: a client that indexes response.tags[k] without a null guard — which is safe against AWS because the map is always present — faults on the emulator.
Fix: the Application serializer: serialize TagsMap as {} rather than omitting it when empty.
Traces: mgn-application-create-update-archive-delete#task#1.

Cause 5 of 10 — ListApplications items drop the empty tags map and healthStatus.
AWS: as cause 4, applied to each `ApplicationsList` element.
Emulator: `$.items[0].applicationAggregatedStatus.healthStatus` absent and `$.items[0].tags` absent.
Why: same as cause 4, on the paging path a client uses to enumerate everything.
Fix: the shared Application serializer used by ListApplications.
Traces: mgn-application-create-update-archive-delete#task#2.

Cause 6 of 10 — UpdateApplication drops healthStatus and the empty tags map.
AWS: Smithy: UpdateApplication -> output shape `Application`, @http POST /UpdateApplication code 200; same aggregated-status and tags contract as CreateApplication.
Emulator: `$.applicationAggregatedStatus.healthStatus` absent, `$.tags` absent.
Why: a client that re-renders an application from the update response loses the health and tag view it had.
Fix: the UpdateApplication handler's Application serializer.
Traces: mgn-application-create-update-archive-delete#task#3.

Cause 7 of 10 — ArchiveApplication drops healthStatus and empty tags and leaves progressStatus NOT_STARTED.
AWS: as causes 2 and 4 combined.
Emulator: healthStatus absent, tags absent, progressStatus 'NOT_STARTED' instead of 'COMPLETED'.
Why: as causes 2 and 4.
Fix: the ArchiveApplication handler and the Application serializer.
Traces: mgn-application-create-update-archive-delete#task#6.

Cause 8 of 10 — ListApplications items drop healthStatus and empty tags and report NOT_STARTED for an archived application.
AWS: as causes 2, 3 and 4 combined, per list element.
Emulator: `$.items[0].applicationAggregatedStatus.healthStatus` absent, `$.items[0].applicationAggregatedStatus.progressStatus` = 'NOT_STARTED', `$.items[0].tags` absent.
Why: as above.
Fix: the shared Application serializer used by ListApplications.
Traces: mgn-application-create-update-archive-delete#task#7.

Cause 9 of 10 — ListApplications omits healthStatus even when nothing else about the item diverges.
AWS: as cause 3.
Emulator: `$.items[0].applicationAggregatedStatus.healthStatus` absent (the sole divergence on this step).
Why: isolates the healthStatus omission from the tags and progress faults, so a fix that only addresses tags still fails here.
Fix: ApplicationAggregatedStatus construction in application state.
Traces: mgn-associate-source-servers-unknown-server-rejected#task#4.

Cause 10 of 10 — ListApplications omits healthStatus and empty tags for EVERY item of a multi-item page, not just the first.
AWS: as causes 3 and 4, applied to each element of `items`.
Emulator: both listed applications (matched by their `arn`) are missing `applicationAggregatedStatus.healthStatus` and `tags`.
Why: confirms the omission is in the per-item serializer, not in a first-element special case, so the filter/paging path is affected uniformly.
Fix: the shared Application serializer used by ListApplications.
Traces: mgn-list-applications-archive-filter-and-paging#task#4.

Related open issues that do NOT cover these: 20261207T200742Z-mgn-reopens-mgn-createapplication-again-refuses-the-served-account.md (an initialization-gate refusal, not a response-shape omission) and 20261208T184514Z-mgn-account-initialization-gate-never-refuses-the-served--r2.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-application-archive-and-delete#setup#1, CreateApplication, 201 vs 201):
  $.isArchived: type_mismatch (expected absent, got False)
  $.applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)

Cause 2 (mgn-application-archive-and-delete#task#2, ArchiveApplication, 200 vs 200):
  $.applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.applicationAggregatedStatus.progressStatus: value_mismatch (expected 'COMPLETED', got 'NOT_STARTED')

Cause 3 (mgn-application-archive-and-delete#task#3, ListApplications, 200 vs 200):
  $.items[0].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[0].applicationAggregatedStatus.progressStatus: value_mismatch (expected 'COMPLETED', got 'NOT_STARTED')

Cause 4 (mgn-application-create-update-archive-delete#task#1, CreateApplication, 201 vs 201):
  $.isArchived: type_mismatch (expected absent, got False)
  $.applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.tags: missing (expected {}, got None)

Cause 5 (mgn-application-create-update-archive-delete#task#2, ListApplications, 200 vs 200):
  $.items[0].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[0].tags: missing (expected {}, got None)
  (cluster also covers mgn-application-create-update-archive-delete#task#4, mgn-application-wave-associate-disassociate#task#5, mgn-list-applications-archive-filter-and-paging#task#3, mgn-list-applications-archive-filter-and-paging#task#7, mgn-source-servers-of-new-application-none#task#5)

Cause 6 (mgn-application-create-update-archive-delete#task#3, UpdateApplication, 200 vs 200):
  $.applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.tags: missing (expected {}, got None)

Cause 7 (mgn-application-create-update-archive-delete#task#6, ArchiveApplication, 200 vs 200):
  $.applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.applicationAggregatedStatus.progressStatus: value_mismatch (expected 'COMPLETED', got 'NOT_STARTED')
  $.tags: missing (expected {}, got None)
  (cluster also covers mgn-list-applications-archive-filter-and-paging#task#5, mgn-source-servers-of-new-application-none#task#6)

Cause 8 (mgn-application-create-update-archive-delete#task#7, ListApplications, 200 vs 200):
  $.items[0].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[0].applicationAggregatedStatus.progressStatus: value_mismatch (expected 'COMPLETED', got 'NOT_STARTED')
  $.items[0].tags: missing (expected {}, got None)
  (cluster also covers mgn-list-applications-archive-filter-and-paging#task#6)

Cause 9 (mgn-associate-source-servers-unknown-server-rejected#task#4, ListApplications, 200 vs 200):
  $.items[0].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  (cluster also covers mgn-disassociate-source-servers-unknown-server-rejected#task#4)

Cause 10 (mgn-list-applications-archive-filter-and-paging#task#4, ListApplications, 200 vs 200):
  $.items[arn=".../application/app-e2ca484fc993f4680"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn=".../application/app-e2ca484fc993f4680"].tags: missing (expected {}, got None)
  $.items[arn=".../application/app-e82e5d634c0f2a880"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn=".../application/app-e82e5d634c0f2a880"].tags: missing (expected {}, got None)

The ARNs, application ids and names above are per-run values from one recording and are not part of the requirement; the required parts are the presence of applicationAggregatedStatus.healthStatus, the presence of tags as {} when empty, the absence of an unset isArchived, and progressStatus = COMPLETED once archived.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-application-archive-and-delete, step setup#1 (CreateApplication) — POST /CreateApplication with {"name": "<app-name>"} and no tags; the 201 body omits applicationAggregatedStatus.healthStatus and carries isArchived:false.
4. Then POST /ArchiveApplication for that applicationID (mgn-application-archive-and-delete#task#2) and POST /ListApplications (task#3): applicationAggregatedStatus.progressStatus stays NOT_STARTED instead of becoming COMPLETED and healthStatus is still absent.
5. Repeat with a request that carries no tags and read `tags` from the response (mgn-application-create-update-archive-delete#task#1): it is absent instead of {}.
6. Re-replay every fixture#step listed in Traces/trace_ids to confirm all ten causes are closed.
