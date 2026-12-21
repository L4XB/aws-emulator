Issue-Source: trace-sweep-divergence
Issue-Trace: s3-website-and-cors-empty-doubled-and-unknown-elements
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-website-and-cors-empty-doubled-and-unknown-elements s3-website-index-error-and-redirect-all-documents s3-website-routing-rule-status-code-ranges s3-acl-grant-sets-and-documents s3-object-acls list-directory-buckets-page-size-bounds s3-directory-bucket-delimiter-session-mode-and-token-refusals s3-complete-multipart-checksum-type-declared-at-create s3-multipart-part-number-bounds-and-completion-documents s3-versioning-and-listing-5 s3-versioning-and-listing-6
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetBucketCors|2xx->2xx|$.CORSConfiguration.CORSRule
Issue-Key: s3|GetBucketWebsite|2xx->2xx|$.WebsiteConfiguration.RedirectAllRequestsTo.HostName
Issue-Key: s3|GetBucketWebsite|2xx->2xx|$.WebsiteConfiguration.RoutingRules.RoutingRule.Condition.HttpErrorCodeReturnedEquals
Issue-Key: s3|GetObjectAcl|2xx->2xx|$.AccessControlPolicy.AccessControlList.Grant[*].Permission
Issue-Key: s3|ListDirectoryBuckets|2xx->2xx|$.ListAllMyDirectoryBucketsResult.Buckets
Issue-Key: s3|CreateMultipartUpload|4xx->2xx|$.Error
Issue-Key: s3|CreateMultipartUpload|4xx->2xx|status
Issue-Key: s3|PutBucketVersioning|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketVersioning|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 serves stored configuration and ACL documents back altered

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBucketCors

## Description
Seven net-new causes with one root: what the emulator stores for a configuration/ACL write is not what it serves on the matching read, and the ACL state is not enforced. S3 models no errors; the document shapes (CORSRule, AccessControlPolicy, WebsiteConfiguration) are modeled and are cited where they fix an element name. Statuses and messages below come from the recorded responses.

Cause 1 of 7: GetBucketCors after a PutBucketCors that replaced an earlier configuration. AWS serves the configuration the last write submitted — a single CORSRule with the submitted ID/AllowedOrigin/AllowedMethod. Emulator serves two rules left over from the earlier write (both with the earlier ID). Fix: PutBucketCors must replace, not append, the bucket's CORS state. Traces: s3-website-and-cors-empty-doubled-and-unknown-elements#task#15.

Cause 2 of 7: GetBucketWebsite after a RedirectAllRequestsTo write. AWS returns RedirectAllRequestsTo.HostName exactly as submitted. Emulator returns it empty. Fix: PutBucketWebsite document storage. Traces: s3-website-index-error-and-redirect-all-documents#task#15.

Cause 3 of 7: GetBucketWebsite of a routing rule. AWS returns the Condition.HttpErrorCodeReturnedEquals the write submitted. Emulator returns a different code ('599' where '400' was stored) — a later/other rule's value. Fix: website routing-rule storage and read. Traces: s3-website-routing-rule-status-code-ranges#task#33.

Cause 4 of 7: GetObjectAcl after a grant-set write. AWS returns each Grant with the Permission it was granted (Smithy: Permission enum FULL_CONTROL|WRITE|WRITE_ACP|READ|READ_ACP). Emulator returns the grants with their permissions transposed between entries, so grantee-to-permission mapping is wrong. Fix: ACL grant storage/serialisation order. Traces: s3-acl-grant-sets-and-documents#task#31 (+1 step).

Cause 5 of 7: ListDirectoryBuckets after directory buckets were created. AWS returns ListAllMyDirectoryBucketsResult.Buckets with one <Bucket> per bucket carrying BucketArn, Name and CreationDate. Emulator returns an empty element, so no directory bucket is listed. Fix: ListDirectoryBuckets must read directory-bucket state. Traces: list-directory-buckets-page-size-bounds#task#5 (+1 step).

Cause 6 of 7: CreateMultipartUpload carrying ACL grants against a bucket whose ownership setting disallows ACLs. AWS: 400 'AccessControlListNotSupported', 'The bucket does not allow ACLs'. Emulator: 200, the upload is created. Fix: CreateMultipartUpload must consult the bucket's object-ownership state. Traces: s3-acl-grant-sets-and-documents#task#17 (+2 steps).

Cause 7 of 7: PutBucketVersioning that the caller is not permitted to perform. AWS: 403 'AccessDenied'. Emulator: 400 'InvalidRequest'. Fix: PutBucketVersioning authorisation verdict. Traces: s3-versioning-and-listing-5#task#19 (+1 step).

Why: a client that writes a configuration and reads it back to confirm sees a different document, so convergence loops (CDK/Terraform-style diff-and-apply) never settle and keep rewriting; an ACL read reports the wrong principal holds a permission; and no directory bucket is ever visible to a lister.

## Evidence
Seven mismatch clusters (expected -> actual):
1. s3-website-and-cors-empty-doubled-and-unknown-elements#task#15 GetBucketCors 200/200: CORSRule {ID 'only', AllowedOrigin '*', AllowedMethod 'PUT'} -> two 'dup' rules from the previous write.
2. s3-website-index-error-and-redirect-all-documents#task#15 GetBucketWebsite: RedirectAllRequestsTo.HostName 'www.example.com' -> ''.
3. s3-website-routing-rule-status-code-ranges#task#33: Condition.HttpErrorCodeReturnedEquals '400' -> '599'.
4. s3-acl-grant-sets-and-documents#task#31 GetObjectAcl: Grant[0].Permission READ -> FULL_CONTROL, Grant[1].Permission FULL_CONTROL -> READ (2 steps).
5. list-directory-buckets-page-size-bounds#task#5 ListDirectoryBuckets: Buckets with two Bucket entries -> '' (2 steps).
6. s3-acl-grant-sets-and-documents#task#17 CreateMultipartUpload: 400 AccessControlListNotSupported -> 200 (3 steps).
7. s3-versioning-and-listing-5#task#19 PutBucketVersioning: 403 AccessDenied -> 400 InvalidRequest (2 steps).

## Steps to Reproduce
Replay the listed fixture steps. Equivalently: PUT a CORS configuration twice with different rule sets and GET ?cors (the first write's rules are still present); or PUT a website configuration with RedirectAllRequestsTo and GET ?website (HostName comes back empty).
