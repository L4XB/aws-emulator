Issue-Source: trace-sweep-divergence
Issue-Trace: eks-anywhere-list-include-status-enum
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-anywhere-list-include-status-enum eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|ListEksAnywhereSubscriptions|2xx->4xx|$.subscriptions
Issue-Key: eks|ListEksAnywhereSubscriptions|2xx->4xx|status
Issue-Key: eks|DisassociateAccessPolicy|4xx->2xx|$
Issue-Key: eks|DisassociateAccessPolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: eks|DisassociateAccessPolicy|4xx->2xx|status
Issue-Key: eks|UpdateAddon|4xx->4xx|$.message
Issue-Commit: 8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7

# eks answers three request-validation paths with the wrong status or wording

> _Note: this issue was identified against the code base at commit `8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEksAnywhereSubscriptions

## Description
Three net-new wire divergences where the emulator takes the wrong decision on a request: a legal query parameter is refused, an illegal delete is accepted, and a schema-validation refusal is worded differently from AWS. None is marked owned by an open issue.

Cause 1 of 3: ListEksAnywhereSubscriptions refuses a legal includeStatus filter with 400 instead of returning a list.
AWS: Smithy — ListEksAnywhereSubscriptions GET /eks-anywhere-subscriptions, code 200, output {subscriptions: EksAnywhereSubscriptionList, nextToken}; includeStatus is an httpQuery list of EksAnywhereSubscriptionStatusValues, and the modeled client errors (ClientException 400, InvalidParameterException 400) apply only to a malformed request. Recorded behavior: listing with includeStatus set to the modeled status values answers 200 with subscriptions [] when the account has no subscriptions — an empty list, not an error.
Emulator: the call is answered 400 and the subscriptions member is absent entirely.
Why: 'no subscriptions' and 'bad request' are different outcomes. A client that filters subscriptions by status (the normal discovery call before any EKS Anywhere work) is told its request is invalid, so it cannot proceed and cannot tell a legal filter value from an illegal one; three consecutive steps of the fixture fail the same way.
Fix: the includeStatus query-parameter parsing/validation in the ListEksAnywhereSubscriptions handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/list_eks_anywhere_subscriptions.rs) — accept every EksAnywhereSubscriptionStatusValues token and return 200 with an empty subscriptions list.
Traces: eks-anywhere-list-include-status-enum#task#3 (cluster also covers task#4 and task#5 of the same fixture).

Cause 2 of 3: DisassociateAccessPolicy answers 200 for an association that does not exist, where AWS answers 404 ResourceNotFoundException.
AWS: Smithy — DisassociateAccessPolicy DELETE /clusters/{clusterName}/access-entries/{principalArn}/access-policies/{policyArn}, empty output, modeled errors InvalidRequestException (400), ResourceNotFoundException (404), ServerException (500). Recorded behavior: disassociating a policy that is not associated is refused HTTP 404 with the header x-amzn-errortype 'ResourceNotFoundException' and a body carrying message 'The specified resource could not be found.' with clusterName, nodegroupName, fargateProfileName, addonName and subscriptionId all null. Fixed text: the whole sentence 'The specified resource could not be found.'.
Emulator: HTTP 200 with an empty body {} and no x-amzn-errortype header — the delete is silently treated as a no-op.
Why: the operation is reported as having removed a policy that was never attached. A client that uses the 404 to detect 'already disassociated' (or that asserts a policy it expected to be attached really was) gets a false success, so access-policy reconciliation believes it converged while the cluster's authorization state is not what it thinks.
Fix: the lookup-before-delete in the DisassociateAccessPolicy handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/disassociate_access_policy.rs) — raise ResourceNotFoundException (404) with EKS's sentence when the (principalArn, policyArn) association is absent.
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#20.

Cause 3 of 3: UpdateAddon's configurationValues schema refusal names the wrong schema violation.
AWS: Smithy — UpdateAddon.configurationValues is validated against the add-on's configuration schema and refused 400 with InvalidParameterException. Recorded behavior: a configurationValues document whose member is declared in the add-on schema but carries an out-of-enumeration value is refused with the message 'ConfigurationValue provided in request is not supported: Json schema validation failed with error: [$.<member path>: does not have a value in the enumeration [<the schema's permitted values, comma-separated>]]'. Fixed text: 'ConfigurationValue provided in request is not supported: Json schema validation failed with error: [' + the JSON-path of the offending member + ': does not have a value in the enumeration [' + the schema's enumerated values + ']]'; the member path and the value list come from the request and from the add-on's published configuration schema.
Emulator: the same 400 status and code, but the message reports '[$.<member path>: is not defined in the schema and the schema does not allow additional properties]' — the emulator's copy of the add-on configuration schema does not declare the member at all, so it reports an unknown-property violation rather than an enum violation.
Why: the two messages tell a client opposite things: 'this setting does not exist for this add-on' versus 'this setting exists but that value is not allowed'. An operator debugging a kube-proxy-style mode setting removes a legal setting instead of correcting its value, and message assertions on the enum violation fail. It also shows the served add-on configuration schema is missing members AWS publishes, so legal configurations are rejected too.
Fix: the add-on configuration schema data and the JSON-schema validator's error rendering in the UpdateAddon path of the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/update_addon.rs) — declare the member with its enumeration and emit the enumeration-violation sentence. Related but distinct open issue: 20261209T003343Z-eks-catalog-reads-omit-and-mis-render-published.md covers DescribeAddonConfiguration's served schema text on the READ path; this cause is the validation decision taken on UpdateAddon and is not covered there.
Traces: eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#25.

## Evidence
Cause 1 — eks-anywhere-list-include-status-enum#task#3 ListEksAnywhereSubscriptions: status expected 200, got 400; $.subscriptions missing — expected [], got None. Cluster also covers task#4 and task#5 of the same fixture.
Cause 2 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#20 DisassociateAccessPolicy: status expected 404, got 200; body expected {'clusterName': None, 'nodegroupName': None, 'fargateProfileName': None, 'addonName': None, 'subscriptionId': None, 'message': 'The specified resource could not be found.'}, got {} (empty_body); $headers.x-amzn-errortype expected 'ResourceNotFoundException', got None.
Cause 3 — eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#25 UpdateAddon (400/400): $.message value_mismatch — expected 'ConfigurationValue provided in request is not supported: Json schema validation failed with error: [$.mode: does not have a value in the enumeration [iptables, ipvs, nftables]]', got 'ConfigurationValue provided in request is not supported: Json schema validation failed with error: [$.mode: is not defined in the schema and the schema does not allow additional properties]'.

## Steps to Reproduce
1. Replay eks-anywhere-list-include-status-enum#task#3 (and task#4, task#5), and eks-access-policy-scope-addon-config-update-and-kro-capability-lifecycle#task#20 and #task#25.
2. Cause 1: eks.list_eks_anywhere_subscriptions(includeStatus=[<one or more EksAnywhereSubscriptionStatusValues tokens>]) on an account with no subscriptions — expect 200 with subscriptions == [].
3. Cause 2: on a cluster with an access entry, eks.disassociate_access_policy(clusterName=<c>, principalArn=<p>, policyArn=<a policy that is NOT associated>) — expect 404, header x-amzn-errortype 'ResourceNotFoundException' and message 'The specified resource could not be found.'.
4. Cause 3: eks.update_addon(clusterName=<c>, addonName=<an add-on whose schema enumerates a member>, configurationValues='{"mode":"<a value outside the enumeration>"}') — expect 400 whose message reports the enumeration violation and lists the schema's permitted values, not 'is not defined in the schema and the schema does not allow additional properties'.
