Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.dnssec-list-rejects-forged-next-token route53resolver.dnssec-list-rejects-unknown-filter-key route53resolver.dnssec-update-rejects-vpc-arn-as-resource-id route53resolver.endpoint-duplicate-ip-and-unissued-page-token-rejected route53resolver.list-resolver-query-log-configs-unissued-next-token-rejected route53resolver.list-resolver-query-log-configs-unknown-filter-and-sort-keys-rejected
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.dnssec-list-rejects-forged-next-token|run#16|AssertionError|assert (code, status) == ("InvalidParameterException", 400), (
Issue-Key: route53resolver.dnssec-list-rejects-unknown-filter-key|run#16|AssertionError|assert text == f'[RSLVR-01809] The filter key "{_FILTER_KEY}" is invalid.', (
Issue-Key: route53resolver.dnssec-update-rejects-vpc-arn-as-resource-id|run#10|AssertionError|assert (code, status) == ("InvalidParameterException", 400), (
Issue-Key: route53resolver.endpoint-duplicate-ip-and-unissued-page-token-rejected|run#23|AssertionError|assert _ENDPOINT_ID.match(endpoint_id), f"endpoint id {endpoint_id!r} is not an outbound endpoint id"
Issue-Key: route53resolver.list-resolver-query-log-configs-unissued-next-token-rejected|run#8|AssertionError|assert got == (
Issue-Key: route53resolver.list-resolver-query-log-configs-unknown-filter-and-sort-keys-rejected|run#10|AssertionError|assert got == (
Issue-Commit: e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2

# route53resolver: six refusal/identity divergences — unissued NextToken and bad-filter/sort-key refusals carry the wrong error class and RSLVR message, VPC-ARN ResourceId is refused as AccessDenied, and outbound endpoint ids are one hex digit short

> _Note: this issue was identified against the code base at commit `e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResolverDnssecConfigs

## Description
Six distinct net-new root causes in the Route 53 Resolver emulator, all grounded in failing behavioral checks. They are independent and must each be closed before this issue is submitted.

=== Cause 1 of 6: ListResolverDnssecConfigs refuses an unissued NextToken as InvalidNextTokenException instead of InvalidParameterException [RSLVR-01801] ===
AWS: Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json) binds BOTH InvalidNextTokenException and InvalidParameterException to ListResolverDnssecConfigs, each HTTP 400 (httpError defaulted, awsJson1_1), and models no message text — so the requirement is the recorded behavior: a NextToken this listing never issued is refused HTTP 400 with error code InvalidParameterException and a Message whose FIXED text is `[RSLVR-01801] The value of NextToken is invalid.`, followed by the service-wide trailing clause ` Trace Id: "<root>"` whose only VARIABLE part is the X-Ray root echoed from the request (a per-run value, never part of the template).
Emulator: the same call is refused HTTP 400 with code InvalidNextTokenException (replay: "a NextToken the service never issued gave 'InvalidNextTokenException' with HTTP 400"); the assertion fails on the code before the message is even compared.
Why: every modeled error of this operation shares HTTP 400, so the error CODE is a client's primary discriminator. A caller resuming a stale or mis-persisted pagination cursor branches on InvalidParameterException (restart the listing from the beginning, report a bad argument) and instead sees an exception class botocore surfaces as a different type — error-code-keyed `except client.exceptions.InvalidParameterException` handlers, retry policies and alarms never fire.
Fix: the ListResolverDnssecConfigs handler's NextToken validation path (and the shared pagination-token decoder it calls) in the route53resolver service crate: this operation's unissued-token refusal must be classed InvalidParameterException with the RSLVR-01801 body, not the generic invalid-next-token refusal. Note AWS is NOT uniform here — ListResolverEndpointIpAddresses genuinely answers InvalidNextTokenException with [RSLVR-00302] (asserted and passing inside check endpoint-duplicate-ip-and-unissued-page-token-rejected), so the fix is per-operation classification, not a global swap.
Traces: route53resolver.dnssec-list-rejects-forged-next-token.

=== Cause 2 of 6: ListResolverDnssecConfigs reports an unknown filter key under the wrong RSLVR code (RSLVR-01004 instead of RSLVR-01809) ===
AWS: the model declares Filters as a free-form list with no enumerated key names and no message text, so the requirement is the recorded behavior: ListResolverDnssecConfigs refuses a filter key it does not define with code InvalidParameterException, HTTP 400, and a Message whose FIXED text is `[RSLVR-01809] The filter key "` ... `" is invalid.` with the VARIABLE part being the offending key copied verbatim from the request's Filters[].Name, plus the trailing ` Trace Id: "<root>"` clause.
Emulator: the code and status are right, but the Message is served as `[RSLVR-01004] The filter key "NoSuchAttribute" is invalid.` — the DNSSEC-config listing reuses the generic/query-log filter-key code RSLVR-01004 instead of its own RSLVR-01809. (RSLVR-01004 IS the correct code for ListResolverQueryLogConfigs, asserted and passing in check list-resolver-query-log-configs-unknown-filter-and-sort-keys-rejected, so the two listings must not share one code.)
Why: the bracketed RSLVR code is the only machine-readable discriminator AWS gives inside a 400 whose error shape is shared by a dozen faults; clients, SDK wrappers and log pipelines that key on the per-operation code mis-attribute the fault to the query-logging listing.
Fix: the filter-key validation of ListResolverDnssecConfigs (its handler's filter validation / shared Filter-name validator) must raise the RSLVR-01809 message builder rather than the RSLVR-01004 one.
Traces: route53resolver.dnssec-list-rejects-unknown-filter-key.

=== Cause 3 of 6: UpdateResolverDnssecConfig refuses a VPC ARN passed as ResourceId with AccessDeniedException instead of InvalidParameterException ===
AWS: Smithy models UpdateResolverDnssecConfig with required ResourceId (@length 1-64) and required Validation, and binds AccessDeniedException, InternalServiceErrorException, InvalidParameterException, InvalidRequestException, ResourceNotFoundException and ThrottlingException all at HTTP 400; no message text is modeled. Recorded behavior: the operation takes a BARE VPC id, and the same VPC named by its ARN (`arn:aws:ec2:<region>:<account>:vpc/<vpc-id>`) is refused HTTP 400 with code InvalidParameterException and a Message whose FIXED text is `The ID of the resource is invalid.` (no RSLVR prefix), followed by the ` Trace Id: "<root>"` clause; the refusal changes nothing — a subsequent GetResolverDnssecConfig on the bare id still reads ValidationStatus DISABLED.
Emulator: the ARN form is refused HTTP 400 with code AccessDeniedException (replay: "naming the VPC by its ARN gave 'AccessDeniedException' with HTTP 400").
Why: a malformed-identifier fault reported as an authorization failure sends a caller down a completely wrong remediation path — credential/IAM-policy debugging, paging an operator on a permissions alarm, or aborting a retry loop — when the actual defect is in the argument it passed. It also hides a genuine AccessDenied signal by making it ambiguous.
Fix: the ResourceId validation in the UpdateResolverDnssecConfig handler (its input validation, before the authorization/ownership check) must recognise a non-bare-id ResourceId as an invalid parameter and raise InvalidParameterException with the `The ID of the resource is invalid.` body.
Traces: route53resolver.dnssec-update-rejects-vpc-arn-as-resource-id.

=== Cause 4 of 6: CreateResolverEndpoint mints outbound endpoint ids with 16 hex digits instead of 17 ===
AWS: the model puts no pattern on ResolverEndpoint.Id, so this is recorded behavior only: a Route 53 Resolver endpoint id is the direction-specific prefix followed by SEVENTEEN lowercase hex digits — an outbound endpoint matches `^rslvr-out-[0-9a-f]{17}$`. (The same 17-hex-digit convention is visible in the model's own OutpostArn pattern, `op-[a-f0-9]{17}`, and the check asserts the sibling endpoint-IP ids as `^rni-[0-9a-f]{17}$`.)
Emulator: CreateResolverEndpoint(Direction="OUTBOUND") returned an Id with only 16 hex digits — one run produced `rslvr-out-910a2dec89025cc1` (the digits themselves are per-run and are not a requirement; the LENGTH is). The check fails on the first id-shape assertion, so everything it covers downstream (duplicate-IP ResourceExistsException [RSLVR-00407], IpAddressCount after a refusal, MaxResults=1 paging, and the unissued-token InvalidNextTokenException [RSLVR-00302]) is left unverified by this run and should be re-replayed after the fix.
Why: resolver endpoint ids appear in IAM resource ARNs, CloudFormation physical ids, tag-based inventories and client-side id validators; an id one digit short fails regex validation and ARN construction in any client that encodes AWS's id shape.
Fix: the id generator used by the CreateResolverEndpoint handler / resolver-endpoint state in the route53resolver crate must emit 17 hex digits after the `rslvr-out-`/`rslvr-in-` prefix.
Traces: route53resolver.endpoint-duplicate-ip-and-unissued-page-token-rejected.

=== Cause 5 of 6: ListResolverQueryLogConfigs refuses an unissued NextToken as InvalidNextTokenException [RSLVR-00302] instead of InvalidParameterException [RSLVR-00301] ===
AWS: the model binds both InvalidNextTokenException and InvalidParameterException to ListResolverQueryLogConfigs at HTTP 400 and models no message text. Recorded behavior: a NextToken no listing issued is refused HTTP 400 with code InvalidParameterException and a Message whose entire FIXED text is `[RSLVR-00301] The value of NextToken is invalid.` — the request's token value is NOT echoed; only the optional trailing ` Trace Id: "<root>"` clause varies per request.
Emulator: the call is refused with code InvalidNextTokenException and Message `[RSLVR-00302] Invalid next token: "not-a-real-pagination-token", invalid version.` — the wrong error class, the wrong RSLVR code, and a message template that echoes the submitted token (the quoted token is the request's value, the rest is the emulator's fixed text). This is the generic endpoint-IP-listing refusal (correct for ListResolverEndpointIpAddresses) leaking into the query-log listing.
Why: as in Cause 1, all errors here are HTTP 400, so class and RSLVR code carry the whole signal; a client restarting a stale query-logging cursor cannot distinguish this from a token-format fault, and echoing the caller's token also reflects unvalidated request input back into an error body.
Fix: the NextToken validation of ListResolverQueryLogConfigs must raise InvalidParameterException with the RSLVR-00301 body instead of the shared RSLVR-00302 invalid-next-token builder.
Traces: route53resolver.list-resolver-query-log-configs-unissued-next-token-rejected.

=== Cause 6 of 6: ListResolverQueryLogConfigs refuses an unknown SortBy with an unmodelled ad-hoc message instead of [RSLVR-01016] ===
AWS: Smithy models SortBy as SortByKey (a plain string, @length 1-64) with no enumerated values and no message text; the operation binds InvalidParameterException at HTTP 400. Recorded behavior: a SortBy the service does not define is refused HTTP 400 with code InvalidParameterException and a Message whose text is entirely FIXED — `[RSLVR-01016] The value of the sort key is invalid.` — with NO variable part at all (the rejected key is deliberately not echoed), aside from the optional trailing ` Trace Id: "<root>"` clause.
Emulator: the code is right but the Message is the emulator's own sentence, `'Colour' is not a valid SortBy for ListResolverQueryLogConfigs` — no RSLVR code, AWS's wording replaced, and the caller's sort key interpolated into text AWS keeps constant. (The sibling unknown-FILTER-key refusal on this same operation, `[RSLVR-01004] The filter key "Colour" is invalid.`, is correct and passes; only the sort-key path diverges.)
Why: a message with no RSLVR code cannot be matched by any log/alarm rule or client-side classifier written against AWS, and the differing wording defeats message-based branching that is the only way to tell this 400 apart from the other faults the shared InvalidParameterException shape covers.
Fix: the SortBy validation in the ListResolverQueryLogConfigs handler must raise the service's RSLVR-01016 invalid-sort-key refusal builder (fixed text, no interpolation) rather than formatting its own sentence.
Traces: route53resolver.list-resolver-query-log-configs-unknown-filter-and-sort-keys-rejected.

## Evidence
Suite simparity-behavioral-aws-v1, 148/160 passed. All six causes are route53resolver [mismatch] verdicts (per-service line: route53resolver 136/144 (94%), 8 failed; the two remaining failures are the ListFirewallRuleTypes scaffold stub already filed for us, and the four cloudformation__route53resolver errors are OWNED by 20261109T161636Z-cloudformation-route53resolver-no-aws-route53resolver-resource-type-is.md).

Cause 1 — route53resolver.dnssec-list-rejects-forged-next-token:
  Expected (AWS): code InvalidParameterException, HTTP 400, Message `[RSLVR-01801] The value of NextToken is invalid.` + ` Trace Id: "1-<8 hex>-<24 hex>"`.
  Actual (emulator): AssertionError at check line 130 — "a NextToken the service never issued gave 'InvalidNextTokenException' with HTTP 400" for list_resolver_dnssec_configs(MaxResults=1, NextToken="eyJwYWdlIjogOTk5OX0=").

Cause 2 — route53resolver.dnssec-list-rejects-unknown-filter-key:
  Expected (AWS): Message `[RSLVR-01809] The filter key "<Filters[].Name>" is invalid.` (code InvalidParameterException / 400 matched).
  Actual (emulator): AssertionError at check line 130 — `[RSLVR-01004] The filter key "NoSuchAttribute" is invalid.` for list_resolver_dnssec_configs(Filters=[{"Name": "NoSuchAttribute", "Values": [<vpc-id>]}]). The key name is the request's value; the diverging part is the bracketed code.

Cause 3 — route53resolver.dnssec-update-rejects-vpc-arn-as-resource-id:
  Expected (AWS): code InvalidParameterException, HTTP 400, Message `The ID of the resource is invalid.` + trace clause; nothing enabled.
  Actual (emulator): AssertionError at check line 107 — "naming the VPC by its ARN gave 'AccessDeniedException' with HTTP 400" for update_resolver_dnssec_config(ResourceId="arn:aws:ec2:<region>:<account>:vpc/<vpc-id>", Validation="ENABLE").

Cause 4 — route53resolver.endpoint-duplicate-ip-and-unissued-page-token-rejected:
  Expected (AWS): CreateResolverEndpoint(Direction="OUTBOUND") Id matching `^rslvr-out-[0-9a-f]{17}$`.
  Actual (emulator): AssertionError at check line 151 — "endpoint id 'rslvr-out-910a2dec89025cc1' is not an outbound endpoint id": 16 hex digits, not 17 (the digit values are per-run; the length is the requirement).

Cause 5 — route53resolver.list-resolver-query-log-configs-unissued-next-token-rejected:
  Expected (AWS): ('InvalidParameterException', '[RSLVR-00301] The value of NextToken is invalid.') after the trailing ` Trace Id: "..."` clause is cut.
  Actual (emulator): AssertionError at check line 47 — ('InvalidNextTokenException', '[RSLVR-00302] Invalid next token: "not-a-real-pagination-token", invalid version.') for list_resolver_query_log_configs(Filters=[{"Name":"Name","Values":[<absent name>]}], MaxResults=5, NextToken="not-a-real-pagination-token"). The quoted token is the request's value.

Cause 6 — route53resolver.list-resolver-query-log-configs-unknown-filter-and-sort-keys-rejected:
  Expected (AWS): ('InvalidParameterException', '[RSLVR-01016] The value of the sort key is invalid.') — wholly fixed text.
  Actual (emulator): AssertionError at check line 56 — ('InvalidParameterException', "'Colour' is not a valid SortBy for ListResolverQueryLogConfigs") for list_resolver_query_log_configs(Filters=[{"Name":"Name","Values":[<absent name>]}], SortBy="Colour"). The unknown-filter-key assertion `[RSLVR-01004] The filter key "Colour" is invalid.` on the same operation PASSED.

Model evidence (smithy_query query="operation" on services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json): ListResolverDnssecConfigs and ListResolverQueryLogConfigs each bind InvalidNextTokenException AND InvalidParameterException at HTTP 400 (defaulted) and are @paginated on NextToken; ListResolverQueryLogConfigs.SortBy targets SortByKey @length 1-64 (no enum); UpdateResolverDnssecConfig takes required ResourceId @length 1-64 and binds AccessDeniedException and InvalidParameterException both at 400; CreateResolverEndpoint output ResolverEndpoint carries no pattern on Id. No message text is modeled for any of these errors, so the recorded AWS bodies above are the requirement.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it (the behavioral suite does this).
2. Point a botocore route53resolver (and ec2) client at the emulator and replay these checks, or reproduce by hand:
   Cause 1/2: create a VPC, call update_resolver_dnssec_config(ResourceId=<vpc-id>, Validation="ENABLE") and wait for ENABLED, then (a) list_resolver_dnssec_configs(MaxResults=1, NextToken="eyJwYWdlIjogOTk5OX0=") and read Error.Code / ResponseMetadata.HTTPStatusCode — expect InvalidParameterException / 400 with `[RSLVR-01801] The value of NextToken is invalid.`; (b) list_resolver_dnssec_configs(Filters=[{"Name":"NoSuchAttribute","Values":[<vpc-id>]}]) and read Error.Message — expect the `[RSLVR-01809] ...` code.
   Cause 3: with that VPC present, call update_resolver_dnssec_config(ResourceId="arn:aws:ec2:<region>:<account>:vpc/<vpc-id>", Validation="ENABLE") and read Error.Code — expect InvalidParameterException with `The ID of the resource is invalid.`, and confirm get_resolver_dnssec_config(ResourceId=<vpc-id>) still reads DISABLED.
   Cause 4: create a VPC 10.64.0.0/16, a subnet 10.64.8.0/24 and a security group, then create_resolver_endpoint(CreatorRequestId=<uuid>, Direction="OUTBOUND", SecurityGroupIds=[<sg>], IpAddresses=[{SubnetId:<subnet>,Ip:"10.64.8.30"},{SubnetId:<subnet>,Ip:"10.64.8.31"}]) and match ResolverEndpoint.Id against ^rslvr-out-[0-9a-f]{17}$ — it has 16 hex digits.
   Cause 5/6: with no matching config, call list_resolver_query_log_configs(Filters=[{"Name":"Name","Values":["<name-nothing-carries>"]}], MaxResults=5, NextToken="not-a-real-pagination-token") and then the same Filters with SortBy="Colour"; read Error.Code and Error.Message with the trailing ` Trace Id: "..."` clause cut.
3. Re-replay exactly these checks to confirm the fix: route53resolver.dnssec-list-rejects-forged-next-token, route53resolver.dnssec-list-rejects-unknown-filter-key, route53resolver.dnssec-update-rejects-vpc-arn-as-resource-id, route53resolver.endpoint-duplicate-ip-and-unissued-page-token-rejected, route53resolver.list-resolver-query-log-configs-unissued-next-token-rejected, route53resolver.list-resolver-query-log-configs-unknown-filter-and-sort-keys-rejected. Note Cause 4's check fails on its first id assertion, so its downstream assertions (duplicate-IP ResourceExistsException [RSLVR-00407], IpAddressCount after a refusal, MaxResults=1 paging, unissued-token InvalidNextTokenException [RSLVR-00302]) are exercised for the first time only after the id shape is fixed.
