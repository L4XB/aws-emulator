Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings
Issue-Key: acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings|run#30|AssertionError|assert warned == {
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# acm__apigateway__route53__s3: a REGIONAL custom domain whose mutualTlsAuthentication truststore holds an expired CA reports no truststoreWarnings at all — GetDomainName returns mutualTlsAuthentication with only truststoreUri

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
One net-new root cause (Cause 1 of 1). Failing check: acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings.

Cause 1 of 1: API Gateway (REST, v1) never reports truststore validation warnings for a custom domain name whose mutual-TLS truststore object contains an invalid (expired) CA certificate.

AWS:      Smithy (com.amazonaws.apigateway): MutualTlsAuthentication.truststoreWarnings — 'A list of warnings that API Gateway returns while processing your truststore. Invalid certificates produce warnings. Mutual TLS is still enabled, but some clients might not be able to access your API.' CreateDomainName/UpdateDomainName accept mutualTlsAuthentication.truststoreUri pointing at an S3 PEM bundle; once the domain reaches domainNameStatus AVAILABLE, GetDomainName returns mutualTlsAuthentication containing BOTH truststoreUri and a non-empty truststoreWarnings entry naming each invalid CA. The recorded warning for an expired CA has the form '<CA subject DN>->Certificate has expired' — the fixed text is '->Certificate has expired' and the variable part is the subject DN of the offending certificate in the uploaded bundle (in the recording, 'CN=stale-<label>', where the label is a per-run generated name and is NOT part of the contract). A truststore whose CAs are all valid returns mutualTlsAuthentication with truststoreUri and NO truststoreWarnings member. The call succeeds (HTTP 200) in both cases; this is not an error path.
Emulator: GetDomainName on the AVAILABLE domain returns mutualTlsAuthentication == {'truststoreUri': 's3://<bucket>/mixed.pem'} — the truststoreWarnings member is absent entirely even though the referenced PEM bundle contains an expired CA. The emulator evidently stores truststoreUri verbatim and never parses the referenced S3 object, so no CA is ever classified as invalid.
Why:      a client that uploads a truststore and then reads the domain back to find out whether API Gateway accepted every CA in it is told, indistinguishably, that the bundle is clean. Operators use truststoreWarnings as the only signal that some clients will be unable to complete mutual TLS; with the member never emitted, a broken or expired truststore looks identical to a good one and the check that distinguishes the two cannot be satisfied.
Fix:      the API Gateway CreateDomainName/UpdateDomainName/GetDomainName handlers and their domain-name state: the truststore referenced by mutualTlsAuthentication.truststoreUri must be fetched and its PEM entries validated when the domain is brought to AVAILABLE, with one truststoreWarnings entry per invalid CA serialized into the mutualTlsAuthentication structure of the GetDomainName/CreateDomainName responses (and the member omitted when no CA is invalid).
Related, NOT covering: open issues 20261122T205312Z-acm-apigateway-s3-a-regional-custom-domain-with.md and 20261208T202905Z-acm-apigateway-s3-getdomainname-publishes-regionaldomainname-as-an.md are about the mTLS handshake never being enforced and about the unserved regionalDomainName host, both under a different service heading; neither fixes the missing truststoreWarnings member, and the replay did not report this check as OWNED.
Traces:   acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings.

## Evidence
Check acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false — the emulator served the apigateway calls).

Actual (emulator):
  File "check_acm__apigateway__route53__s3_rest_mtls_exposes_client_cert_context_and_truststore_warnings.py", line 278, in run
    assert warned == {
  AssertionError: an expired CA in the truststore must be named in truststoreWarnings, got {'truststoreUri': 's3://sim2real-behav-mtls-b7d3bd82af53/mixed.pem'}

What the check does (abridged):
  apigw.create_domain_name(domainName=domain, regionalCertificateArn=cert_arn, securityPolicy='TLS_1_2',
                           endpointConfiguration={'types': ['REGIONAL']},
                           mutualTlsAuthentication={'truststoreUri': f's3://{bucket}/mixed.pem'})
  warned = <GetDomainName once domainNameStatus == 'AVAILABLE'>['mutualTlsAuthentication']
  assert warned == {'truststoreUri': mixed_uri,
                    'truststoreWarnings': ['CN=stale-<label>->Certificate has expired']}

Expected (AWS): mutualTlsAuthentication carries truststoreUri plus truststoreWarnings with one entry per invalid CA in the bundle; for the expired CA the entry is '<that CA's subject DN>->Certificate has expired'. The bucket name, the generated CN label and the region are per-run values; the requirement is that the member is present and names the invalid CA. After the truststore is replaced by one holding only valid CAs, mutualTlsAuthentication must read back as {'truststoreUri': <new uri>} with no truststoreWarnings member.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. Upload a PEM bundle to S3 that concatenates one valid CA certificate and one expired CA certificate (key 'mixed.pem').
3. Request an ACM certificate for a domain in a hosted zone and CreateDomainName with endpointConfiguration types=[REGIONAL], regionalCertificateArn=<that cert>, mutualTlsAuthentication={'truststoreUri': 's3://<bucket>/mixed.pem'}.
4. Poll GetDomainName until domainNameStatus is AVAILABLE and read mutualTlsAuthentication.
5. Observe {'truststoreUri': 's3://<bucket>/mixed.pem'} — no truststoreWarnings member.
6. Expected: truststoreWarnings is present with one entry per invalid CA, '<CA subject DN>->Certificate has expired' for the expired one; replacing the truststore with a bundle of valid CAs then reads back with no truststoreWarnings member.
7. Re-replay acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings to confirm the fix.
