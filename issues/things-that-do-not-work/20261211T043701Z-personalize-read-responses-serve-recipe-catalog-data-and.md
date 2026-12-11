Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-catalog-list-recipes
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-catalog-list-recipes personalize-recipe-feature-transformation-describes personalize-schema-listing-membership
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-customers-who-viewed-x-also-viewed"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-customers-who-viewed-x-also-viewed"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-frequently-bought-together"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-frequently-bought-together"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-purchases"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-purchases"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-views"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-popular-items-by-views"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-recommended-for-you"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-ecomm-recommended-for-you"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-affinity"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-affinity"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-item-attribute-affinity"]
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-next-best-action"]
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking-v2"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-personalized-ranking-v2"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-popularity-count"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-popularity-count"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-semantic-similarity"]
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-similar-items"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-similar-items"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-sims"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-sims"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-trending-now"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-trending-now"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization-v2"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-personalization-v2"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-user-segmentation"]
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-because-you-watched-x"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-because-you-watched-x"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-more-like-x"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-more-like-x"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-most-popular"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-most-popular"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-top-picks"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-top-picks"].lastUpdatedDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-trending-now"].creationDateTime
Issue-Key: personalize|ListRecipes|2xx->2xx|$.recipes[name="aws-vod-trending-now"].lastUpdatedDateTime
Issue-Key: personalize|DescribeRecipe|2xx->2xx|$.recipe.description
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-7183da44"].creationDateTime
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-7183da44"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 5ffe127179322c2a1c0492c00c002864cc4fbff8

# personalize read responses serve recipe-catalog data and timestamps AWS never returns

> _Note: this issue was identified against the code base at commit `5ffe127179322c2a1c0492c00c002864cc4fbff8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecipes

## Description
Three defects in the data Personalize read paths serve. All three steps match on HTTP status (200 vs 200) and carry no error code or error message — only the response bodies diverge. 3 causes; each has its own fixture and step, listed under its own Traces line, and all three must be closed before submitting.

Cause 1 of 3: the published recipe catalog ListRecipes enumerates is incomplete and every entry reports one hard-coded instant for both of its Date members.
AWS: Smithy ListRecipes -> ListRecipesResponse.recipes (list of RecipeSummary, @length 0..100, paginated by nextToken/maxResults); RecipeSummary members name (Name, @length 1..63, pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$), recipeArn (Arn), status (Status), creationDateTime and lastUpdatedDateTime (both target Date, type timestamp, documented "The date and time (in Unix time) that the recipe was created / was last updated"), domain (Domain enum). The model does not enumerate the catalog's membership or its dates, so: recorded behavior only. The recording shows (a) recipes the emulator does not publish at all — aws-item-attribute-affinity, aws-next-best-action, aws-semantic-similarity and aws-user-segmentation, each with recipeArn arn:aws:personalize:::recipe/<name> and status ACTIVE; and (b) that creationDateTime is per-recipe — the launch-era recipes report one date and a later-published recipe such as aws-item-affinity reports a later one — while lastUpdatedDateTime is the catalog's own last-update instant and is NOT equal to the recipe's creationDateTime. The requirement is the published catalog's membership and the per-recipe shape of those two dates; the literal epoch numbers in any one recording are that catalog's values, not a template to copy.
Emulator: it serves a hard-coded catalog that omits those four recipes entirely ("$.recipes[name=\"aws-item-attribute-affinity\"]: missing", likewise aws-next-best-action, aws-semantic-similarity, aws-user-segmentation) and stamps EVERY recipe's creationDateTime and lastUpdatedDateTime with the same single constant 1543622400 (2018-12-01T00:00:00Z) regardless of when that recipe was published or last updated, so both members diverge on every one of the ~20 recipes it does publish.
Why: a client that discovers recipes through ListRecipes cannot see four recipes the real service publishes, so a workflow that picks a user-segmentation, semantic-similarity, next-best-action or item-attribute-affinity recipe finds nothing to select and a CreateSolution naming one of those ARNs is refused as an invalid recipe — whole use cases are unreachable, not merely mis-labelled. A client that keys a cache on, or displays, the catalog's dates sees every recipe claiming to have been created and last updated at the same instant, so "newest recipe" ordering and any change detection on lastUpdatedDateTime are meaningless.
Fix: the static recipe catalog in the Personalize state's pipeline module — the RECIPES table and the single catalog-date constant it is read through (see Traces for file/line). The table needs the missing recipes added (with their recipeType, domain, description and service_by/supports_update properties), and each entry needs its own publication date plus a catalog last-updated instant distinct from it, instead of one shared constant returned for both members by recipe_summary/recipe output builders.
Traces: personalize-catalog-list-recipes#task#1 (ListRecipes, 200 vs 200). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state/pipeline.rs line 114 (RECIPE_CATALOG_SECONDS_SINCE_EPOCH = 1_543_622_400), lines 118-120 (recipe_catalog_date_time) and lines 144-332 (the RECIPES table).

Cause 2 of 3: DescribeRecipe returns a paraphrased description instead of the description AWS publishes for the recipe.
AWS: Smithy DescribeRecipe takes recipeArn (Arn, required, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$) and returns Recipe, whose description member (target Description) is documented "The description of the recipe"; errors InvalidInputException (400) and ResourceNotFoundException (404). The model does not carry the text, so: recorded behavior only — the recording shows AWS's published description for the User-Personalization recipe, "Predicts items a user will interact with and performs exploration on cold items. Based on Hierarchical Recurrent Neural Networks which model the temporal order of user-item interactions." That whole sentence pair is fixed text of the catalog entry: it has no variable parts taken from the request or from state.
Emulator: it answers 200 with its own wording, "Predicts the items a user will interact with, from the user's own interaction history and the newest items in the catalog." — same recipe, different prose, so no byte of the published description is reproduced.
Why: the description is the only thing in the Recipe shape that tells a caller what the recipe does and which algorithm family it is built on; a client that surfaces it in a recipe picker, matches on it, or documents a chosen recipe from it reports text the real service never emits, and the algorithmic detail AWS states (cold-item exploration, HRNN) is lost. The same hard-coded strings are what ListRecipes/DescribeRecipe both read, so the divergence is catalog-wide rather than specific to one read.
Fix: the description field of each entry in the same static RECIPES catalog (the value DescribeRecipe's output builder copies into Recipe.description) must carry the catalog's published description verbatim for every recipe, not an emulator-authored summary.
Traces: personalize-recipe-feature-transformation-describes#task#1 (DescribeRecipe, 200 vs 200). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state/pipeline.rs lines 144-332 (RECIPES entry descriptions; the aws-user-personalization entry is lines 145-153).

Cause 3 of 3: ListSchemas serialises the schema summaries' Date members with sub-millisecond precision, so neither timestamp has the shape AWS returns.
AWS: Smithy ListSchemas -> ListSchemasResponse.schemas (list of DatasetSchemaSummary); DatasetSchemaSummary.creationDateTime and .lastUpdatedDateTime target Date (type timestamp) with no timestampFormat override, so under awsJson1_1 they are epoch-seconds numbers. The literal instant is per-run and the corpus therefore records it as '<shaped-not-asserted>': recorded behavior only for the precision. Hypothesis: the asserted shape is epoch seconds at AWS's at-most-millisecond resolution (no more than three fractional digits); the requirement is that the number have that recorded shape, never that it equal a particular run's instant.
Emulator: it emits the raw f64 conversion of the stored SystemTime, e.g. 1796962817.4021819 — seven fractional digits — for both $.schemas[*].creationDateTime and $.schemas[*].lastUpdatedDateTime, which fails the recorded timestamp shape on every ListSchemas page.
Why: a client that round-trips the value (storing it, re-sending it, or comparing it with a timestamp obtained from another AWS API), or that renders/hashes the raw JSON number, sees a resolution AWS never produces and disagrees with the real service; it also leaks the emulator's wall-clock resolution inside a modelled value.
Fix: the shared timestamp helper the Personalize read handlers funnel through — the SystemTime -> aws_smithy_types::DateTime conversion in the service's state module — must build the DateTime at AWS's epoch-seconds resolution instead of being handed the full as_secs_f64 value; the schema-summary output builder then inherits the correct shape. Note: the open issue 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md describes this same over-precision defect and even lists ListSchemas among its keys, but it does NOT own this replay key (the replay reports this cluster unowned, because its recorded key embeds a per-run schema name), so this cause is filed with its own wire step and the two should be closed together.
Traces: personalize-schema-listing-membership#task#2 (ListSchemas, 200 vs 200). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state.rs lines 454-457 (timestamp_of, DateTime::from_secs_f64(since_epoch.as_secs_f64())) and lines 484-491 (the DatasetSchemaSummary builder).

## Evidence
Cause 1 — personalize-catalog-list-recipes#task#1, ListRecipes, expected 200 / actual 200: "$.recipes[name=\"aws-item-attribute-affinity\"]: missing (expected {'creationDateTime': 1629849600.0, 'lastUpdatedDateTime': 1787926370.79, 'name': 'aws-item-attribute-affinity', 'recipeArn': 'arn:aws:personalize:::recipe/aws-item-attribute-affinity', 'status': 'ACTIVE'}, got None)", and the same `missing` verdict for $.recipes[name="aws-next-best-action"], $.recipes[name="aws-semantic-similarity"] and $.recipes[name="aws-user-segmentation"]. For every recipe the emulator DOES publish both Date members diverge, e.g. "$.recipes[name=\"aws-ecomm-recommended-for-you\"].creationDateTime: value_mismatch (expected 1560124800.0, got 1543622400)", "$.recipes[name=\"aws-ecomm-recommended-for-you\"].lastUpdatedDateTime: value_mismatch (expected 1787926370.79, got 1543622400)", "$.recipes[name=\"aws-item-affinity\"].creationDateTime: value_mismatch (expected 1626307200.0, got 1543622400)" — the actual is the identical constant 1543622400 for creation AND last-update on all ~20 entries, whereas the recorded catalog has per-recipe creation dates and a separate last-update instant. No error code or message is involved (200 vs 200).
Cause 2 — personalize-recipe-feature-transformation-describes#task#1, DescribeRecipe, expected 200 / actual 200: "$.recipe.description: value_mismatch (expected 'Predicts items a user will interact with and performs exploration on cold items. Based on Hierarchical Recurrent Neural Networks which model the temporal order of user-item interactions.', got \"Predicts the items a user will interact with, from the user's own interaction history and the newest items in the catalog.\")". The expected string is fixed catalog text with no request- or state-derived parts.
Cause 3 — personalize-schema-listing-membership#task#2, ListSchemas, expected 200 / actual 200: "$.schemas[name=\"sim2real-probe-pers-lst-sch-7183da44\"].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796962817.4021819)" and "$.schemas[name=\"sim2real-probe-pers-lst-sch-7183da44\"].lastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796962817.4021819)" — seven fractional digits against the recorded epoch-seconds shape; the schema name and the instant are per-run values, the over-precision is the defect.

## Steps to Reproduce
Cause 1: call ListRecipes with no filters and (a) look for the entries named aws-item-attribute-affinity, aws-next-best-action, aws-semantic-similarity and aws-user-segmentation — none is returned; (b) read creationDateTime and lastUpdatedDateTime of any two recipes published in different years (e.g. aws-popularity-count and aws-item-affinity) — all four numbers are the single constant 1543622400. Replay personalize-catalog-list-recipes#task#1.
Cause 2: call DescribeRecipe(recipeArn=arn:aws:personalize:::recipe/aws-user-personalization) and compare $.recipe.description with the catalog description AWS publishes for that recipe — the emulator returns its own paraphrase. Replay personalize-recipe-feature-transformation-describes#task#1.
Cause 3: CreateSchema(name=<n>, schema=<avro>), then ListSchemas and read $.schemas[*].creationDateTime — the epoch-seconds number carries sub-millisecond (seven-digit) precision instead of AWS's at-most-millisecond shape. Replay personalize-schema-listing-membership#task#2.
