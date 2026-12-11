Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-auto-snapshot-add-on lightsail-disk-created-at-epoch-seconds lightsail-disk-snapshot-restore-lifecycle lightsail-disk-tag-resource-merge-and-overwrite lightsail-bucket-created-at-epoch-seconds lightsail-bucket-instance-access-grant-and-revoke lightsail-key-pair-untag-resource lightsail-static-ip-account-listing-membership lightsail-static-ip-attach-detach-instance lightsail-key-pair-created-at-epoch-seconds
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDisk|2xx->2xx|$.disk.supportCode
Issue-Key: lightsail|GetBuckets|2xx->2xx|$.buckets[*].supportCode
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-fb5376c1"].supportCode
Issue-Key: lightsail|GetKeyPair|2xx->2xx|$.keyPair.supportCode
Issue-Key: lightsail|GetStaticIp|2xx->2xx|$.staticIp.supportCode
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.bucket.supportCode
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.operations[*].errorCode
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.operations[*].errorDetails
Issue-Key: lightsail|CreateBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|GetBuckets|2xx->2xx|$.buckets[*].resourcesReceivingAccess
Issue-Key: lightsail|GetKeyPair|2xx->2xx|$.keyPair.fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-b1198e5e"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-b1198e5e"].supportCode
Issue-Key: lightsail|CreateKeyPair|2xx->2xx|$.keyPair.supportCode
Issue-Related: 20261207T140511Z-lightsail-createkeypair-publickeybase64-is-not-base64-the-openssh.md
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail resource reads publish an emulator-minted supportCode, fingerprint and empty access list

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDisk

## Description
10 net-new causes sharing ONE fault: every Lightsail resource read publishes supportCode as the string '<12-digit account id>/<uuid>', which is not the shape AWS's support code has, and the same minting shortcut produces an off-shape key-pair fingerprint. Smithy: supportCode is documented on Bucket, Disk, DiskSnapshot, KeyPair, Alarm, Domain, RelationalDatabase and LoadBalancerTlsCertificate as 'The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information' — it is an OPAQUE support-lookup code, not a composition of the caller's account id and the resource's own uuid. The fixtures assert its SHAPE (not a literal value) and every read fails that assertion. Two clusters carry a second member each (see causes 7 and 9). A fixer must close all 10 causes below before submitting.

Cause 1 of 10: GetDisk (lightsail-disk-and-snapshot-listing-lifecycle, task#3; this cluster also covers 8 further steps across lightsail-disk-auto-snapshot-add-on, lightsail-disk-created-at-epoch-seconds, lightsail-disk-snapshot-restore-lifecycle and lightsail-disk-tag-resource-merge-and-overwrite).
AWS: disk.supportCode is an opaque support code whose shape the recording fixes; it does not embed the account id and the resource uuid.
Emulator: '<account id>/<resource uuid>' — the account prefix and the resource's own identifier concatenated.
Why: a client that stores or displays the support code records a value in the wrong form, and anything that parses it (or treats it as account-independent) breaks; it also leaks the resource's internal uuid into a field AWS does not key that way.
Fix: the support-code minting helper in the service's state module (used by every resource record) must produce AWS's opaque code shape, and the read projections must serve it.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#3.

Cause 2 of 10: GetBuckets (lightsail-bucket-created-at-epoch-seconds, task#2; cluster also covers lightsail-bucket-instance-access-grant-and-revoke#task#8).
AWS/Emulator/Fix: as cause 1 on buckets[].supportCode (Smithy Bucket.supportCode, NonEmptyString).
Traces: lightsail-bucket-created-at-epoch-seconds#task#2.

Cause 3 of 10: GetDisks (lightsail-disk-created-at-epoch-seconds, task#4).
AWS/Emulator/Fix: as cause 1 on the listed disk's supportCode.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 4 of 10: GetKeyPair (lightsail-key-pair-untag-resource, task#4).
AWS/Emulator/Fix: as cause 1 on keyPair.supportCode (Smithy KeyPair.supportCode).
Traces: lightsail-key-pair-untag-resource#task#4.

Cause 5 of 10: GetStaticIp (lightsail-static-ip-account-listing-membership, task#2; cluster also covers lightsail-static-ip-attach-detach-instance#task#7 and #task#10).
AWS/Emulator/Fix: as cause 1 on staticIp.supportCode.
Traces: lightsail-static-ip-account-listing-membership#task#2.

Cause 6 of 10: CreateBucket (lightsail-bucket-created-at-epoch-seconds, task#1).
AWS: the create response's bucket.supportCode has the opaque shape, and its operations[0] carries errorCode '', errorDetails '' and operationDetails.
Emulator: the '<account>/<uuid>' support code AND all three operation members absent.
Fix: the CreateBucket handler (support-code helper plus the Operation builder).
Traces: lightsail-bucket-created-at-epoch-seconds#task#1.

Cause 7 of 10: GetBuckets after a resource-access grant (lightsail-bucket-instance-access-grant-and-revoke, task#6; cluster also covers task#10).
AWS: supportCode as above, and resourcesReceivingAccess is ABSENT when no Lightsail resource has been granted access (Smithy Bucket.resourcesReceivingAccess, AccessReceiverList — 'An array of objects that describe Lightsail instances that have access to the bucket').
Emulator: the wrong support code, and resourcesReceivingAccess is served as an empty list.
Why: a client that tests for the member's presence to decide whether any instance has bucket access sees an empty list where AWS omits the member, inverting the 'never granted' signal.
Fix: the GetBuckets projection must omit resourcesReceivingAccess when the list is empty.
Traces: lightsail-bucket-instance-access-grant-and-revoke#task#6.

Cause 8 of 10: GetKeyPair reading back a created key pair (lightsail-key-pair-created-at-epoch-seconds, task#2).
AWS: keyPair.fingerprint is the RSA fingerprint of the key (Smithy KeyPair.fingerprint, target Base64 — 'The RSA fingerprint of the key pair'), whose shape the recording fixes; supportCode as above.
Emulator: a colon-separated hex MD5 digest and the '<account>/<uuid>' support code.
Why: a client that compares the reported fingerprint with the fingerprint it computes from the public key it holds never matches, so key identity cannot be verified.
Fix: the key-pair record in state (written by CreateKeyPair/ImportKeyPair) must store the fingerprint in the modelled Base64 form.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#2.

Cause 9 of 10: GetKeyPairs (same fixture, task#3).
AWS/Emulator/Fix: as cause 8 on the listed key pair's fingerprint and supportCode.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

Cause 10 of 10: CreateKeyPair (same fixture, task#1).
AWS: the create response's keyPair.supportCode has the opaque shape.
Emulator: '<account>/<uuid>'. (The same step also diverges on publicKeyBase64; that facet is already filed as 20261207T140511Z-lightsail-createkeypair-publickeybase64-is-not-base64-the-openssh.md and this issue does not re-file it — the supportCode cause is net-new and this replay key is not carried by that issue.)
Fix: the CreateKeyPair handler's support-code helper.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#1.

## Evidence
All 10 clusters are HTTP 200 vs 200 body mismatches; the fixtures assert the member's SHAPE, which the emulator's value fails:
1. GetDisk — $.disk.supportCode: shape assertion failed, got '000000000000/00650a3a-e89c-dae8-d9f0-ec312e50aaec' (that run's account id and disk uuid).
2. GetBuckets — $.buckets[0].supportCode: got '000000000000/294e29dc-3724-c5c2-83bf-973e86c43225'.
3. GetDisks — $.disks[name=...].supportCode: got '000000000000/e7c1b51f-c207-af79-8493-2cc5236e496a'.
4. GetKeyPair — $.keyPair.supportCode: got '000000000000/b1b8ea4a-4a11-3d24-6362-b5de6e9c9486'.
5. GetStaticIp — $.staticIp.supportCode: got '000000000000/7049a4fa-5dc0-86b2-5624-8961bdd3a8f4'.
6. CreateBucket — $.bucket.supportCode same form; $.operations[0].errorCode expected '', got None; errorDetails expected '', got None; operationDetails expected a value, got None.
7. GetBuckets (access grant) — supportCode same form; $.buckets[0].resourcesReceivingAccess expected absent (None), got [].
8. GetKeyPair — $.keyPair.fingerprint shape assertion failed, got 'e8:dc:7d:a9:86:2e:25:6c:bb:db:78:b2:85:50:77:5e'; supportCode same form.
9. GetKeyPairs — same two members on the listed key pair.
10. CreateKeyPair — $.keyPair.supportCode same form.
The literal ids above are per-run values; the requirement is the shape of supportCode and fingerprint and the omission of an empty resourcesReceivingAccess.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the fixtures/steps under Traces.
3. Or by hand: CreateDisk/CreateBucket/CreateKeyPair/AllocateStaticIp, then GetDisk/GetDisks/GetBuckets/GetKeyPair/GetKeyPairs/GetStaticIp and read supportCode — every value is '<account id>/<resource uuid>'. On the key pair compare fingerprint with the RSA fingerprint of the returned public key. On a bucket with no SetResourceAccessForBucket grant, check whether resourcesReceivingAccess is present (it is, as []).
