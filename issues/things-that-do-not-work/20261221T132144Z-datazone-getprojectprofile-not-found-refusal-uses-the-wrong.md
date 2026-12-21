Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-project-profile-lifecycle
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-project-profile-lifecycle datazone-project-profile-read-back-and-delete
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetProjectProfile|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: a1b8cd29143aa7c79348f21aee0259368008ae06

# datazone GetProjectProfile not-found refusal uses the wrong error message wording

> _Note: this issue was identified against the code base at commit `a1b8cd29143aa7c79348f21aee0259368008ae06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProjectProfile

## Description
1 cause, on service datazone, replayed from the simparity-wire-aws-v1 corpus with an empty stub_path and an empty owned_by.

Cause 1 of 1: GetProjectProfile's ResourceNotFoundException body carries 'Project profile not found' where AWS words the same refusal 'Project Profile not found'.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models GetProjectProfile as GET /v2/domains/{domainIdentifier}/project-profiles/{identifier}, success HTTP 200, with ResourceNotFoundException (errorKind client, httpError 404) among its errors - documented as "The specified resource cannot be found." The model does not state the message text, so the message itself is recorded behavior only: after the addressed project profile has been deleted (DeleteProjectProfile, DELETE on the same URI, HTTP 204), the recorded GetProjectProfile response is HTTP 404 with body {"message": "Project Profile not found"}. That message is entirely FIXED text - it has no variable part, so it is not filled from the request or from state; the capitalised resource noun "Project Profile" is part of the fixed text.
  Emulator: answers the correct HTTP 404 and the correct x-amzn-errortype, but the body's message is 'Project profile not found' - the same sentence with a lower-case 'profile'. The text comes from ResourceKind::ProjectProfile.not_found_message() in services/service-com-amazonaws-datazone-datazone/src/state.rs, which get_project_profile.rs uses when the domain holds no profile at the requested identifier (src/ops/get_project_profile.rs, the ResourceNotFoundException constructed at the project_profiles.get(..).ok_or_else(..) arm).
  Why: the error message is part of the response contract. A client that asserts on the refusal text - a test fixture, a log matcher, a retry/branch rule keyed on the human-readable reason, or any code that surfaces the message to an operator - sees a sentence AWS never emits, so the emulator reports the right condition in words that do not match production and such a check fails against the emulator while passing against AWS (or vice versa).
  Fix: the ProjectProfile arm of ResourceKind::not_found_message() in src/state.rs (the shared not-found wording for the project-profile resource), which GetProjectProfile's handler returns verbatim; no status, error type or shape change is needed.
  Traces: datazone-project-profile-lifecycle#task#14 (representative) and datazone-project-profile-read-back-and-delete#task#9, both GetProjectProfile after the profile was deleted.

The open issue 20261216T000653Z-datazone-project-profile-create-read-update-and-delete.md does NOT cover this: its Cause 6 / Cause 8 are about DeleteProjectProfile being a non-writing scaffold so that GetProjectProfile kept answering 200 with the profile body and no error at all. The delete now takes effect and the 404 refusal fires; what diverges here is only the message wording the refusal carries, which the replay reports as its own cluster with an empty owned_by.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 818 steps, 662 passed, 132 mismatched, 24 blocked, score 80.9%, 34 divergence clusters. This cluster carries stub_path="" and owned_by=[].

Cause 1 - GetProjectProfile, expected status 404, actual status 404 (cluster of 2 steps):
  divergence_key: service=datazone|GetProjectProfile|status=404->404|keys=$.message
  $.message: value_mismatch (expected 'Project Profile not found', got 'Project profile not found')
  Members: datazone-project-profile-lifecycle#task#14 (representative), datazone-project-profile-read-back-and-delete#task#9.

Status (404) and x-amzn-errortype (ResourceNotFoundException) agree with the recording; $.message is the only diverging key. The whole message is fixed text - there is no id, name, timestamp or other per-run value in it - so the divergence is a straight wording defect and not a per-run value difference.

Smithy cited: GetProjectProfile GET /v2/domains/{domainIdentifier}/project-profiles/{identifier}, http code 200, errors AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400), UnauthorizedException(401); DeleteProjectProfile DELETE on the same URI, http code 204.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-project-profile-lifecycle step task#14 (and datazone-project-profile-read-back-and-delete step task#9) - create a domain and a project profile in it, DELETE the profile (204), then GET /v2/domains/{domainId}/project-profiles/{profileId}.
4. Observe HTTP 404 with body {"message": "Project profile not found"}; the recorded AWS response is HTTP 404 with {"message": "Project Profile not found"}.
5. Re-replay datazone-project-profile-lifecycle#task#14 and datazone-project-profile-read-back-and-delete#task#9 to confirm the fix.
