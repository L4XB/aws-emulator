Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-custom-lens-share-listing
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-custom-lens-share-listing wellarchitected-custom-lens-version-difference-listing wellarchitected-profile-from-template-shares-and-deletion wellarchitected-profile-workload-association-lifecycle wellarchitected-tool-profile-lifecycle wellarchitected-workload-trusted-advisor-check-listings wellarchitected-review-template-lens-upgrade-and-shares
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$.ResourceId
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$.ResourceType
Issue-Key: wellarchitected|ListLensShares|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListLensShares|4xx->4xx|$.ResourceId
Issue-Key: wellarchitected|GetLensVersionDifference|4xx->4xx|$.Message
Issue-Key: wellarchitected|GetProfile|4xx->4xx|$.Message
Issue-Key: wellarchitected|UpgradeReviewTemplateLensReview|4xx->4xx|$.Message
Issue-Key: wellarchitected|UpgradeReviewTemplateLensReview|4xx->4xx|$.ResourceId
Issue-Key: wellarchitected|UpgradeReviewTemplateLensReview|4xx->4xx|$.ResourceType
Issue-Key: wellarchitected|UpgradeReviewTemplateLensReview|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|UpgradeReviewTemplateLensReview|4xx->4xx|status
Issue-Related: 20261209T084836Z-wellarchitected-validationexception-message-reason-and-fields-diverge-from-aws.md
Issue-Commit: 5ef4ed89cff68fbaba88752bb12229761b3bbe77

# ResourceNotFoundException is missed or mis-shaped: wrong status, ResourceId and message

> _Note: this issue was identified against the code base at commit `5ef4ed89cff68fbaba88752bb12229761b3bbe77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLensShares

## Description
Seven causes, one shared fault: the emulator's not-found path. Smithy: ResourceNotFoundException {Message (required), ResourceId (required), ResourceType (required)}, httpError 404. AWS words this error to one template — Message "[ResourceNotFound] <RESOURCE_TYPE> with id <resource id> not found" (optionally followed by a sentence naming the precondition), with ResourceId carrying the bare resource identifier and ResourceType the resource-type token. The emulator instead emits its own prose, ARNs where AWS puts ids, and in two cases the wrong status altogether.

Cause 1 of 7: ListLensShares on a lens that exists but is not published returns 200.
AWS: recorded behavior only — 404 ResourceNotFoundException with ResourceType "LENS", ResourceId the lens id taken from the request, and Message "[ResourceNotFound] LENS with id <lens id> not found. Lens is not published." (fixed text apart from the id).
Emulator: 200 with a share listing; no error body, no x-amzn-errortype header.
Why: a client reading the shares of a draft lens is told the lens is shareable, so it never learns it must publish first.
Fix: ListLensShares' handler — gate on the lens's published state before listing.
Traces: wellarchitected-custom-lens-share-listing#task#2.

Cause 2 of 7: ListLensShares' own not-found body puts an ARN in ResourceId and rewords the Message.
AWS: ResourceId is the bare lens id from the request; Message "[ResourceNotFound] LENS with id <lens id> not found. Lens is not published."
Emulator: ResourceId is the full lens ARN and Message is "[ResourceNotFound] No lens with alias <lens arn> was found in account <account id>."
Why: clients that key retries or cache invalidation on ResourceId get an ARN where AWS hands back an id, and the message does not state the publish precondition.
Fix: ListLensShares' error construction + the shared ResourceNotFoundException serializer.
Traces: wellarchitected-custom-lens-share-listing#task#8.

Cause 3 of 7: GetLensVersionDifference's not-found message for an absent lens version.
AWS: recorded behavior only — Message "[ResourceNotFound] Lens <lens arn from the request> with version <version from the request> does not exist" (fixed text; arn and version are request values).
Emulator: "[ResourceNotFound] No version <version> of the lens with alias <lens arn> was found in account <account id>."
Why: a message that differs from AWS's wording breaks clients and operators matching on it.
Fix: GetLensVersionDifference's handler/error construction.
Traces: wellarchitected-custom-lens-version-difference-listing#task#8.

Cause 4 of 7: GetProfile's not-found message for a deleted profile.
AWS: Message "[ResourceNotFound] PROFILE with id <profile ARN as supplied in the request> not found".
Emulator: "[ResourceNotFound] No profile with ARN <profile arn> was found in account <account id>."
Why/Fix: as Cause 3, in GetProfile's error construction.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#10.

Cause 5 of 7: ListProfileShares' not-found message for a deleted profile — same divergence as Cause 4 on a different operation (AWS: "[ResourceNotFound] PROFILE with id <profile arn> not found"; emulator: "No profile with ARN ... was found in account ...").
Fix: ListProfileShares' error construction.
Traces: wellarchitected-profile-from-template-shares-and-deletion#task#11.

Cause 6 of 7: ListCheckSummaries' not-found message for an absent workload.
AWS: Message "[ResourceNotFound] WORKLOAD with id <workload id from the request> not found".
Emulator: "[ResourceNotFound] No workload with ID <workload id> was found in account <account id>."
Fix: ListCheckSummaries' error construction.
Traces: wellarchitected-workload-trusted-advisor-check-listings#task#9.

Cause 7 of 7: UpgradeReviewTemplateLensReview returns 400 ValidationException where AWS returns 404 ResourceNotFoundException.
AWS: Smithy UpgradeReviewTemplateLensReview models both ResourceNotFoundException (404) and ValidationException (400). Recorded response for a lens alias not associated with the template: 404 with ResourceType "LENS", ResourceId the lens alias from the request, and Message "[ResourceNotFound] LENS with id <lens alias> not found. Lens <lens alias> is not associated with this review template".
Emulator: 400 with x-amzn-errortype "ValidationException:http://internal.amazon.com/coral/com.amazonaws.wellarchitected/" and Message "[Validation] No lens review for lens alias <alias> was found in review template <template arn>." — wrong status, wrong error shape, no ResourceId/ResourceType.
Why: a client catching ResourceNotFoundException to create the association never catches it, and a 400 is not retried/handled the way a 404 is.
Fix: UpgradeReviewTemplateLensReview's handler — raise ResourceNotFoundException for an unassociated lens.
Traces: wellarchitected-review-template-lens-upgrade-and-shares#task#8.

## Evidence
Cause 1: expected status 404 with ResourceType 'LENS', ResourceId '<lens id>', Message '[ResourceNotFound] LENS with id <lens id> not found. Lens is not published.'; actual status 200 and no error members.
Cause 2: expected ResourceId '<lens id>'; actual 'arn:aws:wellarchitected:<region>:<account>:lens/<lens id>'. Expected Message '[ResourceNotFound] LENS with id <lens id> not found. Lens is not published.'; actual '[ResourceNotFound] No lens with alias <arn> was found in account <account>.'
Cause 3: expected '[ResourceNotFound] Lens <arn> with version <v> does not exist'; actual '[ResourceNotFound] No version <v> of the lens with alias <arn> was found in account <account>.'
Cause 4/5: expected '[ResourceNotFound] PROFILE with id <profile arn> not found'; actual '[ResourceNotFound] No profile with ARN <arn> was found in account <account>.'
Cause 6: expected '[ResourceNotFound] WORKLOAD with id <id> not found'; actual '[ResourceNotFound] No workload with ID <id> was found in account <account>.'
Cause 7: expected status 404 ResourceNotFoundException (ResourceType 'LENS', ResourceId '<lens alias>', Message '[ResourceNotFound] LENS with id <alias> not found. Lens <alias> is not associated with this review template'); actual status 400 ValidationException.

## Steps to Reproduce
Replay the wellarchitected wire fixtures and inspect: wellarchitected-custom-lens-share-listing#task#2 (ListLensShares on an unpublished custom lens) and #task#8 (ListLensShares on a deleted lens), wellarchitected-custom-lens-version-difference-listing#task#8 (GetLensVersionDifference for a version that does not exist), wellarchitected-profile-from-template-shares-and-deletion#task#10 and #task#11 (GetProfile / ListProfileShares on a deleted profile), wellarchitected-workload-trusted-advisor-check-listings#task#9 (ListCheckSummaries on a deleted workload), wellarchitected-review-template-lens-upgrade-and-shares#task#8 (UpgradeReviewTemplateLensReview for a lens alias not associated with the template).
