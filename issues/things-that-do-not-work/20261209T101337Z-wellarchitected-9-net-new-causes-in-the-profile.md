Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wellarchitected.deleted-profile-stays-on-its-workload wellarchitected.detach-unattached-profile-rejected wellarchitected.second-profile-on-workload-rejected wellarchitected.prioritized-risk-counts-follow-prioritized-answers wellarchitected.question-priority-filter-without-profile-rejected wellarchitected.profile-choices-above-template-maximum-rejected wellarchitected.profile-upgrade-milestone-keeps-prior-profile-version wellarchitected.profile-upgrade-moves-workload-to-latest-version wellarchitected.profile-versions-keep-their-own-selections
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected.deleted-profile-stays-on-its-workload|run#16|AssertionError|assert message.replace(arn, "<profile-arn>") == "[ResourceNotFound] PROFILE with id <profile-arn> not found", (
Issue-Key: wellarchitected.detach-unattached-profile-rejected|run#13|AssertionError|assert code == "ValidationException", f"detaching an unattached profile gave {code!r}: {message!r}"
Issue-Key: wellarchitected.second-profile-on-workload-rejected|run#12|AssertionError|assert code == "ValidationException", f"attaching a second profile gave {code!r}: {message!r}"
Issue-Key: wellarchitected.prioritized-risk-counts-follow-prioritized-answers|run#15|AssertionError|assert prioritized and set(prioritized) < set(every), (
Issue-Key: wellarchitected.question-priority-filter-without-profile-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: wellarchitected.profile-choices-above-template-maximum-rejected|run#5|AssertionError|assert top < len(multi["QuestionChoices"]), (
Issue-Key: wellarchitected.profile-upgrade-milestone-keeps-prior-profile-version|run#18|KeyError|before = wa.get_workload(WorkloadId=wid)["Workload"]["PrioritizedRiskCounts"]
Issue-Key: wellarchitected.profile-upgrade-moves-workload-to-latest-version|run#13|AssertionError|assert _VERSION.match(first), f"CreateProfile returned ProfileVersion {first!r}, not MAJOR.MINOR.PATCH"
Issue-Key: wellarchitected|GetProfile|ResourceNotFoundException
Issue-Commit: e2db41a94409c2480f7b8b97323c448b77322545

# wellarchitected: 9 net-new causes in the profile plane — profile refusals carry the wrong code and wording, the QuestionPriority filter prioritizes nothing, PrioritizedRiskCounts is absent, versions are bare integers and prior versions are unreadable

> _Note: this issue was identified against the code base at commit `e2db41a94409c2480f7b8b97323c448b77322545`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateProfiles

## Description
Nine net-new root causes, all in the profile subsystem (profile versions, the profile-template catalog, workload/profile association and the prioritized-answer view). They are bundled because they share one service; a fixer must close all nine before submitting. Related open issues that do NOT cover these checks (no replay key of theirs is carried by them): 20261209T084836Z-wellarchitected-profile-version-numbering-and-the-profile-template-question.md (wire-corpus version/catalog causes — overlaps Causes 8 and 6 here), 20261209T084836Z-wellarchitected-workload-profile-association-drops-profile-metadata-prioritizedriskcounts-and.md (overlaps Cause 7), 20261209T084836Z-wellarchitected-resourcenotfoundexception-is-missed-or-mis-shaped-wrong-status.md and 20261209T084836Z-wellarchitected-validationexception-message-reason-and-fields-diverge-from-aws.md (generic envelope causes).

Cause 1 of 9: the not-found refusal for a deleted profile uses the emulator's own sentence instead of AWS's PROFILE-with-id wording.
AWS: GetProfile and CreateWorkload(ProfileArns=[<deleted profile>]) answer 404 ResourceNotFoundException with Message "[ResourceNotFound] PROFILE with id <ProfileArn> not found" — fixed text "[ResourceNotFound] PROFILE with id " … " not found", the single variable part being the ProfileArn taken from the request. Smithy: ResourceNotFoundException, httpError 404, modelled on GetProfile/CreateWorkload.
Emulator: 404 ResourceNotFoundException, but Message "[ResourceNotFound] No profile with ARN <ProfileArn> was found in account <account id>." — different fixed text, a trailing full stop and an extra account-id variable AWS does not include.
Why: a client that matches the refusal text (or that parses the resource kind and id out of it) does not recognise the deletion; error-message assertions and user-facing surfacing both break.
Fix: the shared profile-lookup refusal in the profile handlers' not-found path (GetProfile, UpdateProfile, CreateWorkload's profile resolution).
Traces: wellarchitected.deleted-profile-stays-on-its-workload; the same wording is asserted again in wellarchitected.profile-versions-keep-their-own-selections.

Cause 2 of 9: DisassociateProfiles of a profile the workload does not hold is refused as not-found instead of as a validation error.
AWS: 400 ValidationException with Message "[Validation] Cannot disassociate profile which is not currently associated on workload <WorkloadId>." — fixed text with the WorkloadId from the request as its only variable part. Smithy: DisassociateProfiles models both ValidationException (400) and ResourceNotFoundException (404); AWS classifies this case as validation because the profile itself exists.
Emulator: 404 ResourceNotFoundException "[ResourceNotFound] No profile with ARN <arn> associated with a workload with ID <workload id> was found in account <account id>."
Why: a client that retries on 404 (treating it as eventual consistency) or that distinguishes "profile gone" from "profile not attached" takes the wrong branch; the HTTP status is wrong too (404 vs 400).
Fix: DisassociateProfiles' handler — classify a missing association as ValidationException with AWS's sentence, reserving ResourceNotFoundException for an unknown profile ARN.
Traces: wellarchitected.detach-unattached-profile-rejected.

Cause 3 of 9: AssociateProfiles of a second profile is refused 409 ConflictException instead of 400 ValidationException.
AWS: a workload holds at most one profile (Smithy: Workload.Profiles is a list with @length max 1). Attaching a second answers 400 ValidationException with Message "[Validation] Cannot associate profile to a workload that already has an associated profile" — entirely fixed text, no variable parts.
Emulator: 409 ConflictException "[Conflict] The workload with ID <workload id> is already associated with the profile with ARN <profile arn>."
Why: wrong status, wrong error code and wrong message; a client that treats 409 as a retryable idempotency conflict retries forever, and one that branches on ValidationException never sees the limit.
Fix: AssociateProfiles' handler — the one-profile-per-workload rule belongs in its request validation.
Traces: wellarchitected.second-profile-on-workload-rejected.

Cause 4 of 9: ListAnswers with QuestionPriority=PRIORITIZED returns nothing even when a profile IS associated.
AWS: recorded behavior only (Smithy models QuestionPriority as an enum PRIORITIZED|NONE on ListAnswers). With a profile attached, QuestionPriority=PRIORITIZED returns the AnswerSummaries of the questions that profile prioritizes — a non-empty, strict subset of the lens's questions — while QuestionPriority=NONE returns all of them.
Emulator: 200 with an empty AnswerSummaries list for PRIORITIZED; zero of the lens's 57 framework questions are reported as prioritized, so the filter is effectively inert.
Why: the prioritized review is the whole point of a profile; a client building the prioritized question list gets an empty review and shows the user nothing to answer.
Fix: ListAnswers' handler/state — derive the prioritized question set from the workload's associated profile's selected choices, and apply the QuestionPriority filter.
Traces: wellarchitected.prioritized-risk-counts-follow-prioritized-answers.

Cause 5 of 9: ListAnswers accepts QuestionPriority on a workload with no associated profile instead of refusing it.
AWS: 400 ValidationException with Message "[Validation] Cannot set QuestionPriority if workload is not associated with a profile" — entirely fixed text. The refusal applies both to a workload that never had a profile and to one whose profile was just detached, while the same ListAnswers call without QuestionPriority still returns the full answer list.
Emulator: 200 with an empty AnswerSummaries list, no refusal at all.
Why: the client cannot tell "no profile attached" from "nothing prioritized" and silently renders an empty prioritized review instead of surfacing the configuration error.
Fix: ListAnswers' input validation — reject QuestionPriority when the workload holds no profile.
Traces: wellarchitected.question-priority-filter-without-profile-rejected.

Cause 6 of 9: the published profile template offers no question whose choice list exceeds its own MaxSelectedChoices, so the per-question maximum is unenforceable and untestable.
AWS: recorded behavior only for catalog content. GetProfileTemplate's TemplateQuestions include questions whose QuestionChoices count is strictly greater than MaxSelectedChoices, and CreateProfile with one choice more than the maximum is refused 400 ValidationException with Message "[Validation] SelectedChoiceIds for '<QuestionId>' exceeded maximum size of <MaxSelectedChoices>." (fixed text; the quoted question id and the limit come from the request and the template).
Emulator: the question with the largest MaxSelectedChoices ('profile-regulatory-requirements') offers exactly 6 choices with MaxSelectedChoices 6, so no over-maximum selection can even be expressed and the refusal above is never reachable. The served template catalog is not the one AWS publishes (see the related wire issue on the profile-template catalog).
Fix: the profile-template seed catalog GetProfileTemplate serves, plus CreateProfile's per-question MaxSelectedChoices validation and its message.
Traces: wellarchitected.profile-choices-above-template-maximum-rejected.

Cause 7 of 9: GetWorkload omits Workload.PrioritizedRiskCounts.
AWS: Smithy Workload.PrioritizedRiskCounts targets the RiskCounts map; AWS returns it for a workload with an associated profile, keyed by risk level (UNANSWERED, HIGH, MEDIUM, NONE, NOT_APPLICABLE) and totalling exactly the prioritized questions, moving as prioritized answers change.
Emulator: the member is absent from the GetWorkload payload entirely (the check raises KeyError 'PrioritizedRiskCounts').
Why: a client reading the prioritized risk roll-up — a required member of the profile feature — gets nothing; code indexing the map crashes.
Fix: GetWorkload's serializer plus the state that derives prioritized risk counts from the profile's prioritized questions (same root as Cause 4). Already reported from the wire corpus as 20261209T084836Z-wellarchitected-workload-profile-association-drops-profile-metadata-prioritizedriskcounts-and.md Cause 1; this behavioral check is not carried by it.
Traces: wellarchitected.profile-upgrade-milestone-keeps-prior-profile-version.

Cause 8 of 9: CreateProfile returns a bare-integer ProfileVersion instead of AWS's dotted version string.
AWS: recorded behavior only — Smithy constrains ProfileVersion only as a string, @length 1..32, @pattern ^[A-Za-z0-9-]+$; the service convention AWS returns is a dotted <major>.<minor>.<patch> string, the first version of a new profile being "1.0.0" and a choice-changing update bumping the major component.
Emulator: CreateProfile returns ProfileVersion "1" (and UpdateProfile "2").
Why: a client that parses or compares versions as dotted triples, or that round-trips the version into GetProfile/UpgradeProfileVersion, mismatches on every profile.
Fix: the shared profile-version counter/formatter used by CreateProfile, UpdateProfile, ListProfiles and the workload-profile association. Overlaps the open wire issue 20261209T084836Z-wellarchitected-profile-version-numbering-and-the-profile-template-question.md, which does not carry this check.
Traces: wellarchitected.profile-upgrade-moves-workload-to-latest-version.

Cause 9 of 9: an earlier profile version is not retained — GetProfile with a prior ProfileVersion is refused 404.
AWS: Smithy GetProfile takes an optional ProfileVersion query parameter (@length 1..32, @pattern ^[A-Za-z0-9-]+$). Recorded behavior: after UpdateProfile creates a new version, GetProfile(ProfileArn, ProfileVersion=<the earlier version>) still returns 200 with that version's own ProfileQuestions/SelectedChoiceIds, while GetProfile without the parameter returns the latest; both stop resolving only once the profile is deleted.
Emulator: 404 ResourceNotFoundException "[ResourceNotFound] No version <version> of a profile with ARN <arn> was found in account <account id>." — the update replaced the profile rather than versioning it, so no historical version is readable.
Why: a workload pinned to an older profile version cannot be reviewed against the selections it was created with, and the version-upgrade flow has no "before" to compare against.
Fix: UpdateProfile's state — keep each published profile version with its own answers, and GetProfile's version resolution.
Traces: wellarchitected.profile-versions-keep-their-own-selections.

## Evidence
Cause 1: expected ResourceNotFoundException '[ResourceNotFound] PROFILE with id <profile-arn> not found'; actual '[ResourceNotFound] No profile with ARN arn:aws:wellarchitected:<region>:<account>:profile/<id> was found in account <account>.'
Cause 2: expected ValidationException (400) '[Validation] Cannot disassociate profile which is not currently associated on workload <workload-id>.'; actual ResourceNotFoundException (404) '[ResourceNotFound] No profile with ARN <arn> associated with a workload with ID <wid> was found in account <account>.'
Cause 3: expected ValidationException (400) '[Validation] Cannot associate profile to a workload that already has an associated profile'; actual ConflictException (409) '[Conflict] The workload with ID <wid> is already associated with the profile with ARN <arn>.'
Cause 4: expected a non-empty strict subset of the lens's questions for QuestionPriority=PRIORITIZED; actual "0 prioritized questions, 0 not in the lens's 57".
Cause 5: expected ValidationException '[Validation] Cannot set QuestionPriority if workload is not associated with a profile'; actual HTTP 200 with an empty AnswerSummaries list ("expected a refusal, but the call succeeded: set()").
Cause 6: expected at least one template question with len(QuestionChoices) > MaxSelectedChoices (and then ValidationException "[Validation] SelectedChoiceIds for '<QuestionId>' exceeded maximum size of <max>."); actual question 'profile-regulatory-requirements' offers 6 choices with maximum 6.
Cause 7: expected Workload.PrioritizedRiskCounts present as a RiskCounts map; actual member absent — KeyError: 'PrioritizedRiskCounts'.
Cause 8: expected CreateProfile ProfileVersion matching MAJOR.MINOR.PATCH ('1.0.0'); actual '1'.
Cause 9: expected GetProfile(ProfileVersion=<prior version>) 200 with that version's selections; actual 404 ResourceNotFoundException '[ResourceNotFound] No version 1 of a profile with ARN <arn> was found in account <account>.'

## Steps to Reproduce
Replay the nine wellarchitected behavioral checks in trace_ids. By hand: (1) CreateProfile from GetProfileTemplate, note ProfileVersion is '1' (Cause 8); (2) UpdateProfile, then GetProfile with the first version -> 404 (Cause 9); (3) DeleteProfile, then GetProfile and CreateWorkload naming it -> wrong not-found wording (Cause 1); (4) CreateWorkload + AssociateProfiles, then AssociateProfiles a second profile -> 409 ConflictException (Cause 3); (5) DisassociateProfiles naming a profile that is not attached -> 404 (Cause 2); (6) GetWorkload on the profiled workload -> no PrioritizedRiskCounts (Cause 7); (7) ListAnswers(LensAlias=wellarchitected, QuestionPriority=PRIORITIZED) with the profile attached -> empty list (Cause 4) and on a workload with no profile -> 200 instead of ValidationException (Cause 5); (8) inspect GetProfileTemplate: every question's MaxSelectedChoices equals its choice count (Cause 6).
