Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-list-tags-arn-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-list-tags-arn-length-bound cloudextensions-tag-resource-arn-length-bound
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|ListTagsForResource|4xx->4xx|$.message
Issue-Key: cloudextensions|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|ListTagsForResource|4xx->4xx|status
Issue-Key: cloudextensions|TagResource|4xx->4xx|$.message
Issue-Key: cloudextensions|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|TagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: dc1cffbe56e1dc39249ef721360be615391b85af

# CloudExtensions tag operations reject a well-formed resource ARN instead of reporting the resource missing

> _Note: this issue was identified against the code base at commit `dc1cffbe56e1dc39249ef721360be615391b85af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
The emulator's tag-path resource-ARN handling rejects ARNs that satisfy the modelled `Arn` constraints, answering an unmodelled 400 `BadRequestException` with the message `Invalid input resource arn` instead of resolving the ARN and reporting the resource missing as a 404. Both Cloud Extensions tag operations exercised by the corpus show the same fault, which points at the shared resourceArn resolution step rather than at either handler's tagging logic.

Cause 1 of 2: ListTagsForResource on a long-but-valid resource ARN (fixture cloudextensions-list-tags-arn-length-bound, step task#4).
AWS: Smithy: ListTagsForResource.resourceArn targets `com.amazonaws.cloudextensions#Arn`, @length min 20 max 1011, @pattern ^arn:[a-z0-9-]+:cloudextensions:[a-z0-9-]*:([0-9]{0,12}|aws):[a-z]+/[a-zA-Z0-9/_:-]+$, and is bound as an @httpLabel on GET /tags/{resourceArn}. The operation's modelled errors are ResourceNotFoundException (404), ValidationException (400), AccessDeniedException (403), InternalServerException (500) and ThrottlingException (429); there is no `BadRequestException` in the model at all, and the modelled validation error is ValidationException, whose `reason` member is required. An ARN that is inside the length bound and matches the pattern is therefore NOT a validation failure: it must be resolved, and when no such resource exists AWS answers HTTP 404 with the ResourceNotFoundException shape, whose `message` is documented as "A short summary that is the same for every ResourceNotFoundException" — the recorded response gives that fixed text as `Resource was not found`, with the varying detail carried in the shape's `resourceType` and `identifier` members rather than in the message. Expected status 404, error type ResourceNotFoundException, message exactly `Resource was not found` (entirely fixed text; the request-derived parts of the answer are `resourceType`/`identifier`, taken from the ARN in the request).
Emulator: answers HTTP 400 with header x-amzn-errortype: BadRequestException and body `{"message": "Invalid input resource arn"}`. Neither the status, the error code nor the message matches, and the error shape is not one the service models.
Why: a client that tags or reads tags by ARN cannot distinguish "this resource does not exist" from "you sent me garbage". SDK error handling keyed on ResourceNotFoundException never fires, so clean-up and "create if absent" flows that catch not-found abort instead; and because BadRequestException is absent from the model, generated clients cannot deserialize it into a typed error at all and surface an opaque unknown-error. The 400 is also non-retryable-and-non-recoverable in the wrong way: the caller is told its input is malformed when its input is well-formed.
Fix: the shared resourceArn validation/resolution used by the tag operations' handlers. It must accept any ARN satisfying the `Arn` length and pattern constraints, look the referenced resource up in state, and return ResourceNotFoundException (404) on a miss. Reject only ARNs that actually violate the modelled constraints, and then as ValidationException (400) with its required `reason`, never as BadRequestException.
Traces: cloudextensions-list-tags-arn-length-bound#task#4.

Cause 2 of 2: TagResource on a long-but-valid resource ARN (fixture cloudextensions-tag-resource-arn-length-bound, step task#5).
AWS: Smithy: TagResource.resourceArn targets the same `Arn` shape with the same @length 20..1011 and the same @pattern, bound as an @httpLabel on POST /tags/{resourceArn}; modelled errors are ResourceNotFoundException (404), ValidationException (400), AccessDeniedException (403), InternalServerException (500), ThrottlingException (429). Tagging an ARN that is well-formed but names no existing resource is a not-found condition, so AWS answers HTTP 404 ResourceNotFoundException with the same fixed summary message `Resource was not found`.
Emulator: answers HTTP 400 with x-amzn-errortype: BadRequestException and message `Invalid input resource arn`.
Why: identical client impact on the write path — a tagging call against a missing or already-deleted resource reports a malformed request, so callers that retry-on-not-found or treat not-found as success during teardown instead fail hard, and the untyped BadRequestException cannot be caught by name.
Fix: same component — the shared tag-path resourceArn resolution, ahead of TagResource's handler applying the tag map.
Traces: cloudextensions-tag-resource-arn-length-bound#task#5.

No open issue covers this: the existing CloudExtensions issues concern profile state round-tripping, profile-entry version projection, extension documentation links and the runtime extension interface, none of which touch the tag operations or their ARN resolution.

## Evidence
Replay of the simparity-wire-aws-v1 corpus (21 fixtures, 211 steps, 6 divergences) reported two mismatch clusters with no stub_path and no owning issue:

1) fixture cloudextensions-list-tags-arn-length-bound, step task#4, operation ListTagsForResource, verdict mismatch:
   status: expected 404, got 400
   $.message: value_mismatch (expected 'Resource was not found', got 'Invalid input resource arn')
   $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')

2) fixture cloudextensions-tag-resource-arn-length-bound, step task#5, operation TagResource, verdict mismatch:
   status: expected 404, got 400
   $.message: value_mismatch (expected 'Resource was not found', got 'Invalid input resource arn')
   $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')

Expected (AWS, per the recordings and the Smithy model): 404 / ResourceNotFoundException / message 'Resource was not found'.
Actual (emulator): 400 / BadRequestException / message 'Invalid input resource arn'. BadRequestException is not a member of either operation's modelled error set, and the modelled 400 error (ValidationException) requires a `reason` member the emulator does not emit.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture cloudextensions-list-tags-arn-length-bound and stop at step task#4: GET /tags/{resourceArn} with a resourceArn that is within the Arn @length bound (20..1011) and matches the Arn @pattern but names no existing Cloud Extensions resource. Observe 400 BadRequestException 'Invalid input resource arn' where the recording has 404 with message 'Resource was not found'.
3. Replay fixture cloudextensions-tag-resource-arn-length-bound and stop at step task#5: POST /tags/{resourceArn} with an equivalently well-formed, non-existent resourceArn and a tag map. Observe the same 400 BadRequestException 'Invalid input resource arn' where the recording has 404 'Resource was not found'.
4. Re-replay both fixtures after the fix; both steps must return 404 with x-amzn-errortype ResourceNotFoundException and message 'Resource was not found'.
