Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__iam__wafv2.disassociate-web-acl-from-a-stage-needs-set-web-acl-not-the-waf-action
Issue-Key: apigateway__iam__wafv2.disassociate-web-acl-from-a-stage-needs-set-web-acl-not-the-waf-action|_refusal#25|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# DisassociateWebACL on an API Gateway stage succeeds without the apigateway:SetWebACL grant

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateWebACL

## Description
Cause 1 of 1: detaching a web ACL from a REST API stage is not authorized against apigateway:SetWebACL.

AWS: WAFv2's AssociateWebACL/DisassociateWebACL on an API Gateway stage ARN is authorized by the API Gateway action apigateway:SetWebACL on the stage resource, not by wafv2:DisassociateWebACL. A caller holding only wafv2:GetWebACL and wafv2:DisassociateWebACL is refused AccessDeniedException with 'User: <caller arn> is not authorized to perform: apigateway:SetWebACL on resource: <stage arn> because no identity-based policy allows the apigateway:SetWebACL action' and the stage keeps its web ACL; a caller holding apigateway:SetWebACL on the stage detaches it successfully. The sentence is AWS's fixed identity-policy denial template; the caller ARN and the stage ARN are taken from the request and the signing identity, and the action name is apigateway:SetWebACL.

Emulator: the WAF-only role's DisassociateWebACL answers 200 with an empty body and the stage's association is removed.

Why: a least-privilege policy that AWS rejects works here, so an emulator-validated policy under-grants (or over-permits) in production; the authorization model for cross-service WAF association is not reproduced and the denial message a client parses never appears.

Fix: the authorization check in the wafv2 AssociateWebACL/DisassociateWebACL handler for apigateway stage resources — it must require apigateway:SetWebACL and emit the identity-based denial.

Traces: the failing check below.

## Evidence
Expected: ('AccessDeniedException', 'User: <caller> is not authorized to perform: apigateway:SetWebACL on resource: <stage-arn> because no identity-based policy allows the apigateway:SetWebACL action') and GetWebACLForResource still naming the ACL.
Actual: AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}.

## Steps to Reproduce
1. Create a REGIONAL web ACL and associate it with a deployed REST API stage ARN.
2. Create a role whose policy allows only wafv2:GetWebACL on the ACL and wafv2:DisassociateWebACL on *, and assume it.
3. Call DisassociateWebACL(ResourceArn=<stage arn>) with that role.
4. Observe 200 and the association removed instead of AccessDeniedException naming apigateway:SetWebACL.
