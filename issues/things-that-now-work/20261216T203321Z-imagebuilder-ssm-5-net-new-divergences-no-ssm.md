Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: imagebuilder__ssm.distribution-ssm-output-to-a-string-list-parameter-rejected-until-it-is-a-string imagebuilder__ssm.distribution-ssm-output-without-a-data-type-on-a-text-parameter-rejected imagebuilder__ssm.update-distribution-to-an-ec2-image-output-on-a-text-parameter-rejected imagebuilder__ssm.recipe-parent-image-naming-a-missing-parameter-rejected-until-it-exists imagebuilder__ssm.recipe-parent-image-parameter-without-an-ami-id-rejected-until-overwritten
Issue-Key: imagebuilder__ssm.distribution-ssm-output-to-a-string-list-parameter-rejected-until-it-is-a-string|_refused#8|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {accepted!r}")
Issue-Key: imagebuilder__ssm.distribution-ssm-output-without-a-data-type-on-a-text-parameter-rejected|_refused#7|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {accepted!r}")
Issue-Key: imagebuilder__ssm.update-distribution-to-an-ec2-image-output-on-a-text-parameter-rejected|_refused#14|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {accepted!r}")
Issue-Key: imagebuilder__ssm.recipe-parent-image-naming-a-missing-parameter-rejected-until-it-exists|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {result!r}")
Issue-Key: imagebuilder__ssm.recipe-parent-image-parameter-without-an-ami-id-rejected-until-overwritten|_rejected#14|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {answer!r}")
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder com.amazonaws.ssm#AmazonSSM
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# imagebuilder__ssm: 5 net-new divergences — no SSM Parameter Store validation on distribution ssmParameterConfigurations (create and update) or on an SSM parentImage reference

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionConfiguration

## Description
Image Builder resolves and validates SSM parameters at control-plane call time. The emulator performs none of those checks, so five distinct refusals never happen. All five are grounded in failing checks of this run.

Cause 1 of 5: CreateDistributionConfiguration accepts an output parameter whose existing SSM parameter is not of type String.
AWS: Distribution.ssmParameterConfigurations[].parameterName is @required (Smithy: SsmParameterConfiguration.parameterName, length 1..1011, pattern ^[a-zA-Z0-9_.\-\/]+$) and Image Builder checks the named parameter in SSM; a parameter that exists with type StringList is refused — recorded behavior only (the operation's modeled errors do not name it): HTTP 400 `InvalidParameterValueException`, message "The value supplied for parameter 'distributions[0].ssmParameterConfigurations[0].parameterName' is not valid. Parameter '<parameterName>' exists but is not of type String." Fixed text is everything outside the two substitutions; the member path (its indices) comes from the request and <parameterName> is the parameter the request named. Nothing is stored: ListDistributionConfigurations shows no configuration under that name.
Emulator: HTTP 200, the configuration is created and its ARN returned.
Traces: imagebuilder__ssm.distribution-ssm-output-to-a-string-list-parameter-rejected-until-it-is-a-string.

Cause 2 of 5: CreateDistributionConfiguration accepts an output whose dataType does not match the existing parameter's data type.
AWS: SsmParameterConfiguration.dataType (enum SsmParameterDataType) must agree with the parameter already in the Parameter Store; an output naming a text-typed parameter without aws:ec2:image is refused with HTTP 400 `InvalidParameterValueException` and "The value supplied for parameter 'distributions[0].ssmParameterConfigurations[0].dataType' is not valid. Parameter '<parameterName>' exists but is not of specified data-type aws:ec2:image." (recorded behavior only). Fixed text apart from the member path, <parameterName> and the data type named by the request/default. Nothing is stored.
Emulator: HTTP 200, the configuration is created.
Traces: imagebuilder__ssm.distribution-ssm-output-without-a-data-type-on-a-text-parameter-rejected.

Cause 3 of 5: UpdateDistributionConfiguration performs the same dataType check nowhere.
AWS: the same refusal on the update path (HTTP 400 InvalidParameterValueException, same message template as Cause 2), and the stored description/ssmParameterConfigurations are left exactly as they were.
Emulator: HTTP 200 with a distributionConfigurationArn, and the stored distribution is overwritten.
Traces: imagebuilder__ssm.update-distribution-to-an-ec2-image-output-on-a-text-parameter-rejected.

Cause 4 of 5: CreateImageRecipe accepts a parentImage naming an SSM parameter that does not exist.
AWS: parentImage (@required, Smithy: CreateImageRecipe.parentImage) may be an ssm: parameter reference, which Image Builder resolves at create time; an absent parameter is refused with HTTP 400 `ResourceNotFoundException` whose message is the fixed head "The following required resource 'SsmParameter' cannot be found: '" + the parameter name from the request + "'." (recorded behavior only).
Emulator: HTTP 200 with an imageRecipeArn and latestVersionReferences — the recipe is created against a parameter that is not there.
Traces: imagebuilder__ssm.recipe-parent-image-naming-a-missing-parameter-rejected-until-it-exists.

Cause 5 of 5: CreateImageRecipe accepts a parentImage whose SSM parameter holds something that is not an AMI id.
AWS: refused with HTTP 400 `InvalidParameterValueException` and the wholly fixed message "The value supplied for parameter 'parentImage' is not valid. The supplied SSM Parameter is not an AMI ID." (recorded behavior only); the refused recipe appears in no recipe listing.
Emulator: HTTP 200, recipe version 2.0.0 created.
Traces: imagebuilder__ssm.recipe-parent-image-parameter-without-an-ami-id-rejected-until-overwritten.

Why (all five): a client that relies on Image Builder refusing a mistyped or absent SSM parameter at configuration time gets a configuration or recipe the emulator reports as healthy and only fails much later (or never), and negative-path handling for InvalidParameterValueException / ResourceNotFoundException is never exercised; the refused request also must leave no stored resource behind, which the emulator violates by storing one.
Fix: the SSM resolution/validation step of CreateDistributionConfiguration, UpdateDistributionConfiguration and CreateImageRecipe handlers (the cross-service read of the ssm store plus the refusal wording), ahead of the first write.

## Evidence
Cause 1 expected: ('InvalidParameterValueException', "The value supplied for parameter 'distributions[0].ssmParameterConfigurations[0].parameterName' is not valid. Parameter '<name>' exists but is not of type String."); actual: 200 with 'arn:...:distribution-configuration/<name>' (AssertionError "the call was expected to be refused but was accepted").
Cause 2/3 expected: ('InvalidParameterValueException', "The value supplied for parameter 'distributions[0].ssmParameterConfigurations[0].dataType' is not valid. Parameter '<name>' exists but is not of specified data-type aws:ec2:image."); actual: 200 (create returns the ARN; update returns HTTP 200 with distributionConfigurationArn and clientToken).
Cause 4 expected: ('ResourceNotFoundException', "The following required resource 'SsmParameter' cannot be found: '<parameter>'."); actual: HTTP 200 with imageRecipeArn .../1.0.0 and latestVersionReferences.
Cause 5 expected: ('InvalidParameterValueException', "The value supplied for parameter 'parentImage' is not valid. The supplied SSM Parameter is not an AMI ID."); actual: HTTP 200 with imageRecipeArn .../2.0.0.

## Steps to Reproduce
Replay the five imagebuilder__ssm checks listed in trace_ids. Each seeds an SSM parameter (or deliberately omits it) with ssm.put_parameter, then calls CreateDistributionConfiguration / UpdateDistributionConfiguration with distributions[0].ssmParameterConfigurations, or CreateImageRecipe with an ssm: parentImage, and asserts the refusal code+message and that nothing was stored.
