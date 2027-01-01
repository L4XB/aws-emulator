Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile
Issue-Key: connectcases|SearchRelatedItems|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.connectcases#AmazonConnectCases com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: c64a156b1521791c284259c64d91e129b42b0a2e

# connectcases SearchRelatedItems on an absent/deleted case returns GetCase's ResourceNotFoundException wording instead of AWS's "A case with the specified ID was not found."

> _Note: this issue was identified against the code base at commit `c64a156b1521791c284259c64d91e129b42b0a2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchRelatedItems

## Description
Cause 1 of 1: SearchRelatedItems reuses GetCase's not-found message when the addressed case does not exist.

AWS: SearchRelatedItems (com.amazonaws.connectcases#SearchRelatedItems) models ResourceNotFoundException (HTTP 404) for a case the domain does not hold (Smithy model services/service-com-amazonaws-connectcases-amazonconnectcases/smithy-model/com-amazonaws-connectcases-amazonconnectcases.json; the operation's modeled errors are AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400). The model does not carry the message text, so this is recorded behavior: the recording shows SearchRelatedItems refusing an absent case with error code ResourceNotFoundException and the message 'A case with the specified ID was not found.' — that whole string is FIXED text with NO variable part (it says "the specified ID" rather than echoing the id). This is deliberately a DIFFERENT wording from the one the same service uses for GetCase, which the same recording shows as "A case with id '<caseId>' could not be found." — fixed text "A case with id '" + the caseId FROM THE REQUEST + "' could not be found." The check asserts both in sequence against the same deleted case: the GetCase refusal matches today, the SearchRelatedItems refusal does not.

Emulator: the emulator answers SearchRelatedItems with the right code (ResourceNotFoundException) but with GetCase's message template — the replay reports expected ('ResourceNotFoundException', 'A case with the specified ID was not found.'), got ('ResourceNotFoundException', "A case with id '<caseId>' could not be found."), i.e. it echoes the requested case id into a message whose AWS form names no id at all.

Why: a client that branches on the refusal text — or a recorded-response fixture, a regression assertion, or an SDK/retry layer that matches the documented message of this operation — sees the wrong sentence for SearchRelatedItems and cannot distinguish this operation's not-found from GetCase's. The error message is part of the operation's contract, so a message that differs from AWS's wording is a defect even where status and code are right.

Fix: the case-resolution step of the SearchRelatedItems handler. It resolves the case through crate::state::Domain::addressed_case_id / Domain::case with crate::state::NotFoundWording::AddressedResource, which renders GetCase's id-echoing template; SearchRelatedItems needs the not-found wording of its own operation (fixed text, no id interpolated) for both the addressed-id resolution and the subsequent case lookup. Note: the open issue 20261029T233519Z-connectcases-searchrelateditems-stub.md ("Implement connectcases SearchRelatedItems: unimplemented scaffold stub") does NOT cover this — the operation is implemented and serving; only its not-found wording diverges.

Traces: behavioral check cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile (listed under service heading cloudformation__connectcases__customer-profiles). Handler: services/service-com-amazonaws-connectcases-amazonconnectcases/src/ops/search_related_items.rs lines 227-239 (domain/addressed-case/case resolution, NotFoundWording::AddressedResource).

## Evidence
Replay output for check cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile:

  File "check_cloudformation__connectcases_deploy_cfn_cases_template_case_relateditem_against_live_customer_profile.py", line 350, in run
    expect_error(lambda: cc.search_related_items(domainId=cases_domain_id, caseId=case_id), *_RELATED_CASE_NOT_FOUND)
  AssertionError: expected ('ResourceNotFoundException', 'A case with the specified ID was not found.'),
  got ('ResourceNotFoundException', "A case with id '5a9fb80e-ad35-4cd8-91f2-f9bfef6e7d37' could not be found.")

(The uuid above is one run's generated case id; it is not part of the requirement. Expected message text for this operation carries NO variable part.)

Expected (AWS): HTTP 404, Code=ResourceNotFoundException, Message='A case with the specified ID was not found.'
Actual (emulator): HTTP 404, Code=ResourceNotFoundException, Message="A case with id '<caseId from the request>' could not be found."

Control in the same check, which PASSES and shows the two wordings are distinct in AWS: GetCase on the very same deleted case is expected to answer, and does answer, "A case with id '<caseId>' could not be found." (check source lines 71779-71785 of the report: _RELATED_CASE_NOT_FOUND = ("ResourceNotFoundException", "A case with the specified ID was not found.")).

## Steps to Reproduce
1. Deploy the check's stack A (an AWS::Cases::Domain plus an AWS::CustomerProfiles::Domain) and stack B (template/case/related-item), or equivalently: CreateDomain in connectcases, CreateTemplate, CreateCase, CreateRelatedItem.
2. Delete the case (the check reaches this state by deleting the stack that owns the case / tombstoning it) so the domain no longer holds it.
3. Call GetCase(domainId=<domain>, caseId=<deleted case id>, fields=[{id: title}]) — observe 404 ResourceNotFoundException with "A case with id '<caseId>' could not be found." (correct).
4. Call SearchRelatedItems(domainId=<domain>, caseId=<deleted case id>) — the emulator answers 404 ResourceNotFoundException with that SAME GetCase message; AWS answers 404 ResourceNotFoundException with 'A case with the specified ID was not found.'
5. Re-replay: behavioral check cloudformation__connectcases.deploy-cfn-cases-template-case-relateditem-against-live-customer-profile.
