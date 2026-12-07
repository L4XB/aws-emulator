Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Commit: 3fe99137d06e66bb493c1a24dc84c7b0d2a5428a

# resiliencehub ResolveAppVersionResources returns a resolutionId whose form diverges from the recorded wire

> _Note: this issue was identified against the code base at commit `3fe99137d06e66bb493c1a24dc84c7b0d2a5428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
One net-new wire cause on the resiliencehub (V1, apiVersion 2020-04-30) resolve path: the `resolutionId` handle ResolveAppVersionResources answers with does not match the recorded wire value for that member. The cluster is not stub-blocked (stub_path "") and is reported with empty owned_by.

Cause 1 of 1 — ResolveAppVersionResources' `resolutionId` (fixture resiliencehub-app-version-draft-composition, step task#12; the same cluster also covers resiliencehub-app-version-publish#task#6).
AWS: Smithy com.amazonaws.resiliencehub#AwsResilienceHub (sdkId/endpointPrefix/sigv4Name `resiliencehub`, protocols ["restJson1"], version 2020-04-30). ResolveAppVersionResources is POST /resolve-app-version-resources with success status 200; input `appArn` @required (Arn pattern) and `appVersion` @required (EntityVersion, pattern ^\S{1,50}$); output `appArn` @required, `appVersion` @required, `resolutionId` @required (String255, @length 1..255, documented as "The identifier for a specific resolution.") and `status` @required (ResourceResolutionStatusType: Failed | InProgress | Pending | Success). The model states ONLY the length bound for the handle, so its FORM is recorded behavior only: the fixture records `$.resolutionId` as a shaped value, and the emulator's value does not satisfy it, while `appArn`, `appVersion` and `status` of the same 200 response DO match. So what the recording pins is the FORM of the resolution handle AWS hands out, not the shape of the response.
Emulator: answers 200 with a freshly minted canonical hyphenated version-4 UUID as the handle — replay detail `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '002ca2bc-132c-476b-9e60-7228bfef6484')`, expected_status 200, actual_status 200. The value comes from `mint_resolution_id()` (services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs, ~line 1554: `::uuid::Uuid::new_v4().hyphenated().to_string()`), called by `ResourceResolution::started_at` from `start_resolution`, and returned by the handler at src/ops/resolve_app_version_resources.rs lines 194-201. A NEW handle is minted on EVERY call: the handler never reuses the version's current resolution. The specific UUID quoted above is a per-run value, not a requirement; what diverges is the form of the token and/or whether a repeat resolve mints a new one.
Why: a client that validates, stores or correlates the resolution handle it got from AWS — asserting the form AWS hands out, or matching a handle recorded against AWS — sees a token AWS would not have returned, so a test written against the AWS wire fails against the emulator even though the call itself succeeded. Functionally the handle still round-trips inside the emulator (DescribeAppVersionResourcesResolutionStatus / resolution-scoped reads accept it), which is why this is LOW rather than a broken call.
Hypothesis (the recording is the authority, so read it before editing): either (a) AWS's `resolutionId` is not a canonical 8-4-4-4-12 v4 UUID and the emulator must mint the recorded form instead — note that the emulator's CreateApp `appArn`, which embeds an equally fresh UUID, passes at other steps of these fixtures, so a freshly minted id OF THE RECORDED FORM is tolerated and the form is what fails here; or (b) AWS answers a repeat resolve of the same app version with that version's EXISTING/current resolution handle rather than minting a new one, so the recorded value is one already bound earlier in the fixture.
Fix: the resolution-handle minter and its caller — `mint_resolution_id` / `ResourceResolution::started_at` / `ComAmazonawsResiliencehubAwsresiliencehubState::start_resolution` in src/state.rs, and the `handle` body in src/ops/resolve_app_version_resources.rs that returns `resolution.resolution_id`. Whichever of (a)/(b) the recorded step shows, the change belongs there and nowhere else; every resolution-scoped read addresses the handle through `state::resolution`, so the two affected steps (a draft resolve and a release resolve) are closed by the same edit.
Traces: resiliencehub-app-version-draft-composition#task#12 and resiliencehub-app-version-publish#task#6 (ResolveAppVersionResources, 200 vs 200, key $.resolutionId).

Related but NOT covering: no open issue names this service's V1 endpoint; the two open resiliencehubv2 issues concern the V2 crate, a different service.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 9 fixtures replayed, 99 steps (87 passed, 12 mismatched, 0 errored, 0 blocked, 8 not_implemented), 3 divergence clusters, score_pct 87.9, bootstrap_signal false.

Cluster — fixture resiliencehub-app-version-draft-composition, step task#12, service resiliencehub, operation ResolveAppVersionResources, verdict mismatch, affected_count 2 (also resiliencehub-app-version-publish#task#6), stub_path "", owned_by [].
  divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  status: expected 200, got 200 (status agrees)
  $.resolutionId: value_mismatch — expected '<shaped-not-asserted>' (the recorded handle is a shaped value the fixture does not assert literally), got '002ca2bc-132c-476b-9e60-7228bfef6484'
  No other member is flagged: appArn, appVersion and status of the same response match, so the response shape and the resolution status (Pending on a just-started resolution) are correct and only the handle's form diverges.
  Smithy: ResolveAppVersionResources POST /resolve-app-version-resources, success 200; output member resolutionId targets String255 (@length 1..255) @required, doc "The identifier for a specific resolution." — no pattern and no format is modeled, so the form is recorded behavior only.

In-tree origin of the actual value: src/state.rs ~line 1554 `fn mint_resolution_id() -> String { ::uuid::Uuid::new_v4().hyphenated().to_string() }`, called from `ResourceResolution::started_at` (~line 478) via `start_resolution` (~line 885); returned by src/ops/resolve_app_version_resources.rs lines 194-201, which mints a new resolution on every call.

The UUID quoted above is a per-run generated id and is not itself the requirement; the requirement is the FORM of the handle AWS serializes for this member (and, under hypothesis (b), that a repeat resolve of the same app version answers the handle it already has).

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). The cluster appears as divergence 1 of 3, stub_path "", owned_by [].
2. Replay fixture resiliencehub-app-version-draft-composition step task#12 (and resiliencehub-app-version-publish step task#6), or by hand:
   a. POST /create-app with a name to create an application, then add resources to its draft version (POST /create-app-version-resource …); for the second step, POST /publish-app-version first.
   b. POST /resolve-app-version-resources with body {"appArn": "<that appArn>", "appVersion": "draft"} (and "release" for the published case).
      Expected: 200 whose resolutionId is a handle of the form the recording carries for this member.
      Actual: 200 whose resolutionId is a fresh canonical hyphenated v4 UUID, e.g. 002ca2bc-132c-476b-9e60-7228bfef6484, which does not match the recorded handle's form.
   c. Call /resolve-app-version-resources again for the same appArn/appVersion: the emulator mints a second, unrelated UUID. Compare both responses against the two recorded steps to decide between hypothesis (a) (wrong token form) and (b) (a repeat resolve should answer the version's existing handle).
3. Confirm the fix by re-replaying BOTH steps named under Traces.
