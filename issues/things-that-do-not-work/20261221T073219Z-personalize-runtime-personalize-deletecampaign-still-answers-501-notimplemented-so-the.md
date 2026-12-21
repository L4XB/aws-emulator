Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize-runtime.get-personalized-ranking-round-trip personalize-runtime.recommendations-recipe-type-mismatch-rejected
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 86298a059e53a465be8920180a7883881747f0d7

# personalize DeleteCampaign still answers 501 NotImplemented, so the GetPersonalizedRanking round trip is killed in its teardown

> _Note: this issue was identified against the code base at commit `86298a059e53a465be8920180a7883881747f0d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCampaign

## Description
Cause 1 of 1: DeleteCampaign is still the generated scaffold and answers HTTP 501 NotImplemented for every well-formed request, so a campaign created over the wire can never be removed and any caller that deletes a campaign and then waits for it to disappear hangs. Failing check: personalize-runtime.get-personalized-ranking-round-trip (the check builds a full aws-personalized-ranking pipeline, calls GetPersonalizedRanking, then runs its registered cleanups; its process is killed at the 60 s budget inside that teardown).

This re-grounds the already-open issue 20261217T043504Z-personalize-runtime-personalize-deletecampaign-is-an-unimplemented-501-scaffold-so.md, which names this same operation, handler file and check id; this replay confirms the defect is still present at the current commit (the replay report did NOT mark the check as OWNED or ALREADY FILED, so it is re-filed here rather than skipped). It is NOT a regression of the fixed issue 20261110T163937Z-personalize-runtime-personalize-provisioning-never-reaches-an-active-campaign-inside.md, which carried the same check id: provisioning now reaches an ACTIVE campaign on the first poll of every loop, and the whole remaining budget is consumed in the teardown's DeleteCampaign retries.

AWS: Smithy com.amazonaws.personalize#DeleteCampaign — input DeleteCampaignRequest with one member campaignArn (target Arn, @required, @length 0..256, @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$), @idempotent, output shape Unit (empty body) with HTTP 200. Its ONLY modeled failures are InvalidInputException (400), ResourceInUseException (409) and ResourceNotFoundException (404, documented "Could not find the specified resource"). Documentation: DeleteCampaign "Removes a campaign by deleting the solution deployment... A deleted campaign can no longer be specified in a GetRecommendations request". After an accepted DeleteCampaign, DescribeCampaign (which models only 400/404) for the same ARN is refused as ResourceNotFoundException — the fixed absent-resource text with the campaign ARN taken verbatim from the request as its only variable part. AWS never answers 501 for this operation and the model admits no NotImplemented envelope.

Emulator: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs still carries the '//! SCAFFOLDED, NOT IMPLEMENTED' marker (line 4) and its handle body ends in Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign")) (line 172), i.e. HTTP 501 NotImplemented with no state change. Nothing is removed from the campaign map, so DescribeCampaign keeps answering 200 with the campaign ACTIVE indefinitely, the campaign entry the Personalize Runtime inference registry holds is never withdrawn, and DeleteSolution — which refuses while a campaign still deploys one of the solution's versions — can never succeed either, leaving the solution, its versions and the dataset group unremovable. In the failing check the teardown retries DeleteCampaign three times sleeping between attempts, which alone exhausts the 60 s check budget before the following describe-until-gone poll is ever entered; the process is killed, which is why the replay reports only "the check timed out" and no botocore error.

Why: a client cannot release a Personalize deployment. The documented lifecycle (create a campaign, serve inference, delete the campaign, redeploy the solution later) dead-ends: the campaign name and ARN stay occupied so a re-create of the same name collides, the solution and dataset group underneath stay undeletable, and any application or test that cleans up after itself hangs in its delete-then-wait loop instead of being told anything. A caller that handles the three modeled refusals (400/409/404) instead receives an unmodeled 501 envelope its SDK surfaces as an unknown error.

Fix: the DeleteCampaign handler, services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs — resolve campaignArn against the campaign map in the Personalize state store, remove the record and the inference-registry entry CreateCampaign registered (so GetRecommendations/GetPersonalizedRanking/GetActionRecommendations stop serving it), answer 200 with the empty output, refuse an ARN naming no campaign with ResourceNotFoundException (404) and a campaign whose own create/update is still outstanding with ResourceInUseException (409); then delete the SCAFFOLDED marker line.

Traces: personalize-runtime.get-personalized-ranking-round-trip. The suite reported 3 personalize-runtime mismatches (11/14) but printed details for only two of them, so one failing check id is unknown and is not clustered here.

## Evidence
Suite report: personalize-runtime 11/14 (79%), 3 failed. [mismatch] personalize-runtime.get-personalized-ranking-round-trip — "the check timed out: its process outlived its 60s budget and was killed", with no botocore error reported. The check provisions schema -> dataset group -> dataset -> dataset import job -> solution -> solution version -> campaign (every status poll now returns ACTIVE on its first iteration), calls GetPersonalizedRanking, then runs the cleanups it registered, the first of which is:
    _delete_and_wait_gone(describe_fn=personalize.describe_campaign(campaignArn=<arn>), delete_fn=personalize.delete_campaign(campaignArn=<arn>), timeout_s=900, interval_s=20)
    for _ in range(3): try delete_fn(); break except Exception: time.sleep(interval_s)
Expected: DeleteCampaign -> HTTP 200 with an empty body, then DescribeCampaign -> HTTP 404 ResourceNotFoundException whose message is the fixed absent-campaign text with the campaign ARN from the request, so the retry loop breaks on its first attempt and the wait returns at once.
Actual: DeleteCampaign -> HTTP 501 NotImplemented (unmodeled; the operation models only 400 InvalidInputException / 409 ResourceInUseException / 404 ResourceNotFoundException), so all three attempts raise and the loop sleeps between each, exhausting the check budget; DescribeCampaign would keep answering 200 with the campaign still ACTIVE for the remaining wait, and the following DeleteSolution is then refused because a campaign still deploys one of its versions.
Source state at the replayed commit: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs line 4 '//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented and asserts NOTHING about DeleteCampaign's real behaviour'; line 172 'Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign"))'. The campaign ARN, the retry interval and the 900 s wait cap are values of one run and not part of the requirement; the requirement is that an accepted DeleteCampaign answers 200 with an empty body and that the following DescribeCampaign is refused as ResourceNotFoundException.

## Steps to Reproduce
1. Boot the emulator.
2. personalize.CreateSchema(name=<n>, schema=<Interactions avro schema>) -> 200; personalize.CreateDatasetGroup(name=<n>) -> 200; poll DescribeDatasetGroup until ACTIVE.
3. personalize.CreateDataset(datasetType="Interactions", schemaArn=<arn>, datasetGroupArn=<arn>) -> 200; put an interactions CSV in an S3 bucket and personalize.CreateDatasetImportJob(dataSource={"dataLocation": "s3://<bucket>/interactions.csv"}, roleArn=<role>) -> 200; poll DescribeDatasetImportJob until ACTIVE.
4. personalize.CreateSolution(recipeArn="arn:aws:personalize:::recipe/aws-personalized-ranking", datasetGroupArn=<arn>) -> 200; personalize.CreateSolutionVersion(solutionArn=<arn>) -> 200; poll DescribeSolutionVersion until ACTIVE.
5. personalize.CreateCampaign(name=<n>, solutionVersionArn=<arn>) -> 200; poll DescribeCampaign until ACTIVE.
6. personalize.DeleteCampaign(campaignArn=<the campaign ARN from step 5>). Observed: HTTP 501 NotImplemented. Expected: HTTP 200 with an empty body.
7. personalize.DescribeCampaign(campaignArn=<same ARN>). Observed: HTTP 200, campaign still present with status ACTIVE. Expected: HTTP 404 ResourceNotFoundException naming that campaign ARN.
8. personalize.DeleteSolution(solutionArn=<arn from step 4>). Observed: refused because a campaign still deploys one of its versions — a refusal no client can clear, since step 6 can never succeed.
9. Replay personalize-runtime.get-personalized-ranking-round-trip: provisioning and the GetPersonalizedRanking call complete, then the teardown's three DeleteCampaign attempts sleep between retries and the check process is killed at its 60 s budget.
