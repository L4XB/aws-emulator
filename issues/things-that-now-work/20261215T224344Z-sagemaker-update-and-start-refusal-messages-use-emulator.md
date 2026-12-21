Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-image-update-and-list-versions-unknown-name-refused
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-image-update-and-list-versions-unknown-name-refused sagemaker-notebook-instance-start-and-update-unknown-name-refused sagemaker-space-settings-update
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|UpdateImageVersion|4xx->4xx|$.Message
Issue-Key: sagemaker|StartNotebookInstance|4xx->4xx|$.message
Issue-Key: sagemaker|UpdateNotebookInstance|4xx->4xx|$.message
Issue-Key: sagemaker|UpdateSpace|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: d0d0b6231289d0ce60478d60b70bb54fe3494b8d

# SageMaker update and start refusal messages use emulator wording

> _Note: this issue was identified against the code base at commit `d0d0b6231289d0ce60478d60b70bb54fe3494b8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartNotebookInstance

## Description
4 net-new causes under the `sagemaker` service heading: update/start operations refuse with the right HTTP status but with emulator-authored message text instead of AWS's, and one of them names the wrong resource in its ARN.

Cause 1 of 4 — UpdateImageVersion's not-found message names the Image instead of the ImageVersion (fixture sagemaker-image-update-and-list-versions-unknown-name-refused, step task#2).
AWS:      Smithy: UpdateImageVersion takes ImageName plus Version/Alias and declares ResourceNotFound (client error, HTTP 400); its output is an ImageVersionArn (@pattern …:image-version/<name>/<version>). Because the operation addresses a VERSION, AWS's refusal names the version: fixed text 'ImageVersion with ARN {imageVersionArn} does not exist', where {imageVersionArn} is arn:aws:sagemaker:<region>:<account>:image-version/<ImageName>/<Version> built from the request.
Emulator: HTTP 400 with 'Image with ARN arn:aws:sagemaker:<region>:<account>:image/<ImageName> does not exist' — the wrong resource word and an image-level ARN that drops the version segment.
Why:      the message is the only signal of WHICH entity is missing; a client that parses it to decide between creating the image and creating the version takes the wrong branch, and text-matching assertions on the modeled wording fail.
Fix:      the not-found message template in the sagemaker UpdateImageVersion handler — render the image-version ARN for the requested version, with the 'ImageVersion with ARN …' wording.
Traces:   sagemaker-image-update-and-list-versions-unknown-name-refused#task#2.

Cause 2 of 4 — StartNotebookInstance's unknown-name refusal carries a composed sentence instead of AWS's fixed 'RecordNotFound' (fixture sagemaker-notebook-instance-start-and-update-unknown-name-refused, step task#1).
AWS:      Smithy: StartNotebookInstance's modeled errors do not include a not-found shape; recorded behavior is HTTP 400 whose message member is exactly the fixed string 'RecordNotFound' — no variable parts, no resource name, no ARN.
Emulator: HTTP 400 with message 'Notebook Instance arn:aws:sagemaker:<region>:<account>:notebook-instance/<name> does not exist' — emulator-authored prose carrying a generated ARN.
Why:      clients key retry/branching on the exact refusal text for this operation; an entirely different message is not recognized, and the emulator's variant also leaks an ARN AWS does not return here.
Fix:      the sagemaker StartNotebookInstance handler's not-found path — emit AWS's fixed 'RecordNotFound' message.
Traces:   sagemaker-notebook-instance-start-and-update-unknown-name-refused#task#1.

Cause 3 of 4 — UpdateNotebookInstance's unknown-name refusal has the same divergence (fixture sagemaker-notebook-instance-start-and-update-unknown-name-refused, step task#2).
AWS:      recorded behavior only: HTTP 400 with message exactly 'RecordNotFound' for an UpdateNotebookInstance naming an instance that does not exist (fixed text, no variable parts).
Emulator: HTTP 400 with 'Notebook Instance arn:aws:sagemaker:<region>:<account>:notebook-instance/<name> does not exist'.
Why:      same as cause 2 — the refusal text a client matches on is not the one AWS sends, so a correctly-refused update looks like an unclassified failure.
Fix:      the sagemaker UpdateNotebookInstance handler's not-found path (same message template as cause 2).
Traces:   sagemaker-notebook-instance-start-and-update-unknown-name-refused#task#2.

Cause 4 of 4 — UpdateSpace's refusal for an attempted AppType change is reworded (fixture sagemaker-space-settings-update, step task#13).
AWS:      Smithy: UpdateSpace accepts SpaceSettings but the space's app type is immutable; AWS refuses with HTTP 400 and the fixed message 'Updating AppType for Space is not supported.' (no variable parts).
Emulator: HTTP 400 with "You can't edit the app type of a space in the SpaceSettings." — same status, different wording.
Why:      a client that surfaces or matches the service's wording shows text AWS never sends, and assertion fixtures on the documented refusal do not match.
Fix:      the immutability check's message in the sagemaker UpdateSpace handler.
Traces:   sagemaker-space-settings-update#task#13.

No open issue owns these clusters (the replay reports stub_path and owned_by empty for all four). The open issue 20261210T034307Z-sagemaker-create-time-refusal-messages-use-emulator-wording.md covers the same class of defect for CREATE-time refusals and does not carry these update/start replay keys.

## Evidence
Cause 1 — sagemaker-image-update-and-list-versions-unknown-name-refused#task#2, UpdateImageVersion (both sides 400): $.Message value_mismatch (expected 'ImageVersion with ARN arn:aws:sagemaker:us-west-2:000000000000:image-version/<image>/1 does not exist', got 'Image with ARN arn:aws:sagemaker:us-west-2:000000000000:image/<image> does not exist').
Cause 2 — sagemaker-notebook-instance-start-and-update-unknown-name-refused#task#1, StartNotebookInstance (both sides 400): $.message value_mismatch (expected 'RecordNotFound', got 'Notebook Instance arn:aws:sagemaker:us-west-2:000000000000:notebook-instance/<name> does not exist').
Cause 3 — same fixture #task#2, UpdateNotebookInstance (both sides 400): $.message value_mismatch (expected 'RecordNotFound', got the same composed 'Notebook Instance <arn> does not exist').
Cause 4 — sagemaker-space-settings-update#task#13, UpdateSpace (both sides 400): $.message value_mismatch (expected 'Updating AppType for Space is not supported.', got "You can't edit the app type of a space in the SpaceSettings.").

## Steps to Reproduce
Cause 1:
1. UpdateImageVersion(ImageName=<name that does not exist>, Version=1, …) — expect HTTP 400 with 'ImageVersion with ARN arn:aws:sagemaker:<region>:<account>:image-version/<name>/1 does not exist'. Observed: 'Image with ARN …:image/<name> does not exist'.

Cause 2:
1. StartNotebookInstance(NotebookInstanceName=<name that does not exist>) — expect HTTP 400 with message 'RecordNotFound'. Observed: 'Notebook Instance <arn> does not exist'.

Cause 3:
1. UpdateNotebookInstance(NotebookInstanceName=<name that does not exist>, …) — expect HTTP 400 with message 'RecordNotFound'. Observed: 'Notebook Instance <arn> does not exist'.

Cause 4:
1. CreateDomain, then CreateSpace with SpaceSettings.AppType=<type A>.
2. UpdateSpace(DomainId=<id>, SpaceName=<space>, SpaceSettings.AppType=<type B>) — expect HTTP 400 'Updating AppType for Space is not supported.' Observed: "You can't edit the app type of a space in the SpaceSettings."
