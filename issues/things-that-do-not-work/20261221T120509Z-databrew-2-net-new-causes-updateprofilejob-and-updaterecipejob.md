Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.update-profile-job-on-recipe-job-rejected databrew.update-recipe-job-on-profile-job-rejected
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.update-profile-job-on-recipe-job-rejected|run#38|AssertionError|assert got == (
Issue-Key: databrew.update-recipe-job-on-profile-job-rejected|run#38|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 6d2493248d0496e1a186e5649c93905d18634328

# databrew: 2 net-new causes — UpdateProfileJob and UpdateRecipeJob answer ResourceNotFoundException "Job <name> wasn't found." for an existing job of the other type instead of ValidationException "Updates to a profile job can't be applied to a recipe job." / "... recipe job can't be applied to a profile job."

> _Note: this issue was identified against the code base at commit `6d2493248d0496e1a186e5649c93905d18634328`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfileJob

## Description
Both causes are one family — the job lookup in the type-specific update handlers is filtered by job type, so a job that EXISTS but is of the other type is reported as absent (404 ResourceNotFoundException) instead of as a type mismatch (400 ValidationException). They are counted and must be closed separately because they live in two handlers with two distinct messages.

Cause 1 of 2: UpdateProfileJob on an existing RECIPE job. Failing check: databrew.update-profile-job-on-recipe-job-rejected.
AWS: Smithy (com-amazonaws-databrew-awsgluedatabrew): UpdateProfileJob PUT /profileJobs/{Name}, Name @required @httpLabel, modeled errors AccessDeniedException(403), ResourceNotFoundException(404), ValidationException(400). ResourceNotFoundException means "One or more resources can't be found" — it does not apply when the named job exists. For a job that exists but whose Type is RECIPE, AWS refuses with ValidationException (HTTP 400) and the message "Updates to a profile job can't be applied to a recipe job." — that message is entirely fixed text, it interpolates nothing from the request. Recorded behavior confirms the refusal is a ValidationException and the job is left untouched (Type RECIPE, the Timeout/MaxRetries/Outputs/RecipeReference last written by UpdateRecipeJob survive).
Emulator: returns ResourceNotFoundException with message "Job <name> wasn't found." (observed: "Job sim2real-brew-rj-job-523277e88ea8 wasn't found."), i.e. HTTP 404 with the not-found code, even though the same name was just created by CreateRecipeJob and DescribeJob/UpdateRecipeJob resolve it in the same run (the check's positive control on UpdateRecipeJob succeeded immediately before).
Why: a client distinguishing "this job does not exist" from "this job is the wrong type" is told the job is gone. Provisioning code keyed on ResourceNotFoundException will branch into a create path and either fail with a duplicate/conflict or silently diverge, and the 404/400 split breaks retry and error-classification logic; the real constraint (you must call UpdateRecipeJob for a RECIPE job) is never surfaced.
Fix: the UpdateProfileJob handler's resource resolution/validation — look the job up by name first, and only when it is found with Type != PROFILE emit ValidationException with the fixed message above; reserve ResourceNotFoundException for a name that is not in state at all. The accepted-path behavior and the "leave the job unmodified on refusal" requirement must hold too.

Cause 2 of 2: UpdateRecipeJob on an existing PROFILE job. Failing check: databrew.update-recipe-job-on-profile-job-rejected.
AWS: Smithy: UpdateRecipeJob PUT /recipeJobs/{Name}, Name @required @httpLabel, modeled errors AccessDeniedException(403), ResourceNotFoundException(404), ValidationException(400). For a job that exists but whose Type is PROFILE, AWS refuses with ValidationException (HTTP 400) and the message "Updates to a recipe job can't be applied to a profile job." — again all fixed text, nothing interpolated. The profile job keeps everything the preceding UpdateProfileJob gave it (Type PROFILE, its Timeout/MaxRetries and its OutputLocation).
Emulator: returns ResourceNotFoundException with message "Job <name> wasn't found." (observed: "Job sim2real-brew-pj-job-211e71349f71 wasn't found."), again HTTP 404 for a job the emulator itself holds and that UpdateProfileJob/DescribeJob resolved moments earlier.
Why: same as cause 1, mirrored — a caller is told a profile job it just created and updated does not exist, so the wrong-API condition is indistinguishable from a deleted resource.
Fix: the UpdateRecipeJob handler's resource resolution/validation — resolve the job by name independently of type, then emit ValidationException with the fixed message above when the found job's Type is PROFILE.

Note: none of the open databrew issues cover these; the nearest (20261219T022738Z-databrew-2-net-new-causes-describedataset-omits-the.md, which covers StopJobRun's job-miss naming the RunId) is about a different operation's not-found message, not the type-mismatch classification of the Update*Job handlers.

## Evidence
Cause 1 — databrew.update-profile-job-on-recipe-job-rejected:
  setup: CreateDataset + CreateRecipe/PublishRecipe + CreateRecipeJob(Name=<job>) + CreateProfileJob(Name=<profile_job>); UpdateProfileJob on <profile_job> succeeded, UpdateRecipeJob on <job> succeeded (Type RECIPE, Timeout 45, MaxRetries 1, Outputs key clean-v2/).
  call: UpdateProfileJob(Name=<job>, RoleArn=<role>, Timeout=90, MaxRetries=2, OutputLocation={Bucket:<bucket>, Key:"profile-out/"})
  expected: ClientError ('ValidationException', 'Updates to a profile job can\u2019t be applied to a recipe job.') rendered with a plain apostrophe: "Updates to a profile job can't be applied to a recipe job." — HTTP 400.
  actual:   ('ResourceNotFoundException', "Job sim2real-brew-rj-job-523277e88ea8 wasn't found.") — HTTP 404. The job name is the only variable part of the emulator's message; the code, status and message class are all wrong.
  assertion: AssertionError: UpdateProfileJob on a recipe job answered ('ResourceNotFoundException', "Job sim2real-brew-rj-job-523277e88ea8 wasn't found.")

Cause 2 — databrew.update-recipe-job-on-profile-job-rejected:
  setup: CreateProfileJob(Name=<job>) then UpdateProfileJob on it succeeded (Type PROFILE, Timeout 45, MaxRetries 1, output key profile-v2/).
  call: UpdateRecipeJob(Name=<job>, RoleArn=<role>, Timeout=90, MaxRetries=2, Outputs=[{Location:{Bucket:<bucket>, Key:"recipe-out/"}, Format:"CSV"}])
  expected: ('ValidationException', "Updates to a recipe job can't be applied to a profile job.") — HTTP 400.
  actual:   ('ResourceNotFoundException', "Job sim2real-brew-pj-job-211e71349f71 wasn't found.") — HTTP 404.
  assertion: AssertionError: UpdateRecipeJob on a profile job answered ('ResourceNotFoundException', "Job sim2real-brew-pj-job-211e71349f71 wasn't found.")

In both cases the job names shown are per-run generated names; the requirement is the code/status/fixed message, not those literals.

## Steps to Reproduce
1. Create an S3 bucket with an input object, an IAM role DataBrew can assume, a DataBrew dataset over that object, and a published recipe.
2. CreateRecipeJob(Name=R, DatasetName=<dataset>, RecipeReference={Name:<recipe>, RecipeVersion:"1.0"}, RoleArn=<role>, Outputs=[{Location:{Bucket:<bucket>,Key:"clean/"},Format:"CSV"}]) and CreateProfileJob(Name=P, DatasetName=<dataset>, RoleArn=<role>, OutputLocation={Bucket:<bucket>,Key:"stats/"}).
3. Cause 1: call UpdateProfileJob(Name=R, RoleArn=<role>, Timeout=90, MaxRetries=2, OutputLocation={Bucket:<bucket>,Key:"profile-out/"}). Observe ResourceNotFoundException "Job R wasn't found." (404); expect ValidationException "Updates to a profile job can't be applied to a recipe job." (400). Then DescribeJob(Name=R) must still read Type RECIPE with the Timeout/MaxRetries/Outputs/RecipeReference last set by UpdateRecipeJob.
4. Cause 2: call UpdateRecipeJob(Name=P, RoleArn=<role>, Timeout=90, MaxRetries=2, Outputs=[{Location:{Bucket:<bucket>,Key:"recipe-out/"},Format:"CSV"}]). Observe ResourceNotFoundException "Job P wasn't found." (404); expect ValidationException "Updates to a recipe job can't be applied to a profile job." (400). Then DescribeJob(Name=P) must still read Type PROFILE with its previous Timeout/MaxRetries and OutputLocation.
5. Re-replay databrew.update-profile-job-on-recipe-job-rejected and databrew.update-recipe-job-on-profile-job-rejected.
