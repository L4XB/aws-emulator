Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__iam.custom-designation-outside-permission-set-rejected datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected datazone__iam.iam-allowed-role-without-project-designation-update-rejected datazone__iam.list-data-sources-owner-without-iam-allow-rejected
Issue-Key: datazone__iam.custom-designation-outside-permission-set-rejected|_until#4|AssertionError|raise AssertionError(f"{what} not reached in {budget:.0f}s; last read {value!r}")
Issue-Key: datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected|_until#4|AssertionError|raise AssertionError(f"{what} not reached in {budget:.0f}s; last read {value!r}")
Issue-Key: datazone__iam.iam-allowed-role-without-project-designation-update-rejected|_until#4|AssertionError|raise AssertionError(f"{what} not reached in {budget:.0f}s; last read {value!r}")
Issue-Key: datazone__iam.list-data-sources-owner-without-iam-allow-rejected|_until#4|AssertionError|raise AssertionError(f"{what} not reached in {budget:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# datazone__iam: GetProject never reports environmentDeploymentDetails, so every cross-service DataZone+IAM authorization check hangs waiting for a project to finish deploying

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProject

## Description
Cause 1 of 1: GetProject omits environmentDeploymentDetails for a project created from a project profile, so a client that waits for the project's environments to finish deploying never observes any deployment status and never gets past project setup. All four datazone__iam checks in this suite die at exactly that wait, before they reach the IAM-authorization behavior they were written to exercise.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) declares on GetProjectOutput (GET /v2/domains/{domainIdentifier}/projects/{identifier}, HTTP 200) — and on CreateProjectOutput (POST /v2/domains/{domainIdentifier}/projects, HTTP 201) — the member environmentDeploymentDetails targeting the structure EnvironmentDeploymentDetails {overallDeploymentStatus: OverallDeploymentStatus, environmentFailureReasons: EnvironmentFailureReasons}, documented as "The environment deployment status of a project". OverallDeploymentStatus is the enum PENDING_DEPLOYMENT | IN_PROGRESS | SUCCESSFUL | FAILED_VALIDATION | FAILED_DEPLOYMENT. A project created in a V2 domain with a projectProfileId deploys that profile's environment configurations and AWS reports the progress in this member, settling on a terminal value (SUCCESSFUL, or FAILED_VALIDATION/FAILED_DEPLOYMENT with environmentFailureReasons naming the failing environment). The member and the status values are the model's; the ordering of the transitions is recorded/documented behavior only.

Emulator: the 200 body of every GetProject call omits the key entirely, so a poll reading response.get("environmentDeploymentDetails", {}).get("overallDeploymentStatus") reads None forever and the wait exhausts its budget. Each of the four checks fails with 'AssertionError: project deployed not reached in 40s; last read None' raised from its _until() helper, called from the check's _project() setup helper.

Why: a client cannot tell whether a project's environments are still deploying, have deployed, or have failed. Every caller that creates a project from a project profile and then waits for deployment (the documented way to use projectProfileId) either crashes on the absent member or waits forever; a failed deployment is reported as no failure at all because environmentFailureReasons is never emitted either. Here it also makes the whole DataZone+IAM authorization surface untestable: four checks cannot reach their subject.

Fix: the project state and the projections that build the member — the GetProject handler and the CreateProject handler, plus the Project record in the emulator's datazone state so there is a deployment status to project from (settled by the existing clock, as the domain lifecycle already is). A project created WITHOUT a projectProfileId has no environments to deploy and AWS omits the member there, so it must be emitted for profile-backed projects rather than unconditionally.

Relation to already-open issues: 20261215T201428Z-datazone-getproject-createproject-never-report-environmentdeploymentdetails-so-a.md describes this same defect, and 20261216T000653Z-datazone-project-create-and-read-responses-omit-domainunitid.md also mentions the omitted member. Neither carries the replay keys of these four datazone__iam checks — the replay report marks none of them as OWNED or ALREADY FILED — because those issues were grounded in checks that fail with KeyError on the datazone heading, whereas these four read the member defensively and fail as a timeout under the datazone__iam heading. This issue exists to carry those four check ids: a fixer closing the earlier issue must re-replay the checks listed in trace_ids, not just the ones that issue names.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: datazone__iam 0/4 (0%), all four failing identically.

- [mismatch] datazone__iam.custom-designation-outside-permission-set-rejected:
  check_datazone__iam_custom_designation_outside_permission_set_rejected.py:243 in _project -> deployed = _until(...)
  line 137: raise AssertionError(f"{what} not reached in {budget:.0f}s; last read {value!r}")
  AssertionError: project deployed not reached in 40s; last read None
- [mismatch] datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected: same failure at line 250 -> line 144.
- [mismatch] datazone__iam.iam-allowed-role-without-project-designation-update-rejected: same failure at line 223 -> line 117.
- [mismatch] datazone__iam.list-data-sources-owner-without-iam-allow-rejected: same failure at line 251 -> line 145.

The polled expression in each check is:
  lambda: dz.get_project(domainIdentifier=domain_id, identifier=project_id).get("environmentDeploymentDetails", {}).get("overallDeploymentStatus")
waited until it is one of SUCCESSFUL / FAILED_VALIDATION / FAILED_DEPLOYMENT, then asserted == 'SUCCESSFUL'. It reads None on every poll because the key is never present.

Expected: GetProject's 200 body carries environmentDeploymentDetails with an overallDeploymentStatus from the modeled enum, settling on a terminal value, for a project created from a project profile. Actual: the member is absent from every response, and from CreateProject's 201 body as well.

Smithy cited: GetProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails; CreateProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails; EnvironmentDeploymentDetails.overallDeploymentStatus -> OverallDeploymentStatus enum [PENDING_DEPLOYMENT, IN_PROGRESS, SUCCESSFUL, FAILED_VALIDATION, FAILED_DEPLOYMENT]; environmentFailureReasons -> EnvironmentFailureReasons.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite).
3. CreateDomain with domainVersion=V2 and a domain execution role; wait for status AVAILABLE.
4. CreateProjectProfile in that domain with status=ENABLED (and environment configurations).
5. CreateProject in that domain with projectProfileId set to the profile's id — the 201 body carries no environmentDeploymentDetails key.
6. GET /v2/domains/{domainId}/projects/{projectId} (GetProject) repeatedly — the 200 body never carries environmentDeploymentDetails, so overallDeploymentStatus can never be read and the deployment wait never terminates (the checks give up after 40 s with 'last read None').
7. Re-replay the four checks in trace_ids to confirm the fix; each must get past its _project() setup and go on to exercise its IAM-authorization assertion.
