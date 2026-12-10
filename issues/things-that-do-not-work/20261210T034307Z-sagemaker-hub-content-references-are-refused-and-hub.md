Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-hub-content-reference-to-public-model
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-hub-content-reference-to-public-model sagemaker-hub-model-reference-listing sagemaker-hub-content-notebook-import-describe-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateHubContentReference|2xx->4xx|$.HubArn
Issue-Key: sagemaker|CreateHubContentReference|2xx->4xx|$.HubContentArn
Issue-Key: sagemaker|CreateHubContentReference|2xx->4xx|status
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*]
Issue-Key: sagemaker|CreateHubContentReference|4xx->4xx|$.Message
Issue-Key: sagemaker|CreateHubContentReference|4xx->4xx|$.__type
Issue-Key: sagemaker|ListTags|2xx->4xx|$.Tags
Issue-Key: sagemaker|ListTags|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker hub content references are refused and hub-content ListTags fails

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHubContentReference

## Description
Four independent net-new root causes under the `sagemaker` service heading on the hub-content surface. This issue bundles FOUR causes (Cause 1 of 4 ... Cause 4 of 4) and ALL FOUR must be closed before submitting.

Note on an existing issue: the open behavioral issue 20261209T113836Z-sagemaker-10-net-new-causes-public-hub-content.md describes the same refusal as its Cause 1, grounded in behavioral check ids. The replay report lists these wire clusters as neither already filed nor owned — no open issue carries their fixture/step replay keys — so they are filed here with their own bindings; Causes 1 and 2 below should fall out of the same fix.

Cause 1 of 4: CreateHubContentReference refuses a well-formed public-hub content ARN with HTTP 400.
AWS:      Smithy: CreateHubContentReference requires HubName (HubNameOrArn) and SageMakerPublicHubContentArn, whose @pattern is ^arn:[a-z0-9-\\.]{1,63}:sagemaker:\\w+(?:-\\w+)+:aws:hub-content\\/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}\\/Model\\/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,63}$ — the service hosts an `aws`-owned public hub whose Model content is addressable — and it returns HubArn + HubContentArn, modelling ResourceInUse / ResourceLimitExceeded / ResourceNotFound (HTTP 400). Recorded AWS answers 200 with both ARNs for a reference to a public JumpStart model.
Emulator: HTTP 400 with neither HubArn nor HubContentArn in the body.
Why:      every JumpStart-style flow is blocked at its first step — a client cannot create a model reference in its own hub, so nothing downstream (describe, listing, presigned artifact URLs, cross-hub isolation) is reachable.
Fix:      hub state must seed the AWS-managed public hub under the `aws` account namespace the ARN pattern mandates, and CreateHubContentReference's handler must resolve SageMakerPublicHubContentArn against it.
Traces:   sagemaker-hub-content-reference-to-public-model#task#3 (cluster also covers sagemaker-hub-model-reference-listing#task#4).

Cause 2 of 4: ListHubContents returns no ModelReference summary for the reference.
AWS:      Smithy: ListHubContents returns HubContentSummaries; for a ModelReference the recorded summary carries HubContentArn, HubContentName, HubContentStatus=Available, HubContentType=ModelReference, HubContentVersion and SageMakerPublicHubContentArn (the public source it points at).
Emulator: HubContentSummaries[0] is absent — the listing is empty.
Why:      a client inventories its hub by listing it; with no summary it cannot discover its references, and SageMakerPublicHubContentArn — the link back to the public source — is unavailable even once Cause 1 is fixed unless the summary carries it.
Fix:      hub-content state / ListHubContents' serializer must list ModelReference entries with all six members, including SageMakerPublicHubContentArn and Available status. Verify this step separately after fixing Cause 1.
Traces:   sagemaker-hub-content-reference-to-public-model#task#5 (cluster also covers sagemaker-hub-model-reference-listing#task#5).

Cause 3 of 4: the duplicate-reference refusal uses the wrong error code and carries no message.
AWS:      Smithy: CreateHubContentReference models ResourceInUse (HTTP 400) — the modeled error for "this content version already exists". Recorded AWS answers HTTP 400 with `__type` = `ResourceInUse` and `Message` = `Hub content with version <HubContentVersion> already exists.` Fixed text: `Hub content with version ` and ` already exists.`; the variable part is the colliding content version.
Emulator: HTTP 400 with `__type` = `ValidationException` and no `Message` member at all.
Why:      a client that creates references idempotently branches on ResourceInUse to treat the collision as success; seeing ValidationException it treats a benign duplicate as a malformed request and aborts. With no message, an operator also gets no indication which version collided.
Fix:      CreateHubContentReference's handler must raise the modeled ResourceInUse error with AWS's sentence for an existing content version, instead of a generic ValidationException.
Traces:   sagemaker-hub-content-reference-to-public-model#task#6.

Cause 4 of 4: ListTags is refused with HTTP 400 for a hub-content ARN.
AWS:      Smithy: ListTags takes ResourceArn with @pattern ^arn:aws[a-z-]*:sagemaker:[a-z0-9-]*:[0-9]{12}:.+$ — ANY SageMaker resource ARN, hub content included — declares NO modeled errors, and returns Tags. Recorded AWS answers 200 with the tags the import set, e.g. [{'Key': '<key>', 'Value': '<value>'}].
Emulator: HTTP 400 with no Tags member.
Why:      tags on hub content are how a client classifies and bills catalogue entries; a 400 on a listing AWS always answers breaks any tag-driven inventory or cost-allocation sweep, and the operation declares no error for a client to handle.
Fix:      ListTags' handler must resolve hub-content ARNs (every ARN shape matching the member's pattern) against the tag store rather than refusing them.
Traces:   sagemaker-hub-content-notebook-import-describe-delete#task#8.

## Evidence
Cause 1 — sagemaker-hub-content-reference-to-public-model#task#3 (and sagemaker-hub-model-reference-listing#task#4), CreateHubContentReference: status expected 200, got 400; $.HubArn expected the hub ARN and $.HubContentArn expected 'arn:aws:sagemaker:<region>:<account>:hub-content/<hub>/ModelReference/<name>', both got None.

Cause 2 — sagemaker-hub-content-reference-to-public-model#task#5 (and sagemaker-hub-model-reference-listing#task#5), ListHubContents, 200 vs 200:
  $.HubContentSummaries[0] expected {'HubContentArn': '<ref arn>/<version>', 'HubContentName': '<name>', 'HubContentStatus': 'Available', 'HubContentType': 'ModelReference', 'HubContentVersion': <shaped>, 'SageMakerPublicHubContentArn': 'arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<public model id>'}, got None.

Cause 3 — sagemaker-hub-content-reference-to-public-model#task#6, CreateHubContentReference, 400 vs 400:
  $.__type expected 'ResourceInUse', got 'ValidationException'; $.Message expected 'Hub content with version 1.0.0 already exists.', got None.

Cause 4 — sagemaker-hub-content-notebook-import-describe-delete#task#8, ListTags: status expected 200, got 400; $.Tags expected [{'Key': 'sim2real', 'Value': 'hub-content-import'}], got None.

## Steps to Reproduce
Cause 1/2/3: CreateHub(H), wait InService; CreateHubContentReference(HubName=H, SageMakerPublicHubContentArn='arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<public model id>', HubContentName=R) — must be 200 with HubArn + HubContentArn; ListHubContents(HubName=H, HubContentType='ModelReference') must list R as Available with its SageMakerPublicHubContentArn; repeating the create for the same version must be 400 ResourceInUse with 'Hub content with version <version> already exists.'
Cause 4: import hub content with Tags=[{'Key':'sim2real','Value':'hub-content-import'}], then ListTags(ResourceArn=<the hub-content ARN>) — must be 200 with those tags.
