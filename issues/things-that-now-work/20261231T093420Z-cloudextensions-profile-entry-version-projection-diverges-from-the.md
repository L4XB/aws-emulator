Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-entry-profile-identifier-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-entry-profile-identifier-length-bound cloudextensions-profile-entry-execution-role-grammar cloudextensions-profile-entry-approve-path-grammar cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-entry-required-approval-kept-on-update cloudextensions-profile-entry-tags-and-settings-update
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.latestVersion
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.resolvedVersion
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.versionPolicy
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.latestVersion
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.resolvedVersion
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.versionPolicy
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: d82ff362113055f3958e327e4f5cd855ba67bdd4

# CloudExtensions profile-entry version projection diverges from the recorded responses: no default versionPolicy and an unnarrowed latestVersion

> _Note: this issue was identified against the code base at commit `d82ff362113055f3958e327e4f5cd855ba67bdd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
Every operation that projects a profile entry (CreateProfileEntry, GetProfileEntry, UpdateProfileEntry, ListProfileEntries) reports the entry's version members differently from the recorded AWS responses, in two independent ways. 2 causes, observed across 4 divergence clusters (10 steps) in the wire corpus.

Cause 1 of 2: a profile entry created WITHOUT a versionPolicy is served with no versionPolicy member and resolves to the extension's newest release, instead of being given the service's default policy that tracks the extension's LOWEST published major line.
AWS: recorded behavior only (the model leaves the default unstated: CreateProfileEntryInput.versionPolicy is optional, VersionPolicy = {updateStrategy: UpdateStrategy, versionSelector: SemanticVersionSelector}, and CreateProfileEntryOutput.resolvedVersion is documented 'The extension version the entry's version policy selects, which the Cloud Extensions Runtime runs.'). The recorded 201 for a CreateProfileEntry that states NO versionPolicy carries versionPolicy {updateStrategy: 'AUTOMATIC', versionSelector: '<lowest published major>.x.x'} and resolvedVersion equal to the newest release of that major line — for an extension publishing 1.0.0 and 2.1.0 the recording shows versionSelector '1.x.x' and resolvedVersion '1.0.0'. Every later read of the same entry (GetProfileEntry, UpdateProfileEntry, ListProfileEntries items) reports that same service-authored policy. The major line and the release are values of the catalog the entry references; the requirement is the relation (an unconstrained entry is given an AUTOMATIC policy whose selector is the lowest published major, and resolves inside that line), not these literals.
Emulator: the create stores the request's policy verbatim and substitutes nothing, so the entry has no policy at all: the responses omit versionPolicy entirely ('$.versionPolicy: missing (expected {"updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x"}, got None)') and report resolvedVersion '2.1.0' where the recording has '1.0.0'. Status is unaffected (201/200 as recorded); only the body diverges.
Why: resolvedVersion names the release the Cloud Extensions Runtime actually runs, so a deployer that binds an extension without stating a policy is silently moved onto a different (newer) major line than AWS puts it on — a different configuration schema and a different capability set — and the entry reports no policy at all, so a client reading back versionPolicy to learn what the entry tracks, or writing it back on an update, has nothing to read.
Fix: CreateProfileEntry's version-policy defaulting and the release selection behind it — the handler must materialise the service default policy for an absent input.versionPolicy and store it on the entry, so every reader's projection reports it and selects inside it.

Cause 2 of 2: latestVersion is reported as the catalog's newest release instead of the newest release the entry's version policy admits.
AWS: Smithy (com.amazonaws.cloudextensions#ControlPlane) CreateProfileEntryOutput.latestVersion -> SemanticVersion, documented 'The extension's latest released version, whether or not the entry's version policy selects it'; GetProfileEntryOutput.latestVersion and ProfileEntrySummary.latestVersion carry the same member. The RECORDED responses contradict that sentence: for an entry whose policy carries versionSelector '1.x.x' against an extension whose catalog latest is '2.1.0' (the same catalog whose per-extension latest the passing ListExtensions/ListExtensionVersions steps agree with), every recorded entry projection reports latestVersion '1.0.0' — the newest release the entry's selector admits. Hypothesis: the recorded service narrows latestVersion by the entry's policy, making it the top of the tracked line rather than the top of the catalog.
Emulator: reports the extension's newest release — '$.latestVersion: value_mismatch (expected "1.0.0", got "2.1.0")' — on CreateProfileEntry, GetProfileEntry, UpdateProfileEntry and ListProfileEntries items alike, including entries whose policy explicitly pins the older line (those steps diverge on latestVersion ONLY, with versionPolicy and resolvedVersion matching the recording).
Why: a client that compares latestVersion with resolvedVersion to decide whether an upgrade is pending sees a pending upgrade AWS does not report, and an upgrade dashboard built on the recorded contract flags every selector-constrained entry as out of date.
Fix: the shared profile-entry projection — the latestVersion derivation in the entry view. NOTE for the fixer: this directly contradicts open behavioral issue 20261230T214815Z-cloudextensions-profile-entry-version-reporting-diverges-latestversion-constrained.md, which (on the model's doc sentence) requires the opposite for BOTH causes; the current code is the state after that issue's direction was applied, and that is what the wire corpus now diverges from. The two corpora must be reconciled before either is closed, not fixed in isolation. Other open issues that do NOT cover this: 20261228T014137Z-cloudextensions-updateprofileentry-response-and-validation-errors-diverge-from-the.md (UpdateProfileEntry validation/response envelope) and 20261224T041936Z-cloudextensions-listextensionversions-serves-emulator-authored-release-text-and.md (release text and documentationLink).

Traces: cloudextensions-entry-profile-identifier-length-bound#task#4 (Causes 1+2, CreateProfileEntry; cluster also covers cloudextensions-profile-entry-execution-role-grammar#setup#3), cloudextensions-profile-entry-execution-role-grammar#task#5 (Causes 1+2, GetProfileEntry), cloudextensions-profile-entry-approve-path-grammar#task#6 (Cause 2, CreateProfileEntry), cloudextensions-profile-entry-approve-path-grammar#task#7 (Cause 2, GetProfileEntry). Code citations: services/service-com-amazonaws-cloudextensions-controlplane/src/state/views.rs line 169 (latestVersion = Extension::latest) and resolved_version lines 306-319; src/ops/create_profile_entry.rs lines 331-343 (version_policy = input.version_policy.clone(), then selected_release); src/state/catalog.rs Extension::latest lines 67-71 and the seeded releases (aws:parameterstore 1.0.0/2.1.0 lines 568-590).

## Evidence
Wire corpus simparity-wire-aws-v1, 211 steps, 175 passed, 32 mismatched; all 4 clusters below are net-new (stub_path empty, owned_by empty).

Cluster 1 — CreateProfileEntry, fixture cloudextensions-entry-profile-identifier-length-bound step task#4 (also cloudextensions-profile-entry-execution-role-grammar#setup#3), status 201 as expected:
  $.latestVersion: value_mismatch (expected '1.0.0', got '2.1.0')
  $.resolvedVersion: value_mismatch (expected '1.0.0', got '2.1.0')
  $.versionPolicy: missing (expected {'updateStrategy': 'AUTOMATIC', 'versionSelector': '1.x.x'}, got None)

Cluster 2 — GetProfileEntry, fixture cloudextensions-profile-entry-execution-role-grammar steps task#5, task#7, task#9, status 200 as expected: same three keys (latestVersion/resolvedVersion '1.0.0' vs '2.1.0'; versionPolicy {'updateStrategy': 'AUTOMATIC', 'versionSelector': '1.x.x'} missing). The sibling UpdateProfileEntry steps task#6/task#8 of the same fixture show the identical three keys and are owned by 20261228T014137Z (UpdateProfileEntry issue), which is why they are not listed here.

Cluster 3 — CreateProfileEntry, fixture cloudextensions-profile-entry-approve-path-grammar step task#6 (also cloudextensions-profile-entry-grammar-and-tag-limits#task#9, cloudextensions-profile-entry-required-approval-kept-on-update#task#2, cloudextensions-profile-entry-tags-and-settings-update#setup#2), status 201 as expected:
  $.latestVersion: value_mismatch (expected '1.0.0', got '2.1.0')
  (versionPolicy and resolvedVersion match the recording in these steps — the entry states its own policy, so only Cause 2 shows.)

Cluster 4 — GetProfileEntry, fixture cloudextensions-profile-entry-approve-path-grammar step task#7 (also cloudextensions-profile-entry-grammar-and-tag-limits#task#10, cloudextensions-profile-entry-required-approval-kept-on-update#task#5 and #task#7), status 200 as expected:
  $.latestVersion: value_mismatch (expected '1.0.0', got '2.1.0')

ListProfileEntries carries the same projection ($.items[0].latestVersion / resolvedVersion / versionPolicy, fixture cloudextensions-entry-profile-identifier-length-bound#task#5), but that cluster is owned by 20261230T081157Z-cloudextensions-profile-state-round-trip-writes-rejected-and.md and is not re-filed here.

Model evidence (smithy_query, model_path services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json): CreateProfileEntryOutput.versionPolicy -> VersionPolicy 'Controls which extension version this entry tracks and how it adopts new releases' (optional, no documented default); .resolvedVersion -> SemanticVersion 'The extension version the entry's version policy selects, which the Cloud Extensions Runtime runs'; .latestVersion -> SemanticVersion 'The extension's latest released version, whether or not the entry's version policy selects it'; VersionPolicy.versionSelector pattern ^(0|[1-9]\d{0,7})(\.[xX*](\.[xX*])?|\.(0|[1-9]\d{0,7})(\.([xX*]|0|[1-9]\d{0,7}))?)?$. The versions quoted above ('1.0.0', '2.1.0', selector '1.x.x') are the catalog's values filling the template, not the requirement.

## Steps to Reproduce
1. Boot the cloudextensions control-plane emulator from this checkout and replay fixture cloudextensions-entry-profile-identifier-length-bound.
2. Cause 1: CreateProfile(name=<unique>), then CreateProfileEntry(profileIdentifier=<profile id>, extensionIdentifier=<an extension publishing more than one major line, e.g. aws:parameterstore>, approve=<its required capabilities>) with NO versionPolicy member. Read the 201 body: versionPolicy is absent and resolvedVersion is the extension's newest release ('2.1.0'), where the recording has versionPolicy {'updateStrategy':'AUTOMATIC','versionSelector':'1.x.x'} and resolvedVersion '1.0.0'. GetProfileEntry / ListProfileEntries on the same entry report the same absence.
3. Cause 2: in a fresh profile, CreateProfileEntry on the same extension WITH versionPolicy {'updateStrategy':'AUTOMATIC','versionSelector':'1.x.x'}. versionPolicy and resolvedVersion now match the recording, but latestVersion is reported as '2.1.0' where the recording has '1.0.0' (the newest release the selector admits). GetProfileEntry, UpdateProfileEntry and ListProfileEntries on that entry repeat the same value.
4. Compare each response against the recorded steps listed under Traces.

## Resolution

Both causes fixed. The reconciliation this issue asks for with `20261230T214815Z-cloudextensions-profile-entry-version-reporting-diverges-latestversion-constrained.md` (which requires the opposite direction, on the model's doc sentence) is recorded in that issue file under "Reconciliation with the wire corpus": the recorded responses govern where they disagree with the doc prose, so that issue's two causes are superseded, and with the catalog as it stands (one published `aws:parameterstore` release) both of its behavioral checks hold under the rule implemented here.
