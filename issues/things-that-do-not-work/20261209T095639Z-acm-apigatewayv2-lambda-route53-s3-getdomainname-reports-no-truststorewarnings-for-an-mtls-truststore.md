Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context
Issue-Key: acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context|run#30|AssertionError|assert warned == {
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# GetDomainName reports no TruststoreWarnings for an mTLS truststore that contains an expired CA

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: the mutual-TLS truststore of an HTTP API custom domain is accepted without reporting the certificates API Gateway could not use.

AWS: when a domain name is configured with MutualTlsAuthentication.TruststoreUri, API Gateway validates every certificate in the PEM bundle and reports each one it will not trust in MutualTlsAuthentication.TruststoreWarnings, a list of strings naming the offending certificates (Smithy: apigatewayv2 MutualTlsAuthentication members TruststoreUri, TruststoreVersion, TruststoreWarnings). An expired CA in the bundle is a warning: the domain still comes up, and GetDomainName/CreateDomainName echo the warning so the operator can see that a client signed by that CA will not be admitted.
Emulator: GetDomainName answers with TruststoreWarnings: [] for a bundle holding an expired CA - the truststore is reported as entirely usable.
Why: an operator cannot tell that part of the truststore was rejected; the mTLS handshake then fails for clients whose CA the service silently dropped, with nothing in the control plane to explain it.
Fix: the apigatewayv2 domain-name handler's truststore validation (the code that parses the PEM bundle fetched from the TruststoreUri and fills MutualTlsAuthentication.TruststoreWarnings).
Traces: the failing check below.

## Evidence
Check acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context:

AssertionError: an expired CA in the truststore must be named in TruststoreWarnings, got {'TruststoreUri': 's3://<bucket>/mixed.pem', 'TruststoreWarnings': []}

Expected: MutualTlsAuthentication.TruststoreWarnings non-empty, naming the expired certificate in the bundle (the bundle object key and bucket are per-run values; the requirement is that the expired CA is named).

## Steps to Reproduce
1. Put a PEM bundle in S3 that contains one valid CA and one expired CA.
2. Create an apigatewayv2 HTTP API, then CreateDomainName with DomainNameConfigurations (ACM certificate) and MutualTlsAuthentication.TruststoreUri pointing at that object.
3. Call GetDomainName and read MutualTlsAuthentication.TruststoreWarnings.
4. Observe an empty list; AWS lists the expired certificate as a warning.
