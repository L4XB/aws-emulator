Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.create-application-same-client-token-returns-first-application opensearch.list-applications-summary-matches-get-application opensearch.get-index-returns-schema-members-set-by-create-index
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.create-application-same-client-token-returns-first-application|run#25|AssertionError|assert got["status"] == "ACTIVE", f"application settled at {got['status']!r}, expected ACTIVE"
Issue-Key: opensearch.list-applications-summary-matches-get-application|_settled#9|AssertionError|raise AssertionError(f"application never settled; last status {last and last.get('status')!r}")
Issue-Key: opensearch.get-index-returns-schema-members-set-by-create-index|_active#15|AssertionError|raise AssertionError(f"domain never became active; last Processing={last and last.get('Processing')!r}")
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 7a2865170797c6f6da349aaf788d2c89c7bc3768

# opensearch: 2 net-new causes — a created application is never observed leaving CREATING, and a VPC domain is never reported active so the CreateIndex/GetIndex path is unreachable

> _Note: this issue was identified against the code base at commit `7a2865170797c6f6da349aaf788d2c89c7bc3768`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApplication

## Description
Two net-new root causes in the opensearch crate, both on the "transient record reaches its settled state" path, both grounded in behavioral checks the replay reports as unowned (no ALREADY FILED / OWNED marker). Neither is covered by an open issue; the closest ones describe different defects on the same resources (20261207T151038Z-opensearch-3-net-new-causes-a-started-restart.md, for a maintenance action that never reaches a terminal status, and 20261209T151542Z / 20261209T193139Z for the GetIndex IndexSchema projection).

Cause 1 of 2: a newly created OpenSearch UI application never reaches ACTIVE for any reader in the client's session — GetApplication keeps answering status CREATING.
Failing checks: opensearch.create-application-same-client-token-returns-first-application, opensearch.list-applications-summary-matches-get-application.
AWS: Smithy — CreateApplication (POST /2021-01-01/opensearch/application, 200) mints the application; GetApplication (GET /2021-01-01/opensearch/application/{id}, 200) reports `status` targeting ApplicationStatus, an enum whose values are CREATING | UPDATING | DELETING | ACTIVE | FAILED, documented as "The current status of an OpenSearch application". ListApplications reports the same member on ApplicationSummary. The model does not state a timing, so the lifecycle itself is recorded behavior only: a create that is accepted leaves the transient CREATING state and settles in ACTIVE (or FAILED), and every read of the application after that instant — GetApplication and the ListApplications summary alike — reports that settled status. A client's contract is only that polling GetApplication terminates in a settled status; CREATING is a transient, not a resting, state.
Emulator: for the whole life of both checks no read ever reported a settled status. In create-application-same-client-token-returns-first-application, after CreateApplication, a same-clientToken retry, a same-name/fresh-token ConflictException and a ListApplications poll that already listed the application, GetApplication answered status 'CREATING' (assertion: "application settled at 'CREATING', expected ACTIVE"). In list-applications-summary-matches-get-application, the GetApplication poll for a settled status (ACTIVE or FAILED) produced no settled read at all and the check abandoned it with "application never settled; last status None" — i.e. the ListApplications/GetApplication parity assertions on arn, createdAt, endpoint, id, lastUpdatedAt, name and status are never reached.
Hypothesis (not stated by the model or the recording): the settle is owed rather than performed — services/service-com-amazonaws-opensearch-amazonopensearchservice/src/ops/create_application.rs stores status = APPLICATION_STATUS_CREATING with owed = ACTIVE due `now + state::PROVISIONING`, and GetApplication materialises it only on a later read (ops/get_application.rs -> store.settled_application_mut). The CREATING window the emulator chooses (crate::state::PROVISIONING) is longer than a client's immediate read-back, and longer than the wait the behavioral checks can afford, so the settled status is never observed. The replay budget interacts with this: the window a check reserves for settling is derived from its remaining per-check time, so an emulator whose transient window is not left behind by the next few calls is observed in CREATING only.
Why: a client that does CreateApplication and then polls GetApplication (or ListApplications) before using the application — the documented way to wait for an application — sees only CREATING and either loops to its own deadline or acts on an application it believes is still provisioning. DeleteApplication of a CREATING application is refused, so the resource also cannot be cleaned up, which leaks state into later work.
Fix: the application lifecycle in the opensearch crate's state (crate::state::Application / the state's settle_applications and settled_application_mut, and the span crate::state::PROVISIONING that create_application.rs owes the ACTIVE move at) — a created application must be reported ACTIVE by the reads that follow the create in the same session, and the ListApplications summary must agree with GetApplication on that status.
Traces: opensearch.create-application-same-client-token-returns-first-application, opensearch.list-applications-summary-matches-get-application.

Cause 2 of 2: a VPC-attached domain created by CreateDomain is never reported as an active domain, so no index operation on it is ever reachable.
Failing check: opensearch.get-index-returns-schema-members-set-by-create-index.
AWS: Smithy — CreateDomain answers 200 with DomainStatus; DescribeDomain (GET, 200) reports DomainStatus with Created ("True if domain creation is complete. False if domain creation is still in progress"), Processing ("True if OpenSearch Service is processing configuration changes. False if the configuration is active") and, for a domain in a VPC, Endpoints — "the key-value pair that exists if the OpenSearch Service domain uses VPC endpoints", e.g. the 'vpc' key — rather than the public Endpoint. The lifecycle timing is recorded behavior only: a DescribeDomain poll on an accepted CreateDomain terminates in a DomainStatus with Created=true, Processing=false and a published endpoint (Endpoint, or an Endpoints entry for a VPC domain), which is the precondition for AuthorizeVpcEndpointAccess, CreateIndex and GetIndex on that domain.
Emulator: CreateSecurityGroup and CreateDomain were accepted (the DomainStatus.ARN matched arn:aws*:es:<region>:<account>:domain/<name>), but the check's readiness wait over DescribeDomain — Created && !Processing && (Endpoint || Endpoints) — produced no qualifying DomainStatus and the check gave up with "domain never became active; last Processing=None" (no DescribeDomain result was retained at all). Everything after it — AuthorizeVpcEndpointAccess for features.opensearchservice.amazonaws.com, CreateIndex with mappings/settings, and the GetIndex read-back of those members — was never exercised.
Hypothesis (not stated by the model or the recording): readiness of a freshly created VPC domain is not reported within the window a client/check can wait; the emulator owes the create's outcome a stored span (crate::state::DOMAIN_PROVISIONING / DOMAIN_WORK) materialised on a later read, and the descriptors withhold the endpoint until the cluster behind it exists (Domain::cluster_exists), so a poll that cannot wait that long never sees an active domain.
Why: every data-plane and index operation on a domain is gated on the domain being reported active, so a client that follows CreateDomain with the documented DescribeDomain wait never gets to call CreateIndex/GetIndex, AuthorizeVpcEndpointAccess or anything else on a VPC domain — the whole VPC-domain index path is unreachable, independently of the separately filed GetIndex projection defects.
Fix: the CreateDomain/DescribeDomain readiness path in the opensearch crate — the domain state's provisioning settle (crate::state domains module, the DOMAIN_PROVISIONING span and the endpoint-withholding predicate) and the DescribeDomain DomainStatus projection, so a created VPC domain is reported with Created=true, Processing=false and an Endpoints entry for the 'vpc' key by the reads that follow the create.
Traces: opensearch.get-index-returns-schema-members-set-by-create-index.

## Evidence
Cause 1 — opensearch.create-application-same-client-token-returns-first-application [mismatch]:
  File "check_opensearch_create_application_same_client_token_returns_first_application.py", line 98, in run
    assert got["status"] == "ACTIVE", ...
  AssertionError: application settled at 'CREATING', expected ACTIVE
  (CreateApplication 200, the same-clientToken retry returned the same id/arn/name, the same-name/fresh-token call was refused ConflictException "Application name <name> already exists", and ListApplications listed exactly the created id — only the status never settled. HTTP status and error code of every call matched; the divergence is the value of GetApplicationResponse.status.)

Cause 1 — opensearch.list-applications-summary-matches-get-application [mismatch]:
  File "check_opensearch_list_applications_summary_matches_get_application.py", line 42, in _settled
    raise AssertionError(f"application never settled; last status {last and last.get('status')!r}")
  AssertionError: application never settled; last status None
  (CreateApplication 200 with a well-formed id matching ^[a-z0-9]{3,30}$ and arn arn:aws*:opensearch:<region>:<account>:application/<id>; no read reported status ACTIVE or FAILED, so the arn/createdAt/endpoint/id/lastUpdatedAt/name/status parity between the ListApplications summary and GetApplication was never compared.)

Cause 2 — opensearch.get-index-returns-schema-members-set-by-create-index [mismatch]:
  File "check_opensearch_get_index_returns_schema_members_set_by_create_index.py", line 131, in run -> line 79, in _active
    raise AssertionError(f"domain never became active; last Processing={last and last.get('Processing')!r}")
  AssertionError: domain never became active; last Processing=None
  (CreateDomain of a t3.small.search / 1 node / gp3 10 GiB OpenSearch_2.19 domain in one private subnet was accepted and its ARN matched arn:aws*:es:<region>:<account>:domain/<name>; the DescribeDomain readiness predicate Created && !Processing && (Endpoint || Endpoints) was never satisfied, so AuthorizeVpcEndpointAccess, CreateIndex and GetIndex on that domain were never reached.)

All names, ids, accounts, regions and timestamps above are per-run values and are not part of the requirement; the requirement is that a created application is reported ACTIVE and a created domain is reported Created=true / Processing=false with a published (VPC) endpoint by the reads that follow the create.

## Steps to Reproduce
Cause 1:
1. Replay check opensearch.create-application-same-client-token-returns-first-application: CreateApplication{name=<3-30 lowercase name>, clientToken=<uuid>, tagList=[...]}, repeat it with the same clientToken (same id/arn/name is returned), issue the same name with a fresh clientToken (ConflictException), poll ListApplications until the id appears, then call GetApplication{id}. Observe status 'CREATING' where AWS's poll terminates in 'ACTIVE'.
2. Replay check opensearch.list-applications-summary-matches-get-application: CreateApplication{name,...}, then poll GetApplication{id} for a status in (ACTIVE, FAILED). Observe no settled status is ever reported, so the ListApplications-summary vs GetApplication parity on arn/createdAt/endpoint/id/lastUpdatedAt/name/status is never evaluated.

Cause 2:
3. Replay check opensearch.get-index-returns-schema-members-set-by-create-index: CreateSecurityGroup in the test VPC, then CreateDomain{DomainName, VPCOptions{SubnetIds:[subnet], SecurityGroupIds:[sg]}, EngineVersion=OpenSearch_2.19, ClusterConfig{t3.small.search,1,no master,no zone awareness}, EBSOptions{gp3,10}, AccessPolicies}, then poll DescribeDomain{DomainName} for DomainStatus with Created=true, Processing=false and Endpoint or Endpoints present. Observe the poll never sees such a DomainStatus, so AuthorizeVpcEndpointAccess{Service=features.opensearchservice.amazonaws.com}, CreateIndex{IndexSchema{mappings,settings}} and the GetIndex read-back are never exercised.
