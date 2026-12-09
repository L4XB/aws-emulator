Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-profile-workload-association-lifecycle
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-profile-workload-association-lifecycle wellarchitected-tool-profile-lifecycle wellarchitected-workload-profile-version-upgrade wellarchitected-profile-from-template-shares-and-deletion
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.PrioritizedRiskCounts
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.Profiles[*].ProfileDescription
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.Profiles[*].ProfileName
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.Profiles[*].ProfileVersion
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.UpdatedAt
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.Profiles
Issue-Key: wellarchitected|DisassociateProfiles|2xx->4xx|$
Issue-Key: wellarchitected|DisassociateProfiles|2xx->4xx|status
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|$.Message
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|$.Reason
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|status
Issue-Key: wellarchitected|GetProfileTemplate|2xx->2xx|$.ProfileTemplate.TemplateName
Issue-Related: 20261209T084836Z-wellarchitected-profile-version-numbering-and-the-profile-template-question.md
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# Workload profile association drops profile metadata, PrioritizedRiskCounts and association state

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkload

## Description
Seven causes, one shared fault: the emulator's workload/profile association state. It stores only the profile ARN and version, never the profile's name or description, never derives PrioritizedRiskCounts, loses the association on read, rejects a legitimate disassociation, accepts an under-answered profile, and seeds the profile template with the wrong name. Smithy: Workload.Profiles is a list<WorkloadProfile> (max 1) and Workload.PrioritizedRiskCounts is a RiskCounts map; GetProfileTemplate returns ProfileTemplate.TemplateName.

Cause 1 of 7: GetWorkload omits the associated profile's name and description and omits PrioritizedRiskCounts.
AWS: recorded 200 after AssociateProfiles returns Workload.Profiles[0] with ProfileArn, ProfileVersion, ProfileName and ProfileDescription (the associated profile's own name and description from state), and Workload.PrioritizedRiskCounts as a full RiskCounts map with a key for each risk level (UNANSWERED, HIGH, MEDIUM, NONE, NOT_APPLICABLE).
Emulator: Profiles[0] carries only ProfileArn and a bare-integer ProfileVersion; ProfileName, ProfileDescription and PrioritizedRiskCounts are absent.
Why: a console or client listing a workload's profile cannot name it without a second GetProfile call, and the prioritized-risk view a profile exists to provide is simply missing.
Fix: GetWorkload's handler/state — carry the profile's name/description on the association and compute PrioritizedRiskCounts from the profile's prioritized questions.
Traces: wellarchitected-profile-workload-association-lifecycle#task#9.

Cause 2 of 7: GetWorkload drops Workload.Profiles entirely while the profile is still associated.
AWS: recorded 200 still returns Profiles as a one-element list (ProfileArn, ProfileVersion, ProfileName, ProfileDescription) plus PrioritizedRiskCounts.
Emulator: Profiles and PrioritizedRiskCounts are both absent.
Why: the client concludes no profile is associated and re-associates or skips the prioritized review.
Fix: as Cause 1 — the association must survive the intervening updates.
Traces: wellarchitected-profile-workload-association-lifecycle#task#12.

Cause 3 of 7: GetWorkload omits the same profile metadata and PrioritizedRiskCounts after a profile version upgrade.
AWS: Profiles[0] with ProfileName/ProfileDescription and the upgraded dotted ProfileVersion, plus PrioritizedRiskCounts.
Emulator: name/description/PrioritizedRiskCounts absent, ProfileVersion a bare integer.
Fix: as Cause 1.
Traces: wellarchitected-tool-profile-lifecycle#task#9.

Cause 4 of 7: DisassociateProfiles returns 404 for a profile that is associated with the workload.
AWS: Smithy DisassociateProfiles (PATCH /workloads/{WorkloadId}/disassociateProfiles) has an empty output; the recorded response is 200 with an empty body.
Emulator: 404 ResourceNotFoundException with ResourceType "PROFILE" and Message "[ResourceNotFound] No profile with ARN <profile arn> associated with a workload with ID <workload id> was found in account <account id>." — the association it is asked to remove is not in its state.
Why: the client cannot detach a profile from a workload at all; the workload is stuck with a profile it cannot remove.
Fix: DisassociateProfiles' handler and the workload-profile association state it reads.
Traces: wellarchitected-profile-workload-association-lifecycle#task#13.

Cause 5 of 7: CreateProfile accepts a profile that does not answer every template question.
AWS: recorded 400 ValidationException with Reason the empty string and Message "[Validation] All questions must be answered: [<template question ids, comma separated>]" (fixed text; the bracketed list is the template's question ids).
Emulator: 200 and a created profile.
Why: a partially answered profile is created, and every prioritized-risk computation downstream is based on a profile AWS would have refused.
Fix: CreateProfile's input validation against the profile template.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#8.

Cause 6 of 7: ListProfiles returns a profile the recorded call does not list.
AWS: recorded 200 for this listing returns no ProfileSummaries entry.
Emulator: returns one summary (a profile created earlier in the fixture), i.e. the listing is not scoped the way AWS scopes it for the request's filters.
Why: a client paging profiles sees profiles outside the requested scope and acts on the wrong one.
Fix: ListProfiles' handler — apply the request's scoping/filter before serializing summaries.
Traces: wellarchitected-profile-workload-association-lifecycle#task#3.

Cause 7 of 7: GetProfileTemplate returns the wrong TemplateName.
AWS: recorded 200 returns ProfileTemplate.TemplateName "Wellarchitected Profile Template".
Emulator: "Default Profile Template".
Why: a client that keys off the template name (or asserts on it before building a profile) does not recognise the template it got.
Fix: the profile-template seed data GetProfileTemplate serves.
Traces: wellarchitected-profile-workload-association-lifecycle#task#1.

## Evidence
Cause 1: expected $.Workload.Profiles[0].ProfileName and .ProfileDescription present and $.Workload.PrioritizedRiskCounts = {UNANSWERED: <count>, HIGH: 0, MEDIUM: 0, NONE: 0, NOT_APPLICABLE: 0}; actual all missing.
Cause 2: expected $.Workload.Profiles = [{ProfileArn, ProfileVersion, ProfileName, ProfileDescription}] and PrioritizedRiskCounts; actual both missing.
Cause 3: same members missing with ProfileVersion '2' instead of '2.0.0'.
Cause 4: expected status 200 with an empty body; actual status 404 with __type 'ResourceNotFoundException', ResourceType 'PROFILE'.
Cause 5: expected status 400, Message '[Validation] All questions must be answered: [<template question ids>]', Reason ''; actual status 200.
Cause 6: expected no $.ProfileSummaries[0]; actual one extra profile summary.
Cause 7: expected $.ProfileTemplate.TemplateName 'Wellarchitected Profile Template'; actual 'Default Profile Template'.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect: wellarchitected-profile-workload-association-lifecycle#task#1 (GetProfileTemplate), #task#3 (ListProfiles), #task#9 and #task#12 (GetWorkload after AssociateProfiles) and #task#13 (DisassociateProfiles for the associated profile); wellarchitected-tool-profile-lifecycle#task#9 (GetWorkload after a profile upgrade); wellarchitected-profile-from-template-shares-and-deletion#task#8 (CreateProfile answering only some template questions).
