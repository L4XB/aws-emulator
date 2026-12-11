Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-bucket-access-key-list-and-delete
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-bucket-access-key-list-and-delete lightsail-bucket-instance-access-grant-and-revoke lightsail-container-service-create-read-metrics-delete lightsail-container-service-deployment-and-log lightsail-instance-setup-history lightsail-disk-tag-resource-merge-and-overwrite lightsail-key-pair-untag-resource lightsail-load-balancer-tls-certificate-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|DeleteBucketAccessKey|4xx->4xx|$.code
Issue-Key: lightsail|DeleteBucketAccessKey|4xx->4xx|$.message
Issue-Key: lightsail|GetBucketAccessKeys|4xx->4xx|$.code
Issue-Key: lightsail|GetBucketAccessKeys|4xx->4xx|$.message
Issue-Key: lightsail|SetResourceAccessForBucket|4xx->4xx|$.code
Issue-Key: lightsail|SetResourceAccessForBucket|4xx->4xx|$.message
Issue-Key: lightsail|GetContainerServices|4xx->4xx|$.message
Issue-Key: lightsail|GetContainerServiceDeployments|4xx->4xx|$.__type
Issue-Key: lightsail|GetContainerServiceDeployments|4xx->4xx|$.message
Issue-Key: lightsail|GetSetupHistory|4xx->4xx|$.__type
Issue-Key: lightsail|GetSetupHistory|4xx->4xx|$.code
Issue-Key: lightsail|GetSetupHistory|4xx->4xx|$.message
Issue-Key: lightsail|GetSetupHistory|4xx->4xx|$
Issue-Key: lightsail|TagResource|4xx->4xx|$.message
Issue-Key: lightsail|UntagResource|4xx->4xx|$.message
Issue-Key: lightsail|DeleteLoadBalancerTlsCertificate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail not-found refusals use code DoesNotExist and emulator-authored message text

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucketAccessKey

## Description
10 net-new causes sharing ONE fault: when a request names a resource that does not exist, the emulator answers its own error envelope — error code 'DoesNotExist' (or the wrong exception shape) and a hand-written sentence of the form 'The <Type> does not exist: <name>' — instead of AWS's. Smithy: these operations model NotFoundException and InvalidInputException; Lightsail serves the refusal as HTTP 400 with __type/code/message, and the recordings fix which shape and which sentence belongs to each case. The HTTP status already matches; the error code and the message do not, and both are requirements. A fixer must close all 10 causes below before submitting.

Cause 1 of 10: DeleteBucketAccessKey for an unknown access key (lightsail-bucket-access-key-list-and-delete, task#7).
AWS: 400, code 'NotFoundException', message 'Requested resource not found: {<accessKeyId>}' — the fixed text 'Requested resource not found: ' followed by the requested identifier in braces.
Emulator: code 'DoesNotExist', message 'The bucket access key does not exist: <accessKeyId> is not an access key of the Bucket <bucketName>'.
Why: a client branching on the error code never sees NotFoundException, so retry/ignore logic for a missing key does not fire.
Fix: the DeleteBucketAccessKey handler's refusal path must raise the modelled NotFoundException with AWS's message template.
Traces: lightsail-bucket-access-key-list-and-delete#task#7.

Cause 2 of 10: GetBucketAccessKeys for an unknown bucket (same fixture, task#8).
AWS: 400, code 'NotFoundException', message 'Requested resource not found: {<bucketName>}'.
Emulator: code 'DoesNotExist', message 'The Bucket does not exist: <bucketName>'.
Fix: the GetBucketAccessKeys handler.
Traces: lightsail-bucket-access-key-list-and-delete#task#8.

Cause 3 of 10: SetResourceAccessForBucket naming a non-existent instance (lightsail-bucket-instance-access-grant-and-revoke, task#5).
AWS: 400, code 'NotFoundException', message 'Requested resource not found: {<resourceName>}'.
Emulator: code 'DoesNotExist', message 'The Instance does not exist: <resourceName>'.
Fix: the SetResourceAccessForBucket handler's resource lookup refusal.
Traces: lightsail-bucket-instance-access-grant-and-revoke#task#5.

Cause 4 of 10: GetContainerServices for a deleted service (lightsail-container-service-create-read-metrics-delete, task#6; cluster also covers lightsail-container-service-deployment-and-log#teardown#10).
AWS: 400 with message 'The specified resource does not exist' — fixed text with NO interpolated name.
Emulator: 'The ContainerService does not exist: <serviceName>'.
Fix: the GetContainerServices handler.
Traces: lightsail-container-service-create-read-metrics-delete#task#6.

Cause 5 of 10: GetContainerServiceDeployments for a service that does not exist (lightsail-container-service-deployment-and-log, task#8).
AWS: 400 with __type 'InvalidInputException' and message 'Resource with name "<serviceName>" does not exist.' — the name quoted, the sentence ending in a period.
Emulator: __type 'NotFoundException' and 'The ContainerService does not exist: <serviceName>'.
Why: the exception CLASS is wrong in the opposite direction here, so a client that catches InvalidInputException for a bad service name does not catch this refusal at all.
Fix: the GetContainerServiceDeployments handler must raise InvalidInputException with AWS's sentence.
Traces: lightsail-container-service-deployment-and-log#task#8.

Cause 6 of 10: GetSetupHistory for an unknown instance (lightsail-instance-setup-history, task#6).
AWS: 400 with __type and code both 'InvalidInputException' and message 'Requested resource not found.' — fixed text, no name interpolated.
Emulator: __type 'NotFoundException', code 'DoesNotExist', message 'The Instance does not exist: <instanceName>'.
Fix: the GetSetupHistory handler.
Traces: lightsail-instance-setup-history#task#6.

Cause 7 of 10: GetSetupHistory for an instance whose setup history is being polled (same fixture, task#8).
AWS: the same refusal as cause 6; the fixture polls it, so the wrong code also makes the poll never settle (it ran to its 180 s cap).
Emulator: NotFoundException/DoesNotExist with the hand-written sentence on every attempt.
Fix: same handler.
Traces: lightsail-instance-setup-history#task#8.

Cause 8 of 10: TagResource naming an unknown resource (lightsail-disk-tag-resource-merge-and-overwrite, task#9).
AWS: 400 with message '<resourceName> was not found.' — the requested name followed by the fixed text ' was not found.'
Emulator: "resourceName '<resourceName>' does not name a resource of this account in <region>".
Fix: the TagResource handler's resource-lookup refusal.
Traces: lightsail-disk-tag-resource-merge-and-overwrite#task#9.

Cause 9 of 10: UntagResource naming an unknown resource (lightsail-key-pair-untag-resource, task#5).
AWS/Emulator/Fix: as cause 8, in the UntagResource handler.
Traces: lightsail-key-pair-untag-resource#task#5.

Cause 10 of 10: DeleteLoadBalancerTlsCertificate for a certificate that is not attached to the named load balancer (lightsail-load-balancer-tls-certificate-lifecycle, task#10).
AWS: 400 with message 'Certificate <certificateName> is not associated with the load balancer <loadBalancerName>' — the fixed text with both names from the request; AWS reports the ASSOCIATION, not the existence of the certificate.
Emulator: 'The LoadBalancerTlsCertificate does not exist: <certificateName>'.
Why: the client is told the certificate does not exist when the real condition is that it is not attached to that load balancer, which points at the wrong remedy.
Fix: the DeleteLoadBalancerTlsCertificate handler must distinguish 'not associated with this load balancer' from 'unknown certificate' and use AWS's sentence.
Traces: lightsail-load-balancer-tls-certificate-lifecycle#task#10.

## Evidence
All 10 clusters are HTTP 400 vs 400 with a diverging error envelope. Expected (recorded AWS) vs actual (emulator):
1. DeleteBucketAccessKey — code 'NotFoundException' vs 'DoesNotExist'; message 'Requested resource not found: {EMULATORAKILXLLL5XKT}' vs 'The bucket access key does not exist: EMULATORAKILXLLL5XKT is not an access key of the Bucket sim2real-probe-ls-bkt-f67dc766'.
2. GetBucketAccessKeys — 'NotFoundException' vs 'DoesNotExist'; 'Requested resource not found: {<bucket>}' vs 'The Bucket does not exist: <bucket>'.
3. SetResourceAccessForBucket — 'NotFoundException' vs 'DoesNotExist'; 'Requested resource not found: {<instance>}' vs 'The Instance does not exist: <instance>'.
4. GetContainerServices — message 'The specified resource does not exist' vs 'The ContainerService does not exist: <service>'.
5. GetContainerServiceDeployments — __type 'InvalidInputException' vs 'NotFoundException'; message 'Resource with name "<service>" does not exist.' vs 'The ContainerService does not exist: <service>'.
6./7. GetSetupHistory — __type 'InvalidInputException' vs 'NotFoundException'; code 'InvalidInputException' vs 'DoesNotExist'; message 'Requested resource not found.' vs 'The Instance does not exist: <instance>'; in cause 7 the fixture's poll for the correct code never settles (37 attempts, 180 s cap).
8./9. Tag/UntagResource — message '<name> was not found.' vs "resourceName '<name>' does not name a resource of this account in us-west-2".
10. DeleteLoadBalancerTlsCertificate — message 'Certificate <cert> is not associated with the load balancer <lb>' vs 'The LoadBalancerTlsCertificate does not exist: <cert>'.
The identifiers quoted are the recordings' values filling each template; the fixed text and which parts come from the request are the requirement. Smithy: these operations model NotFoundException and InvalidInputException as client errors.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand, against a fresh emulator: DeleteBucketAccessKey(bucketName=<existing>, accessKeyId=<unknown>); GetBucketAccessKeys(bucketName=<unknown>); SetResourceAccessForBucket(resourceName=<unknown instance>, bucketName=<existing>, access='allow'); GetContainerServices(serviceName=<deleted>); GetContainerServiceDeployments(serviceName=<unknown>); GetSetupHistory(resourceName=<unknown instance>); TagResource/UntagResource(resourceName=<unknown>); DeleteLoadBalancerTlsCertificate(loadBalancerName=<existing>, certificateName=<already deleted>). Compare __type, code and message with the expected values above.
