Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-custom-framework-control-tree-edits
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-custom-framework-control-tree-edits assurance-custom-framework-publish-pending-to-active assurance-custom-framework-get-update-and-delete
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|PublishFramework|4xx->2xx|$.__type
Issue-Key: assurance|PublishFramework|4xx->2xx|$.message
Issue-Key: assurance|PublishFramework|4xx->2xx|status
Issue-Key: assurance|UpdateFramework|4xx->4xx|$.message
Issue-Key: assurance|PublishFramework|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: f64af79e3b69eb2334fd8d09bc710ff2efaf72a8

# PublishFramework skips the empty-framework refusal and framework not-found messages omit the version

> _Note: this issue was identified against the code base at commit `f64af79e3b69eb2334fd8d09bc710ff2efaf72a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishFramework

## Description
Three causes on the version-addressed custom-framework operations (PublishFramework and UpdateFramework). All three must be closed before this issue is submitted.

Cause 1 of 3: PublishFramework publishes a framework version that has no controls.
- AWS: PublishFramework "Publishes a custom framework, transitioning its status from PENDING to ACTIVE" (Smithy doc) and is modeled with ValidationException (httpError 400, required `message`). A framework version with no controls cannot be published: AWS refuses with HTTP 400 and `__type` "com.amazon.truenorthfrontendservice#ValidationException". The empty-framework rule itself is recorded behavior only; message shape: the fixed text "Framework ", the framework name from the request, " version ", the frameworkVersion from the request, then the fixed text " has no controls. Add at least one control before publishing it".
- Emulator: answers HTTP 200 and publishes the empty framework; no `__type`, no `message`.
- Why: a client can transition an empty framework to ACTIVE and then enable it on an environment, a state real AWS never produces. Tests that assert the guardrail pass against the emulator and fail against AWS, and downstream assessment flows run against a framework with no controls.
- Fix: the PublishFramework handler's pre-publish validation — count the controls bound to the addressed (framework, frameworkVersion) in state and raise ValidationException when it is zero, before flipping status to ACTIVE.
- Traces: assurance-custom-framework-control-tree-edits#task#4, assurance-custom-framework-publish-pending-to-active#task#3 (2 steps).

Cause 2 of 3: UpdateFramework's ResourceNotFoundException message omits the requested version.
- AWS: UpdateFramework addresses a framework by name AND frameworkVersion (Smithy: both `framework` and `frameworkVersion` are @required on UpdateFrameworkInput) and is modeled with ResourceNotFoundException (httpError 404, required `message`). When that version does not exist the message identifies the addressed version: the fixed text "Framework not found: ", the framework name from the request, the fixed text " version ", and the frameworkVersion from the request (recorded behavior for the wording).
- Emulator: returns the correct 404 status but a message naming only the framework — "Framework not found: <framework>" — with the " version <frameworkVersion>" segment missing.
- Why: the request key is (name, version), so a client cannot tell from the error whether the framework is absent entirely or only the addressed version is, and log/assertion matching on the AWS message text fails.
- Fix: the UpdateFramework handler's not-found error construction — format the message from both request members, not the name alone.
- Traces: assurance-custom-framework-get-update-and-delete#task#9 (1 step).

Cause 3 of 3: PublishFramework's ResourceNotFoundException message omits the requested version.
- AWS: same rule as cause 2 for PublishFramework (Smithy: PublishFrameworkInput requires `framework` and `frameworkVersion`; ResourceNotFoundException httpError 404). Message: "Framework not found: " + the framework name + " version " + the frameworkVersion from the request.
- Emulator: 404 with "Framework not found: <framework>", dropping the " version <frameworkVersion>" segment.
- Why: as cause 2 — a publish against a mistyped version reports an error a client cannot attribute to the version, so retry logic cannot distinguish "wrong version" from "no such framework".
- Fix: the PublishFramework handler's not-found error construction, same formatting rule as cause 2.
- Traces: assurance-custom-framework-publish-pending-to-active#task#8 (1 step).

Related but NOT covering these: open issue 20261218T135005Z-assurance-resourcenotfound-and-conflict-messages-use-emulator-prose-not.md covers emulator prose in ResourceNotFound/Conflict messages for environments, frameworks-already-exist and projects; the replay reports causes 2 and 3 as unowned — here the status and the error class are right and only the version segment of the message is missing.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — assurance-custom-framework-control-tree-edits#task#4, PublishFramework: expected status 400, got 200. $.__type missing (expected 'com.amazon.truenorthfrontendservice#ValidationException', got None); $.message missing (expected, for the recorded request, 'Framework sim2real-probe-asr-tree-4937203b version 0.9 has no controls. Add at least one control before publishing it'; the name and version are request values). 2 affected steps (also assurance-custom-framework-publish-pending-to-active#task#3).

Cause 2 — assurance-custom-framework-get-update-and-delete#task#9, UpdateFramework: status 404 on both sides; $.message value_mismatch — expected 'Framework not found: <name> version <version>' (recorded: 'Framework not found: sim2real-probe-asr-fw-ff0951bc version 9.9'), got 'Framework not found: sim2real-probe-asr-fw-ff0951bc'. 1 affected step.

Cause 3 — assurance-custom-framework-publish-pending-to-active#task#8, PublishFramework: status 404 on both sides; $.message value_mismatch — expected 'Framework not found: <name> version <version>' (recorded: 'Framework not found: sim2real-probe-framework-a2d6474e version 9.9'), got 'Framework not found: sim2real-probe-framework-a2d6474e'. 1 affected step.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay assurance-custom-framework-control-tree-edits step task#4 — CreateFramework a custom draft version with no controls, then PublishFramework it; the emulator answers 200 instead of 400 ValidationException.
4. Cause 2: replay assurance-custom-framework-get-update-and-delete step task#9 — UpdateFramework naming an existing framework with a version that does not exist; the 404 message omits ' version <frameworkVersion>'.
5. Cause 3: replay assurance-custom-framework-publish-pending-to-active step task#8 — PublishFramework with a non-existent version; the 404 message omits ' version <frameworkVersion>'.
