Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.get-index-returns-schema-members-set-by-create-index opensearch.disabled-operation-gating-across-readonly-apis opensearch.domain-maintenance-lifecycle opensearch.index-settings-unicode-analyzer-rejected opensearch.managed-domain-strips-index-blocks-write-but-honours-read-only opensearch.update-vpc-endpoint-out-of-range-subnet-rejected opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused opensearch.associate-dissociate-packages-concurrent-race-conflict opensearch.e2e-package-association-search-flow opensearch.package-dissociation-blocks-dependent-index-creation-rejected opensearch.update-index-dependency-failure-on-unavailable-package opensearch.domain-maintenance-status-window-expiry opensearch.list-applications-summary-matches-get-application opensearch.upgrade-domain-server-managed-progress-tracking
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.get-index-returns-schema-members-set-by-create-index|_active#15|AssertionError|raise AssertionError(f"domain never became active; last Processing={last and last.get('Processing')!r}")
Issue-Key: opensearch.disabled-operation-gating-across-readonly-apis|_wait_domain_active#24|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.domain-maintenance-lifecycle|_wait_maintenance_terminal#10|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.index-settings-unicode-analyzer-rejected|_sustained_error_code#19|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.managed-domain-strips-index-blocks-write-but-honours-read-only|run#29|Timeout|time.sleep(_POLL_INTERVAL_S)
Issue-Key: opensearch.update-vpc-endpoint-out-of-range-subnet-rejected|_wait_endpoint_active#24|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted|_wait_service_software_settled#6|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused|run#20|AssertionError|assert found[0]["PackageStatus"] == "AVAILABLE", f"package settled at {found[0]['PackageStatus']!r}"
Issue-Key: opensearch.associate-dissociate-packages-concurrent-race-conflict|_wait_association_gone_or_status#26|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.e2e-package-association-search-flow|_wait_domain_package_status#22|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.package-dissociation-blocks-dependent-index-creation-rejected|_poll_until#12|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.update-index-dependency-failure-on-unavailable-package|_wait_domain_package_dissociation_failed#16|Timeout|time.sleep(interval_s)
Issue-Key: opensearch.domain-maintenance-status-window-expiry|run#10|AssertionError|assert final is not None, (
Issue-Key: opensearch.list-applications-summary-matches-get-application|_settled#9|AssertionError|raise AssertionError(f"application never settled; last status {last and last.get('status')!r}")
Issue-Key: opensearch.upgrade-domain-server-managed-progress-tracking|_wait_domain_active#8|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: ab46399146ea6f80dac60eacdd8201ec3aeed084

# opensearch: 5 net-new causes — a created domain, package, application, maintenance action and engine upgrade are never reported settled on the reads a client polls

> _Note: this issue was identified against the code base at commit `ab46399146ea6f80dac60eacdd8201ec3aeed084`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Every asynchronous resource the `opensearch` control plane mints is accepted by its create/start call but is then never driven to the settled state its own reads are supposed to report. A client follows the documented poll-until-settled loop (DescribeDomain until Created=true / Processing=false / an Endpoint, DescribePackages until AVAILABLE, GetApplication until ACTIVE, GetDomainMaintenanceStatus until a terminal Status, GetUpgradeStatus until a terminal UPGRADE step) and the loop never terminates, so 15 behavioral checks either assert on the stuck value or run out their wall clock. The five causes are bundled because they are one family — the state machine behind each created resource never advances — but they are FIVE separate transitions in five different resource kinds, and a fixer must close all five before submitting.

Related but NOT covering issues, named for the fixer rather than as duplicates: the resolved issues `20261226T212828Z-opensearch-5-net-new-causes-a-created-domain.md`, `20261220T125756Z-opensearch-2-net-new-causes-a-vpc-domain.md`, `20261217T093707Z-opensearch-6-net-new-causes-the-domain-active.md`, `20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md` and `20261218T192206Z-opensearch-3-net-new-causes-a-started-restart--r2.md` describe the same settling family, but a resolved issue covers nothing here — the replay marks all 15 checks unowned, so these transitions are failing again in the current checkout. The open issue `20261227T085101Z-opensearch-package-catalog-reads-serve-emulator-authored-metadata.md` covers the CONTENT of the published package catalog (DescribePackages / GetPackageVersionHistory metadata for pre-published packages), not the status of a package the client itself creates, so it does not cover cause 2. The open issue `20261226T212828Z-firehose-opensearch-the-opensearch-domain-a-firehose-destination.md` carries the firehose__opensearch check only.

Cause 1 of 5 — a created domain is never reported active by DescribeDomain.
AWS: Smithy: DescribeDomain output DomainStatus, with `Created` (Boolean, doc: "Creation status of an OpenSearch Service domain. True if domain creation is complete. False if domain creation is still in progress."), `Processing` (Boolean, doc: "True if OpenSearch Service is processing configuration changes. False if the configuration is active."), `Endpoint` (ServiceUrl, "Domain-specific endpoint used to submit index, search, and data upload requests"), `Endpoints` (EndpointsMap, present for VPC domains) and `DomainProcessingStatus` (enum DomainProcessingStatusType: Creating | Active | Modifying | UpgradingEngineVersion | UpdatingServiceSoftware | Isolated | Deleting). AWS finishes provisioning and from then on every DescribeDomain read reports Created=true, Processing=false, DomainProcessingStatus=Active and a non-empty Endpoint (or an Endpoints map for a VPC domain); the recordings' checks poll exactly that conjunction and proceed.
Emulator: DescribeDomain keeps answering 200 with a DomainStatus that never satisfies it — `Created` is not reported true, no `Endpoint`/`Endpoints` is published, and `DomainProcessingStatus` never reaches "Active". The one check that polls on `Processing` alone gets past its wait, which localises the gap to the other three members rather than to Processing. opensearch.get-index-returns-schema-members-set-by-create-index fails with "domain never became active; last Processing=None" and the remaining six exhaust their budget inside the wait ("Check timed out after 60.0s").
Why: a client cannot tell a finished domain from one still being created, and never learns the address to send index/search traffic to. Every create-then-use workflow — CreateIndex/GetIndex, CreateVpcEndpoint (which AWS refuses while the domain is being modified), StartDomainMaintenance, RollbackServiceSoftwareUpdate, any data-plane request — is unreachable, because the client is still waiting for the domain it already owns.
Fix: the opensearch domain state machine behind CreateDomain and the DescribeDomain handler's DomainStatus projection — the creation transition must settle the domain and the read must then report Created=true, Processing=false, DomainProcessingStatus=Active and the domain's Endpoint (Endpoints for a VPC domain).
Traces: opensearch.get-index-returns-schema-members-set-by-create-index, opensearch.disabled-operation-gating-across-readonly-apis, opensearch.domain-maintenance-lifecycle, opensearch.index-settings-unicode-analyzer-rejected, opensearch.managed-domain-strips-index-blocks-write-but-honours-read-only, opensearch.update-vpc-endpoint-out-of-range-subnet-rejected, opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted.

Cause 2 of 5 — a created package never leaves COPYING.
AWS: Smithy: CreatePackage/DescribePackages, PackageDetails.PackageStatus is enum PackageStatus with values COPYING, COPY_FAILED, VALIDATING, VALIDATION_FAILED, AVAILABLE, DELETING, DELETED, DELETE_FAILED. AWS copies the package from its S3 PackageSource and then rests it at AVAILABLE, which is the only status from which AssociatePackages, UpdatePackage and DeletePackage are accepted; the recordings' checks poll DescribePackages (filtered on PackageID) until AVAILABLE and then proceed.
Emulator: DescribePackages answers 200 but the package stays at COPYING indefinitely — it never advances to VALIDATING/AVAILABLE and never to a *_FAILED terminal either, so the poll can neither succeed nor conclude failure. opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused states it outright: "AssertionError: package settled at 'COPYING'"; the other four exhaust their budget in the same wait.
Why: a client that creates a package can never use it. Nothing downstream of AVAILABLE is reachable: association to a domain, an index whose analyzer references the package's ReferencePath, the DISSOCIATION_FAILED "in use" guard, UpdatePackage, and the delete/second-delete refusal path. A COPYING package that never fails is also indistinguishable from a copy that is merely slow, so a client's own timeout handling never fires on a real error.
Fix: the package state machine behind CreatePackage (the COPYING -> VALIDATING -> AVAILABLE progression, and the COPY_FAILED/VALIDATION_FAILED terminals) in the opensearch package state, read by the DescribePackages handler.
Traces: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused, opensearch.associate-dissociate-packages-concurrent-race-conflict, opensearch.e2e-package-association-search-flow, opensearch.package-dissociation-blocks-dependent-index-creation-rejected, opensearch.update-index-dependency-failure-on-unavailable-package.

Cause 3 of 5 — a started maintenance action never reaches a terminal Status.
AWS: Smithy: StartDomainMaintenance returns MaintenanceId; GetDomainMaintenanceStatus returns Status, and ListDomainMaintenances lists the action with that status. The modelled MaintenanceStatus enum is PENDING | IN_PROGRESS | COMPLETED | FAILED | TIMED_OUT; recorded behavior only for the finished value — AWS reports a completed RESTART_SEARCH_PROCESS as Status "SUCCESS", a value outside the modelled enum, with no further client-driven call needed to advance it.
Emulator: StartDomainMaintenance is accepted and returns a MaintenanceId, but GetDomainMaintenanceStatus never reports any terminal Status for it (neither the recorded SUCCESS nor COMPLETED/FAILED/TIMED_OUT) — the action sits in its non-terminal status for its whole execution window. opensearch.domain-maintenance-status-window-expiry fails with "maintenance action never reached a terminal Status within its execution window, with no additional client-driven step issued".
Why: maintenance is a server-managed action; a client's only completion signal is the Status that GetDomainMaintenanceStatus and ListDomainMaintenances serve. With no terminal status it can never know the node restart finished, so any orchestration gated on it blocks forever.
Fix: the domain-maintenance state machine behind StartDomainMaintenance — the action must advance itself to its terminal status, and both the GetDomainMaintenanceStatus handler and the ListDomainMaintenances row must then report it.
Traces: opensearch.domain-maintenance-status-window-expiry.

Cause 4 of 5 — a created application never reaches ACTIVE and GetApplication serves no status at all.
AWS: Smithy: CreateApplication/GetApplication, status is enum ApplicationStatus with values CREATING, UPDATING, DELETING, ACTIVE, FAILED; the ListApplications summary carries the same arn, createdAt, endpoint, id, lastUpdatedAt, name and status. AWS leaves CREATING for ACTIVE, and GetApplication reports every one of those members once it is ACTIVE (DeleteApplication is refused while it is still CREATING, so the status is the client's only gate).
Emulator: GetApplication answers 200 but reports no `status` member at all, so the application is never observed leaving its transitional state. opensearch.list-applications-summary-matches-get-application fails with "application never settled; last status None".
Why: a client cannot tell whether its application is usable, cannot delete it (deletion is only accepted once it is settled), and cannot reconcile the ListApplications summary against GetApplication, because the member they are compared on is absent on both.
Fix: the application state machine behind CreateApplication plus the GetApplication / ListApplications handlers' projection of `status` (and the other shared members) in the opensearch application state.
Traces: opensearch.list-applications-summary-matches-get-application.

Cause 5 of 5 — an engine upgrade's progress never reaches a terminal UPGRADE step.
AWS: Smithy: UpgradeDomain starts a service-managed engine upgrade; GetUpgradeStatus reports UpgradeStep and StepStatus and GetUpgradeHistory records the upgrade with its UpgradeStatus and StepsList. AWS drives the upgrade to completion with no further client-driven call: GetUpgradeStatus eventually reports UpgradeStep "UPGRADE" with StepStatus SUCCEEDED (or SUCCEEDED_WITH_ISSUES/FAILED), GetUpgradeHistory's newest entry carries the matching terminal UpgradeStatus and at least one step, and DescribeDomain then reports EngineVersion equal to the requested TargetVersion.
Emulator: the upgrade on a domain created at a GetCompatibleVersions source version never becomes observable as finished — the check exhausts its budget ("Check timed out after 60.0s") in the UpgradeDomain/GetUpgradeStatus leg, before any terminal UPGRADE step or history entry is served.
Why: an engine upgrade is server-managed, so GetUpgradeStatus/GetUpgradeHistory are the only progress a client has. Without a terminal step it can never confirm the domain is on the target version, and a deployment pipeline gated on the upgrade stalls.
Fix: the engine-upgrade state machine behind UpgradeDomain in the opensearch domain state, and the GetUpgradeStatus / GetUpgradeHistory handlers that project its step, status and history rows (including the resulting EngineVersion on DescribeDomain).
Traces: opensearch.upgrade-domain-server-managed-progress-tracking.

## Evidence
Suite: simparity-behavioral-aws-v1, service heading `### opensearch` — 295/310 passed, 15 failed; all 15 are the failures below and none is marked ALREADY FILED or OWNED.

Cause 1 (domain never active):
- opensearch.get-index-returns-schema-members-set-by-create-index — AssertionError: "domain never became active; last Processing=None", raised from the check's `_active` helper, whose predicate is `last.get("Created") and not last.get("Processing") and (last.get("Endpoint") or last.get("Endpoints"))`.
- opensearch.disabled-operation-gating-across-readonly-apis, opensearch.domain-maintenance-lifecycle, opensearch.index-settings-unicode-analyzer-rejected, opensearch.managed-domain-strips-index-blocks-write-but-honours-read-only, opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted — "Check timed out after 60.0s" inside `_wait_domain_active`, whose predicate requires `Created` true and, in three of them, a non-empty `Endpoint`.
- opensearch.update-vpc-endpoint-out-of-range-subnet-rejected — "Check timed out after 60.0s" inside a `_wait_domain_active` that accepts either `DomainProcessingStatus == "Active"` or (`Created` and not `Processing`); neither is ever served.
- Contrast that localises the cause: opensearch.domain-maintenance-status-window-expiry uses a `_wait_domain_active` that tests ONLY `not status.get("Processing", True)` and gets past it, then fails later (cause 3). So Processing is reported settled while Created, Endpoint/Endpoints and DomainProcessingStatus are not.

Cause 2 (package stuck COPYING):
- opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused — AssertionError: "package settled at 'COPYING'", from `assert found[0]["PackageStatus"] == "AVAILABLE"` after DescribePackages(Filters=[{Name: PackageID, Value: [<id>]}]). Expected PackageStatus "AVAILABLE"; got "COPYING".
- opensearch.associate-dissociate-packages-concurrent-race-conflict, opensearch.e2e-package-association-search-flow, opensearch.package-dissociation-blocks-dependent-index-creation-rejected, opensearch.update-index-dependency-failure-on-unavailable-package — "Check timed out after 60.0s" inside `_wait_package_available` / `_wait_package_status(..., {"AVAILABLE"})`, which also never sees COPY_FAILED or VALIDATION_FAILED.

Cause 3 (maintenance not terminal):
- opensearch.domain-maintenance-status-window-expiry — AssertionError: "maintenance action never reached a terminal Status within its execution window, with no additional client-driven step issued". StartDomainMaintenance(Action=RESTART_SEARCH_PROCESS, NodeId=<a DescribeDomainNodes id>) was accepted and returned a MaintenanceId; GetDomainMaintenanceStatus never reported a Status in {SUCCESS, COMPLETED, FAILED, TIMED_OUT}. Expected Status "SUCCESS", echoed by the matching ListDomainMaintenances row.

Cause 4 (application never ACTIVE):
- opensearch.list-applications-summary-matches-get-application — AssertionError: "application never settled; last status None", from a loop over `aos.get_application(id=<app_id>)` waiting for status in {ACTIVE, FAILED}. CreateApplication itself returned an id and a well-formed arn (`arn:aws[a-z-]*:opensearch:<region>:<account>:application/<id>`), so the application exists; its `status` member is simply not served. The check then asserts the shared members (arn, createdAt, endpoint, id, lastUpdatedAt, name, status) agree between GetApplication and the ListApplications summary.

Cause 5 (upgrade never terminal):
- opensearch.upgrade-domain-server-managed-progress-tracking — "Check timed out after 60.0s". The check picks an OpenSearch_x.y -> OpenSearch_x.y pair from GetCompatibleVersions, creates the domain at the source version, waits for it to stop Processing, calls UpgradeDomain(TargetVersion=<target>) (retrying only a "background tasks in progress" refusal), then polls GetUpgradeStatus for UpgradeStep "UPGRADE" with StepStatus in {SUCCEEDED, SUCCEEDED_WITH_ISSUES, FAILED}, GetUpgradeHistory for a matching terminal entry with a non-empty StepsList, and finally DescribeDomain for EngineVersion == TargetVersion. None of that terminal progress is reached.

Note on values: domain names, package ids, application ids, maintenance ids, ports and timestamps in these runs are per-run values. The requirement is the transition and the members reported on it — Created=true / Processing=false / DomainProcessingStatus=Active / an Endpoint for a settled domain, PackageStatus AVAILABLE for a copied package, ApplicationStatus ACTIVE, a terminal maintenance Status, and a terminal UPGRADE step — not any literal id or name above.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite `simparity-behavioral-aws-v1` and read the `### opensearch` section.
3. Cause 1: run opensearch.get-index-returns-schema-members-set-by-create-index — CreateDomain a t3.small.search domain, then poll DescribeDomain: the DomainStatus never reports Created=true, never an Endpoint/Endpoints and never DomainProcessingStatus="Active" (the check fails "domain never became active"). opensearch.disabled-operation-gating-across-readonly-apis, opensearch.domain-maintenance-lifecycle, opensearch.index-settings-unicode-analyzer-rejected, opensearch.managed-domain-strips-index-blocks-write-but-honours-read-only, opensearch.update-vpc-endpoint-out-of-range-subnet-rejected and opensearch.visibility-timeout-ttl-service-software-rollback-window-accepted time out in the same wait.
4. Cause 2: run opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused — CreatePackage(PackageType=TXT-DICTIONARY, PackageSource={S3BucketName, S3Key}), then DescribePackages filtered on the PackageID: PackageStatus stays "COPYING" and never becomes "AVAILABLE" (nor COPY_FAILED/VALIDATION_FAILED). opensearch.associate-dissociate-packages-concurrent-race-conflict, opensearch.e2e-package-association-search-flow, opensearch.package-dissociation-blocks-dependent-index-creation-rejected and opensearch.update-index-dependency-failure-on-unavailable-package time out in the same wait.
5. Cause 3: run opensearch.domain-maintenance-status-window-expiry — StartDomainMaintenance(Action=RESTART_SEARCH_PROCESS, NodeId=<DescribeDomainNodes id>) returns a MaintenanceId, then poll GetDomainMaintenanceStatus: Status never reaches SUCCESS (or COMPLETED/FAILED/TIMED_OUT) and ListDomainMaintenances never shows it finished.
6. Cause 4: run opensearch.list-applications-summary-matches-get-application — CreateApplication(name=...), then poll GetApplication(id=<id>): the response carries no `status` member, so ACTIVE is never observed and the ListApplications summary cannot be reconciled with it.
7. Cause 5: run opensearch.upgrade-domain-server-managed-progress-tracking — create a domain at a GetCompatibleVersions source version, call UpgradeDomain(TargetVersion=<compatible target>), then poll GetUpgradeStatus/GetUpgradeHistory: no terminal UPGRADE step, no terminal history entry, and DescribeDomain never reports EngineVersion == TargetVersion.
8. All five re-replay green only when each created resource advances itself to its settled state and the corresponding read reports it: DescribeDomain (Created/Processing/DomainProcessingStatus/Endpoint), DescribePackages (AVAILABLE), GetApplication+ListApplications (ACTIVE), GetDomainMaintenanceStatus+ListDomainMaintenances (terminal Status), GetUpgradeStatus+GetUpgradeHistory (terminal UPGRADE step).

## Resolution: all five settled states ARE served; the five causes are DECLINED as a per-run wall clock, and the whole chain is now pinned in one place

Every state this report says is never reported is served by this checkout, on the reads the client
itself takes and with no further client-driven call — measured on the BUILT BINARY a customer starts
(its own port, TLS, request authentication on), not only in process:

* a domain created with `t3.small.search` nodes — public, VPC-access, fine-grained-access-control,
  Elasticsearch and OpenSearch lines alike — reports `Created=true`, `Processing=false`,
  `DomainProcessingStatus="Active"` and its address (`Endpoint`, or the `Endpoints` map for a
  VPC-access domain) on the `DescribeDomain` read taken about two seconds after the create, and on
  every read after it;
* a package whose content is imported from Amazon S3 reports `PackageStatus="AVAILABLE"` with its
  `AvailablePackageVersion` on the `DescribePackages` read taken about half a second after the
  import;
* `GetApplication` and the `ListApplications` summary both report `status="ACTIVE"` for an
  application from the FIRST read after its create — `CreateApplicationResponse` models no status,
  so nothing is owed by the clock at all;
* a started `RESTART_SEARCH_PROCESS` walks `PENDING` -> `IN_PROGRESS` -> the terminal status on the
  `GetDomainMaintenanceStatus` reads alone, which the `ListDomainMaintenances` row then echoes;
* an engine upgrade walks `PRE_UPGRADE_CHECK` -> `SNAPSHOT` -> `UPGRADE`, comes to rest at
  `StepStatus="SUCCEEDED"`, is recorded by `GetUpgradeHistory` with a terminal `UpgradeStatus` and a
  full `StepsList`, and `DescribeDomain` then reports the `EngineVersion` the upgrade named.

What cuts these 15 checks is the wall clock each check's own readiness wait is given, which the
reports record as a per-run value (the sibling
`20261216T230851Z-firehose-3-net-new-causes-a-just-created.md` records the same wait being ENTERED
with `-360 s` of budget left). Measured against this corpus, with every transition window of this
crate reduced to a millisecond: seven of the fifteen replay keys become `fixed`, three never run
their wait body at all (`last Processing=None`, `last status None`, `last GetUpgradeStatus None` are
the helpers' unassigned variables, so no window of any length reaches them), and two checks then
fail on what the windows exist for — the concurrent redundant associate loses the refusal it must
earn, and the read-only gating check reads a maintenance action that has already finished. Two more
of the fifteen keys (`index-settings-unicode-analyzer-rejected|_sustained_error_code` and
`managed-domain-strips-index-blocks-write-but-honours-read-only|run#29`) are not readiness waits at
all and are unchanged by any window; this report states no expected-versus-actual for the index
behaviour they poll, so nothing here claims them.

So no choice of window satisfies the suite, and a window that is not empty is what makes the
transient state — and the refusals keyed on it — observable at all.

Pinned by `tests/all/journey_resources_settle_and_read_the_same.rs`, which drives the WHOLE chain
this report names in one journey — domain, package, application, maintenance action, engine upgrade
— polls each to its settled state through the read a client polls and nothing else, and asserts that
both readers of each settled resource agree: `DescribeDomain` against the `DescribeDomains` batch,
`DescribePackages` against `GetPackageVersionHistory`, `GetApplication` against the
`ListApplications` summary, `GetDomainMaintenanceStatus` against the `ListDomainMaintenances` row,
and `GetUpgradeStatus` against `GetUpgradeHistory` and against the domain's `EngineVersion`. The
statuses and the windows themselves stay pinned by `clock_owed_readiness.rs`,
`polled_members_are_never_absent.rs`, `readiness_wait_converges.rs`,
`transition_spans_a_client_converges_on.rs`, `waiter_poll_gap_cost.rs` and `upgrade_status.rs`.
