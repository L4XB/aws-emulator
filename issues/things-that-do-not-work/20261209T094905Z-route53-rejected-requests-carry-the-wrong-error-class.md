Issue-Source: trace-sweep-divergence
Issue-Trace: cidr-blocks-next-token-length-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cidr-blocks-next-token-length-bound route53-cidr-collection-change-invalid-cidr-input route53-list-hosted-zones-by-name-dns-name-length-bound route53-update-hosted-zone-comment-length-bound traffic-policy-comment-update-bounds key-signing-key-status-length-bound route53-key-signing-key-deactivate-length-bounds route53-reusable-delegation-set-from-zone-already-reusable-refused
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ListCidrBlocks|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListHostedZonesByName|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|UpdateHostedZoneComment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|UpdateTrafficPolicyComment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|CreateKeySigningKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|DeactivateKeySigningKey|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|DeactivateKeySigningKey|4xx->4xx|status
Issue-Key: route53|UpdateTrafficPolicyComment|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|UpdateTrafficPolicyComment|4xx->4xx|status
Issue-Key: route53|CreateReusableDelegationSet|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|CreateReusableDelegationSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261209T094905Z-route53-changecidrcollection-accepts-invalid-cidr-blocks-and-corrupts.md
Issue-Related: 20261209T094905Z-route53-validation-messages-name-the-request-member-instead.md
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 rejected requests carry the wrong error class and message text

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCidrBlocks

## Description
Route 53 does not report every rejected request through one generic validation envelope: some constraints are enforced by the XML schema and reported as an "Invalid XML ..." parse failure, some have a service-specific sentence, and some inputs must be checked AFTER the resource lookup so the answer is a 404 not-found rather than a 400 validation error. The emulator funnels all of them through the same Smithy-constraint validator, so the error class, the HTTP status and the message text diverge. 9 net-new causes, all in service route53.

Cause 1 of 9: ListCidrBlocks refuses an over-long NextToken with the opaque sentence "The input is not valid." instead of AWS's validation message.
AWS: Smithy: ListCidrBlocks input member `NextToken` is @httpQuery("nexttoken") targeting PaginationToken with @length max 1024; errors InvalidInput (400), NoSuchCidrCollectionException (404), NoSuchCidrLocationException (404). The recording shows AWS refusing a token longer than its accepted bound with 400 and Message "1 validation error detected: Value '<token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 256" — fixed text as quoted, with the token value from the request, the field token `nextToken` and the limit 256 as the variable parts.
Emulator: answers 400 with Message 'The input is not valid.' — the InvalidInput shape's documentation sentence rather than the validation detail.
Why: the caller is told only that something was wrong. It cannot see which member failed or what the bound is, so a paginating client that has corrupted or concatenated a token cannot diagnose it, and a message-matching test against AWS fails.
Fix: the ListCidrBlocks handler's input validation — the pagination-token bound must be reported through the "1 validation error detected" renderer naming `nextToken` and the 256 limit, not by falling back to the error shape's doc string.
Traces: cidr-blocks-next-token-length-bound#task#3 (cluster also covers task#4 and task#5).

Cause 2 of 9: ChangeCidrCollection reports a locationName pattern violation as a Smithy constraint error instead of AWS's XML-schema parse failure.
AWS: Smithy: CidrCollectionChange.LocationName targets CidrLocationNameDefaultNotAllowed with @length 1..16 and @pattern "^[0-9A-Za-z_\\-]+$". Because the member arrives inside the request's XML body, AWS rejects it at the schema layer: the recorded 400 Message is "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: <n>; columnNumber: <n>; cvc-pattern-valid: Value '<value>' is not facet-valid with respect to pattern '[0-9A-Za-z_\\-]+' for type 'CidrLocationNameDefaultNotAllowed'." The fixed text is the "Invalid XML ; javax.xml.stream...cvc-pattern-valid: Value ... is not facet-valid with respect to pattern ... for type ..." frame; the variable parts are the offending value, the pattern (unanchored), the schema type name, and the line/column of the offending element in the submitted document.
Emulator: answers 400 with "1 validation error detected: Value '<value>' at 'changes.1.member.locationName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9A-Za-z_\\-]+$".
Why: a client cannot tell a body-schema rejection from a parameter-validation rejection. Tooling that classifies errors by message shape (to decide whether to re-serialize the request or to re-prompt for a field) takes the wrong branch, and the type name AWS reports — which tells the caller WHICH schema type the value failed — is absent.
Fix: the ChangeCidrCollection request deserializer — body members whose constraints AWS enforces in the XML schema must be refused with the Invalid XML / cvc-* message built from the schema type and the unanchored pattern.
Traces: route53-cidr-collection-change-invalid-cidr-input#task#5.

Cause 3 of 9: ListHostedZonesByName's too-long-domain refusal uses the problem token DomainTooLong instead of DomainNameTooLong.
AWS: Smithy: ListHostedZonesByName input `DNSName` is @httpQuery("dnsname") targeting DNSName with @length max 1024; errors InvalidDomainName (400), InvalidInput (400). The recording shows the 400 Message "FATAL problem: DomainNameTooLong (Domain name is too long) encountered with '<dnsname>'" — the fixed text is "FATAL problem: DomainNameTooLong (Domain name is too long) encountered with " plus the submitted name in single quotes.
Emulator: emits "FATAL problem: DomainTooLong (Domain name is too long) encountered with '<dnsname>'" — the problem token is DomainTooLong.
Why: the parenthesised prose is identical, so the only machine-readable discriminator in this message is the token, and clients (and AWS's own documentation of the FATAL problem list) key on it. A caller matching DomainNameTooLong sees an unrecognised failure and falls through to a generic error path.
Fix: the ListHostedZonesByName handler's domain-name validation — the problem token in the FATAL-problem sentence must be DomainNameTooLong.
Traces: route53-list-hosted-zones-by-name-dns-name-length-bound#task#1 (cluster also covers task#2).

Cause 4 of 9: UpdateHostedZoneComment reports an over-long Comment as a Smithy constraint error instead of AWS's XML-schema maxLength failure.
AWS: Smithy: UpdateHostedZoneComment (POST /2013-04-01/hostedzone/{Id}) input `Comment` targets ResourceDescription with @length max 256; error InvalidInput (400). The Comment travels in the XML body, so AWS refuses it at the schema layer with Message "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: <n>; columnNumber: <n>; cvc-maxLength-valid: Value '<value>' with length = '<len>' is not facet-valid with respect to maxLength '256' for type 'ResourceDescription'." Fixed text is that frame; the variable parts are the submitted comment IN FULL (AWS does not truncate it), its length, the maxLength from the model and the schema type name.
Emulator: answers 400 with "1 validation error detected: Value '<first 250 chars>... [257 bytes]' at 'comment' failed to satisfy constraint: Member must have length less than or equal to 256" — a different frame, and it elides the value and replaces the tail with a byte count.
Why: the client loses both the classification (body schema vs parameter validation) and the echoed value, so it cannot show the user what was submitted; a client that diffs the message against AWS's wording never matches.
Fix: the UpdateHostedZoneComment request deserializer / its body-member validation — emit the Invalid XML cvc-maxLength-valid message with the untruncated value, its length and the schema type name.
Traces: route53-update-hosted-zone-comment-length-bound#task#2 (cluster also covers task#6).

Cause 5 of 9: UpdateTrafficPolicyComment reports an over-long Comment the same wrong way.
AWS: Smithy: UpdateTrafficPolicyComment (POST /2013-04-01/trafficpolicy/{Id}/{Version}) input `Comment` is required and targets TrafficPolicyComment with @length max 1024; error InvalidInput (400). The recorded 400 Message is the same XML-schema frame: "Invalid XML ; ... cvc-maxLength-valid: Value '<value>' with length = '<len>' is not facet-valid with respect to maxLength '1024' for type 'TrafficPolicyComment'."
Emulator: "1 validation error detected: Value '<truncated value>... [1025 bytes]' at 'comment' failed to satisfy constraint: Member must have length less than or equal to 1024".
Why: as cause 4 — wrong error family, truncated value, no schema type name.
Fix: the UpdateTrafficPolicyComment request deserializer / body-member validation; it should share one XML-schema-refusal renderer with cause 4.
Traces: traffic-policy-comment-update-bounds#task#2.

Cause 6 of 9: CreateKeySigningKey's bad-Status refusal serves the InvalidKeySigningKeyStatus doc sentence instead of AWS's "cannot be created with status" message.
AWS: Smithy: CreateKeySigningKey input `Status` is required, targets SigningKeyStatus (@length 5..150), and the operation models InvalidKeySigningKeyStatus (400, doc "The key-signing key (KSK) status isn't valid or another KSK has the status INTERNAL_FAILURE."). The recording shows that a syntactically acceptable but off-value status is refused with Message "Key Signing Key cannot be created with status: '<status>'. Please use either ACTIVE or INACTIVE." — fixed text as quoted (including the enumerated alternatives), with the submitted status as the only variable part.
Emulator: returns the shape's documentation sentence "The key-signing key (KSK) status isn't valid or another KSK has the status INTERNAL_FAILURE." for this case.
Why: AWS's message tells the caller exactly what it sent and what the two accepted values are; the emulator's tells it that some OTHER KSK may be in INTERNAL_FAILURE, which sends an operator looking at unrelated keys instead of fixing a typo in one request field.
Fix: the CreateKeySigningKey handler's Status validation — emit the create-specific sentence for an unaccepted status value and keep the doc sentence for the actual INTERNAL_FAILURE/invalid-transition condition.
Traces: key-signing-key-status-length-bound#task#2 (cluster also covers task#3, task#4, task#5).

Cause 7 of 9: DeactivateKeySigningKey validates the KSK Name before the hosted-zone lookup, turning a 404 NoSuchKeySigningKey into a 400 InvalidInput.
AWS: Smithy: DeactivateKeySigningKey (POST /2013-04-01/keysigningkey/{HostedZoneId}/{Name}/deactivate) has path labels HostedZoneId (ResourceId, @length max 32) and Name (SigningKeyName, @length 3..128), and models NoSuchKeySigningKey (404) as well as InvalidInput (400). The recording shows that when the hosted zone does not exist AWS answers status 404 with Error.Code NoSuchKeySigningKey and Message "No hosted zone found with ID: <hostedZoneId>" — fixed text "No hosted zone found with ID: " plus the id from the request — even though the Name in the same request is below its minimum length.
Emulator: answers 400 with Code InvalidInput and Message "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 3".
Why: status and code are both wrong, so a client's not-found branch (treat as already deleted, stop retrying, continue teardown) never runs; it instead sees a validation fault and treats its own request as malformed. Cleanup and idempotent-delete logic breaks on it.
Fix: the DeactivateKeySigningKey handler's ordering — resolve the hosted zone first and raise NoSuchKeySigningKey (404) with AWS's message before applying the Name length constraint.
Traces: route53-key-signing-key-deactivate-length-bounds#task#3 (cluster also covers task#4).

Cause 8 of 9: UpdateTrafficPolicyComment validates the Version range before the policy lookup, turning a 404 NoSuchTrafficPolicy into a 400 InvalidInput.
AWS: Smithy: UpdateTrafficPolicyComment path label `Version` targets TrafficPolicyVersion with @range 1..1000, and the operation models NoSuchTrafficPolicy (404, doc "No traffic policy exists with the specified ID."). The recording shows AWS answering status 404, Error.Code NoSuchTrafficPolicy, Message "The policy does not exist." for a request naming a version above the range on a policy/version pair that does not exist.
Emulator: answers 400 with Code InvalidInput and Message "1 validation error detected: Value '<version>' at 'version' failed to satisfy constraint: Member must have value less than or equal to 1000".
Why: as cause 7 — the caller's not-found handling is bypassed and a missing resource is reported as a bad parameter, so code that creates-on-missing or tolerates-on-missing fails instead.
Fix: the UpdateTrafficPolicyComment handler's ordering — look the policy version up and raise NoSuchTrafficPolicy (404) with Message "The policy does not exist." before enforcing the @range bound.
Traces: traffic-policy-comment-update-bounds#task#3.

Cause 9 of 9: CreateReusableDelegationSet reports an unusable HostedZoneId as HostedZoneNotFound instead of InvalidArgument with AWS's wording.
AWS: Smithy: CreateReusableDelegationSet (POST /2013-04-01/delegationset) input `HostedZoneId` targets ResourceId and the operation models both HostedZoneNotFound (400, doc "The specified HostedZone can't be found.") and InvalidArgument (400, doc "Parameter name is not valid."). The recording shows AWS answering 400 with Error.Code InvalidArgument and Message '"<hostedZoneId>" is not a valid hosted zone id. is not a valid encrypted identifier' — the fixed text is the '" ... " is not a valid hosted zone id. is not a valid encrypted identifier' frame (the doubled sentence is AWS's own wording) and the quoted id comes from the request.
Emulator: answers 400 with Code HostedZoneNotFound and Message "No hosted zone found with ID: <hostedZoneId>".
Why: the two codes mean different things to a caller: InvalidArgument says the id it holds is not a well-formed Route 53 zone id (fix the input), HostedZoneNotFound says a well-formed id names nothing (create the zone, or stop). A client branching on the code takes the wrong recovery, and conditional/idempotent provisioning keyed on HostedZoneNotFound fires on a request that was simply malformed.
Fix: the CreateReusableDelegationSet handler's HostedZoneId resolution — an id that is not a valid zone identifier must raise InvalidArgument with AWS's sentence, leaving HostedZoneNotFound for a well-formed but unknown id.
Traces: route53-reusable-delegation-set-from-zone-already-reusable-refused#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%). All 9 bundled clusters are verdict=mismatch on route53:

1) cidr-blocks-next-token-length-bound#task#3 (ListCidrBlocks, 400->400, cluster of 3 steps): $.ErrorResponse.Error.Message: expected "1 validation error detected: Value 'AAAA...' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 256", got 'The input is not valid.'.
2) route53-cidr-collection-change-invalid-cidr-input#task#5 (ChangeCidrCollection, 400->400): expected "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: 121; cvc-pattern-valid: Value 'edge.a' is not facet-valid with respect to pattern '[0-9A-Za-z_\\-]+' for type 'CidrLocationNameDefaultNotAllowed'.", got "1 validation error detected: Value 'edge.a' at 'changes.1.member.locationName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9A-Za-z_\\-]+$".
3) route53-list-hosted-zones-by-name-dns-name-length-bound#task#1 (ListHostedZonesByName, 400->400, cluster of 2 steps): expected "FATAL problem: DomainNameTooLong (Domain name is too long) encountered with 'aaaa...'", got "FATAL problem: DomainTooLong (Domain name is too long) encountered with 'aaaa...'".
4) route53-update-hosted-zone-comment-length-bound#task#2 (UpdateHostedZoneComment, 400->400, cluster of 2 steps): expected "Invalid XML ; ... cvc-maxLength-valid: Value '<257-char comment>' with length = '257' is not facet-valid with respect to maxLength '256' for type 'ResourceDescription'.", got "1 validation error detected: Value '<comment truncated>... [257 bytes]' at 'comment' failed to satisfy constraint: Member must have length less than or equal to 256".
5) traffic-policy-comment-update-bounds#task#2 (UpdateTrafficPolicyComment, 400->400): expected "Invalid XML ; ... cvc-maxLength-valid: Value '<1025-char comment>' with length = '1025' is not facet-valid with respect to maxLength '1024' for type 'TrafficPolicyComment'.", got "1 validation error detected: Value '...[1025 bytes]' at 'comment' failed to satisfy constraint: Member must have length less than or equal to 1024".
6) key-signing-key-status-length-bound#task#2 (CreateKeySigningKey, 400->400, cluster of 4 steps): expected "Key Signing Key cannot be created with status: 'ACTIV'. Please use either ACTIVE or INACTIVE.", got "The key-signing key (KSK) status isn't valid or another KSK has the status INTERNAL_FAILURE.".
7) route53-key-signing-key-deactivate-length-bounds#task#3 (DeactivateKeySigningKey, cluster of 2 steps): status: expected 404, got 400; Error.Code expected 'NoSuchKeySigningKey', got 'InvalidInput'; Error.Message expected 'No hosted zone found with ID: Z0000000000000000000000000000000', got "1 validation error detected: Value 'kk' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 3".
8) traffic-policy-comment-update-bounds#task#3 (UpdateTrafficPolicyComment): status: expected 404, got 400; Error.Code expected 'NoSuchTrafficPolicy', got 'InvalidInput'; Error.Message expected 'The policy does not exist.', got "1 validation error detected: Value '1001' at 'version' failed to satisfy constraint: Member must have value less than or equal to 1000".
9) route53-reusable-delegation-set-from-zone-already-reusable-refused#task#5 (CreateReusableDelegationSet, 400->400): Error.Code expected 'InvalidArgument', got 'HostedZoneNotFound'; Error.Message expected '"Z0000000000000000NONE" is not a valid hosted zone id. is not a valid encrypted identifier', got 'No hosted zone found with ID: Z0000000000000000NONE'.

Model evidence: ListCidrBlocks.NextToken -> PaginationToken @length 0..1024, errors InvalidInput(400); CidrCollectionChange.LocationName -> CidrLocationNameDefaultNotAllowed @length 1..16 @pattern ^[0-9A-Za-z_\-]+$; UpdateHostedZoneComment.Comment -> ResourceDescription @length 0..256; UpdateTrafficPolicyComment.Comment -> TrafficPolicyComment @length 0..1024, Version -> TrafficPolicyVersion @range 1..1000, errors include NoSuchTrafficPolicy(404); CreateKeySigningKey.Status -> SigningKeyStatus @length 5..150, errors include InvalidKeySigningKeyStatus(400); DeactivateKeySigningKey errors include NoSuchKeySigningKey(404); CreateReusableDelegationSet errors include both HostedZoneNotFound(400) and InvalidArgument(400).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: fixture cidr-blocks-next-token-length-bound, step task#3 — GET the cidrblocks collection with a nexttoken longer than 256 characters; the 400 Message is 'The input is not valid.' instead of the validation sentence naming nextToken.
4. Cause 2: fixture route53-cidr-collection-change-invalid-cidr-input, step task#5 — ChangeCidrCollection with LocationName 'edge.a'; compare the Invalid XML / cvc-pattern-valid frame against the emitted Smithy-constraint sentence.
5. Cause 3: fixture route53-list-hosted-zones-by-name-dns-name-length-bound, step task#1 — GET /2013-04-01/hostedzonesbyname?dnsname=<name over the accepted length>; check the FATAL problem token.
6. Cause 4: fixture route53-update-hosted-zone-comment-length-bound, step task#2 — UpdateHostedZoneComment with a 257-character Comment.
7. Cause 5: fixture traffic-policy-comment-update-bounds, step task#2 — UpdateTrafficPolicyComment with a 1025-character Comment.
8. Cause 6: fixture key-signing-key-status-length-bound, step task#2 — CreateKeySigningKey with Status 'ACTIV'.
9. Cause 7: fixture route53-key-signing-key-deactivate-length-bounds, step task#3 — deactivate a KSK on a non-existent hosted zone with a 2-character Name; expect 404 NoSuchKeySigningKey, observe 400 InvalidInput.
10. Cause 8: fixture traffic-policy-comment-update-bounds, step task#3 — UpdateTrafficPolicyComment for version 1001 of a policy that has no such version; expect 404 NoSuchTrafficPolicy, observe 400 InvalidInput.
11. Cause 9: fixture route53-reusable-delegation-set-from-zone-already-reusable-refused, step task#5 — CreateReusableDelegationSet with HostedZoneId 'Z0000000000000000NONE'; expect InvalidArgument, observe HostedZoneNotFound.
