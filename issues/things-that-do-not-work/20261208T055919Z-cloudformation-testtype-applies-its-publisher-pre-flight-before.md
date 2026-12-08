Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.type-registry-not-found-errors
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|TestType|CFNRegistryException
Issue-Commit: ef38f86e1ad79d6059732bf97fed9b1ad647487c

# cloudformation TestType applies its publisher pre-flight before resolving the named extension, so a nonexistent type is refused 400 CFNRegistryException instead of 404 TypeNotFoundException

> _Note: this issue was identified against the code base at commit `ef38f86e1ad79d6059732bf97fed9b1ad647487c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestType

## Description
REOPENS 20261029T214321Z-cloudformation-type-registry-testtype-s-publisher-gate-refuses.md: its fix left the call refused. That issue's Cause 1 named this exact check and this exact refusal; after the fix the call still answers the publisher refusal and the modelled 404 branch is still unreachable, so this is not a new defect but the same one, now gated differently.

One net-new root cause of service `cloudformation`.

Cause 1 of 1: TestType's publisher pre-flight runs before the registry is consulted, so the not-found refusal is unreachable.

AWS:      Smithy models TestType (com.amazonaws.cloudformation#TestType) with exactly two errors — `CFNRegistryException` (errorKind client, httpError 400, awsQueryError CFNRegistryException/400) and `TypeNotFoundException` (client, httpError 404, awsQueryError TypeNotFoundException/404) — and documents the 404 as "The specified extension doesn't exist in the CloudFormation registry." Recorded behaviour of the suite: a TestType call that identifies, by `Arn`, an extension registered nowhere in the caller's account and Region is refused with HTTP 404, Error.Code `TypeNotFoundException`, Error.Message `The type '<Namespace::Service::Resource>' cannot be found.` The message's fixed text is `The type '` + `' cannot be found.`; its one variable part is the three-part extension type name, and the recording shows AWS naming the extension by that three-part NAME form (Namespace::Service::Resource) even when the request identified it by ARN — i.e. the name is reconstructed from the ARN's `type/<kind>/<Namespace-Service-Resource>/<version>` segment, not echoed as the raw ARN. The same not-found refusal is what the check also asserts for DeactivateType, DeregisterType, SetTypeConfiguration and SetTypeDefaultVersion on the same missing type, and those four already answer it; TestType is the one operation that does not. The publisher-registration refusal is recorded behaviour only (no modelled error distinguishes it) and is NOT what AWS answers here: the account used by this check has registered no publisher, and AWS still resolves the named extension first and reports that it does not exist.

Emulator: the same call answers HTTP 400, Error.Code `CFNRegistryException`, Error.Message `You must register as a publisher with CloudFormation to call test-type.` The handler reads the caller's publisher registration as an unconditional pre-flight and returns that refusal before any registry lookup, so for a caller that is not a registered publisher no TestType request can ever reach `TypeNotFoundException`, whatever extension it names. The handler's own module documentation states this ordering deliberately ("this is a PRE-FLIGHT of the whole operation: it is answered ... before the registry is consulted at all ... An account that is not a publisher therefore never learns from this operation whether the extension it named exists") — that documented rule is the divergence.

Why: a client gets the wrong error class and the wrong HTTP status for a missing extension. Status-based layers (retry/5xx-vs-4xx routing, 404-to-absent mapping) and error-code taxonomies branch on 400/CFNRegistryException where AWS sends 404/TypeNotFoundException, so "extension not registered" is indistinguishable from "caller not entitled". A tool that follows the emulator's advice and registers as a publisher then gets a different answer from the emulator than from AWS for the same request, and CLI/SDK wrappers that key resource-absence off TypeNotFoundException never see it. It also makes the type-registry error surface internally inconsistent: four sibling operations report the missing type correctly and TestType does not.

Fix: the TestType handler's gate ordering — resolve the extension the request identifies against this account/Region registry (and the AWS-published set) FIRST and answer the modelled 404 when nothing answers to it; apply the publisher-registration gate only where AWS does, i.e. not ahead of extension resolution. The 404 message must render the three-part extension type name parsed out of an ARN-form identifier rather than the ARN string, so that an ARN-identified missing type produces `The type 'Namespace::Service::Resource' cannot be found.` Keep the existing publisher refusal text and 400 class for the case AWS does use it in; no other operation's gate changes.

Traces: cloudformation.type-registry-not-found-errors.

## Evidence
Failing check cloudformation.type-registry-not-found-errors [mismatch], assertion at check line 73 (the `cf.test_type(Arn=private_arn)` expectation):

  File "check_cloudformation_type_registry_not_found_errors.py", line 73, in run
    _expect_error(
  File "check_cloudformation_type_registry_not_found_errors.py", line 20, in _expect_error
    assert error == expected, f"expected {expected!r}, got {error!r}"
  AssertionError: expected ('TypeNotFoundException', "The type 'Sim2realBehav::Probe::780f3742f2c8' cannot be found."), got ('CFNRegistryException', 'You must register as a publisher with CloudFormation to call test-type.')

Expected vs actual:
  expected: HTTP 404, Error.Code TypeNotFoundException, Error.Message "The type '<Namespace::Service::Resource>' cannot be found."
  actual:   HTTP 400, Error.Code CFNRegistryException, Error.Message "You must register as a publisher with CloudFormation to call test-type."

Message anatomy: in the expected message, `The type '` and `' cannot be found.` are the fixed text; `Sim2realBehav::Probe::780f3742f2c8` is a per-run value — the check builds the type name as `Sim2realBehav::Probe::<ctx.unique_name()[:20]>`, so the trailing token differs every run and only the three-part NAME form (not the ARN the request carried) is part of the template. The actual message is entirely fixed text and carries nothing from the request.

Positive control in the same check passes, so the type-management API family and this account's wiring work: DescribeType(Type='RESOURCE', TypeName='AWS::S3::Bucket') resolves the real type. The four sibling expectations on the SAME missing type — DeactivateType, DeregisterType, SetTypeConfiguration, SetTypeDefaultVersion, all asserting ('TypeNotFoundException', "The type '<name>' cannot be found.") — are reached and pass, and ActivateType's and PublishType's CFNRegistryException expectations pass; TestType is the single diverging call.

Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): TestType errors = CFNRegistryException {errorKind: client, httpError: 400, awsQueryError CFNRegistryException/400}, TypeNotFoundException {errorKind: client, httpError: 404, awsQueryError TypeNotFoundException/404}; input members Arn (TypeArn, length 0..1024, pattern ^arn:aws[A-Za-z0-9-]{0,64}:cloudformation:[A-Za-z0-9-]{1,64}:([0-9]{12})?:type/.+$), Type (ThirdPartyType enum), TypeName (TypeName, length 10..204, pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}$), VersionId, LogDeliveryBucket; TestType is @idempotent.

Emulator source: services/service-com-amazonaws-cloudformation-cloudformation/src/ops/test_type.rs — the publisher gate is evaluated at lines 204-210 (`if store.publisher(None).is_none() { return Err(registry_exception(NOT_A_PUBLISHER.to_string())); }`), ahead of the registry resolution at lines 212-242 that produces `type_not_found(...)`; the ordering is asserted as intended in the module doc comment at lines 24-47, and NOT_A_PUBLISHER is defined at lines 281-282. The 404 path at lines 227-241 passes `identifier.named()`, which for an ARN-form request is the ARN (see `Identifier::named`, lines 303-311), not the three-part type name the recorded message carries.

## Steps to Reproduce
1. Pick a region and build an identifier for an extension registered nowhere, e.g. type name `Sim2realBehav::Probe::<token>` and the private type ARN `arn:aws:cloudformation:<region>:111122223333:type/resource/Sim2realBehav-Probe-<token>/00000001`.
2. As an account that has NOT called RegisterPublisher, call cloudformation.TestType(Arn=<that private type ARN>).
3. Observe HTTP 400 / Error.Code CFNRegistryException / Error.Message 'You must register as a publisher with CloudFormation to call test-type.'. AWS answers HTTP 404 / TypeNotFoundException / "The type 'Sim2realBehav::Probe::<token>' cannot be found."
4. Controls that must keep working after the fix:
   - DescribeType(Type='RESOURCE', TypeName='AWS::S3::Bucket') still resolves the real type (TypeName echoed back).
   - DeactivateType / DeregisterType / SetTypeConfiguration / SetTypeDefaultVersion on the same missing type still answer TypeNotFoundException with "The type '<Namespace::Service::Resource>' cannot be found."
   - ActivateType(PublicTypeArn=<public type ARN>) still answers CFNRegistryException 'TypeName is invalid', and PublishType(Arn=<private type ARN>) still answers CFNRegistryException 'Type not found in your account.'
   - A TestType call naming an extension that DOES exist and is private still honours whatever publisher entitlement AWS requires there.
5. Re-replay to confirm: cloudformation.type-registry-not-found-errors.
