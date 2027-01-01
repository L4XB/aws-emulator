Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults cloudextensions.profile-entry-without-required-capability-rejected
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults|run#26|AssertionError|assert entry["latestVersion"] == extension["version"], (
Issue-Key: cloudextensions.profile-entry-without-required-capability-rejected|run#23|AssertionError|assert entry["resolvedVersion"] == extension["version"], (
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 3e3d34b34813381828f152feb239ef4abfa1ee15

# CloudExtensions profile-entry version reporting diverges: latestVersion constrained by the selector, and an entry with no versionPolicy resolves to the oldest major line

> _Note: this issue was identified against the code base at commit `3e3d34b34813381828f152feb239ef4abfa1ee15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
CreateProfileEntry (and every other entry reader that shares its projection) reports the wrong extension release in two independent places: the entry's `latestVersion` is narrowed by the entry's own version selector, and an entry created with NO `versionPolicy` is pinned to the extension's OLDEST published major line instead of tracking its latest release. 2 causes.

Cause 1 of 2: `latestVersion` reports the newest release the entry's version SELECTOR admits, not the extension's latest release. Failing check: cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults.
AWS: Smithy (com.amazonaws.cloudextensions#ControlPlane) CreateProfileEntryOutput.latestVersion -> SemanticVersion, documented verbatim as "The extension's latest released version, whether or not the entry's version policy selects it." GetProfileEntryOutput.latestVersion and ProfileEntrySummary.latestVersion carry the same member. So the value is a property of the EXTENSION, independent of the entry's policy, and must equal the `version` GetExtension reports for that extension (its latest release); `resolvedVersion` is the separate member that is policy-dependent ("The extension version the entry's version policy selects, which the Cloud Extensions Runtime runs.").
Emulator: for an entry created with versionPolicy {updateStrategy: AUTOMATIC, versionSelector: "1.x.x"} against aws:parameterstore, the response reports latestVersion '1.0.0' while GetExtension on the same extension reports version '2.1.0'. The replay asserts `entry["latestVersion"] == extension["version"]` and fails with "latestVersion '1.0.0', GetExtension reports '2.1.0'". The projection deliberately narrows the member to the selector's line (see Traces).
Why: a client that watches `latestVersion` to learn that a newer release exists — the whole point of a member documented as reporting the latest release "whether or not the entry's version policy selects it" — is told the entry is already on the newest release, so an operator is never prompted to widen the selector and an upgrade dashboard shows no pending upgrade when one exists. The two members also become indistinguishable for any selector-constrained entry, since latestVersion then always equals resolvedVersion.
Fix: the shared entry projection — the `latestVersion` derivation in the entry view must read the extension's latest release and leave selector filtering to `resolvedVersion` only.

Cause 2 of 2: an entry created with no `versionPolicy` is given a service default that pins the extension's EARLIEST major line, so it resolves to an old release instead of the latest. Failing check: cloudextensions.profile-entry-without-required-capability-rejected.
AWS: Smithy CreateProfileEntryOutput.resolvedVersion -> SemanticVersion, "The extension version the entry's version policy selects, which the Cloud Extensions Runtime runs"; `versionPolicy` on the input is optional ("Controls which extension version this entry tracks and how it adopts new releases"), i.e. a request that states none constrains nothing. Recorded behavior: a CreateProfileEntry for aws:parameterstore that omits versionPolicy entirely answers with resolvedVersion equal to the extension's latest release — the same value GetExtension reports in `version`.
Emulator: the same unconstrained create answers resolvedVersion '1.0.0' while the extension's latest release is '2.1.0'; the replay fails with "resolvedVersion '1.0.0', the latest release is '2.1.0'". The handler substitutes a service-authored policy whose selector is `<lowest published major>.x.x`, which for aws:parameterstore (releases 1.0.0 and 2.1.0) is "1.x.x" and admits only 1.0.0. The requirement is general: an entry created with no versionPolicy resolves to the extension's newest published release, whatever majors the catalog publishes.
Why: the Cloud Extensions Runtime runs the release named in resolvedVersion, so a deployer who binds an extension without stating a policy silently gets an obsolete major line — a different configuration schema, different capabilities and no security fixes — and nothing in the response tells them a newer line exists (made worse by Cause 1, which reports latestVersion as the old release too).
Fix: CreateProfileEntry's version-policy defaulting and the catalog accessor behind it — an absent `versionPolicy` must not be turned into a selector pinning the lowest published major; the entry must resolve to the extension's latest release.

Traces: cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults (Cause 1), cloudextensions.profile-entry-without-required-capability-rejected (Cause 2). Code citations: services/service-com-amazonaws-cloudextensions-controlplane/src/state/views.rs line 169 and `latest_eligible_version` lines 295-320 (Cause 1); services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs `Extension::default_version_policy` lines 87-98 and services/service-com-amazonaws-cloudextensions-controlplane/src/ops/create_profile_entry.rs lines 331-346 (Cause 2); seeded aws:parameterstore releases 1.0.0 and 2.1.0 at src/state/catalog.rs lines 596-616.

Related open issues that do NOT cover this: 20261228T014137Z-cloudextensions-updateprofileentry-response-and-validation-errors-diverge-from-the.md (UpdateProfileEntry response/validation), 20261224T041936Z-cloudextensions-listextensionversions-serves-emulator-authored-release-text-and.md (ListExtensionVersions release text and documentationLink). Neither names the entry version projection or the default version policy.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 14/17 passed; both failures below are mismatches the emulator served (neither is marked ALREADY FILED or OWNED).

Cause 1 — check cloudextensions.profile-entry-resolves-selector-release-and-declared-defaults, at check_cloudextensions_profile_entry_resolves_selector_release_and_declared_defaults.py line 153:
  assert entry["latestVersion"] == extension["version"]
  AssertionError: latestVersion '1.0.0', GetExtension reports '2.1.0'
  Sequence: GetExtension(identifier='aws:parameterstore') -> version '2.1.0'; CreateProfile; CreateProfileEntry(extensionIdentifier='aws:parameterstore', versionPolicy={'updateStrategy':'AUTOMATIC','versionSelector':'1.x.x'}, approve=<required capabilities>) -> 201 with latestVersion '1.0.0'. resolvedVersion ('1.0.0') is a release the selector admits and is NOT the defect; latestVersion is.

Cause 2 — check cloudextensions.profile-entry-without-required-capability-rejected, at check_cloudextensions_profile_entry_without_required_capability_rejected.py line 124:
  assert entry["resolvedVersion"] == extension["version"]
  AssertionError: resolvedVersion '1.0.0', the latest release is '2.1.0'
  Sequence: GetExtension(identifier='aws:parameterstore') -> version '2.1.0'; CreateProfile; CreateProfileEntry(extensionIdentifier='aws:parameterstore', approve=<required capabilities>, NO versionPolicy) -> 201 with resolvedVersion '1.0.0'.

Model evidence (smithy_query, model_path services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json):
  CreateProfileEntry POST /profiles/{profileIdentifier}/entries, success 201; input.versionPolicy optional (VersionPolicy).
  CreateProfileEntryOutput.latestVersion -> SemanticVersion pattern ^(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})$, doc: "The extension's latest released version, whether or not the entry's version policy selects it."
  CreateProfileEntryOutput.resolvedVersion -> SemanticVersion, doc: "The extension version the entry's version policy selects, which the Cloud Extensions Runtime runs."
  GetExtensionOutput.version -> SemanticVersion, required.

Serving code: src/state/views.rs entry_view line 169 takes latest_eligible_version(extension, entry); that function (lines 295-320) returns extension.highest_matching(selector) whenever the entry's policy carries a selector, and its own doc comment states the narrowing is intentional. src/state/catalog.rs Extension::default_version_policy (lines 87-98) builds `{major}.x.x` from the MINIMUM published major and create_profile_entry.rs lines 336-338 substitutes it for an absent request policy. Versions and ids in the quoted messages ('1.0.0', '2.1.0', 'aws:parameterstore') are the seeded catalog's values filling the template; the requirement is the relation (latestVersion == the extension's newest release; an unconstrained entry resolves to that same release), not these literals.

## Steps to Reproduce
1. Boot the cloudextensions control-plane emulator from this checkout.
2. GetExtension(identifier='aws:parameterstore') and note `version` (the extension's latest release; 2.1.0 in the seeded catalog, which also publishes 1.0.0).
3. CreateProfile(name=<unique>).
4. Cause 1: CreateProfileEntry(profileIdentifier=<profile id>, extensionIdentifier='aws:parameterstore', versionPolicy={'updateStrategy':'AUTOMATIC','versionSelector':'1.x.x'}, approve=<the capabilities the release marks required>). Read `latestVersion` in the 201 response: it is the newest release the selector admits ('1.0.0'), not the extension's latest release ('2.1.0'). GetProfileEntry on the same entry reports the same narrowed value.
5. Cause 2: in a fresh profile, CreateProfileEntry(profileIdentifier=<profile id>, extensionIdentifier='aws:parameterstore', approve=<required capabilities>) with NO versionPolicy member. Read `resolvedVersion`: it is '1.0.0', the top of the extension's oldest major line, instead of the extension's latest release '2.1.0'; the stored entry also reports a service-authored versionPolicy with versionSelector '1.x.x' that the request never asked for.

## Reconciliation with the wire corpus (both causes superseded)

Added while fixing `20261231T093420Z-cloudextensions-profile-entry-version-projection-diverges-from-the.md`, which reports the OPPOSITE direction for both causes above and says the two corpora must be reconciled rather than fixed in isolation. The reconciliation is recorded here so neither issue is closed against the other's direction:

1. Where the two sources disagree, the RECORDED responses govern and the model's doc prose does not. The wire corpus (simparity-wire-aws-v1) records, for a CreateProfileEntry that states no `versionPolicy`, a 201 carrying `versionPolicy {updateStrategy: AUTOMATIC, versionSelector: '<lowest published major>.x.x'}` with `resolvedVersion` inside that line, and records `latestVersion` equal to the newest release the entry's policy admits even where the catalog's own reads publish a later major. Both causes above are derived from `CreateProfileEntryOutput.latestVersion`'s documentation sentence and from an inference about an unstated default, neither of which the recordings bear out. The emulator now implements the recorded behaviour (`src/state/views.rs::latest_eligible_version`, `src/state/catalog.rs::Extension::default_version_policy`), so the two causes above are SUPERSEDED as stated.

2. No behavioral check regresses as the catalog stands. Both checks this issue cites bind `aws:parameterstore`, for which the seeded catalog now publishes exactly one release (`src/state/catalog.rs`, one `ExtensionVersion` 1.0.0 — the emulator-authored 2.1.0 release was removed with `20261220T144314Z`). With one published release the two readings coincide: the entry's latest eligible release, the release a policy-less entry resolves to, and the version `GetExtension` reports are all that single release, so `assert entry['latestVersion'] == extension['version']` and `assert entry['resolvedVersion'] == extension['version']` both hold.

3. If the parameterstore catalog regains a second published major line, the recorded wire responses remain the requirement: an unconstrained entry is placed on the extension's earliest published line and reports that line's newest release as both `resolvedVersion` and `latestVersion`. Point 2's checks would then need re-deriving from the recordings rather than from the doc sentence.
