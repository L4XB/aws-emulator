Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.stage-client-certificate-takes-acm-arn-outside-client-certificate-apis apigateway.update-stage-client-certificate-id-takes-an-imported-acm-certificate-arn apigateway.stage-client-certificate-acm-key-usage-without-signature-rejected apigateway.stage-client-certificate-acm-without-client-auth-eku-rejected apigateway.stage-client-certificate-unknown-acm-arn-rejected apigateway.update-stage-acm-client-certificate-without-client-auth-eku-rejected apigateway.put-integration-cache-key-parameter-undeclared-on-method-rejected apigateway.put-integration-rejects-cache-key-parameter-the-method-does-not-declare apigateway.put-integration-undeclared-cache-key-parameter-rejected apigateway.get-tags-on-deleted-stage-rejected-after-listing-only-direct-tags apigateway.tag-resource-on-the-arn-of-an-uncreated-stage-rejected apigateway.reparent-under-own-descendant-rejected apigateway.update-documentation-part-with-non-json-properties-rejected apigateway.endpoint-type-edge-to-regional-update-and-private-to-edge-rejected apigateway.import-minimum-compression-size-past-ten-mib-rejected apigateway.imported-minimum-compression-size-compresses-only-bodies-at-or-above-it apigateway.create-rest-api-clone-from-copies-resources-not-stages apigateway.update-documentation-part-replace-drops-properties-absent-from-the-new-map apigateway.create-resource-under-a-parent-of-another-rest-api-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: api-gateway|UpdateStage|BadRequestException
Issue-Key: apigateway.stage-client-certificate-acm-key-usage-without-signature-rejected|run#15|AssertionError|assert refused == ("BadRequestException",
Issue-Key: apigateway.stage-client-certificate-acm-without-client-auth-eku-rejected|run#16|AssertionError|assert got == want, f"serverAuth-only EKU gave {got!r}"
Issue-Key: apigateway.stage-client-certificate-unknown-acm-arn-rejected|run#17|AssertionError|assert got == ("BadRequestException",
Issue-Key: apigateway.update-stage-acm-client-certificate-without-client-auth-eku-rejected|run#16|AssertionError|assert got == want, f"UpdateStage with a serverAuth-only ACM certificate answered {got!r}"
Issue-Key: apigateway.put-integration-cache-key-parameter-undeclared-on-method-rejected|run#8|AssertionError|assert got == want, f"PutIntegration with an undeclared cache key answered {got!r}, expected {want!r}"
Issue-Key: apigateway.put-integration-rejects-cache-key-parameter-the-method-does-not-declare|run#10|AssertionError|assert got == want, f"an undeclared cache key: expected {want!r}, got {got!r}"
Issue-Key: apigateway.put-integration-undeclared-cache-key-parameter-rejected|run#15|AssertionError|assert got == expected, f"an undeclared cache key answered {got!r}, expected {expected!r}"
Issue-Key: apigateway.get-tags-on-deleted-stage-rejected-after-listing-only-direct-tags|run#21|AssertionError|assert got == want, f"GetTags on the deleted stage's ARN answered {got!r}, expected {want!r}"
Issue-Key: apigateway.tag-resource-on-the-arn-of-an-uncreated-stage-rejected|run#17|AssertionError|assert got == want, (
Issue-Key: apigateway.reparent-under-own-descendant-rejected|run#13|AssertionError|assert got == ("BadRequestException", "Resources cannot be cyclical."), f"moving /dept under its grandchild: {got!r}"
Issue-Key: apigateway.update-documentation-part-with-non-json-properties-rejected|run#9|AssertionError|assert got == ("BadRequestException", "Documentation part properties must be a valid JSON."), (
Issue-Key: api-gateway|UpdateRestApi|BadRequestException
Issue-Key: apigateway.import-minimum-compression-size-past-ten-mib-rejected|run#7|AssertionError|assert got == _MAX, f"the 10 MiB import reads back minimumCompressionSize {got!r}"
Issue-Key: apigateway.imported-minimum-compression-size-compresses-only-bodies-at-or-above-it|run#11|AssertionError|assert got == _THRESHOLD, f"GetRestApi minimumCompressionSize {got!r} after the import"
Issue-Key: apigateway.create-rest-api-clone-from-copies-resources-not-stages|run#15|AssertionError|assert (got["name"], got.get("description")) == (clone_name, "clone source"), (
Issue-Key: apigateway.update-documentation-part-replace-drops-properties-absent-from-the-new-map|run#27|AssertionError|assert operation.get("summary") == _SECOND["summary"], (
Issue-Key: apigateway.create-resource-under-a-parent-of-another-rest-api-rejected|run#25|Timeout|time.sleep(2)
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway control plane: 10 causes — clientCertificateId refuses every ACM ARN, four refusal messages diverge from AWS, UpdateRestApi rejects a valid endpoint-type patch, import drops minimumCompressionSize, cloneFrom loses the description, documentation-part replace loses properties, and CreateResource under a foreign parent never answers

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
TEN net-new causes on the apigateway control plane. All ten must be closed before this issue is submitted; each cause names its own failing checks.

Cause 1 of 10: a stage's clientCertificateId does not accept an ACM certificate ARN — every ACM ARN is refused 'Invalid client certificate id specified'.
AWS: Smithy UpdateStage — PATCH /restapis/{restApiId}/stages/{stageName}, output Stage.clientCertificateId: String; errors BadRequestException 400, NotFoundException 404. A stage's clientCertificateId holds either an API Gateway-generated certificate id OR an imported ACM certificate ARN; GetStage reports whichever was set, and the ACM one is NOT listed by GetClientCertificates (GetClientCertificate on it answers 404 NotFoundException 'Invalid client certificate id specified'). Refusals are specific: an ARN naming no certificate -> BadRequestException "Certificate does not exist or is not owned by the caller's account."; a certificate whose Extended Key Usage lacks clientAuth -> BadRequestException 'ACM certificate Extended Key Usage must include clientAuth when present, but found [{Name: <EKU name>,OID: <oid>}].'; a certificate whose Key Usage has neither digitalSignature nor keyAgreement -> BadRequestException 'ACM certificate Key Usage must include digitalSignature or keyAgreement when present, but found [{Name: <KU name>}].' (the bracketed EKU/KU descriptors come from the certificate; the sentences are fixed text).
Emulator: answers BadRequestException 'Invalid client certificate id specified' for EVERY ACM ARN — the valid imported clientAuth certificate, the unknown ARN, the serverAuth-only one and the KEY_ENCIPHERMENT one alike. The feature is entirely absent and all four distinct verdicts collapse into one wrong message.
Why: mutual-TLS to a backend through a stage client certificate is configured exactly this way; the emulator makes the supported configuration impossible and gives no usable diagnosis for the three genuinely invalid certificates.
Fix: UpdateStage's clientCertificateId validation/state — accept an ACM certificate ARN (resolving it in ACM, checking EKU and Key Usage with the three messages above), store it so GetStage reports it, and keep it out of the GetClientCertificates collection.
Traces: apigateway.stage-client-certificate-takes-acm-arn-outside-client-certificate-apis, apigateway.update-stage-client-certificate-id-takes-an-imported-acm-certificate-arn, apigateway.stage-client-certificate-acm-key-usage-without-signature-rejected, apigateway.stage-client-certificate-acm-without-client-auth-eku-rejected, apigateway.stage-client-certificate-unknown-acm-arn-rejected, apigateway.update-stage-acm-client-certificate-without-client-auth-eku-rejected.

Cause 2 of 10: PutIntegration's undeclared-cache-key refusal message carries emulator-composed detail AWS does not send.
AWS: PutIntegration refuses a cacheKeyParameters entry the method does not declare with 400 BadRequestException whose message is exactly 'Invalid cache key parameter specified' (fixed text, no interpolation).
Emulator: appends detail — 'Invalid cache key parameter specified: method.request.querystring.<name>; a cache key parameter must also be a request parameter of the <METHOD> method'.
Why: the status and code are right but the message is a requirement too; clients and tests that match AWS's sentence fail, and the extra clause invents a contract AWS does not have.
Fix: the PutIntegration cacheKeyParameters validation's message — emit AWS's fixed sentence.
Traces: apigateway.put-integration-cache-key-parameter-undeclared-on-method-rejected, apigateway.put-integration-rejects-cache-key-parameter-the-method-does-not-declare, apigateway.put-integration-undeclared-cache-key-parameter-rejected.

Cause 3 of 10: the tagging APIs' not-found message for a stage ARN is the generic stage message instead of AWS's tag-specific one.
AWS: GetTags/TagResource on the ARN of a stage the REST API does not have answer 404 NotFoundException with message 'Stage <stageName> tagged on RestApi <restApiId> was not found' / 'Stage <stageName> on RestApi <restApiId> was not found' — the sentence is fixed text with the stage name and REST API id taken from the ARN in the request.
Emulator: answers NotFoundException 'Invalid stage identifier specified' for both.
Why: the tag-specific sentence is what tells an operator the ARN they tagged is malformed/stale and which API it named; the generic message loses both and breaks tooling matching on it.
Fix: the tag-resource/get-tags ARN resolution path — emit the stage-tagging not-found sentence, interpolating the stage name and REST API id from the submitted ARN.
Traces: apigateway.get-tags-on-deleted-stage-rejected-after-listing-only-direct-tags, apigateway.tag-resource-on-the-arn-of-an-uncreated-stage-rejected.

Cause 4 of 10: UpdateResource's cyclical-parent refusal is worded by the emulator.
AWS: UpdateResource refusing a /parentId that names the resource itself or one of its descendants answers 400 BadRequestException with the fixed message 'Resources cannot be cyclical.' and leaves the tree unchanged.
Emulator: answers BadRequestException '/parentId must not name the resource itself or one of its descendants: <resourceId>' — a different sentence that also leaks the id.
Fix: UpdateResource's parentId validation message — 'Resources cannot be cyclical.'
Traces: apigateway.reparent-under-own-descendant-rejected.

Cause 5 of 10: UpdateDocumentationPart's non-JSON /properties refusal is worded by the emulator.
AWS: a /properties replace whose value is not JSON is refused 400 BadRequestException 'Documentation part properties must be a valid JSON.' (fixed text) and the part keeps its previous properties.
Emulator: answers BadRequestException 'properties must be a content map encoded as a JSON string'.
Fix: UpdateDocumentationPart's properties validation message.
Traces: apigateway.update-documentation-part-with-non-json-properties-rejected.

Cause 6 of 10: UpdateRestApi refuses the documented endpoint-type patch with a message about the op it was actually given.
AWS: UpdateRestApi accepts patchOperations [{op: 'replace', path: '/endpointConfiguration/types/<current>', value: '<new>'}] to move an API from EDGE to REGIONAL (GetRestApi then reports the new type), and refuses an unsupported transition (e.g. PRIVATE to EDGE) with its own BadRequestException.
Emulator: answers 400 BadRequestException 'Invalid patch operation specified. Must be one of: [add, replace, remove]' for that very patch — whose op IS 'replace' — so no endpoint-type change is possible and the message contradicts the request.
Fix: UpdateRestApi's patch parser/dispatcher for /endpointConfiguration/types/<type> paths — apply the replace instead of failing the op-name check, and reserve that message for genuinely unsupported ops.
Traces: apigateway.endpoint-type-edge-to-regional-update-and-private-to-edge-rejected.

Cause 7 of 10: ImportRestApi/PutRestApi ignores the x-amazon-apigateway-minimum-compression-size extension.
AWS: an imported OpenAPI document carrying x-amazon-apigateway-minimum-compression-size stores that value — GetRestApi reports minimumCompressionSize after the import, the stage then compresses only bodies at or above it, and a value past the 10 MiB maximum is refused at import time.
Emulator: GetRestApi reports minimumCompressionSize None after the import (both for a legal value and for the 10 MiB case), so neither the compression behaviour nor the refusal exists.
Fix: the ImportRestApi/PutRestApi extension ingest — read x-amazon-apigateway-minimum-compression-size into the API's minimumCompressionSize, enforce the 0..10485760 bound at import, and honour it in the stage's response compression.
Traces: apigateway.import-minimum-compression-size-past-ten-mib-rejected, apigateway.imported-minimum-compression-size-compresses-only-bodies-at-or-above-it.

Cause 8 of 10: CreateRestApi with cloneFrom does not copy the source API's description.
AWS: CreateRestApi(cloneFrom=<id>, name=<new name>) creates an API carrying its OWN name and the SOURCE's description, with the source's resources copied and its stages NOT copied.
Emulator: the clone's description is None (name correct), so the clone loses configuration the source had.
Fix: the CreateRestApi cloneFrom path — copy the source's description (and the other cloned attributes) onto the new API.
Traces: apigateway.create-rest-api-clone-from-copies-resources-not-stages.

Cause 9 of 10: a documentation-part /properties replace does not survive into the exported documentation.
AWS: after UpdateDocumentationPart replaces /properties with a new map, GetExport of the documented API shows the replaced values (and drops properties absent from the new map).
Emulator: the export's GET /pets summary is None — the replaced properties are not reflected in the export.
Fix: the documentation export path (GetExport with extensions=documentation) — render each part's current properties, and the documentation-part update path so a replace stores the new map wholesale.
Traces: apigateway.update-documentation-part-replace-drops-properties-absent-from-the-new-map.

Cause 10 of 10: CreateResource naming a parentId that belongs to ANOTHER REST API never answers.
AWS: CreateResource with a parentId from a different REST API is refused promptly with a 4xx (NotFoundException for the parent id) and nothing is created.
Emulator: the check is killed at the 60 s budget with no answer — the call neither succeeds nor is refused, so the cross-API parent rule is unobservable and a caller hangs.
Fix: the CreateResource handler's parent resolution — look the parentId up within the request's restApiId only and refuse immediately when it is not there, instead of blocking.
Traces: apigateway.create-resource-under-a-parent-of-another-rest-api-rejected.

Related but NOT covering: 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md (six other missing validations) and 20261208T122011Z-apigateway-getintegration-404-says-invalid-integration-identifier-specified.md (a different 404 message). None of the checks above is reported as owned.

## Evidence
Behavioral suite, all checks under '### apigateway', none 'ALREADY FILED' or 'OWNED by'.

Cause 1: [error] stage-client-certificate-takes-acm-arn-outside-client-certificate-apis — BadRequestException on UpdateStage: 'Invalid client certificate id specified' (expected the ARN to be accepted and reported by GetStage); [error] update-stage-client-certificate-id-takes-an-imported-acm-certificate-arn — same; [mismatch] stage-client-certificate-unknown-acm-arn-rejected — got ('BadRequestException', 'Invalid client certificate id specified'), expected ('BadRequestException', "Certificate does not exist or is not owned by the caller's account."); [mismatch] stage-client-certificate-acm-without-client-auth-eku-rejected and [mismatch] update-stage-acm-client-certificate-without-client-auth-eku-rejected — expected ('BadRequestException', 'ACM certificate Extended Key Usage must include clientAuth when present, but found [{Name: TLS_WEB_SERVER_AUTHENTICATION,OID: 1.3.6.1.5.5.7.3.1}].'); [mismatch] stage-client-certificate-acm-key-usage-without-signature-rejected — expected ('BadRequestException', 'ACM certificate Key Usage must include digitalSignature or keyAgreement when present, but found [{Name: KEY_ENCIPHERMENT}].').

Cause 2: three checks — got ('BadRequestException', 'Invalid cache key parameter specified: method.request.querystring.shade; a cache key parameter must also be a request parameter of the GET method') / '...querystring.city; ...', expected ('BadRequestException', 'Invalid cache key parameter specified').

Cause 3: get-tags-on-deleted-stage-rejected-after-listing-only-direct-tags — got ('NotFoundException', 'Invalid stage identifier specified'), expected ('NotFoundException', 'Stage tagged on RestApi <api-id> was not found'); tag-resource-on-the-arn-of-an-uncreated-stage-rejected — got the same, expected ('NotFoundException', 'Stage later on RestApi <api-id> was not found'). The stage name and api id are request values.

Cause 4: reparent-under-own-descendant-rejected — got ('BadRequestException', '/parentId must not name the resource itself or one of its descendants: <id>'), expected ('BadRequestException', 'Resources cannot be cyclical.').

Cause 5: update-documentation-part-with-non-json-properties-rejected — got ('BadRequestException', 'properties must be a content map encoded as a JSON string'), expected ('BadRequestException', 'Documentation part properties must be a valid JSON.').

Cause 6: [error] endpoint-type-edge-to-regional-update-and-private-to-edge-rejected — BadRequestException on UpdateRestApi: 'Invalid patch operation specified. Must be one of: [add, replace, remove]' for patchOperations [{'op': 'replace', 'path': '/endpointConfiguration/types/EDGE', 'value': 'REGIONAL'}].

Cause 7: import-minimum-compression-size-past-ten-mib-rejected — 'the 10 MiB import reads back minimumCompressionSize None'; imported-minimum-compression-size-compresses-only-bodies-at-or-above-it — 'GetRestApi minimumCompressionSize None after the import'.

Cause 8: create-rest-api-clone-from-copies-resources-not-stages — "the clone's name/description ('<new name>', None); expected its own name and the source's description".

Cause 9: update-documentation-part-replace-drops-properties-absent-from-the-new-map — "the export's GET /pets summary was None, expected the replaced one".

Cause 10: create-resource-under-a-parent-of-another-rest-api-rejected — 'Check timed out after 60.0s'.

Ids, ARNs, names and the OID/EKU descriptors tied to the generated certificates are per-run values; the statuses, codes and the fixed sentences are the requirements.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: import a clientAuth certificate into ACM and UpdateStage /clientCertificateId with its ARN — expect the ARN accepted and returned by GetStage (and absent from GetClientCertificates); then repeat with (a) an ARN naming no certificate, (b) a serverAuth-only certificate, (c) a KEY_ENCIPHERMENT-only certificate, expecting the three distinct messages above. All six calls currently answer 'Invalid client certificate id specified'.
3. Cause 2: PutIntegration with cacheKeyParameters naming a method.request.querystring parameter the method does not declare. Expect message exactly 'Invalid cache key parameter specified'.
4. Cause 3: GetTags / TagResource on arn:aws:apigateway:<region>::/restapis/<id>/stages/<stage> for a stage the API does not have. Expect the 'Stage ... on RestApi ... was not found' sentence.
5. Cause 4: UpdateResource replacing /parentId with a descendant's id. Expect 'Resources cannot be cyclical.'
6. Cause 5: UpdateDocumentationPart replacing /properties with a non-JSON string. Expect 'Documentation part properties must be a valid JSON.'
7. Cause 6: UpdateRestApi with [{'op':'replace','path':'/endpointConfiguration/types/EDGE','value':'REGIONAL'}]. Expect the type to change; actual BadRequestException about the patch op.
8. Cause 7: ImportRestApi with x-amazon-apigateway-minimum-compression-size set, then GetRestApi. Expect the value stored (and >10 MiB refused).
9. Cause 8: CreateRestApi(cloneFrom=<id>, name=<new>) and read the clone. Expect the source's description.
10. Cause 9: UpdateDocumentationPart /properties replace, then GetExport with documentation extensions. Expect the replaced summary.
11. Cause 10: CreateResource(restApiId=A, parentId=<a resource of API B>). Expect a prompt 4xx; actual the call never answers.
