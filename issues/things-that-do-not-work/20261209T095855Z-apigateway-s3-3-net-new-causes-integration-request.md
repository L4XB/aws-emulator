Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__s3.rest-api-s3-copy-from-missing-source-rejected-through-default-500 apigateway__s3.rest-api-s3-put-copy-source-header-copies-object-server-side apigateway__s3.rest-api-s3-put-mapped-headers-become-object-metadata apigateway__s3.s3-put-header-mappings-become-object-metadata-and-content-type apigateway__s3.s3-put-mapped-if-none-match-overwrite-rejected-and-object-kept apigateway__s3.rest-api-s3-put-integration-without-credentials-rejected-until-a-role-is-set apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500
Issue-Key: apigateway__s3.rest-api-s3-copy-from-missing-source-rejected-through-default-500|run#13|AssertionError|assert held == CONTENT, f"the control copy holds {len(held)} bytes unlike the source"
Issue-Key: apigateway__s3.rest-api-s3-put-copy-source-header-copies-object-server-side|run#11|AssertionError|raise AssertionError(f"the copy PUT returned no S3 XML result: {body[:300]!r}") from exc
Issue-Key: apigateway__s3.rest-api-s3-put-mapped-headers-become-object-metadata|run#11|AssertionError|assert head["Metadata"] == {"caller": caller, "via": "rest-api"}, (
Issue-Key: apigateway__s3.s3-put-header-mappings-become-object-metadata-and-content-type|run#21|AssertionError|assert head["Metadata"] == {"note": note, "source": STATIC_SOURCE}, (
Issue-Key: apigateway__s3.s3-put-mapped-if-none-match-overwrite-rejected-and-object-kept|run#24|AssertionError|assert status == 500, (
Issue-Key: apigateway__s3.rest-api-s3-put-integration-without-credentials-rejected-until-a-role-is-set|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500|run#16|AssertionError|assert refused == want_refused, f"PutIntegration refused {refused!r}, expected {want_refused!r}"
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# apigateway__s3: 3 net-new causes — integration.request.header.* mappings never reach an AWS/S3 integration backend, and PutIntegration validates neither a missing credentials role nor an unroutable HTTP endpoint

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegration

## Description
Three net-new root causes in API Gateway REST integrations, bundled because they share the service heading apigateway__s3. A fixer must close all three before submitting.

Cause 1 of 3: request-parameter mappings of the form 'integration.request.header.<name>' are not applied — the header never reaches the AWS (S3) integration backend. Failing checks: apigateway__s3.rest-api-s3-put-mapped-headers-become-object-metadata, apigateway__s3.s3-put-header-mappings-become-object-metadata-and-content-type, apigateway__s3.rest-api-s3-put-copy-source-header-copies-object-server-side, apigateway__s3.rest-api-s3-copy-from-missing-source-rejected-through-default-500, apigateway__s3.s3-put-mapped-if-none-match-overwrite-rejected-and-object-kept.
AWS:      recorded behavior only for the mapping semantics (PutIntegration's requestParameters is modelled only as MapOfStringToString; no Smithy constraint describes what a mapping does). On AWS, a PutIntegration with type=AWS, integrationHttpMethod=PUT, uri=arn:aws:apigateway:<region>:s3:path/<bucket>/<key> and requestParameters mapping method.request.* onto 'integration.request.header.<name>' causes the gateway to send <name> to S3 on the backend request. The recordings exercise four such headers and all four take effect: x-amz-meta-<k> values become the object's user metadata (HeadObject Metadata), Content-Type becomes the stored content type, x-amz-copy-source turns the backend PutObject into a server-side copy (S3 answers 200 with a CopyObjectResult XML body and the target holds the source bytes), and If-None-Match: * makes S3 refuse an overwrite with HTTP 412 so the method's default integration response (status 500) is selected and the existing object is kept.
Emulator: none of the mapped headers arrive. The S3 integration performs a plain PutObject of the request body: mapped x-amz-meta-* / Content-Type leave HeadObject Metadata == {}; a mapped x-amz-copy-source produces a 200 with an EMPTY body (no CopyObjectResult XML) and a 0-byte target object instead of a copy; a mapped If-None-Match: * never produces S3's 412, so the request answers 200 with an empty body and the 500 integration response is never selected.
Why:      every AWS-service integration built with header mappings is silently wrong rather than failing loudly: object metadata and content types are lost, 'copy through the gateway' endpoints truncate objects to zero bytes, and conditional-write protections that clients rely on to avoid clobbering data do not apply, while the caller still sees HTTP 200.
Fix:      the API Gateway integration-execution path for type=AWS (and HTTP) integrations — the component that resolves requestParameters of the form integration.request.header.<name> from method.request.header/querystring/path and attaches them to the backend request — plus the response path that must relay the backend's status and body so selectionPattern/default integration responses are selected from S3's real status.

Cause 2 of 3: PutIntegration accepts an AWS-type integration with no credentials role. Failing check: apigateway__s3.rest-api-s3-put-integration-without-credentials-rejected-until-a-role-is-set.
AWS:      Smithy (com.amazonaws.apigateway) PutIntegration -> errors include BadRequestException (httpError 400); a successful PutIntegration is HTTP 201. On AWS, a PutIntegration with type='AWS' and no 'credentials' member is refused with BadRequestException and the message 'Role ARN must be specified for AWS integrations' (fixed text, no variable part), nothing is stored, and a following GetIntegration for that resource/method is refused NotFoundException 'Invalid Integration identifier specified'.
Emulator: the call succeeds with HTTP 201 and stores the integration (the replay shows the returned body: type 'AWS', httpMethod 'PUT', uri 'arn:aws:apigateway:<region>:s3:path/<bucket>/bare/{key}', no credentials), so GetIntegration then also succeeds.
Why:      a misconfigured API is accepted at configuration time and only fails at request time, where the caller sees an opaque failure instead of the 400 that names the missing role; infrastructure tooling that treats PutIntegration success as validation of the integration ships a broken stage.
Fix:      PutIntegration's input validation in the apigateway integration handler — reject type=AWS (and AWS_PROXY) without credentials with BadRequestException 'Role ARN must be specified for AWS integrations' and store nothing.

Cause 3 of 3: PutIntegration accepts an HTTP integration whose uri names a host that cannot be resolved. Failing check: apigateway__s3.http-proxy-to-an-unroutable-address-or-a-mismatched-certificate-answers-500.
AWS:      Smithy PutIntegration -> BadRequestException (httpError 400). On AWS, a PutIntegration whose uri is an http(s) endpoint whose host does not resolve is refused at configuration time with BadRequestException and the message 'Invalid HTTP endpoint specified for URI' (fixed text, no variable part); integrations naming a resolvable host but a certificate that will not validate are ACCEPTED at configuration time and fail at request time instead.
Emulator: PutIntegration accepts every URI the check offers, including the unresolvable one — the check's collected refusals are {} where it expects {'unresolvable': ('BadRequestException', 'Invalid HTTP endpoint specified for URI')}.
Why:      the one URI class AWS rejects early is accepted, so a typo'd or dead backend host is not reported to the operator until requests start failing at the stage.
Fix:      PutIntegration's uri validation in the apigateway integration handler — resolve the host of an http/https integration uri and refuse an unresolvable one with BadRequestException 'Invalid HTTP endpoint specified for URI', while leaving certificate problems to request time.

Traces:   all seven check ids listed above, grouped per cause.

## Evidence
All seven checks, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false — API Gateway and S3 both answered).

Cause 1 — mapped integration request headers dropped:
  rest-api-s3-put-mapped-headers-become-object-metadata:
    AssertionError: expected metadata from the method header and the static mapping, got {}
  s3-put-header-mappings-become-object-metadata-and-content-type:
    AssertionError: expected user metadata note='note-<id>' and source='gateway-mapped', got {}
  rest-api-s3-put-copy-source-header-copies-object-server-side:
    AssertionError: the copy PUT returned no S3 XML result: b''
  rest-api-s3-copy-from-missing-source-rejected-through-default-500 (positive control, before the refusal it is about):
    AssertionError: the control copy holds 0 bytes unlike the source
    (integration: requestParameters={'integration.request.path.key': 'method.request.querystring.key',
     'integration.request.header.x-amz-copy-source': 'method.request.header.X-Source'})
  s3-put-mapped-if-none-match-overwrite-rejected-and-object-kept:
    AssertionError: an S3 412 must select the default 500 response, got 200: b''
  Expected: HeadObject Metadata equals the mapped x-amz-meta-* values and ContentType the mapped Content-Type; the copy PUT answers 200 with a CopyObjectResult XML body and the target holds the source bytes byte-for-byte; a copy from an absent source answers 500 carrying S3's XML Code 'NoSuchKey', Message 'The specified key does not exist.' and the requested Key, creating no target; a mapped If-None-Match '*' over an existing key answers 500 (S3's 412 selecting the default response) and leaves the stored object unchanged.

Cause 2 — PutIntegration without credentials:
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'type': 'AWS', 'httpMethod': 'PUT', 'uri': 'arn:aws:apigateway:us-west-2:s3:path/<bucket>/bare/{key}', 'connectionType': 'INTERNET', 'requestParameters': {'integration.request.path.key': 'method.request.path.key'}, ...}
  Expected: ClientError BadRequestException, HTTP 400, message 'Role ARN must be specified for AWS integrations'; and a following GetIntegration refused NotFoundException 'Invalid Integration identifier specified'. (The twin PutIntegration that does pass credentials must still succeed with 201.)

Cause 3 — unroutable HTTP integration uri:
  AssertionError: PutIntegration refused {}, expected {'unresolvable': ('BadRequestException', 'Invalid HTTP endpoint specified for URI')}
  Expected: the integration naming an unresolvable host is refused BadRequestException 'Invalid HTTP endpoint specified for URI' at PutIntegration; the one with a mismatched certificate is accepted and answers 500 at request time.

Bucket names, api ids, object keys, generated note values, regions and request ids in these messages are per-run values.

## Steps to Reproduce
Cause 1:
1. Create a REST API with a PUT method on a resource, and PutIntegration type='AWS', integrationHttpMethod='PUT', uri='arn:aws:apigateway:<region>:s3:path/<bucket>/{key}', credentials=<a role that can write the bucket>, and requestParameters mapping method.request.header.<X> onto 'integration.request.header.x-amz-meta-<k>' / 'integration.request.header.Content-Type' / 'integration.request.header.x-amz-copy-source' / 'integration.request.header.If-None-Match'.
2. Deploy a stage and send a SigV4-signed PUT carrying the method headers.
3. Observe: HeadObject on the written key returns Metadata == {} and the default content type; with x-amz-copy-source mapped the answer is 200 with an empty body and a 0-byte object; with If-None-Match '*' over an existing key the answer is 200 instead of the 500 selected from S3's 412.
4. Expected: the mapped headers reach S3 — metadata and content type are stored, the copy is performed server-side and answers S3's CopyObjectResult XML, and S3's 412/404 statuses select the method's 500 integration response with S3's XML error body.
Cause 2:
5. PutIntegration with type='AWS', integrationHttpMethod='PUT', an s3 path uri and NO credentials. Observe HTTP 201 and a stored integration; expected BadRequestException 400 'Role ARN must be specified for AWS integrations' with nothing stored (GetIntegration then NotFoundException 'Invalid Integration identifier specified').
Cause 3:
6. PutIntegration with type='HTTP' (or HTTP_PROXY) and uri='https://<a host that does not resolve>/path'. Observe it is accepted; expected BadRequestException 400 'Invalid HTTP endpoint specified for URI'.
7. Re-replay the seven listed checks to confirm the fix.
