Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__elb.classic-https-listener-with-an-ecdsa-acm-certificate-rejected acm__elb.classic-listener-certificate-arn-of-another-region-rejected acm__elb.classic-https-listener-without-a-policy-gets-the-default-security-policy acm__elb.acm-import-of-der-encoded-certificate-rejected-while-its-pem-form-backs-a-classic-listener acm__elb.classic-listener-certificate-swap-moves-acm-in-use-by acm__elb.classic-listener-swap-to-a-deleted-acm-certificate-rejected acm__elb.classic-listener-switch-to-an-rsa-4096-acm-certificate-rejected acm__elb.removing-the-classic-https-listener-releases-its-acm-certificate-for-deletion
Issue-Key: acm__elb.classic-https-listener-with-an-ecdsa-acm-certificate-rejected|_rejection#16|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {result!r}")
Issue-Key: acm__elb.classic-listener-certificate-arn-of-another-region-rejected|_refusal#21|AssertionError|raise AssertionError(f"the call was accepted, expected a refusal: {answer!r}")
Issue-Key: acm__elb.classic-https-listener-without-a-policy-gets-the-default-security-policy|run#18|AssertionError|assert https["PolicyNames"] == [_DEFAULT_POLICY], (
Issue-Key: acm__elb.acm-import-of-der-encoded-certificate-rejected-while-its-pem-form-backs-a-classic-listener|_repeat_until#30|Timeout|time.sleep(2.0)
Issue-Key: acm__elb.classic-listener-certificate-swap-moves-acm-in-use-by|_poll#13|Timeout|time.sleep(2.0)
Issue-Key: acm__elb.classic-listener-swap-to-a-deleted-acm-certificate-rejected|_settle#12|Timeout|time.sleep(2.0)
Issue-Key: acm__elb.classic-listener-switch-to-an-rsa-4096-acm-certificate-rejected|_poll#14|Timeout|time.sleep(2.0)
Issue-Key: acm__elb.removing-the-classic-https-listener-releases-its-acm-certificate-for-deletion|_wait_for#15|Timeout|time.sleep(2.0)
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__elb: classic HTTPS listeners accept certificates AWS refuses, carry no default security policy, and never appear in ACM InUseBy (4 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancerListeners

## Description
Four independent root causes in the Classic Load Balancer / ACM pairing. All four must be closed before this issue is submitted.

Cause 1 of 4: an HTTPS listener naming an ACM certificate a classic load balancer cannot use is accepted.
AWS: recorded behavior only (documented at elasticloadbalancing/classic elb-update-ssl-cert). A classic listener refuses a certificate the load balancer cannot serve — an ECDSA (EC_prime256v1) ACM certificate — with HTTP 400 CertificateNotFound "Server Certificate not found for the key: <SSLCertificateId>": fixed text "Server Certificate not found for the key: " plus the ARN from the request. The listener is not added and ACM lists no user of the refused certificate. An RSA-2048 certificate on the same port is accepted.
Emulator: CreateLoadBalancerListeners returns HTTP 200 and the ECDSA listener is created.
Why: a client builds a listener real AWS would reject and only discovers it at handshake time; the CertificateNotFound signal that tells it to import an RSA certificate never arrives.
Fix: the SSLCertificateId resolution in the elb CreateLoadBalancerListeners / SetLoadBalancerListenerSSLCertificate handlers (key-type eligibility).
Traces: acm__elb.classic-https-listener-with-an-ecdsa-acm-certificate-rejected.

Cause 2 of 4: an SSLCertificateId naming another Region's ACM certificate is accepted.
AWS: recorded behavior only. A certificate exists only in the Region it was imported to, so a listener naming the same certificate's ARN rewritten to another Region is refused HTTP 400 CertificateNotFound "Server Certificate not found for the key: <foreign arn>"; the listener is not added and ACM lists no user of the local certificate. The identical listener with the local ARN is then accepted.
Emulator: the call is accepted with HTTP 200.
Why: a cross-Region ARN silently "works", hiding a configuration error that fails on AWS.
Fix: the Region check when resolving SSLCertificateId in the elb listener handlers.
Traces: acm__elb.classic-listener-certificate-arn-of-another-region-rejected.

Cause 3 of 4: an HTTPS listener created without a policy carries no security policy.
AWS: recorded behavior only. A classic HTTPS listener created without naming a policy is given the current default predefined security policy, and DescribeLoadBalancerPolicies/the listener's PolicyNames report it (the recording shows ELBSecurityPolicy-2016-08).
Emulator: the listener's policy list reads [] — no default policy is attached.
Whey: a client that reads back the listener to learn which ciphers it negotiates sees nothing, and a policy swap has no baseline to replace.
Why: a client that reads back the listener to learn which ciphers it negotiates sees nothing, and a policy swap has no baseline to replace.
Fix: listener creation in the elb crate — apply the default predefined security policy when the request names none.
Traces: acm__elb.classic-https-listener-without-a-policy-gets-the-default-security-policy.

Cause 4 of 4: ACM's InUseBy never lists a classic load balancer, so every in-use scenario runs out its budget.
AWS: recorded behavior only (acm/gs-acm-delete and the classic listener docs). Once a classic HTTPS listener names an ACM certificate, DescribeCertificate(CertificateArn).InUseBy lists exactly that load balancer's ARN (arn:<partition>:elasticloadbalancing:<region>:<account>:loadbalancer/<name>); DeleteCertificate is then refused ResourceInUseException, swapping the listener's certificate moves the load balancer from the old certificate's InUseBy to the new one's, and deleting the listener empties InUseBy so the delete succeeds.
Emulator: five checks that wait on exactly this linkage never see InUseBy change and are killed at the 60 s check budget with no verdict. Hypothesis: ACM state records no user for a classic ELB listener, so InUseBy stays [] forever and every poll for it is unbounded.
Why: the whole certificate-in-use protection is absent — a certificate a live listener serves can be deleted — and no client can observe which load balancers use a certificate.
Fix: the ACM in-use linkage written when an elb listener names a certificate (and released when the listener is removed), in the elb/acm crates' shared state.
Traces: acm__elb.acm-import-of-der-encoded-certificate-rejected-while-its-pem-form-backs-a-classic-listener, acm__elb.classic-listener-certificate-swap-moves-acm-in-use-by, acm__elb.classic-listener-swap-to-a-deleted-acm-certificate-rejected, acm__elb.classic-listener-switch-to-an-rsa-4096-acm-certificate-rejected, acm__elb.removing-the-classic-https-listener-releases-its-acm-certificate-for-deletion.

## Evidence
Cause 1 — 'the request was accepted where a refusal was expected: {ResponseMetadata: {HTTPStatusCode: 200}}'; expected ('CertificateNotFound', 'Server Certificate not found for the key: <ecdsa certificate arn>').
Cause 2 — 'the call was accepted, expected a refusal: {ResponseMetadata: {HTTPStatusCode: 200}}'; expected ('CertificateNotFound', 'Server Certificate not found for the key: <foreign-region arn>').
Cause 3 — 'the HTTPS listener created without a policy carries [], expected [\'ELBSecurityPolicy-2016-08\']'.
Cause 4 — five checks report 'Error: Check timed out after 60.0s'; each of them polls DescribeCertificate(...).InUseBy for the load balancer ARN (helpers _users_of/_in_use_by/_holders/_in_use) and never observes it populate or empty.

## Steps to Reproduce
1. ImportCertificate an EC_prime256v1 and an RSA-2048 certificate; CreateLoadBalancer with an HTTPS listener on the RSA one; CreateLoadBalancerListeners on port 8443 naming the ECDSA ARN — observe HTTP 200 instead of CertificateNotFound (cause 1).
2. CreateLoadBalancerListeners naming the same certificate's ARN with its Region field rewritten to another Region (cause 2).
3. Create a classic HTTPS listener without naming a policy and read the listener's PolicyNames / DescribeLoadBalancerPolicies (cause 3).
4. Attach an ACM certificate to a classic HTTPS listener and poll acm DescribeCertificate(CertificateArn).InUseBy for the load balancer's ARN; then swap the certificate and delete the listener and poll again (cause 4).
