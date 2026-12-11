Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-certificate-alternative-name-count-limit
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-certificate-alternative-name-count-limit lightsail-certificate-lifecycle lightsail-certificate-wildcard-alternative-name
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|CreateCertificate|2xx->4xx|$.certificate
Issue-Key: lightsail|CreateCertificate|2xx->4xx|$.operations
Issue-Key: lightsail|CreateCertificate|2xx->4xx|status
Issue-Key: lightsail|CreateCertificate|4xx->4xx|$.code
Issue-Key: lightsail|CreateCertificate|4xx->4xx|$.message
Issue-Key: lightsail|GetCertificates|2xx->4xx|$.certificates
Issue-Key: lightsail|GetCertificates|2xx->4xx|status
Issue-Key: lightsail|GetCertificates|2xx->4xx|$.certificates[*].certificateDetail.status
Issue-Key: lightsail|DeleteCertificate|2xx->4xx|$.operations
Issue-Key: lightsail|DeleteCertificate|2xx->4xx|status
Issue-Key: lightsail|DeleteCertificate|4xx->4xx|$.__type
Issue-Key: lightsail|DeleteCertificate|4xx->4xx|$.code
Issue-Key: lightsail|DeleteCertificate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail certificate operations are refused outside us-east-1, so the certificate surface is unreachable

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificate

## Description
6 net-new causes sharing ONE fault: every certificate operation is gated on the request's Region being us-east-1 and is refused 400 'UnsupportedOperation' with the domain/distribution Region sentence, so the whole CreateCertificate/GetCertificates/DeleteCertificate surface is unusable outside us-east-1 and the alternative-name limit that AWS enforces is never reached. Smithy CreateCertificate -> {certificate: CertificateSummary, operations: OperationList}, errors AccessDeniedException(403), InvalidInputException(400), NotFoundException(404), RegionSetupInProgressException(428), ServiceException(500), UnauthenticatedException(401); its documentation restricts the Region only for ATTACHING a certificate to a distribution ('Only certificates created in the us-east-1 Amazon Web Services Region can be attached to Lightsail distributions'), not for creating, reading or deleting one. The recordings create, read and delete certificates in us-west-2. (The region gate itself is also described as cause 2 of the behavioral issue 20261209T131143Z-lightsail-7-state-representation-divergences-disableaddon-drops-the.md; that issue carries no wire replay key for these steps, so the six wire causes are filed here with their fixture bindings.) A fixer must close all 6 causes below before submitting.

Cause 1 of 6: CreateCertificate for a valid request (lightsail-certificate-alternative-name-count-limit, task#3; cluster also covers lightsail-certificate-lifecycle#setup#1 and lightsail-certificate-wildcard-alternative-name#task#1).
AWS: 200 with certificate = {certificateArn, certificateName, domainName, tags} and operations = [{operationType 'CreateCertificate', resourceType 'Certificate', status 'Started', isTerminal false, operationDetails the certificate name, location.availabilityZone 'ALL'}].
Emulator: 400 UnsupportedOperation; no certificate is created.
Why: no client outside us-east-1 can request a Lightsail certificate at all, so container-service TLS and every certificate flow is blocked at step one.
Fix: remove the domain/distribution Region gate from the CreateCertificate handler; keep it for the domain and distribution operations it belongs to.
Traces: lightsail-certificate-alternative-name-count-limit#task#3.

Cause 2 of 6: CreateCertificate exceeding the alternative-name limit (same fixture, task#1; cluster also covers lightsail-certificate-lifecycle#task#4).
AWS: 400 with code 'InvalidInputException' and message 'A maximum of 10 domain names are allowed per certificate.' — fixed text stating the service limit.
Emulator: 400 with code 'UnsupportedOperation' and the Region sentence, so the limit is never evaluated.
Why: a client validating its SAN list against the service is given an unrelated reason and cannot discover the limit.
Fix: with the gate removed, the CreateCertificate validation must count domainName plus subjectAlternativeNames and refuse with AWS's code and sentence.
Traces: lightsail-certificate-alternative-name-count-limit#task#1.

Cause 3 of 6: GetCertificates on an account with no certificates (same fixture, task#2; cluster also covers lightsail-certificate-lifecycle#task#3).
AWS: 200 with certificates = [].
Emulator: 400 UnsupportedOperation.
Why: even READING the (empty) certificate list is impossible, so a client cannot inventory certificates.
Fix: remove the gate from the GetCertificates handler.
Traces: lightsail-certificate-alternative-name-count-limit#task#2.

Cause 4 of 6: GetCertificates reading a requested certificate back (same fixture, task#4; cluster also covers lightsail-certificate-lifecycle#task#2 and lightsail-certificate-wildcard-alternative-name#task#2).
AWS: 200 with certificates[0].certificateDetail populated — arn, createdAt, domainName, one domainValidationRecord per requested name (each {dnsRecordCreationState:{code:''}, domainName, validationStatus 'PENDING_VALIDATION'}), eligibleToRenew 'INELIGIBLE', inUseResourceCount 0, issuerCA 'Amazon', keyAlgorithm 'RSA-2048', name, status and subjectAlternativeNames.
Emulator: 400 UnsupportedOperation; no detail is ever served.
Fix: as cause 3, plus the certificate record must carry the validation-record projection once creates are allowed.
Traces: lightsail-certificate-alternative-name-count-limit#task#4.

Cause 5 of 6: DeleteCertificate for an existing certificate (same fixture, task#5; cluster also covers lightsail-certificate-lifecycle#task#5 and lightsail-certificate-wildcard-alternative-name#task#3).
AWS: 200 with operations = [{operationType 'DeleteCertificate', resourceType 'Certificate', status 'Succeeded', isTerminal true, operationDetails the certificate name, location.availabilityZone 'ALL'}].
Emulator: 400 UnsupportedOperation.
Fix: remove the gate from the DeleteCertificate handler.
Traces: lightsail-certificate-alternative-name-count-limit#task#5.

Cause 6 of 6: DeleteCertificate for a certificate that does not exist (same fixture, task#6; cluster also covers lightsail-certificate-lifecycle#task#6 and lightsail-certificate-wildcard-alternative-name#task#4).
AWS: 400 with __type and code 'NotFoundException' and message 'Requested resource not found: {<certificateName>}' — fixed text plus the requested name in braces.
Emulator: __type 'InvalidInputException', code 'UnsupportedOperation' and the Region sentence.
Why: the not-found case is masked by the Region refusal, so a client cannot distinguish 'already deleted' from 'wrong Region'.
Fix: with the gate removed, the DeleteCertificate handler must raise NotFoundException with AWS's message.
Traces: lightsail-certificate-alternative-name-count-limit#task#6.

## Evidence
Expected (recorded AWS) vs actual (emulator). The emulator's refusal body in causes 1, 3, 4, 5 and the code in 2 and 6 is always {code 'UnsupportedOperation', message 'Domain and distribution APIs are only available in the N. Virginia (us-east-1) Amazon Web Services Region. Please set your Amazon Web Services Region configuration to us-east-1 to create, view, or edit these resources.'}:
1. CreateCertificate — expected 200 {certificate:{certificateArn, certificateName, domainName, tags}, operations:[{operationType 'CreateCertificate', status 'Started', isTerminal false, location:{availabilityZone 'ALL', regionName <region>}}]}; got 400.
2. CreateCertificate (11 names) — expected 400 code 'InvalidInputException', message 'A maximum of 10 domain names are allowed per certificate.'; got 400 code 'UnsupportedOperation' with the Region sentence.
3. GetCertificates — expected 200 {certificates: []}; got 400.
4. GetCertificates — expected 200 with certificates[0].certificateDetail (domainValidationRecords per requested name, validationStatus 'PENDING_VALIDATION', eligibleToRenew 'INELIGIBLE', inUseResourceCount 0, issuerCA 'Amazon', keyAlgorithm 'RSA-2048'); got 400.
5. DeleteCertificate — expected 200 {operations:[{operationType 'DeleteCertificate', status 'Succeeded', isTerminal true, location.availabilityZone 'ALL'}]}; got 400.
6. DeleteCertificate (unknown name) — expected 400 {__type 'NotFoundException', code 'NotFoundException', message 'Requested resource not found: {<name>}'}; got {__type 'InvalidInputException', code 'UnsupportedOperation', Region sentence}.
Certificate and domain names in the recordings fill the templates. Smithy CreateCertificate's own documentation limits the us-east-1 rule to attaching a certificate to a distribution.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at a Region OTHER than us-east-1 (the fixtures use us-west-2).
2. Replay lightsail-certificate-alternative-name-count-limit (steps task#1..task#6), lightsail-certificate-lifecycle and lightsail-certificate-wildcard-alternative-name.
3. Or by hand: CreateCertificate(certificateName=<n>, domainName=<n>.example.com) — 400 UnsupportedOperation instead of 200; GetCertificates() — 400 instead of 200 with []; CreateCertificate with 10 subjectAlternativeNames plus the domain name — the alt-name limit refusal never appears; DeleteCertificate for an existing and for an unknown name.
