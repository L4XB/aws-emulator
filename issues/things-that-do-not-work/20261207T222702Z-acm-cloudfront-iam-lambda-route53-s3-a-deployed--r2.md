Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudfront__iam__lambda__route53__s3.cloudfront-alternate-domain-serves-its-acm-certificate-and-signed-content
Issue-Key: acm__cloudfront__iam__lambda__route53__s3.cloudfront-alternate-domain-serves-its-acm-certificate-and-signed-content|_poll_https#39|TimeoutError|raise TimeoutError(f"{description}: the run budget ended first; not graded")
Issue-Commit: 3fe99137d06e66bb493c1a24dc84c7b0d2a5428a

# acm__cloudfront__iam__lambda__route53__s3: a Deployed distribution's alternate domain name serves nothing at its published edge, so the MissingKey refusal, the ACM viewer certificate and the signed-URL fetch are all unreachable

> _Note: this issue was identified against the code base at commit `3fe99137d06e66bb493c1a24dc84c7b0d2a5428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: a distribution that has reached Deployed, holds an alternate domain name (CNAME) with an issued ACM viewer certificate and a TrustedKeyGroups default cache behaviour never answers an HTTPS viewer request at the address it published, so none of the edge's signed-URL contract can be observed. Failing check: acm__cloudfront__iam__lambda__route53__s3.cloudfront-alternate-domain-serves-its-acm-certificate-and-signed-content.

AWS: CreateDistribution/GetDistribution return Distribution.DomainName — "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net" (Smithy: cloudfront CreateDistribution -> Distribution, member DomainName; http POST /2020-05-31/distribution, 201). Once Status is Deployed, that host accepts HTTPS on port 443 and, when the viewer presents SNI/Host of an alias listed in DistributionConfig.Aliases, serves the ACM certificate named by ViewerCertificate.ACMCertificateArn for that alias (SANs and subject CN = the alternate domain name). The edge data-plane responses themselves are not in the Smithy model — recorded behavior only: with DefaultCacheBehavior.TrustedKeyGroups.Enabled=true, a request carrying no signature is refused with HTTP 403 and CloudFront's XML error document whose fixed text is <Error><Code>MissingKey</Code><Message>Missing Key-Pair-Id query parameter or cookie value</Message></Error> (the only variable part AWS adds is the per-request RequestId element); the origin object is never returned on that path. A request whose query string carries a valid Policy/Signature/Key-Pair-Id triple for a public key in the associated key group is served 200 with the origin object's bytes, fetched from the private S3 origin through the OriginAccessControl.

Emulator: the control plane and DNS all succeed in this run — the certificate issues, the distribution reports Status Deployed with the alias and the ACM viewer certificate, and every name server of the zone now answers the A/AAAA alias to the distribution authoritatively (that stage is the one the open issue 20261117T134237Z-acm-cloudfront-iam-lambda-route53-s3-a-route-53-public-hosted-zone-s-delegated.md describes, and it is passed here, so that issue does not cover this). The next step then never completes: an HTTPS GET sent to the distribution's published DomainName with SNI and Host set to the alternate domain name is retried for the whole remaining budget without ever producing the accepted (403, MissingKey) answer, and the check aborts with, verbatim, `TimeoutError: the alternate domain name answering an unsigned request: the run budget ended first; not graded` raised from `_poll_https`. Because the poll never settles, the three assertions behind it are never reached either: that the served peer certificate's subjectAltName and subject CN are exactly the alternate domain name, that `GET /` is refused the same way, and that a signed URL for the alternate name returns the stored object bytes with 200.

Why: a client that deploys a CloudFront distribution with an alternate domain name and private, signed content gets an address it cannot use. Every viewer request hangs or fails at the transport instead of being answered 403 MissingKey (unsigned) or 200 with the object (signed), so signed-URL/key-group enforcement, the alternate-domain TLS identity and OAC-fronted private-origin delivery cannot be exercised at all; CDN integration tests built on this pattern time out rather than fail or pass.

Fix: the CloudFront edge data plane — the HTTPS listener that must be reachable on the authority published as Distribution.DomainName, its SNI/Host routing from an alias in DistributionConfig.Aliases to the distribution, the ACM viewer-certificate selection for that alias, the TrustedKeyGroups signature check that produces the 403 MissingKey error document, and the OAC-signed origin fetch for a validly signed request. This sits with the same unserved-edge family as the open issues 20261029T175823Z-cloudfront-10-more-divergences-the-edge-data-plane.md and 20261125T173623Z-cloudformation-cloudfront-s3-a-cloudformation-provisioned-distribution-publishes.md; neither carries this check's replay key.

Traces: acm__cloudfront__iam__lambda__route53__s3.cloudfront-alternate-domain-serves-its-acm-certificate-and-signed-content

## Evidence
Expected (AWS): after the distribution reaches Deployed, an HTTPS GET to the published Distribution.DomainName with SNI/Host = the alternate domain name returns HTTP 403 with a body containing <Code>MissingKey</Code> (fixed text; no origin bytes), over a certificate whose subjectAltName DNS entries and subject commonName are exactly that alternate domain name; the same request carrying a valid Policy/Signature/Key-Pair-Id for the key group's public key returns 200 with the object's stored bytes.

Actual (emulator): the poll over that GET never produces an accepted response and the check aborts, verbatim:
  TimeoutError: the alternate domain name answering an unsigned request: the run budget ended first; not graded
raised at `_poll_https` (check file line 273, called from line 595). The preceding stages all succeeded in the same run: ACM certificate issued and attached (ViewerCertificate.CertificateSource == "acm"), GetDistribution reports Aliases.Items == [the alternate name], Status Deployed, and every name server in the zone's delegation set answered the A and AAAA aliases for the name authoritatively (rcode 0, AA set, address records under the name itself, no CNAME). So the published edge address is handed out but serves no viewer request.

## Steps to Reproduce
1. route53: use a public hosted zone; acm (us-east-1): request and validate a certificate for <label>.<zone apex> via DNS validation until ISSUED.
2. s3: create a private bucket (all public access blocked) and PutObject key "object.txt".
3. cloudfront: CreatePublicKey with an RSA 2048 public key, CreateKeyGroup over it, CreateOriginAccessControl (type s3, SigningBehavior always, sigv4).
4. cloudfront: CreateDistribution with Aliases=[the name], ViewerCertificate={ACMCertificateArn, sni-only, TLSv1.2_2021}, one S3 origin carrying the OAC, DefaultCacheBehavior with CachePolicyId CachingDisabled, ViewerProtocolPolicy https-only and TrustedKeyGroups.Enabled=true naming the key group. Add the bucket policy allowing cloudfront.amazonaws.com with AWS:SourceArn = the distribution ARN.
5. route53: ChangeResourceRecordSets CREATE A and AAAA alias records for the name targeting the distribution's DomainName (HostedZoneId Z2FDTNDATAQYW2); wait INSYNC. Wait for the distribution Status == Deployed.
6. Open a TLS connection to the published Distribution.DomainName on port 443 with server_hostname = the alternate domain name and send `GET /object.txt HTTP/1.1` with Host = that name.
7. Observe: no answer is ever accepted — the request never returns 403 with <Code>MissingKey</Code>, and the poll runs out the budget. Expected: 403 + the MissingKey error document over a certificate whose SANs/CN are the alternate domain name; then a correctly signed URL for the same path returns 200 with the object's bytes.
