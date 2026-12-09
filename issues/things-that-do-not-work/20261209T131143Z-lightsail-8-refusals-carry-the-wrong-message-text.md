Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lightsail.auto-snapshot-time-off-the-hour-rejected lightsail.bucket-access-grant-to-deleted-instance-rejected lightsail.delete-auto-snapshot-for-date-without-one-rejected lightsail.deployment-public-endpoint-naming-absent-container-rejected lightsail.disk-snapshot-naming-disk-and-instance-rejected lightsail.load-balancer-cookie-duration-non-integer-rejected lightsail.metadata-hop-limit-above-64-rejected lightsail.put-public-ports-invalid-cidr-rejected
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail.auto-snapshot-time-off-the-hour-rejected|run#13|AssertionError|assert message.startswith(_FORMAT_REFUSAL) and message.endswith("; Proxy: null)"), (
Issue-Key: lightsail.bucket-access-grant-to-deleted-instance-rejected|run#25|AssertionError|assert got == ("NotFoundException", "Requested resource not found: {<name>}"), (
Issue-Key: lightsail.delete-auto-snapshot-for-date-without-one-rejected|run#12|AssertionError|assert code == "InvalidInputException", f"deleting for an absent disk was refused with {code!r}"
Issue-Key: lightsail.deployment-public-endpoint-naming-absent-container-rejected|run#8|AssertionError|assert got == want, f"a public endpoint naming a missing container was refused with {got!r}"
Issue-Key: lightsail.disk-snapshot-naming-disk-and-instance-rejected|run#12|AssertionError|assert (code, message) == ("InvalidInputException", exclusive), (
Issue-Key: lightsail.load-balancer-cookie-duration-non-integer-rejected|run#13|AssertionError|assert got == (
Issue-Key: lightsail.metadata-hop-limit-above-64-rejected|run#12|AssertionError|assert got == (
Issue-Key: lightsail.put-public-ports-invalid-cidr-rejected|run#14|AssertionError|assert got == ("InvalidInputException", '"192.0.2.0/33" is not a valid IPv4 CIDR format.'), (
Issue-Commit: 7f23e13d9d32082498d8c2bff510ca4ed8d08877

# Lightsail: 8 refusals carry the wrong message text (and one the wrong error code) — EnableAddOn, SetResourceAccessForBucket, DeleteAutoSnapshot, CreateContainerServiceDeployment, CreateDiskSnapshot, UpdateLoadBalancerAttribute, UpdateInstanceMetadataOptions, PutInstancePublicPorts

> _Note: this issue was identified against the code base at commit `7f23e13d9d32082498d8c2bff510ca4ed8d08877`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAddOn, SetResourceAccessForBucket, DeleteAutoSnapshot, CreateContainerServiceDeployment, CreateDiskSnapshot, UpdateLoadBalancerAttribute, UpdateInstanceMetadataOptions, PutInstancePublicPorts

## Description
The emulator detects each of the following bad requests and refuses it with a 400 and (except where noted) the right error code, but the MESSAGE is the emulator's own prose instead of AWS's. The message is part of the contract: clients log it, match on it and surface it to operators. This issue bundles 8 net-new ROOT CAUSES, one per operation. The 7 state/representation causes of the same sweep are filed in the companion lightsail issue. A fixer must close all 8 causes below before submitting.

Cause 1 of 8: EnableAddOn — snapshotTimeOfDay that is not on the hour.
AWS: Smithy EnableAddOn(resourceName, addOnRequest) ; AddOn.snapshotTimeOfDay is documented "The time shown is in HH:00 format" and AutoSnapshotAddOnRequest.snapshotTimeOfDay must be an hourly increment. Recorded behavior: 400 InvalidInputException whose message is "AutoSnapshotAddOn: snapshotTimeOfDay should be in HH:00 format. (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <request id>; Proxy: null)" — everything but <request id> is fixed text, including the parenthesised SDK trailer that Lightsail embeds in this error class's message.
Emulator: "addOnRequest.autoSnapshotAddOnRequest.snapshotTimeOfDay '22:30' must be in HH:00 format, and in an hourly increment" (code InvalidInputException, 400 — correct), with no trailer.
Why: a client matching Lightsail's documented sentence (or parsing the trailer for the request id to report) does not recognize the refusal.
Fix: the validation message in the EnableAddOn handler, services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/enable_add_on.rs.
Traces: lightsail.auto-snapshot-time-off-the-hour-rejected.

Cause 2 of 8: SetResourceAccessForBucket — resourceName naming a deleted instance.
AWS: Smithy SetResourceAccessForBucket(resourceName, bucketName, access) ; errors include NotFoundException(404). Recorded behavior: NotFoundException whose message is "Requested resource not found: {<resourceName>}" — fixed text "Requested resource not found: {", the resourceName from the request, then "}".
Emulator: NotFoundException "The Instance does not exist: <resourceName>" — the right code, the wrong sentence, and it discloses a resource type the request never stated.
Why: a client that branches on, or presents, Lightsail's not-found sentence mis-handles the refusal.
Fix: the not-found message in src/ops/set_resource_access_for_bucket.rs (it must use the shared "Requested resource not found: {name}" form, not the typed "The <Type> does not exist" form).
Traces: lightsail.bucket-access-grant-to-deleted-instance-rejected.

Cause 3 of 8: DeleteAutoSnapshot — wrong ERROR CODE for a resource with no automatic snapshot for the date.
AWS: Smithy DeleteAutoSnapshot(resourceName, date) models AccessDeniedException(403), InvalidInputException(400), NotFoundException(404), OperationFailureException(400), RegionSetupInProgressException(428), ServiceException(500), UnauthenticatedException(401). Recorded behavior: the auto-snapshot family reports a missing resource as InvalidInputException (400) — the sibling GetAutoSnapshots refusal in the same corpus is InvalidInputException with message "Requested resource not found: {<resourceName>} (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)" — and DeleteAutoSnapshot for a resource that holds no automatic snapshot for the requested date is refused with that same InvalidInputException class.
Emulator: NotFoundException.
Why: this is a code divergence, not just wording — a client that catches InvalidInputException (as the API's own auto-snapshot behavior teaches) sees an unhandled NotFoundException and aborts.
Fix: the refusal classification in src/ops/delete_auto_snapshot.rs must use the modelled InvalidInputException with the "Requested resource not found: {name}" message for this class, not the typed NotFoundException.
Traces: lightsail.delete-auto-snapshot-for-date-without-one-rejected.

Cause 4 of 8: CreateContainerServiceDeployment — publicEndpoint.containerName naming no container of the request.
AWS: Smithy CreateContainerServiceDeployment(serviceName, containers, publicEndpoint) ; EndpointRequest.containerName must name a container in the request's containers map. Recorded behavior: 400 InvalidInputException with the wholly fixed text "Invalid container name. You must specify the name of a container that is in the containers portion of the request." — no names or values are interpolated.
Emulator: "deployment.publicEndpoint.containerName 'absent' names no container of this deployment, which describes [idler]" (right code, and the refused deployment is correctly not persisted).
Why: a client that matches AWS's sentence does not recognize the refusal; the emulator additionally leaks the deployment's container names into the message where AWS states none.
Fix: the validation message in src/ops/create_container_service_deployment.rs.
Traces: lightsail.deployment-public-endpoint-naming-absent-container-rejected.

Cause 5 of 8: CreateDiskSnapshot — diskName and instanceName both given.
AWS: Smithy CreateDiskSnapshot(diskName, diskSnapshotName (required), instanceName, tags) — diskName and instanceName are each optional and mutually exclusive. Recorded behavior: 400 InvalidInputException with the fixed text "Only 1 of the following parameters can be provided in the same request: diskName and instanceName." (the member names are the model's, nothing is taken from the request).
Emulator: "diskName and instanceName are mutually exclusive: name the disk to snapshot, or the instance whose system volume to snapshot, but not both".
Why: a client matching AWS's generic "Only 1 of the following parameters…" sentence — which Lightsail reuses across operations — does not recognize the refusal.
Fix: the validation message in src/ops/create_disk_snapshot.rs.
Traces: lightsail.disk-snapshot-naming-disk-and-instance-rejected.

Cause 6 of 8: UpdateLoadBalancerAttribute — a non-integer value for a numeric attribute.
AWS: Smithy UpdateLoadBalancerAttribute(loadBalancerName, attributeName (LoadBalancerAttributeName enum), attributeValue (StringMax256)) ; errors include InvalidInputException(400). Recorded behavior: 400 InvalidInputException with message "The given attributeValue '<attributeValue>' is invalid for <attributeName>." — fixed text with the request's own attributeValue and attributeName substituted (e.g. attributeValue 'not-a-number' for SessionStickiness_LB_CookieDurationSeconds), and the stored attribute is left unchanged.
Emulator: "attributeValue 'not-a-number' is not a value of SessionStickiness_LB_CookieDurationSeconds: it must be an integer that represents the cookie duration in seconds".
Why: the generic AWS sentence is what clients key on for every attribute of this operation; the emulator's per-attribute prose does not match for any of them.
Fix: the validation message in src/ops/update_load_balancer_attribute.rs.
Traces: lightsail.load-balancer-cookie-duration-non-integer-rejected.

Cause 7 of 8: UpdateInstanceMetadataOptions — httpPutResponseHopLimit outside 1..64.
AWS: Smithy UpdateInstanceMetadataOptions(instanceName, httpTokens, httpEndpoint, httpPutResponseHopLimit (integer), httpProtocolIpv6) — the model carries no @range, the rule is the service's. Recorded behavior: 64 is accepted and applied; 65 is refused 400 InvalidInputException with the wholly fixed text "The HttpPutResponseHopLimit attribute must be a number between 1 and 64." — the rejected value is NOT echoed — and the applied options are left at 64.
Emulator: "httpPutResponseHopLimit 65 is outside the 1 to 64 hops the instance metadata service accepts".
Why: a client matching AWS's sentence (the same one EC2-style IMDS tooling expects) does not recognize the refusal.
Fix: the validation message in src/ops/update_instance_metadata_options.rs.
Traces: lightsail.metadata-hop-limit-above-64-rejected.

Cause 8 of 8: PutInstancePublicPorts — a cidrs entry that is not a valid IPv4 CIDR.
AWS: Smithy PutInstancePublicPorts(portInfos (required), instanceName (required)) ; PortInfo.cidrs holds IPv4 addresses or ranges in CIDR notation; errors include InvalidInputException(400). Recorded behavior: 400 InvalidInputException with message '"<cidr>" is not a valid IPv4 CIDR format.' — fixed text, with the offending cidr from the request in DOUBLE quotes (e.g. "192.0.2.0/33").
Emulator: "portInfos[0].cidrs entry '192.0.2.0/33' is not an IPv4 address or an IPv4 range in CIDR notation" — single quotes, an index-path prefix AWS does not use, and different wording.
Why: a client matching AWS's sentence does not recognize the refusal, and the differing quoting defeats even a substring match on the offending value.
Fix: the validation message in src/ops/put_instance_public_ports.rs.
Traces: lightsail.put-public-ports-invalid-cidr-rejected.

## Evidence
All eight refuse with HTTP 400 and, except cause 3, the modelled error code AWS uses; only the message diverges. Expected (AWS) vs actual (emulator) — in each expected string, values shown in <> or taken from the request are the template's variable parts and the rest is fixed text:

1. EnableAddOn: expected InvalidInputException "AutoSnapshotAddOn: snapshotTimeOfDay should be in HH:00 format. (Service: Lightsail; Status Code: 400; Error Code: InvalidInputException; Request ID: <id>; Proxy: null)"; actual "addOnRequest.autoSnapshotAddOnRequest.snapshotTimeOfDay '22:30' must be in HH:00 format, and in an hourly increment" ('22:30' is the request's value).
2. SetResourceAccessForBucket: expected ('NotFoundException', 'Requested resource not found: {<name>}'); actual ('NotFoundException', 'The Instance does not exist: <name>').
3. DeleteAutoSnapshot: expected code 'InvalidInputException'; actual code 'NotFoundException' ("deleting for an absent disk was refused with 'NotFoundException'").
4. CreateContainerServiceDeployment: expected ('InvalidInputException', 'Invalid container name. You must specify the name of a container that is in the containers portion of the request.'); actual ('InvalidInputException', "deployment.publicEndpoint.containerName 'absent' names no container of this deployment, which describes [idler]").
5. CreateDiskSnapshot: expected ('InvalidInputException', 'Only 1 of the following parameters can be provided in the same request: diskName and instanceName.'); actual ('InvalidInputException', 'diskName and instanceName are mutually exclusive: name the disk to snapshot, or the instance whose system volume to snapshot, but not both').
6. UpdateLoadBalancerAttribute: expected ('InvalidInputException', "The given attributeValue 'not-a-number' is invalid for SessionStickiness_LB_CookieDurationSeconds."); actual ('InvalidInputException', "attributeValue 'not-a-number' is not a value of SessionStickiness_LB_CookieDurationSeconds: it must be an integer that represents the cookie duration in seconds").
7. UpdateInstanceMetadataOptions: expected ('InvalidInputException', 'The HttpPutResponseHopLimit attribute must be a number between 1 and 64.'); actual ('InvalidInputException', 'httpPutResponseHopLimit 65 is outside the 1 to 64 hops the instance metadata service accepts').
8. PutInstancePublicPorts: expected ('InvalidInputException', '"192.0.2.0/33" is not a valid IPv4 CIDR format.'); actual ('InvalidInputException', "portInfos[0].cidrs entry '192.0.2.0/33' is not an IPv4 address or an IPv4 range in CIDR notation").

## Steps to Reproduce
Boot the emulator from this checkout, point a lightsail client at it, and issue each refused call; compare the Error.Code and Error.Message of the 400 with the expected text above.
1. CreateDisk, wait available, EnableAddOn(resourceName=<disk>, addOnRequest={addOnType:'AutoSnapshot', autoSnapshotAddOnRequest:{snapshotTimeOfDay:'22:30'}}) — replay lightsail.auto-snapshot-time-off-the-hour-rejected.
2. CreateBucket, create then DeleteInstance(<inst>), SetResourceAccessForBucket(resourceName=<inst>, bucketName=<bucket>, access='allow') — replay lightsail.bucket-access-grant-to-deleted-instance-rejected.
3. DeleteAutoSnapshot(resourceName=<a name holding no automatic snapshot>, date=<YYYY-MM-DD>) — replay lightsail.delete-auto-snapshot-for-date-without-one-rejected.
4. CreateContainerService, wait READY, CreateContainerServiceDeployment(containers={'idler': {...}}, publicEndpoint={containerName:'absent', containerPort:80}) — replay lightsail.deployment-public-endpoint-naming-absent-container-rejected.
5. CreateDiskSnapshot(diskName=<disk>, instanceName=<inst>, diskSnapshotName=<snap>) — replay lightsail.disk-snapshot-naming-disk-and-instance-rejected.
6. CreateLoadBalancer, wait active, UpdateLoadBalancerAttribute(attributeName='SessionStickiness_LB_CookieDurationSeconds', attributeValue='not-a-number') — replay lightsail.load-balancer-cookie-duration-non-integer-rejected.
7. CreateInstances, wait running, UpdateInstanceMetadataOptions(httpPutResponseHopLimit=65) — replay lightsail.metadata-hop-limit-above-64-rejected.
8. PutInstancePublicPorts(instanceName=<inst>, portInfos=[{fromPort:80, toPort:80, protocol:'tcp', cidrs:['192.0.2.0/33']}]) — replay lightsail.put-public-ports-invalid-cidr-rejected.
