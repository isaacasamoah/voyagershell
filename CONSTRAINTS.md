# Build constraints

Apply these constraints to every change, test and verification code included.

## Effective tests

Every changed behavior needs a test that first fails for the missing behavior,
or a known-different comparison where a deterministic regression is unsuitable.
The independent reviewer runs a relevant mutation or equivalent negative
control. Passing tests without real application evidence do not complete a slice.

## One maintained verification environment

Use the one native environment in `tests/native/`, with reusable actions and
small feature journeys. Extend it when a capability is missing. Do not copy a
runner per feature, or add feature-private runners, inline proving programs or
new Python acceptance scripts.

Drive the interactions a user performs. Service observations and simulated
providers can corroborate a result or a deterministic failure, and cannot
replace a UI action in a user journey. Silent, decoded or scheduled audio does
not establish audible output.

## Review size and completion

Keep each PR to one complete behavior, about 100 changed lines and roughly 300
at most. Near 1,000, simplify first. If it cannot shrink, use a native GitHub PR
stack of separately reviewable slices, not Graphite, after checking current
stack support and the repository's merge rules.

Each slice gets a fresh-context review with the code-review skill. It may have
one corrective build after that review, then a re-review. If Required issues
remain, stop and report them, and start no dependent slice or further
corrective build. Merge and runtime rollout need their own authorized scope.

At review, look for skipped tests, removed assertions, empty error handlers,
unfinished stubs and secrets. Explain any legitimate removal and prove its
replacement behavior.
