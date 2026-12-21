Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-project-profile-lifecycle
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-project-profile-lifecycle
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListProjectProfiles|2xx->2xx|$.items[*].createdBy
Issue-Key: datazone|ListProjectProfiles|2xx->2xx|$.items
Issue-Key: datazone|ListProjectProfiles|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2f2dc575151d221d942d60f50700a748ee8badaf

# datazone ListProjectProfiles projects a synthetic createdBy and keeps deleted profiles

> _Note: this issue was identified against the code base at commit `2f2dc575151d221d942d60f50700a748ee8badaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProjectProfiles

## Description
DataZone's project-profile LISTING diverges from AWS in two independent ways: every summary it emits carries a caller principal in createdBy that AWS does not report there, and the listing keeps serving project profiles that were deleted, so a client can never observe the resource going away. 2 causes, both on service datazone, both on operation ListProjectProfiles, both replayed from the simparity-wire-aws-v1 corpus with an empty owned_by and an empty stub_path.

Cause 1 of 2: ListProjectProfiles sets each item's createdBy to the emulator's synthetic caller user id where AWS reports the member empty.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models ListProjectProfiles as GET /v2/domains/{domainIdentifier}/project-profiles, HTTP 200, output `items` targeting ProjectProfileSummaries; ProjectProfileSummary declares `createdBy` (target CreatedBy) as a REQUIRED member documented "The user who created the project profile." The model constrains only its type, so this is recorded behavior only for its value: the recorded 200 carries items[*].createdBy as the EMPTY STRING, i.e. AWS surfaces no principal for a project profile listed this way. The required member is still present — the requirement is that it is serialized, with the value the service reports, not that a caller identity is invented for it.
  Emulator: answers 200 with items[0].createdBy set to the user id the emulator mints for the caller. services/service-com-amazonaws-datazone-datazone/src/ops/list_project_profiles.rs builds each ProjectProfileSummary with `created_by: profile.created_by.clone()` (line 283), echoing the principal CreateProjectProfile stored on the ProjectProfile record; there is no projection step that reduces it to what the service actually reports.
  Why: a client that lists project profiles and renders or filters on createdBy (an ownership column, an "only mine" filter, an audit export) sees an identity AWS never returns, and a client that compares a listed summary against the GetProjectProfile read-back of the same profile is comparing two invented values instead of the service's. Any equality assertion on createdBy that passes against AWS fails here, and vice versa.
  Fix: the ListProjectProfiles handler's output projection — the ProjectProfileSummary construction in src/ops/list_project_profiles.rs, together with how CreateProjectProfile populates ProjectProfile::created_by in src/state.rs (the same projection fault is already filed for the GetProjectProfile READ path as Cause 3/7 of open issue 20261216T000653Z-datazone-project-profile-create-read-update-and-delete.md; that issue carries no ListProjectProfiles key and the replay reports this cluster with an empty owned_by, so the listing path is not covered by it).
  Traces: datazone-project-profile-lifecycle#task#9.

Cause 2 of 2: ListProjectProfiles keeps returning project profiles after they were deleted, and a poll that waits for the listing to empty never settles.
  AWS: Smithy models DeleteProjectProfile as DELETE /v2/domains/{domainIdentifier}/project-profiles/{identifier} with HTTP 204 and @idempotent; ListProjectProfiles is @readonly over the domain's project profiles. After every project profile in a domain has been deleted, ListProjectProfiles must answer HTTP 200 with `items` an EMPTY list (the recording's expected body is items: []). The emptiness is the requirement; the ids, names and timestamps of the profiles a particular run created are per-run values.
  Emulator: answers 200 with the profiles still in `items` — the replay reports two extra items and `poll: 2 item(s), not 0 after 20 attempt(s)`, so the listing never drains. The cause is upstream of the listing: services/service-com-amazonaws-datazone-datazone/src/ops/delete_project_profile.rs is still the scaffold (its header says "SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented") and removes nothing from the store, so the profiles stay in `domain.project_profiles` and list_project_profiles.rs faithfully enumerates them from `domain.project_profiles.values()` (line 238).
  Why: deletion is unobservable through the listing. A client that deletes its project profiles and lists to confirm cleanup is told they still exist, so teardown loops spin until they time out, idempotent reconcilers keep re-issuing deletes, and a UI keeps offering profiles the operator withdrew (and will keep creating projects from them).
  Fix: implement the DeleteProjectProfile handler so it removes the profile from the domain's project_profiles in src/state.rs; ListProjectProfiles then drains on its own because it enumerates that map. (Open issue 20261216T000653Z-datazone-project-profile-create-read-update-and-delete.md files the same non-writing delete as it shows up on the GetProjectProfile READ path, Causes 6 and 8; it carries no ListProjectProfiles replay key, and this cluster's owned_by is empty, so the listing symptom is filed here and must be re-replayed separately.)
  Traces: datazone-project-profile-lifecycle#task#15.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 818 steps, 651 passed, 139 mismatched, 24 blocked, 4 errored, score 79.6%, 35 divergence clusters. Both clusters below carry stub_path="" and owned_by=[] (every other cluster in this replay was owned or stub-blocked).

Cause 1 - ListProjectProfiles, expected 200, actual 200 (cluster of 1 step, divergence_key service=datazone|ListProjectProfiles|status=200->200|keys=$.items[0].createdBy):
  $.items[0].createdBy: value_mismatch (expected '', got 'e398d0a2-f1b6-4c5d-8e7a-0b9c1d2e3f40')
  Member: datazone-project-profile-lifecycle#task#9. The expected value is the fixed empty string; the id the emulator returns is its own synthetic caller principal.

Cause 2 - ListProjectProfiles after the profiles were deleted, expected 200, actual 200 (cluster of 1 step, divergence_key service=datazone|ListProjectProfiles|status=200->200|keys=$.items,$.items[0],$.items[1]):
  $.items[0]: extra (expected None, got the first profile's summary)
  $.items[1]: extra (expected None, got the second profile's summary)
  $.items: poll: 2 item(s), not 0 after 20 attempt(s) (expected [], got both summaries)
  Member: datazone-project-profile-lifecycle#task#15. The ids/names/timestamps inside those summaries are per-run values; the divergence is that the list is non-empty at all.
  Source: src/ops/delete_project_profile.rs line 4 - 'SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented'; src/ops/list_project_profiles.rs line 238 enumerates domain.project_profiles.values(), which the delete never shrinks.

Smithy cited (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): ListProjectProfiles GET /v2/domains/{domainIdentifier}/project-profiles -> 200, @readonly, @paginated(items=items), output items: ProjectProfileSummaries, errors AccessDeniedException(403) / InternalServerException(500) / ThrottlingException(429) / ValidationException(400) / UnauthorizedException(401); ProjectProfileSummary members domainId (required), id (required), name (required), description, status (Status enum), createdBy (CreatedBy, required, "The user who created the project profile."), createdAt / lastUpdatedAt (Timestamp, @timestampFormat date-time), domainUnitId; DeleteProjectProfile DELETE /v2/domains/{domainIdentifier}/project-profiles/{identifier} -> 204, @idempotent.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-project-profile-lifecycle step task#9 - create a domain and a project profile in it, then GET /v2/domains/{domainId}/project-profiles. Read items[0].createdBy: the emulator returns its synthetic caller user id where the recording has the empty string.
4. Cause 2: fixture datazone-project-profile-lifecycle step task#15 - after deleting every project profile in the domain (DELETE /v2/domains/{domainId}/project-profiles/{id}), list them again and poll the listing. The emulator keeps answering 200 with the deleted profiles in items and never reaches items: []; the delete handler is a 501 scaffold that writes nothing.
5. Re-replay BOTH datazone-project-profile-lifecycle#task#9 and datazone-project-profile-lifecycle#task#15 to confirm the fix - the second one is not exercised by replaying the first.
