Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-profile-from-template-shares-and-deletion
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-profile-from-template-shares-and-deletion wellarchitected-profile-workload-association-lifecycle wellarchitected-tool-profile-lifecycle wellarchitected-workload-profile-version-upgrade
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|CreateProfile|2xx->2xx|$.ProfileVersion
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].ProfileVersion
Issue-Key: wellarchitected|UpdateProfile|2xx->2xx|$.Profile.ProfileVersion
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*]
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].CreatedAt
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].UpdatedAt
Issue-Key: wellarchitected|ListMilestones|2xx->2xx|$.MilestoneSummaries[*].WorkloadSummary.PrioritizedRiskCounts
Issue-Key: wellarchitected|ListMilestones|2xx->2xx|$.MilestoneSummaries[*].WorkloadSummary.Profiles[*].ProfileVersion
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionId
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].SelectedChoiceIds[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileVersion
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.CreatedAt
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].MaxSelectedChoices
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceId
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.UpdatedAt
Issue-Key: wellarchitected|UpdateProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionId
Issue-Key: wellarchitected|UpdateProfile|2xx->2xx|$.Profile.ProfileQuestions[*].SelectedChoiceIds[*]
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# Profile version numbering and the profile-template question catalog diverge from AWS

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfile

## Description
Ten causes with two shared roots in the profile subsystem: (a) the emulator numbers profile versions with a bare integer instead of AWS's dotted version string, and (b) the profile-template question catalog it answers from is not the catalog AWS publishes (wrong question ids, titles, descriptions, choices, MaxSelectedChoices, and a different question order). Smithy: Profile.ProfileVersion / WorkloadProfile.ProfileVersion are strings, @length 1..32, @pattern ^[A-Za-z0-9-]+$ (so the dotted form AWS returns is a service convention the recordings pin, not a model constraint); ProfileTemplateQuestion carries QuestionId/QuestionTitle/QuestionDescription/QuestionChoices/MinSelectedChoices/MaxSelectedChoices.

Cause 1 of 10: CreateProfile returns ProfileVersion "1" where AWS returns the first dotted version.
AWS: recorded 200 returns ProfileVersion of the form <major>.<minor>.<patch> — the first version of a newly created profile being "1.0.0".
Emulator: ProfileVersion "1".
Why: a client that stores the version and sends it back, or compares versions as dotted triples, mismatches on every profile; ProfileVersion is the handle for profile upgrades on a workload.
Fix: CreateProfile's handler/state — the profile version counter and its formatting.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#2.

Cause 2 of 10: ListProfiles returns the same bare-integer ProfileVersion in each summary.
AWS: ProfileSummaries[].ProfileVersion in the dotted form ("1.0.0" for a freshly created profile).
Emulator: "1".
Fix: ListProfiles' serializer / the shared profile-version formatting.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#6.

Cause 3 of 10: UpdateProfile returns "2" where AWS returns the next dotted version.
AWS: an update that changes selected choices bumps the major component, so the second version reads "2.0.0".
Emulator: "2".
Fix: UpdateProfile's handler — version bump and formatting.
Traces: wellarchitected-tool-profile-lifecycle#task#5.

Cause 4 of 10: ListProfiles returns bare-integer versions AND timestamps the shape check rejects.
AWS: ProfileSummaries[].ProfileVersion dotted; CreatedAt/UpdatedAt as whole epoch seconds (the recorded AWS catalog responses carry integral epoch values).
Emulator: ProfileVersion "1" and CreatedAt/UpdatedAt as fractional epoch values; it also lists a profile the recorded call does not return (see the companion issue on profile listing scope).
Fix: ListProfiles' serializer + the timestamp serializer.
Traces: wellarchitected-profile-workload-association-lifecycle#task#6.

Cause 5 of 10: ListMilestones carries the bare-integer ProfileVersion inside the embedded WorkloadSummary.
AWS: MilestoneSummaries[].WorkloadSummary.Profiles[].ProfileVersion dotted ("1.0.0").
Emulator: "1".
Fix: the milestone WorkloadSummary serializer / shared profile-version formatting.
Traces: wellarchitected-workload-profile-version-upgrade#task#10.

Cause 6 of 10: GetProfile returns the profile's questions in a different order from AWS and with the wrong choice set.
AWS: recorded 200 lists the template's questions in the catalog's own order — the industry-type question before the industry question — each with its own QuestionTitle, QuestionChoices and SelectedChoiceIds, plus the dotted ProfileVersion.
Emulator: questions 1 and 2 are transposed (profile-industry where profile-industry-type belongs and vice versa), so QuestionTitle, QuestionChoices and SelectedChoiceIds all land against the wrong QuestionId, and ProfileVersion reads "1".
Why: a client that reads ProfileQuestions positionally, or renders the selected choices of question i, shows the wrong answer for the wrong question.
Fix: GetProfile's handler/state — order ProfileQuestions by the profile-template catalog order.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#3.

Cause 7 of 10: GetProfile answers from a profile-template catalog whose first and fourth questions differ from AWS's.
AWS: ProfileQuestions[0] is the cloud-adoption-phase question (choices: Envision/Align/Launch/Scale Adoption Phase and Post-Adoption Optimization Phase, MaxSelectedChoices 1) with the published AWS CAF description text.
Emulator: ProfileQuestions[0] is a business-priorities question with its own choice list and MaxSelectedChoices 3, and question 4's choice list differs too; ProfileVersion reads "1".
Why: a client that selects a choice id from the template it fetched gets rejected, because the ids the emulator accepts are not the ids AWS publishes.
Fix: the profile-template catalog the profile state is seeded from, plus GetProfile's serializer.
Traces: wellarchitected-tool-profile-lifecycle#task#4.

Cause 8 of 10: GetProfile returns the same wrong catalog for a profile created from the template, with wrong titles, descriptions, choice ids, choice titles/descriptions and MaxSelectedChoices across all four questions.
AWS/Emulator/Why: as Cause 7.
Fix: as Cause 7.
Traces: wellarchitected-profile-workload-association-lifecycle#task#5.

Cause 9 of 10: GetProfile returns the wrong catalog and the bare-integer version after a profile upgrade.
AWS: ProfileVersion "2.0.0" and the published question catalog.
Emulator: ProfileVersion "2" plus the substituted catalog (business-priorities question in slot 0, an extra environmental-impact choice, MaxSelectedChoices 3 instead of 1, transposed industry questions).
Fix: as Causes 3 and 7.
Traces: wellarchitected-workload-profile-version-upgrade#task#6.

Cause 10 of 10: UpdateProfile returns the transposed industry questions and the bare-integer version.
AWS: ProfileVersion "2.0.0", industry-type question before industry question, SelectedChoiceIds aligned to their own question.
Emulator: ProfileVersion "2" and the two questions transposed, so the selected choice ids are reported against the wrong QuestionId.
Fix: UpdateProfile's handler/state ordering + version formatting.
Traces: wellarchitected-workload-profile-version-upgrade#task#5.

## Evidence
Version format (Causes 1-5, 9, 10): expected '1.0.0' / '2.0.0' at $.ProfileVersion, $.Profile.ProfileVersion, $.ProfileSummaries[*].ProfileVersion and $.MilestoneSummaries[0].WorkloadSummary.Profiles[0].ProfileVersion; actual '1' / '2'.
Question order (Causes 6, 10): expected $.Profile.ProfileQuestions[1].QuestionId 'profile-industry-type' and [2] 'profile-industry' with SelectedChoiceIds 'enterprise' then 'financial-services'; actual the two are swapped.
Catalog content (Causes 7-9): expected $.Profile.ProfileQuestions[0].QuestionTitle 'What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?' with choices 'Envision/Align/Launch/Scale Adoption Phase', 'Post-Adoption Optimization Phase' and MaxSelectedChoices 1; actual a business-priorities question with choices 'Reduce cost', 'Improve operational resilience', 'Strengthen security and compliance', 'Increase speed to market', 'Sustain performance at scale', an extra 'Reduce environmental impact' choice and MaxSelectedChoices 3.
Timestamps (Cause 4): $.ProfileSummaries[0].CreatedAt / UpdatedAt failed the shape assertion — actual fractional epoch values such as 1796805672.431836 where the recorded AWS responses carry whole epoch seconds.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect: wellarchitected-profile-from-template-shares-and-deletion#task#2 (CreateProfile), #task#3 (GetProfile) and #task#6 (ListProfiles); wellarchitected-tool-profile-lifecycle#task#4 (GetProfile) and #task#5 (UpdateProfile); wellarchitected-profile-workload-association-lifecycle#task#5 (GetProfile) and #task#6 (ListProfiles); wellarchitected-workload-profile-version-upgrade#task#5 (UpdateProfile), #task#6 (GetProfile) and #task#10 (ListMilestones). Compare ProfileVersion strings and the ProfileQuestions order/content against GetProfileTemplate's published catalog.
