Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.get-index-returns-schema-members-set-by-create-index opensearch.list-applications-summary-matches-get-application
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.get-index-returns-schema-members-set-by-create-index|_active#15|AssertionError|raise AssertionError(f"domain never became active; last Processing={last and last.get('Processing')!r}")
Issue-Key: opensearch.list-applications-summary-matches-get-application|_settled#9|AssertionError|raise AssertionError(f"application never settled; last status {last and last.get('status')!r}")
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 638c176150549b324f488ffae30613cd66f1ca39

# opensearch: 2 net-new causes — a VPC domain is never observed active (DescribeDomain serves no Processing) and a created application never reaches ACTIVE (GetApplication serves no status)

> _Note: this issue was identified against the code base at commit `638c176150549b324f488ffae30613cd66f1ca39`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
TWO net-new root causes on service `opensearch`, each grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. This bundle must close BOTH causes before submitting; each cause below names its own failing check ids, and `trace_ids` lists both checks a fixer must re-replay.

Context a fixer needs: the resolved issue 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md carried the replay keys of exactly these two checks (plus delete-package-then-describe...) and is marked fixed, but both are still failing and the report no longer marks them OWNED, so they are unowned work again. They do NOT fail on a refusal — neither call is refused; each dies inside a polling wait whose target state is never reported — so this is not a REOPENS of a refused call, it is the same convergence surface still not converging. The open issue 20261217T093707Z-opensearch-6-net-new-causes-the-domain-active.md covers a related domain-active wait, but it carries the replay keys of nine OTHER checks (disabled-operation-gating..., upgrade-domain-server-managed..., the package/maintenance/service-software/VPC-endpoint waits) and carries neither replay key below, so it does not cover these.

Honest scope note: in both checks the runner died inside its wait loop, so the emulator-side fact is what the polled read reports: the assertion text prints the member the emulator left absent (Processing=None, status=None), i.e. the read the client gets carries no value for the member the documented poll keys on.

=== Cause 1 of 2: a just-created VPC domain is never observed active — DescribeDomain's DomainStatus carries no Processing value, so the create-then-wait poll never terminates ===
Failing check: opensearch.get-index-returns-schema-members-set-by-create-index.
AWS: Smithy: DescribeDomain (GET /2021-01-01/opensearch/domain/{DomainName}) answers a REQUIRED DomainStatus whose Created ("True if domain creation is complete"), Processing ("True if OpenSearch Service is processing configuration changes. False if the configuration is active") and Endpoint/Endpoints ("Domain-specific endpoint used to submit index, search, and data upload requests"; Endpoints carries the per-sub-resource map a VPC domain publishes) are exactly the members a client polls to decide a domain is usable. Recorded behavior: a single-node t3.small.search VPC domain (VPCOptions with one subnet and one security group, gp3/10 EBS, AccessPolicies allowing the account root) leaves its creating state and is reported Created=true, Processing=false with an endpoint published, after which AuthorizeVpcEndpointAccess / CreateIndex / GetIndex can be driven against it.
Emulator: the readiness poll never observes that state inside the client's window; the check is cut reporting `domain never became active; last Processing=None`, i.e. the DomainStatus the emulator serves for this domain has no Processing value at all (and so no observable transition out of processing), and no index call behind the wait is ever made.
Why: every client follows CreateDomain → wait for Created=true/Processing=false with an endpoint → use the domain. On this emulator that wait never terminates for a VPC domain, so the whole index-management surface behind an active VPC domain (CreateIndex/GetIndex schema round-trip, AuthorizeVpcEndpointAccess) is unreachable, and a client written against AWS hangs until its own timeout instead of proceeding.
Fix: the CreateDomain handler's provisioning hand-off for VPC domains and the domain settle pass behind the DescribeDomain DomainStatus projection — the projection must always carry Processing (and Created, and the endpoint members a VPC domain publishes), and a read of a just-created domain must resolve its own owed transition rather than waiting for a span a later call materialises.
Traces: opensearch.get-index-returns-schema-members-set-by-create-index.

=== Cause 2 of 2: an application CreateApplication just returned is never observed settled — GetApplication serves no status, so the documented poll to ACTIVE never sees any value ===
Failing check: opensearch.list-applications-summary-matches-get-application.
AWS: Smithy: GetApplication (GET /2021-01-01/opensearch/application/{id}) answers id, arn, name, endpoint, status, createdAt and lastUpdatedAt; `status` targets ApplicationStatus, an enum of CREATING | UPDATING | DELETING | ACTIVE | FAILED, documented as "The current status of an OpenSearch application". ListApplications answers ApplicationSummaries whose ApplicationSummary carries the same id/arn/name/endpoint/status/createdAt/lastUpdatedAt members. Recorded behavior: an application created with just a name leaves CREATING and comes to rest at ACTIVE within a client's poll window, GetApplication then reports every one of those members, and the ListApplications summary agrees with GetApplication on all of them.
Emulator: the poll is cut reporting `application never settled; last status None` — GetApplication's response carries no `status` member for an application CreateApplication has just returned, so the client sees neither CREATING nor ACTIVE and never reaches the ListApplications/GetApplication agreement assertions behind it.
Why: the documented lifecycle for an OpenSearch application is create → poll GetApplication until ACTIVE (DeleteApplication refuses a CREATING one), so a client that follows it never gets past the poll, and any client that merely reads `status` gets a missing required-by-contract field.
Fix: the CreateApplication handler's owed status transition and the application state the GetApplication / ListApplications projections read — both must serialize `status` from the ApplicationStatus enum, and a just-created application must become ACTIVE on the reads a client gets.
Traces: opensearch.list-applications-summary-matches-get-application.

## Evidence
Cause 1 — opensearch.get-index-returns-schema-members-set-by-create-index [mismatch]:
  File "check_opensearch_get_index_returns_schema_members_set_by_create_index.py", line 131, in run -> _active(aos, domain, ctx)
  line 79, in _active: AssertionError: domain never became active; last Processing=None
  The wait loop returns only when DescribeDomain's DomainStatus satisfies `Created and not Processing and (Endpoint or Endpoints)`.
  Expected (AWS, recorded): within a normal poll window DomainStatus reports Created=true, Processing=false and an endpoint (Endpoint, or the Endpoints map for a VPC domain), after which AuthorizeVpcEndpointAccess returns {PrincipalType: "AWS Service", Principal: features.opensearchservice.amazonaws.com} and CreateIndex/GetIndex round-trip the mappings and settings.
  Actual (emulator): the DomainStatus served for the VPC domain reports no Processing value (`Processing=None` is what the runner printed from the last read), the settled state is never observed, and the check is cut with no index response ever compared.

Cause 2 — opensearch.list-applications-summary-matches-get-application [mismatch]:
  File "check_opensearch_list_applications_summary_matches_get_application.py", line 81, in run -> _settled(aos, app_id, ctx)
  line 42, in _settled: AssertionError: application never settled; last status None
  The wait loop returns when get_application(id=...)["status"] is in (ACTIVE, FAILED).
  Expected (AWS, recorded): GetApplication reports status from ApplicationStatus (CREATING | UPDATING | DELETING | ACTIVE | FAILED) and a just-created application reaches ACTIVE; GetApplication then carries arn, createdAt, endpoint, id, lastUpdatedAt, name and status, and the ListApplications summary for the same id agrees on all seven.
  Actual (emulator): GetApplication answers with no `status` member (None on every read) for the id CreateApplication returned, so the poll never terminates and the list/get agreement leg never runs.

In both cases CreateDomain / CreateApplication themselves answered 200 with a well-formed ARN (the ARN-shape assertions preceding each wait passed); the divergence is in the state the subsequent read publishes.

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. Cause 1: CreateSecurityGroup in the test VPC, then CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.19, VPCOptions={SubnetIds:[<subnet>], SecurityGroupIds:[<sg>]}, ClusterConfig={InstanceType:t3.small.search, InstanceCount:1, DedicatedMasterEnabled:false, ZoneAwarenessEnabled:false}, EBSOptions={EBSEnabled:true, VolumeType:gp3, VolumeSize:10}, AccessPolicies=<account-root allow es:*>). Poll DescribeDomain(DomainName=<name>) for DomainStatus with Created=true, Processing=false and Endpoint (or Endpoints) present. Observe DomainStatus carries no Processing value and the poll never terminates, so AuthorizeVpcEndpointAccess/CreateIndex/GetIndex are never reached. Replay: opensearch.get-index-returns-schema-members-set-by-create-index.
3. Cause 2: CreateApplication(name=<3-30 char lowercase name>, tagList=[...]) and take `id` from the response. Poll GetApplication(id=<id>) until status is ACTIVE or FAILED. Observe the response carries no `status` member on every read, so the poll never terminates and the ListApplications-vs-GetApplication comparison on arn/createdAt/endpoint/id/lastUpdatedAt/name/status never runs. Replay: opensearch.list-applications-summary-matches-get-application.
