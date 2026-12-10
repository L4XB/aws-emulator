Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-inbound-endpoint-protocol-and-type-update-refusals
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-inbound-endpoint-protocol-and-type-update-refusals route53resolver-system-resolver-rule-update-and-list-refusals
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->2xx|$.Message
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->2xx|$.__type
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->2xx|status
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->4xx|$.Message
Issue-Key: route53resolver|UpdateResolverRule|4xx->4xx|$.Message
Issue-Key: route53resolver|UpdateResolverRule|2xx->4xx|$.ResolverRule
Issue-Key: route53resolver|UpdateResolverRule|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# route53resolver endpoint and rule update refusals are missing, over-eager, or carry the wrong RSLVR message

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResolverEndpoint

## Description
Four wire divergences in the route53resolver emulator's update-refusal logic: two UpdateResolverEndpoint refusals (one absent, one misworded) and two UpdateResolverRule refusals on a SYSTEM rule (one misworded, one fired when AWS succeeds). Each cause must be closed before this issue is submitted.

=== Cause 1 of 4: UpdateResolverEndpoint ACCEPTS a protocol swap from Do53 to DoH that AWS refuses ===
AWS: Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json) models UpdateResolverEndpoint with optional Protocols (ProtocolList, @length 1-2) and binds InvalidRequestException at HTTP 400 (httpError defaulted, awsJson1_1); the member doc states the protocol rules for inbound endpoints. Recorded behavior: an endpoint's protocol set may not be swapped in one call — the new protocol must be ADDED first and the old one removed afterwards — and the attempt is refused HTTP 400 with __type InvalidRequestException and a Message whose FIXED text is '[RSLVR-00518] Cannot swap from "<from>" to "<to>", as it might impact existing "<from>" traffic. Must add "<to>" protocol first and then remove "<from>".' The quoted VARIABLE parts are the endpoint's current protocol and the requested protocol, lower-cased as the recording shows (do53, doh).
Emulator: answers HTTP 200 and performs the swap — status expected 400 got 200, with $.__type and $.Message absent. The mutated protocol set then shows up on every later read of the endpoint (filed in the ResolverEndpoint shape/state issue).
Why: this refusal is the service's protection against dropping live DNS traffic; a client relying on it to validate a staged protocol migration gets a success, skips the add-then-remove sequence it would have been forced into, and never exercises its error path. The emulator's endpoint is left with a protocol set AWS would never have accepted.
Fix: the UpdateResolverEndpoint handler's Protocols validation in the route53resolver crate — compare requested Protocols against the endpoint's current set and refuse a swap (removal of a protocol in the same call that adds another) with InvalidRequestException and the RSLVR-00518 body.
Traces: route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#6.

=== Cause 2 of 4: UpdateResolverEndpoint's ResolverEndpointType refusal replaces AWS's [RSLVR-00511] message with the emulator's own sentence ===
AWS: ResolverEndpointType is the enum IPV6|IPV4|DUALSTACK, and only IPV4<->DUALSTACK migration is supported. Recorded behavior: any other requested migration is refused HTTP 400 with Message whose text is entirely FIXED — '[RSLVR-00511] Only migration of endpoint type IPV4 to endpoint type DUALSTACK or DUALSTACK to IPV4 is supported.' — with no variable part (the requested type is NOT echoed). The model carries no message text, so the recorded body is the requirement.
Emulator: refuses with the correct HTTP 400 but Message 'ResolverEndpointType cannot be updated to IPV6' — AWS's wording replaced, the bracketed RSLVR code dropped, and the requested type interpolated into text AWS keeps constant.
Why: all of this operation's modeled errors share HTTP 400, so the bracketed RSLVR code is the only machine-readable discriminator inside the body; a client, SDK wrapper or log rule keyed on RSLVR-00511 never matches, and message-based branching that is the only way to tell this 400 from the operation's other faults fails.
Fix: the ResolverEndpointType validation in the UpdateResolverEndpoint handler must raise the service's RSLVR-00511 refusal builder (fixed text, no interpolation).
Traces: route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#8.

=== Cause 3 of 4: UpdateResolverRule refuses a SYSTEM rule under the wrong RSLVR code — RSLVR-00707 instead of RSLVR-00714 ===
AWS: UpdateResolverRule takes required ResolverRuleId and required Config (ResolverRuleConfig: Name, TargetIps, ResolverEndpointId) and binds InvalidRequestException/InvalidParameterException/ResourceUnavailableException and others at HTTP 400, with no modeled message text. Recorded behavior: a SYSTEM-type resolver rule permits only its Name to change, and a request that supplies ResolverEndpointId or TargetIps is refused HTTP 400 with Message whose text is entirely FIXED — '[RSLVR-00714] Cannot update ResolverEndpointId, TargetIps, or NsName field of a SYSTEM type Resolver Rule' — no variable part.
Emulator: refuses with HTTP 400 but Message '[RSLVR-00707] Cannot specify resolver endpoint ID and target IP for SYSTEM type resolver rule.' — the CREATE-time refusal for a SYSTEM rule leaking into the UPDATE path, so both the bracketed code and the wording diverge.
Why: RSLVR-00707 and RSLVR-00714 are different faults with different remediations (do not specify those fields when creating vs. those fields are immutable after creation); a caller or alarm keyed on the update code mis-attributes the failure to a create-time validation problem.
Fix: the UpdateResolverRule handler's SYSTEM-rule validation must raise the RSLVR-00714 update-immutability refusal rather than reusing the create-time RSLVR-00707 builder.
Traces: route53resolver-system-resolver-rule-update-and-list-refusals#task#2.

=== Cause 4 of 4: UpdateResolverRule REFUSES a name-only update of a SYSTEM rule that AWS accepts ===
AWS: the Name field of a SYSTEM-type resolver rule IS mutable — only ResolverEndpointId/TargetIps/NsName are not (Cause 3). Recorded behavior: UpdateResolverRule(ResolverRuleId=<system rule>, Config={'Name': <new name>}) answers HTTP 200 and returns the full ResolverRule with RuleType SYSTEM, Status COMPLETE, ShareStatus NOT_SHARED, the rule's Arn/Id/DomainName/CreatorRequestId/OwnerId, the updated Name, StatusMessage, and ResolverEndpointId and TargetIps both null (a SYSTEM rule carries neither).
Emulator: refuses the call with HTTP 400 and no ResolverRule in the body — status expected 200 got 400 — so the SYSTEM-rule guard is applied to the whole operation instead of only the immutable fields.
Why: renaming a SYSTEM rule is a legitimate, documented operation; a client that relabels the rules it manages (tagging/rename flows, drift remediation) is blocked outright, and because the refusal shares HTTP 400 with the genuine immutability fault the caller cannot tell it is being refused something AWS allows.
Fix: the UpdateResolverRule handler's SYSTEM-rule validation must scope the refusal to the Config members that are actually immutable, and apply a Name-only Config to the rule, returning the updated ResolverRule with RuleType SYSTEM, Status COMPLETE, and null ResolverEndpointId/TargetIps.
Traces: route53resolver-system-resolver-rule-update-and-list-refusals#task#3.

## Evidence
Trace set simparity-wire-aws-v1, 315/350 steps passed; all four clusters are [mismatch] verdicts with empty stub_path and no owning issue.

Cause 1 — route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#6 (UpdateResolverEndpoint): status expected 400, got 200; $.__type expected 'InvalidRequestException', got None; $.Message expected '[RSLVR-00518] Cannot swap from "do53" to "doh", as it might impact existing "do53" traffic. Must add "doh" protocol first and then remove "do53".' (the two quoted protocol names are the endpoint's current and the requested protocol; the rest is fixed text), got None. The same cluster also covers task#7 and task#9 of that fixture.
Cause 2 — route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#8 (UpdateResolverEndpoint, 400->400): $.Message expected '[RSLVR-00511] Only migration of endpoint type IPV4 to endpoint type DUALSTACK or DUALSTACK to IPV4 is supported.' got 'ResolverEndpointType cannot be updated to IPV6'.
Cause 3 — route53resolver-system-resolver-rule-update-and-list-refusals#task#2 (UpdateResolverRule, 400->400): $.Message expected '[RSLVR-00714] Cannot update ResolverEndpointId, TargetIps, or NsName field of a SYSTEM type Resolver Rule' got '[RSLVR-00707] Cannot specify resolver endpoint ID and target IP for SYSTEM type resolver rule.'
Cause 4 — route53resolver-system-resolver-rule-update-and-list-refusals#task#3 (UpdateResolverRule): status expected 200, got 400; $.ResolverRule missing — the recorded success carries RuleType 'SYSTEM', Status 'COMPLETE', ShareStatus 'NOT_SHARED', OwnerId, Arn/Id/DomainName/Name/CreatorRequestId, StatusMessage, and ResolverEndpointId=None, TargetIps=None. (The recording's concrete ids, names and timestamps are per-run values, not requirements; the 200 status and the field set are.)

Model evidence (smithy_query query='operation' and 'shape' on services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json): UpdateResolverEndpoint input has optional Name/ResolverEndpointType/UpdateIpAddresses/Protocols (ProtocolList @length 1-2) and binds InvalidRequestException, InvalidParameterException, ResourceNotFoundException, AccessDeniedException, ThrottlingException, InternalServiceErrorException all at HTTP 400 (defaulted); ResolverEndpointType is the enum IPV6|IPV4|DUALSTACK; UpdateResolverRule takes required ResolverRuleId plus required Config (ResolverRuleConfig with Name, TargetIps, ResolverEndpointId) and returns ResolverRule, binding InvalidRequestException/InvalidParameterException/ResourceUnavailableException/LimitExceededException/ResourceNotFoundException at HTTP 400. No message text is modeled for any of these errors, so the recorded bodies are the requirement.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, and replay trace set simparity-wire-aws-v1.
2. Or by hand with a botocore route53resolver client:
   a. Create a VPC, a subnet and a security group, then an INBOUND resolver endpoint with Protocols=['Do53'] and two addresses in the subnet. Call update_resolver_endpoint(ResolverEndpointId=<id>, Protocols=['DoH']) — expect HTTP 400 InvalidRequestException with the [RSLVR-00518] swap refusal; the emulator returns 200 and performs the swap (Cause 1).
   b. Call update_resolver_endpoint(ResolverEndpointId=<id>, ResolverEndpointType='IPV6') and read Error.Message — expect the fixed '[RSLVR-00511] ...' text; the emulator serves 'ResolverEndpointType cannot be updated to IPV6' (Cause 2).
   c. With a SYSTEM-type resolver rule <ruleId>, call update_resolver_rule(ResolverRuleId=<ruleId>, Config={'Name': <name>, 'ResolverEndpointId': <endpoint>, 'TargetIps': [{'Ip': <ip>, 'Port': 53}]}) and read Error.Message — expect '[RSLVR-00714] Cannot update ResolverEndpointId, TargetIps, or NsName field of a SYSTEM type Resolver Rule'; the emulator serves the [RSLVR-00707] create-time text (Cause 3).
   d. Call update_resolver_rule(ResolverRuleId=<ruleId>, Config={'Name': <new name>}) — expect HTTP 200 with the updated ResolverRule (RuleType SYSTEM, Status COMPLETE, ResolverEndpointId and TargetIps null); the emulator refuses with HTTP 400 (Cause 4).
3. Re-replay these fixture steps to confirm the fix: route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#6 and #task#8, and route53resolver-system-resolver-rule-update-and-list-refusals#task#2 and #task#3.
