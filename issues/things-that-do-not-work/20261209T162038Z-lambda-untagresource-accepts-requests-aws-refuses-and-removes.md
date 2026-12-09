Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-untag-resource-qualified-reserved-and-unreachable-arns
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-untag-resource-qualified-reserved-and-unreachable-arns
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|UntagResource|4xx->2xx|$
Issue-Key: lambda|UntagResource|4xx->2xx|$headers.content-length
Issue-Key: lambda|UntagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|UntagResource|4xx->2xx|status
Issue-Key: lambda|ListTags|2xx->2xx|$.Tags.team
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda UntagResource accepts requests AWS refuses and removes tags anyway (3 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
Three net-new root causes around UntagResource validation. The emulator answers the success status (204) for two requests AWS refuses, and the tag state afterwards is wrong.

Cause 1 of 3: a reserved/invalid TagKeys entry is accepted.
AWS: tag keys that start with 'aws:', are empty, or are duplicated are refused with InvalidParameterValueException, HTTP 400, body {"Type":"User","message":"One or more of your tags had a problem, please ensure none of your tag names start with \"aws:\", none are empty, and there are no duplicate tags"} plus content-length and x-amzn-errortype headers. The message is entirely fixed text (Smithy: UntagResource input TagKeys required, errors InvalidParameterValueException httpError 400; success code 204).
Emulator: answers HTTP 204 with an empty body and performs the removal.
Why: a client can delete tags through a request AWS rejects, and code that handles the reserved-prefix refusal is never exercised; the resource's tag set then differs from AWS's.
Fix: the TagKeys validation in the UntagResource handler (reject before mutating state).
Traces: lambda-untag-resource-qualified-reserved-and-unreachable-arns#task#7

Cause 2 of 3: a Resource ARN from another Region is accepted.
AWS: an ARN whose region is not the endpoint's region is refused with ResourceNotFoundException, HTTP 404, body {"Type":"User","Message":"Functions from '<arn region>' are not reachable in this region ('<endpoint region>')"} - fixed text around two variable parts, the ARN's region and the serving region (Smithy: UntagResource input Resource target TaggableResource whose pattern embeds the region; errors ResourceNotFoundException httpError 404).
Emulator: answers HTTP 204 with an empty body.
Why: a cross-region mistake is silently swallowed; the caller believes a tag was removed from a resource that is not even addressable here.
Fix: the region check in the UntagResource ARN resolution.
Traces: lambda-untag-resource-qualified-reserved-and-unreachable-arns#task#8

Cause 3 of 3: ListTags afterwards is missing a tag the refused calls should have left in place.
AWS: because the two calls above are refused, the function still carries its tag ('team' in the recording), so ListTags reports it.
Emulator: ListTags answers 200 with that key absent - the removal Causes 1/2 wrongly performed is observable.
Why: the tag set a client reads back differs from AWS, so anything driven by tags (cost allocation, tag-based IAM conditions, tag-based discovery) behaves differently. Follow-on of Causes 1-2, but a separately asserted step.
Fix: same handler as Causes 1-2 (no mutation on a refused request).
Traces: lambda-untag-resource-qualified-reserved-and-unreachable-arns#task#10

## Evidence
Cause 1: expected status 400 with body {'Type': 'User', 'message': 'One or more of your tags had a problem, please ensure none of your tag names start with "aws:", none are empty, and there are no duplicate tags'}; got status 204 with an empty body and no content-length/x-amzn-errortype.
Cause 2: expected status 404 with body {'Type': 'User', 'Message': "Functions from 'us-east-1' are not reachable in this region ('us-west-2')"}; got status 204 with an empty body.
Cause 3: ListTags $.Tags.team expected 'blue', got absent.

## Steps to Reproduce
1. TagResource a function with {'team': 'blue'}.
2. UntagResource that function with TagKeys containing a key starting with 'aws:' (or an empty key) -> must be 400 InvalidParameterValueException with the fixed reserved-tag message.
3. UntagResource with a Resource ARN in another region (e.g. us-east-1 while calling us-west-2) -> must be 404 "Functions from 'us-east-1' are not reachable in this region ('us-west-2')".
4. ListTags on the function -> 'team' must still be 'blue'.
