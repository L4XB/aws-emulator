Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-archive-application-non-numeric-account-id-denied
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-archive-application-non-numeric-account-id-denied mgn-network-migration-definition-outbound-cidr-length-bound mgn-replication-configuration-template-delete-id-pattern
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$.message
Issue-Key: mgn|ArchiveApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ArchiveApplication|4xx->4xx|status
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.arn
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.createdAt
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.definitionType
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.name
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.networkMigrationDefinitionID
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.sourceConfigurations
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.tags
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.targetNetwork
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.targetS3Configuration
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.updatedAt
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|$.vpcProvisioningStrategy
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->4xx|status
Issue-Key: mgn|DeleteReplicationConfigurationTemplate|4xx->4xx|$.resourceType
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 2a51506d5e1e8e85d4184575135dc902cb94393a

# mgn request validation rejects valid input and misreports error identity (3 causes)

> _Note: this issue was identified against the code base at commit `2a51506d5e1e8e85d4184575135dc902cb94393a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ArchiveApplication

## Description
Three independent defects in how the MGN emulator decides a request is bad and how it labels the resulting error. All three are wire-visible on the error path of a bootstrapped mgn service. Each cause must be closed separately.

Cause 1 of 3 - ArchiveApplication answers 400 BadRequestException 'Invalid request body' where AWS answers 403 with an authorization denial (fixture mgn-archive-application-non-numeric-account-id-denied, step task#3).
AWS: Smithy: ArchiveApplication (POST /ArchiveApplication, success 200) takes applicationID (required, @length 21..21, @pattern ^app-[0-9a-zA-Z]{17}$) and accountID (@length 12..12, @pattern [0-9]{12,}); its modeled errors are ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402, UninitializedAccountException 400 - there is no modeled 400 for a malformed accountID. Recorded behavior only: for this request AWS evaluates authorization BEFORE shape/pattern validation of the body and returns HTTP 403 whose `message` is the standard IAM denial sentence. Its fixed text is 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a resource-based policy'; its variable parts are the caller principal ARN (from the signed request's credentials), the action token '<service>:<OperationName>' (here mgn:ArchiveApplication) and the resource ARN the deny matched. The recording's own values ('arn:aws:iam::000000000000:user/emulator', 'arn:aws:mgn:*:*:*/*') fill that template for one run and are not themselves the requirement. x-amzn-errortype was not asserted by the fixture.
Emulator: returns HTTP 400 with x-amzn-errortype: BadRequestException and message 'Invalid request body' - a generic deserialization refusal, so the authorization decision is never reached and the error class is wrong (400 client-malformed instead of 403 denied).
Why: a client that distinguishes authorization failure from malformed input - an SDK retry/credential-refresh path, an IAM policy test, or any code branching on 403 AccessDenied - sees a permanent 'bad request' instead of a denial, so permission problems look like client bugs and explicit-deny coverage cannot be exercised at all.
Fix: the ArchiveApplication handler's request pipeline in the mgn service crate: run the authorization/deny evaluation before body shape validation, and emit the 403 denial envelope instead of falling through to the generic BadRequestException deserializer error.
Traces: mgn-archive-application-non-numeric-account-id-denied#task#3 (expected 403, got 400).

Cause 2 of 3 - CreateNetworkMigrationDefinition rejects a targetNetwork CIDR at the upper length bound with 400 instead of creating the definition (fixture mgn-network-migration-definition-outbound-cidr-length-bound, step task#3).
AWS: Smithy: CreateNetworkMigrationDefinition (POST /network-migration/CreateNetworkMigrationDefinition, success code 201) requires name, targetS3Configuration and targetNetwork; TargetNetwork.inboundCidr/outboundCidr/inspectionCidr all target Cidr with @length 9..18. Modeled errors are only ServiceQuotaExceededException 402 and ValidationException 400. Recorded behavior: AWS accepts an outboundCidr at the maximum 18-character length and returns 201 with the full NetworkMigrationDefinition body (arn, networkMigrationDefinitionID matching ^nmd-[0-9a-zA-Z]{17}$, name echoed from the request, sourceConfigurations, definitionType, targetS3Configuration, targetNetwork echoed verbatim including the submitted inbound/outbound/inspection CIDRs, vpcProvisioningStrategy, createdAt, updatedAt, tags). Note the modeled Cidr @pattern would reject a 255 in any of the first three octets, and the recording shows AWS does NOT enforce that narrower pattern here - acceptance is governed by the @length bound.
Emulator: answers HTTP 400 and returns none of the output members ($.arn, $.networkMigrationDefinitionID, $.name, $.sourceConfigurations, $.definitionType, $.targetS3Configuration, $.targetNetwork, $.vpcProvisioningStrategy, $.createdAt, $.updatedAt, $.tags all absent), i.e. the definition is never created.
Why: every caller whose target network uses a CIDR at the top of the allowed length (or any CIDR whose octets fall outside the over-narrow modeled pattern) cannot create a network migration definition at all, and each dependent step of the migration workflow fails downstream on a resource that does not exist.
Fix: CreateNetworkMigrationDefinition's input validation in the mgn service crate - bound the targetNetwork CIDR members by the modeled @length 9..18 rather than a stricter octet pattern, and on acceptance let the handler persist the definition and serialize the 201 NetworkMigrationDefinition response.
Traces: mgn-network-migration-definition-outbound-cidr-length-bound#task#3 (expected 201, got 400).

Cause 3 of 3 - DeleteReplicationConfigurationTemplate's ResourceNotFoundException reports resourceType as the shape name rather than the human-readable resource name (fixture mgn-replication-configuration-template-delete-id-pattern, step task#2).
AWS: Smithy: DeleteReplicationConfigurationTemplate (POST /DeleteReplicationConfigurationTemplate, success 204) takes replicationConfigurationTemplateID (required, @length 21..21, @pattern ^rct-[0-9a-zA-Z]{17}$) and models ResourceNotFoundException (httpError 404) with members message, code, resourceId and resourceType ('Resource type not found error'). Recorded behavior: for an unknown template id AWS returns 404 with resourceType spelled as the space-separated resource name 'Replication Configuration Template'. That string is fixed text for this resource; the variable part of the error is resourceId (the id taken from the request).
Emulator: returns 404 - status and error class are correct - but with resourceType 'ReplicationConfigurationTemplate', the PascalCase shape identifier with the spaces removed.
Why: resourceType is the field a client, log scraper or error-classifying wrapper matches on to say which kind of resource was missing; a value that differs from AWS's wording breaks exact-match handling and surfaces an internal shape name in user-facing error text.
Fix: the ResourceNotFoundException construction for the ReplicationConfigurationTemplate resource in the mgn service crate (the DeleteReplicationConfigurationTemplate handler / its error serializer) must emit the display name, not the shape identifier.
Traces: mgn-replication-configuration-template-delete-id-pattern#task#2 ($.resourceType value_mismatch).

No existing open mgn issue covers any of these three: the open mgn issues concern InitializeService's 204, the tag API / 501 NotImplemented set, Content-Length on 204 tag responses, the account-initialization gate, ListImportFileEnrichments and ListNetworkMigrationMapperSegments.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 - mgn-archive-application-non-numeric-account-id-denied#task#3, ArchiveApplication:
  status: expected 403, got 400
  $.message: expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: mgn:ArchiveApplication on resource: arn:aws:mgn:*:*:*/* with an explicit deny in a resource-based policy', got 'Invalid request body'
  $headers.x-amzn-errortype: expected <shaped-not-asserted>, got 'BadRequestException'

Cause 2 - mgn-network-migration-definition-outbound-cidr-length-bound#task#3, CreateNetworkMigrationDefinition (targetNetwork.outboundCidr is 18 chars, the modeled Cidr @length max):
  status: expected 201, got 400
  $.arn, $.networkMigrationDefinitionID, $.name, $.sourceConfigurations, $.definitionType, $.targetS3Configuration, $.targetNetwork, $.vpcProvisioningStrategy, $.createdAt, $.updatedAt, $.tags: all missing (expected the created NetworkMigrationDefinition, e.g. targetNetwork {topology ISOLATED_VPC, inboundCidr, outboundCidr, inspectionCidr} echoed from the request)

Cause 3 - mgn-replication-configuration-template-delete-id-pattern#task#2, DeleteReplicationConfigurationTemplate (status 404 matches):
  $.resourceType: expected 'Replication Configuration Template', got 'ReplicationConfigurationTemplate'

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture mgn-archive-application-non-numeric-account-id-denied, step task#3 - POST /ArchiveApplication with an accountID that is not 12 digits; expect 403 with the IAM explicit-deny message, observe 400 BadRequestException 'Invalid request body'.
4. Cause 2: replay fixture mgn-network-migration-definition-outbound-cidr-length-bound, step task#3 - POST /network-migration/CreateNetworkMigrationDefinition with targetNetwork.outboundCidr at the 18-character length bound; expect 201 with the full NetworkMigrationDefinition, observe 400 and an empty body.
5. Cause 3: replay fixture mgn-replication-configuration-template-delete-id-pattern, step task#2 - POST /DeleteReplicationConfigurationTemplate with a well-formed but unknown rct- id; expect 404 ResourceNotFoundException with resourceType 'Replication Configuration Template', observe resourceType 'ReplicationConfigurationTemplate'.
