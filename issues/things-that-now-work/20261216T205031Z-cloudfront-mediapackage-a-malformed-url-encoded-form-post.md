Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__mediapackage.field-level-encryption-malformed-form-body-rejected
Issue-Key: cloudfront__mediapackage.field-level-encryption-malformed-form-body-rejected|run#10|AssertionError|assert (status, headers.get("server")) == (400, "CloudFront"), (
Issue-Finder-Service: com.amazonaws.mediapackage#MediaPackage
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.mediapackage#MediaPackage
Issue-Commit: 3c64131a688d48aab3d37526ee6d246f9cf01a72

# cloudfront__mediapackage: a malformed URL-encoded form POST through a field-level-encryption behavior is answered 403 with no Server header instead of CloudFront's 400 from the edge

> _Note: this issue was identified against the code base at commit `3c64131a688d48aab3d37526ee6d246f9cf01a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: with field-level encryption configured for `application/x-www-form-urlencoded` bodies on a cache behavior, the emulator's edge refuses a POST whose form body is malformed with HTTP 403 and no `Server` response header, where CloudFront answers HTTP 400 and identifies itself with `Server: CloudFront`.

  AWS: recorded behavior only — the CloudFront Smithy model describes only the control plane (CreateDistribution / CreateFieldLevelEncryptionConfig / CreateFieldLevelEncryptionProfile and the FieldLevelEncryptionId member of a cache behavior) and says nothing about data-plane status codes. The documented edge behavior (https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/field-level-encryption.html) and the recording agree: when a behavior carries a FieldLevelEncryptionId whose ContentTypeProfileConfig maps `application/x-www-form-urlencoded` to a profile, the edge must PARSE the form body in order to encrypt the configured field patterns. A body it cannot parse (an invalid percent-escape such as `card=%ZZ11`) is a bad request, so the edge terminates the request itself with status 400 and the response carries `Server: CloudFront` — the fixed marker that tells the client the EDGE, not the origin, produced the answer. A well-formed form POST to the same path is encrypted and forwarded to the origin, which is what the same check observed working (the well-formed POST was answered by the origin, with a `Server` other than `CloudFront`).
  Emulator: the malformed form POST is answered 403 and the response carries no `Server` header at all. The status class is wrong (403 Forbidden claims an authorization refusal where AWS reports a malformed request), and nothing in the response attributes it to the edge.
  Why: a client distinguishes "my request body was bad, fix and resend" (4xx 400 from the edge) from "I am not allowed through" (403) and from "the origin answered" (no CloudFront Server header). Against this emulator a client validating its field-level-encryption integration sees an authorization failure and will go hunting for credentials, signed URLs or an origin access control problem that does not exist; and because the answer carries no `Server: CloudFront`, a client that routes edge-generated errors differently from origin-generated ones (retry, alarm, log) misclassifies every such refusal as coming from the origin.
  Fix: the CloudFront edge data-plane request pipeline — the field-level-encryption stage that resolves the behavior's FieldLevelEncryptionId and its ContentTypeProfileConfig and encrypts the matched field patterns. It must, on a body it cannot parse for the mapped content type, terminate the request with 400 and emit the standard edge response headers (`Server: CloudFront`) rather than falling through to a generic 403 with no edge identification.
  Traces: cloudfront__mediapackage.field-level-encryption-malformed-form-body-rejected.

The open CloudFront issue 20261208T143102Z-cloudfront-reopens-field-level-encryption-forwarding-flag-profile.md concerns the field-level-encryption CONTROL plane (the forwarding flag, profile delete and the malformed-profile-id refusal) and does not cover this edge data-plane status/header divergence.

## Evidence
Expected: `(status, headers["server"]) == (400, "CloudFront")` for a POST of `card=%ZZ11&name=sim2real` to a path on a Deployed distribution whose DefaultCacheBehavior sets FieldLevelEncryptionId to a config mapping `application/x-www-form-urlencoded` to a profile with FieldPatterns ["card"].
Actual (replay assertion): "the malformed form POST answered 403 from server None, expected 400 from the edge ('')" — HTTP 403, no `Server` header, empty body.
Control in the same check: the WELL-FORMED POST `card=4111111111111111&name=sim2real` to the same URL was answered by the origin (its `server` header is not `CloudFront`), so the edge is serving and only the malformed-body path diverges.

## Steps to Reproduce
1. Create a MediaPackage channel and origin endpoint to act as the custom origin (origin host + path).
2. cloudfront CreatePublicKey, then CreateFieldLevelEncryptionProfile with EncryptionEntities[0] = {PublicKeyId, ProviderId, FieldPatterns: ["card"]}.
3. CreateFieldLevelEncryptionConfig with ContentTypeProfileConfig.ForwardWhenContentTypeIsUnknown=true and ContentTypeProfiles[0] = {Format: "URLEncoded", ProfileId, ContentType: "application/x-www-form-urlencoded"}.
4. CreateDistributionWithTags over the MediaPackage origin whose DefaultCacheBehavior allows POST and sets FieldLevelEncryptionId to that config id; wait for Status == Deployed.
5. POST `card=4111111111111111&name=sim2real` with Content-Type: application/x-www-form-urlencoded to the distribution's domain + path — it reaches the origin (control).
6. POST `card=%ZZ11&name=sim2real` to the same URL. Observe 403 with no `Server` header; AWS answers 400 with `Server: CloudFront`.
