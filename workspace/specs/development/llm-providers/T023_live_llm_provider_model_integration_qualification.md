# T023: Live LLM Provider and Model Integration Qualification

**Status:** Development

State: development
Primary Feature: llm-providers

**Current stage:** The protected six-provider catalog passed on 2026-09-25.
Canary reports are retained but still fail provider tool-continuation scenarios;
selected and full qualification remain open. The latest Anthropic canary passes
text and streaming and makes a tool call, but refuses the final continuation.

**Related:**
[FT-004: LLM Integration and Agent Loop](../../done/agent-runtime/ft_004_llm_integration_and_agent_loop.md),
[FT-011: LLM Streaming and TUI](../../done/interactive/ft_011_llm_streaming_and_tui.md),
[T007: Configuration Schema Alignment](../../done/llm-providers/T007_configuration_schema_alignment_and_nib_doctor_validation.md),
[T021: OpenAI-Compatible Reasoning and Tool Transport Compatibility](../../done/llm-providers/T021_openai_compatible_reasoning_and_tool_transport_compatibility.md),
[T022: Provider-Neutral LLM Contract and Adapter Conformance](../../done/llm-providers/T022_provider_neutral_llm_contract_and_adapter_conformance.md),
[Task Runner](../../../instructions/tech/task.md), and
[CI](../../../instructions/tech/ci.md)

## Summary

Add a credential-gated live integration qualification system that discovers the model
catalog visible to the test account for OpenAI, Anthropic, Google Gemini, xAI/Grok, and
Meta, then exercises every relevant model through nib's production LLM factory and
adapter. OpenRouter is intentionally narrower: its live matrix runs only a reviewed,
exact-ID allowlist while still checking that every allowlisted model exists in the live
OpenRouter catalog.

Each discovered model receives an explicit outcome. Text-generation models compatible
with a nib transport must pass completion, streaming, and applicable tool-continuation
scenarios. Non-generative or transport-incompatible catalog entries are recorded as
not applicable or unsupported with evidence; authentication, billing, rate-limit,
region, catalog ambiguity, and budget failures are blockers, never silent skips.

The live suite is scheduled and manually runnable, but never runs as part of ordinary
PR, `task check`, or `task test` validation. Deterministic credential-free fixtures in
T022 remain the release-authoritative protocol and safety evidence; live results add
time-bounded compatibility evidence for mutable provider/model combinations.

This spec interprets the requested OpenRouter "redact list" as a **reduced,
restricted, reviewed allowlist**, not as log redaction. If a different meaning was
intended, the allowlist policy is the only design section that needs revision.

## Problem Statement

nib can prove adapter behavior against local fixtures, but fixtures cannot prove that
the current hosted APIs accept nib's requests for every model currently visible to an
account. Provider catalogs, aliases, transport support, tool support, and regional
availability change independently of nib releases. The current static registry also
cannot establish that a model still exists or works with its configured adapter.

Without a live qualification layer:

- a provider can add a model that nib never exercises;
- a previously working model or alias can be removed or change compatibility;
- completion can work while streaming or tool continuation fails;
- the LLM factory can resolve a model to the wrong endpoint or transport;
- a provider catalog can be only partially read because pagination was missed;
- a missing secret, exhausted account, rate limit, or regional restriction can be
  mistaken for model incompatibility;
- OpenRouter's very large and fast-changing catalog can create unbounded cost and an
  unreviewable support claim; and
- ad hoc local commands can leak credentials, model responses, remote error bodies, or
  private fine-tuned model identifiers into logs and CI artifacts.

The requirement is not satisfied by a single provider canary or by testing only the
hard-coded model suggestions. It needs a repeatable inventory, an exhaustive accounting
of that inventory, controlled live calls through production code, and a safe report.

## Decision

Create a separate live LLM qualification harness with four explicit modes:

1. **Catalog:** discover, paginate, normalize, deduplicate, and classify models from
   catalog metadata without making generation requests. Entries whose catalogs expose
   insufficient capability metadata remain `requires_probe`, not guessed.
2. **Canary:** run the qualification scenarios against each provider's configured
   default model and every OpenRouter allowlist entry. This is a fast credential and
   endpoint health signal.
3. **Selected:** run the reviewed core nib task suite against every exact model in the
   external selected matrix for all six providers. This is the bounded CI regression
   signal and never substitutes another model for a missing selection.
4. **Full:** run the applicable scenarios against every text-generation model in the
   completed account-visible catalog for OpenAI, Anthropic, Gemini, Grok, and Meta, and
   against every OpenRouter allowlist entry.

The harness owns provider catalog decoding and orchestration only. Every model request
must be built with the typed T022 request contract and sent through the same provider
registry, configuration resolution, factory, HTTP/SSE codecs, retry policy, terminal
validation, redaction, and tool-continuation path used by nib at runtime. A parallel
"test client" that bypasses production adapters is prohibited.

Live qualification is compatibility monitoring, not the sole correctness gate. A live
pass expires as evidence when its provider/model/catalog snapshot or source revision
changes. A live failure does not justify weakening deterministic validation, changing
request semantics, or automatically falling back to a different model or provider.

## Definitions and Scope Boundary

- **Account-visible catalog:** the complete, fully paginated list returned to the exact
  credential used by one run. It is not a claim about models available to every account,
  region, pricing tier, or date.
- **Catalog entry:** one unique provider-returned canonical model ID. Aliases are stored
  as metadata and are not executed as duplicate models when the provider identifies a
  canonical ID.
- **Transport profile:** a provider, model, and nib wire transport combination, such as
  OpenAI Responses, OpenAI Chat Completions, Anthropic Messages, Gemini
  GenerateContent, or an OpenAI-compatible Chat endpoint.
- **Eligible profile:** a catalog entry for which authoritative catalog metadata or a
  bounded live probe establishes that the nib transport can perform text generation.
- **Advertised model:** a default or suggested model present in nib's provider registry,
  or an exact OpenRouter allowlist entry. Advertised models have stricter pass criteria
  than newly discovered catalog entries.
- **Complete catalog run:** every catalog page was read and every unique entry received
  an evidence-backed eligibility classification. `requires_probe` is allowed because
  catalog mode makes no generation requests.
- **Complete full run:** every catalog page was read and every unique entry received a
  terminal qualification classification; every eligible profile ran every required
  scenario; no result ended `requires_probe`, blocked, unknown, or budget-truncated.

"All models" means all entries visible in the catalog snapshot, not a source-controlled
list. Every entry must be accounted for. Image-only, audio-only, embedding, moderation,
reranking, and other non-text-generation entries are not sent a chat request, but they
must appear in the report as `not_applicable` with the catalog capability that justified
the classification. Private or fine-tuned entries visible to the dedicated test account
are included; their identifiers are pseudonymized in persisted artifacts.

A model added after catalog capture is naturally covered by the next run. A model that
disappears between discovery and execution produces `catalog_drift` and makes the run
incomplete; it is not silently removed from the denominator.

## Goals

- Automatically discover the current account-visible model catalog for every supported
  direct provider and completely account for it.
- Exercise every eligible provider/model/transport profile through nib's production
  LLM layer.
- Prove basic completion, streaming, normalized terminal handling, structured tool
  calls, and native tool-result continuation wherever applicable.
- Detect drift in provider defaults, registry suggestions, aliases, endpoint behavior,
  and OpenRouter allowlist entries.
- Keep OpenRouter execution bounded to a reviewed list of exact canonical model IDs.
- Produce a deterministic machine-readable result and a concise CI summary without
  secrets, raw remote bodies, private continuation state, or unbounded model output.
- Distinguish product incompatibility from infrastructure, credential, billing, quota,
  region, and budget blockers.
- Bound requests, output tokens, attempts, concurrency, duration, and projected cost.
- Keep ordinary local and PR validation free of network calls, secrets, provider
  availability, model nondeterminism, and paid usage.

## Non-Goals

- Replacing T022's credential-free conformance suite, fixtures, or safety gates.
- Benchmarking model intelligence, quality, latency rankings, or cost efficiency.
- Asserting byte-for-byte equality between responses from different requests or models.
- Testing embeddings, image generation, audio, video, reranking, fine-tuning operations,
  batch, file, provider-hosted tools, web search, or computer use.
- Automatically adding newly discovered models to nib's user-facing registry or to the
  OpenRouter allowlist.
- Maintaining a source-controlled catalog for direct providers.
- Testing every OpenRouter model, wildcard family, alias, free variant, or routed
  fallback.
- Sending production data, repository content, user prompts, real tools, or mutating
  tool calls to a provider.
- Proving provider-side privacy, retention, billing accuracy, or service-level
  objectives.
- Running paid live calls on untrusted pull requests or forks.
- Automatically changing runtime defaults, disabling tools/reasoning, or switching
  transport/provider when a test fails.

## Proposed Design

### Harness Boundary

Add a live-only integration target and support modules under `tests/`. The live test is
marked ignored and additionally requires an explicit enable flag so an accidental
`cargo test -- --ignored` does not incur cost. It may reuse the production public API
or a narrowly feature-gated test-support surface from `src/llm`, but qualification-only
code must not be compiled into the release binary.

The orchestrator performs this fixed flow:

1. Load live-test settings and environment credentials without reading or writing the
   project `.nib/config.toml`.
2. Resolve the production provider descriptor, endpoint, transport defaults, and safe
   diagnostic context.
3. Fetch every catalog page under response byte, item, page, and deadline limits.
4. Normalize entries, preserve provider order only as metadata, deduplicate canonical
   IDs, and reject duplicate IDs with conflicting metadata.
5. Determine candidate transport profiles from structural adapter capabilities and
   catalog metadata. Where the catalog lacks sufficient metadata, perform a minimal
   bounded text-generation probe rather than use model-name prefixes.
6. Execute required scenarios for each eligible profile with provider-local bounded
   concurrency and the production retry policy.
7. Reconcile every catalog entry to one terminal classification, enforce completeness
   and advertised-model rules, scan the report for sensitive values, and write results
   atomically.

The harness must never infer support from strings such as `gpt`, `claude`, `gemini`,
`grok`, `llama`, version suffixes, or ownership labels alone.

### Provider Catalog Discovery

#### OpenAI

- Fetch `GET /v1/models` using the live OpenAI credential.
- Treat the returned IDs as the complete account-visible inventory for that response.
- The documented model object has only basic identity/ownership metadata, so it is not
  sufficient to classify text, tool, or transport support.
- Attempt a bounded basic probe for each structurally supported OpenAI transport. Only
  a documented machine-readable endpoint/model incompatibility may produce
  `unsupported_transport`; an ambiguous `4xx` is a failure.
- Run the remaining scenarios for every transport profile whose basic probe succeeds.

#### Anthropic

- Fetch every page from `GET /v1/models` using `after_id` until `has_more` is false.
- When `has_more` is true, use the returned `last_id` as the next `after_id`; do not
  derive a cursor from model order or ID syntax.
- Reject non-progressing cursors, repeated pages, contradictory duplicate entries, and
  a missing next cursor when `has_more` is true.
- Use returned capability metadata when available, but still execute the production
  Anthropic Messages path for every eligible model.

#### Google Gemini

- Fetch every page from `GET /v1beta/models` using `nextPageToken`.
- Select entries whose returned supported generation methods/actions include
  `generateContent`; record all other entries as `not_applicable`.
- Preserve the returned `name` as the canonical catalog identity and the returned
  `baseModelId` as the documented generation target. The request model ID uses
  `baseModelId` when present; a missing or contradictory mapping is malformed catalog
  evidence rather than permission to infer an ID from a display name.
- Distinct catalog entries that map to one `baseModelId` remain distinct accounting
  records. They may share one paid scenario result only when provider metadata proves
  they are aliases for the same generation target; otherwise each entry is executed.
- Reject repeated page tokens, contradictory duplicate entries, and malformed
  capability metadata.

#### xAI/Grok

- Fetch `GET /v1/language-models`, which is narrower and more informative than the
  generic models endpoint for this requirement.
- Use the returned canonical model ID for execution and retain aliases only as catalog
  metadata. Do not run an alias separately when it resolves to the same canonical ID.
- Probe every nib transport that xAI structurally supports; a successful profile must
  run all remaining applicable scenarios.

#### Meta

- Resolve the Meta Model API root through the same endpoint-security rules as the
  production Meta adapter, then fetch its authenticated OpenAI-compatible `/models`
  resource.
- Until an authoritative Meta catalog endpoint and response fixture are verified, the
  workflow requires `NIB_LIVE_META_BASE_URL` and treats missing or incompatible catalog
  support as `blocked_configuration`; it must not substitute OpenRouter's Meta catalog,
  a Llama download list, or a hard-coded Muse/Llama list.
- Once Meta publishes a verified stable default root and catalog contract, record the
  dated evidence in this spec before making the explicit test endpoint optional.
- Exercise returned text-generation candidates through nib's distinct Meta provider
  adapter. OpenAI wire compatibility does not allow relabeling the provider as OpenAI.

#### OpenRouter

- Fetch `GET /api/v1/models?output_modalities=all` so catalog reconciliation does not
  depend on OpenRouter's default text-output filter. Normalize the returned canonical
  slugs, supported parameters, modalities, pricing, and expiration metadata.
- Do not execute every discovered OpenRouter entry. Join the catalog against the
  checked-in reviewed allowlist and run only exact matches.
- A missing, expired, duplicate, non-canonical, modality-incompatible, or capability-
  incompatible allowlist entry is a hard failure. New non-allowlisted catalog entries
  are reported as informational catalog drift and never run automatically.
- OpenRouter routing metadata and the identity of an underlying routed provider remain
  private transport state and are not acceptance evidence for a direct provider.

### OpenRouter Reviewed Allowlist

Create `tests/fixtures/llm_live/openrouter_models.toml` with strict schema validation.
Each entry contains:

- exact canonical model ID (no glob, family prefix, `latest`, `auto`, or fallback list);
- allowed nib transport(s);
- required scenarios (`complete`, `stream`, `tool`, and `tool_continuation`);
- required catalog parameters/modalities;
- rationale for inclusion;
- review owner;
- review date and expiry date; and
- optional per-model projected-cost ceiling when catalog pricing is available.

The initial allowlist is produced by validating the OpenRouter models currently
advertised by nib against the live catalog. Invalid or retired entries must be replaced
through review; they must not be silently normalized to a similarly named model.

Allowlist changes require an ordinary reviewed repository change. CI validates syntax,
unique IDs, dates, bounded strings, supported transports, exact catalog membership,
and expiry. A scheduled job may publish suggested additions or removals in its artifact,
but it does not edit the file or open a support claim automatically.

### Qualification Scenarios

Every scenario uses synthetic, short, non-sensitive input and a fresh cryptographic
nonce. Prompts, tool definitions, and maximum output sizes are constant except for the
nonce and provider-neutral transport requirements.

#### 1. Complete Text

- Ask for a short response containing the exact ASCII nonce.
- Set a small maximum output token limit through the typed contract.
- Use explicit temperature zero only when the model/transport reports or proves it can
  represent that value; otherwise request the provider default rather than dropping a
  configured option.
- Require a validated completed private turn, a safe recognized terminal outcome,
  bounded non-empty text containing the nonce, no tool calls, and sane non-negative
  usage values when usage is returned.

This scenario is also the capability probe when the catalog cannot identify text
generation support. A benign safety refusal is recorded as a model failure because the
fixed probe contains no risky content; the harness does not retry with a different
prompt.

#### 2. Streamed Text

- Send a new request with a different nonce through the production stream path.
- Require one bounded validated private terminal response containing the nonce. Raw
  adapter deltas remain inside `crate::llm` and are not a live-harness observer surface.
- Assert structural parity with `complete` (valid completion and finish class), not
  byte-for-byte content equality between two independent generations.
- Fail premature EOF, duplicate terminal delivery, malformed chunks, remote in-band
  errors, and terminal states that would authorize an incomplete turn.

#### 3. Single Tool Call and Continuation

- Offer one inert `record_probe` function with a strict object schema requiring the
  nonce and no additional properties.
- Force that tool only when the provider/model contract supports tool choice; otherwise
  use a fixed prompt that unambiguously requests it.
- Require exactly one validated provider-neutral tool call containing the nonce, a nib
  `ToolInvocationId` distinct from private provider correlation, and no execution by
  `ToolExecutor`.
- Return a synthetic successful `ToolResult` containing a second receipt nonce through
  the provider's native continuation path.
- Require a final validated answer containing the receipt nonce and no second tool call.

If authoritative catalog metadata says tools are unsupported, classify the scenario as
`not_applicable` while retaining a passing text profile. If an advertised nib model or
OpenRouter allowlist entry is intended for agent use, tool and continuation support are
mandatory; `not_applicable` is then a hard support failure.

#### 4. Parallel Tool Correlation

For models whose catalog metadata and nib transport both claim parallel function tools,
request two inert tools with distinct nonces, return results in the provider-required
order, and require exact one-to-one correlation and a final receipt. Models without a
positive parallel-tools claim record `not_applicable`. T022 fixtures remain responsible
for malformed, duplicate, missing, foreign, and replayed correlation cases; the live
test does not intentionally send invalid paid requests.

### Selected Nib Task Suite and Model Matrix

The bounded CI regression suite is repository-owned external configuration at
`tests/fixtures/llm_live/selected_models.toml`. It is data rather than Rust source so a
maintainer can update model selection through ordinary review without changing harness
logic. The file has a strict versioned schema, suite ID, owner, review/expiry dates,
required and conditional scenario sets, and an exact non-empty model list for every
network provider. Wildcards, aliases such as `latest`, duplicate IDs, unknown providers,
unknown scenarios, expired reviews, and an omitted provider fail before network I/O.

The initial `nib-llm-core-v1` suite defines the tasks nib's LLM layer must complete:

1. `complete_text`: return a bounded non-streamed answer containing the run nonce and
   an authoritative successful terminal status.
2. `streamed_text`: use the production incremental transport and return a bounded
   nonce-bearing authoritative terminal outcome.
3. `single_tool_continuation`: emit one schema-valid inert tool call, preserve the exact
   neutral call/result correlation through the provider-native continuation path, and
   return the final receipt nonce. This is required for every selected model because it
   is the minimum agent execution profile.
4. `parallel_tool_continuation`: preserve two distinct tool call/result correlations and
   finish with the receipt nonce. This is conditional and runs only when authoritative
   catalog metadata positively advertises parallel tool calls; a claimed capability
   that fails the task fails the profile.

`selected` mode executes the three required tasks on every configured provider/model
and production transport. It adds the conditional task where advertised. Exact selected
IDs must be present in the same run's live catalog; there is no fallback to a provider
default, alias, family, or replacement. Selected OpenRouter IDs must also be present and
approved in the reviewed OpenRouter allowlist, so the matrix cannot bypass its separate
cost/capability policy.

The initial selected model set tracks the bundled default for each direct provider and
the four proposed OpenRouter family representatives, which remain blocked by the
separate approval gate:

- OpenAI: `gpt-5.6-sol`
- Anthropic: `claude-opus-5`
- Google: `gemini-3.6-flash`
- Grok/xAI: `grok-4.5`
- Meta: `muse-spark-1.1`
- OpenRouter: `openai/gpt-5.6-sol`, `anthropic/claude-opus-5`,
  `google/gemini-3.6-flash`, and `x-ai/grok-4.5`

Each selected JSON/Markdown report records the suite ID, SHA-256 matrix fingerprint,
review/expiry dates, and task counts. Provider artifacts from an aggregate run must have
the same fingerprint. This makes historical evidence attributable to the exact selected
list even after the external configuration changes.

### Classification and Pass Rules

Each catalog entry and transport profile ends in exactly one bounded local enum:

- `qualified`: every required applicable scenario passed;
- `requires_probe`: catalog metadata cannot establish text-generation or transport
  eligibility; this is terminal only for catalog mode and must be resolved in canary or
  full mode before that run can pass;
- `not_applicable`: catalog metadata proves the entry is outside text generation or a
  specific optional capability;
- `unsupported_transport`: a documented machine-readable response proves the model
  cannot use that nib transport;
- `failed_adapter`: the provider accepted the profile but a completion, stream,
  terminal, tool, continuation, limit, or parsing invariant failed;
- `catalog_drift`: the entry changed or disappeared after catalog capture;
- `blocked_auth`, `blocked_quota`, `blocked_billing`, `blocked_region`,
  `blocked_rate_limit`, `blocked_configuration`, or `blocked_budget`;
- `unknown`: no safe deterministic classification was possible.

Remote message text is never used as the only classifier. Provider adapters may map
documented status, error code, header, and response shape to a local enum without
rendering the remote text.

A direct-provider full run passes only when:

- the catalog is complete and every entry has a terminal result;
- every eligible profile is `qualified`;
- all advertised models are present (or a documented canonical alias), qualify on their
  configured default transport, and pass the tool profile required by nib's agent loop;
- all non-eligible entries have evidence-backed `not_applicable` or
  `unsupported_transport` classifications; and
- no entry is `requires_probe`, blocked, drifted, failed, unknown, or omitted due to
  limits.

The OpenRouter full run applies the same rules to allowlist entries, not to the whole
catalog. The aggregate run passes only if all six provider jobs pass. Missing provider
credentials or a regionally unavailable Meta account makes the aggregate run blocked,
not green.

### Configuration and Secrets

The live suite consumes only process environment or CI environment-scoped secrets:

- `OPENAI_API_KEY`
- `ANTHROPIC_API_KEY`
- `GOOGLE_API_KEY`
- `XAI_API_KEY`
- `META_API_KEY`
- `OPENROUTER_API_KEY`

`NIB_LIVE_META_BASE_URL` is a reviewed HTTPS catalog root, not a credential. Protected
CI reads it from the `llm-live-meta` environment variable until Meta has a verified
repository default.

Keys must belong to dedicated low-privilege test projects/accounts with provider-side
spend and rate limits. They must not be user or production keys. The harness never
loads `.env`, never persists a key, never prints request headers, and never places
credentials in command-line arguments.

Live settings select provider, mode, concurrency, request/token/deadline ceilings,
results directory, and approved maximum projected spend. They cannot override the
catalog or generation endpoint with a URL containing credentials, a query, or a
fragment. Custom endpoint values are treated as sensitive diagnostic inputs and pass
through the production endpoint and redaction validation.

Protected CI live jobs additionally permit only built-in provider origins or an exact
reviewed HTTPS origin stored in environment configuration. Catalog clients reject
cross-origin redirects plus loopback, link-local, and private-network destinations;
local fixture tests use a separate credential-free path and cannot be selected by a
live workflow.

Outside CI, catalog mode requires the network acknowledgement. Canary and full modes
require both independent acknowledgements:

- `NIB_LIVE_TESTS=1` confirms that real network calls are intended; and
- `NIB_LIVE_ACK_COSTS=1` confirms that the caller accepts paid usage within configured
  ceilings.

The protected scheduled CI environment supplies equivalent non-interactive policy.
There is no interactive prompt inside CI, and a catalog-only job cannot select a
generation scenario even when the paid-cost acknowledgement is present globally.

### Cost, Rate, and Time Bounds

Before generation, the harness computes the exact number of discovered entries,
candidate profiles, minimum requests, maximum attempts, and maximum output tokens. It
uses catalog pricing where available to produce a conservative projected cost. Missing
pricing is labeled unpriced and requires an explicit provider-level unpriced allowance
backed by a provider-side spend cap.

Each run enforces:

- a fixed small output-token limit per request;
- at most one tool round and one parallel-tool round per applicable profile;
- production retry semantics with the existing global attempt bound;
- no retry for nonce mismatch, refusal, malformed output, or other semantic failure;
- provider-local concurrency (one by default) and bounded retry delays;
- per-request, per-model, per-provider, and whole-run deadlines; and
- provider request/token/projected-cost ceilings.

If preflight projections exceed a ceiling, the harness makes no generation calls for
that provider and returns `blocked_budget`. If a runtime ceiling is reached, remaining
entries are marked `blocked_budget` and the run is incomplete. A partial run can aid
diagnosis but can never be reported as a pass.

Where a provider does not expose reliable pricing, request and token ceilings plus the
provider account's hard billing limit are the authoritative safeguards. The report must
not claim exact spend from token estimates.

### Result Artifact and Redaction

Write a versioned JSON result plus a generated Markdown summary. The JSON contains:

- schema version, random run ID, source revision, platform, mode, and timestamps;
- provider and transport IDs;
- catalog page/item counts and a hash of normalized catalog metadata;
- one bounded record per model/profile/scenario;
- local classification, safe status/error class, attempts, duration, usage when
  returned, and projected cost when available; and
- completeness, allowlist, advertised-model, budget, and aggregate pass/fail results.

Do not persist raw request/response bodies, headers, remote messages, model reasoning,
stream chunks, prompts, provider call IDs, continuation state, tool arguments/results,
endpoint queries, or routed-provider metadata. Scenario nonces are discarded after the
assertion.

Public base-model IDs may be stored only after bounding, control escaping, and redacting
against every configured sensitive value. Entries identified as customer-owned,
fine-tuned, private, or otherwise non-public are represented in persisted artifacts by
a run-stable keyed digest and safe ownership class, not the raw ID. The in-memory map is
dropped at process exit.

Before publication, serialize into memory, scan the complete bytes for every raw and
encoded credential/sensitive value, apply a maximum artifact size, then publish with an
atomic no-follow write. Any scan hit fails the run and suppresses artifact upload.
The encoded-variant set is finite, versioned, and tested: trimmed/raw bytes, the
production percent-encoding/decoding variants, JSON-string escaping, and standard plus
URL-safe Base64 with and without padding.

### Task Runner and CI

Add canonical tasks with stable names:

- `task test:llm-live:offline`
- `task test:llm-live:catalog`
- `task test:llm-live:canary`
- `task test:llm-live:selected`
- `task test:llm-live:full`

The ordinary `task check`, `task test`, `task dev`, coverage, and PR workflows must not
invoke credentialed modes. Catalog/allowlist/matrix parsers and all orchestration logic
that can be tested without credentials remain part of ordinary deterministic tests and
are also exposed through the focused `offline` target.

Add `.github/workflows/llm-live.yml` with:

- `workflow_dispatch` inputs for provider and mode, including `selected`;
- a scheduled inventory run using protected credentials where the provider requires
  authentication, defaulting to catalog-only with generation structurally disabled;
- a reviewed post-rollout switch that may change the default-branch schedule from
  `catalog` to the bounded `selected` matrix, but never to unbounded `full`;
- one isolated job per provider with matrix fail-fast disabled;
- environment-scoped secrets, read-only repository permissions, no fork/PR trigger,
  bounded job timeouts, and one concurrency group per provider;
- a final aggregate job that fails on missing/blocked provider results and publishes a
  compact GitHub summary; and
- short-retention sanitized artifacts for trend and catalog-diff review.

A provider failure must not cancel other provider jobs. Workflow logs contain only
bounded progress counters, safe local classifications, pseudonymized private models,
and artifact locations. Debug HTTP logging is forcibly disabled even when a caller sets
generic Rust logging variables.

The first implementation may combine catalog and full schedules if every catalog
requires authentication; the semantic modes and reports remain separate.

### Relationship to T022

T022 owns the typed neutral contract, provider registry, distinct adapters, structural
capabilities, native tool continuation, terminal authority, safe errors, retries, and
credential-free conformance. T023 depends on those boundaries and must not duplicate or
weaken them.

T023 can land catalog parsers, the OpenRouter allowlist schema, dry-run planning, and CI
scaffolding while T022 is in development. Paid generation scenarios cannot become
release evidence until the corresponding T022 provider path passes deterministic
conformance. T022 can move to done without a T023 paid sweep because live paid calls
remain optional for deterministic releases; T023 cannot move to done until its own
exact-revision live acceptance matrix passes.

## Implementation Plan

1. Add failing deterministic tests for paginated catalog decoding, loop detection,
   duplicate/conflicting entries, normalization, classification completeness,
   OpenRouter allowlist validation, result bounds, pseudonymization, and secret scans.
2. Define live-only catalog, profile, scenario, classification, budget, and report
   types; implement a dry-run planner that performs no generation.
3. Implement catalog adapters for OpenAI, Anthropic, Gemini, xAI, OpenRouter, and the
   explicitly configured Meta root with bounded shared HTTP support and production
   endpoint/redaction rules.
4. Implement complete and streaming nonce scenarios through the production T022
   factory and contract.
5. Implement inert single/parallel tool and native continuation scenarios without
   invoking ToolExecutor.
6. Add completeness and advertised-model reconciliation, catalog drift comparison,
   cost/request/token/deadline guards, atomic sanitized artifacts, and deterministic
   local tests for every failure class.
7. Add the five Task targets and the protected manual/scheduled GitHub workflow.
8. Add the strict selected task/model matrix, selected planner mode, report provenance,
   and deterministic validation for every provider, task, and exact model selection.
9. Validate and review the initial OpenRouter exact-ID allowlist against the live
   catalog.
10. Run catalog, canary, selected, then full provider matrices; fix adapter defects
    rather than weakening assertions or excluding failing eligible models.
11. Perform independent spec-compliance and technical/security reviews, run canonical
    deterministic gates, record exact live evidence, and only then move T023 to done.

## Rollout Plan

### Phase 1: Offline Harness

Land schema, catalog fixtures, classification/reconciliation logic, report safety, dry
run, Task names, and ignored-test safeguards. Normal CI proves that paid calls cannot be
triggered accidentally.

### Phase 2: Catalog and Canary

Configure dedicated provider accounts and the protected CI environment. Run all catalog
jobs, resolve pagination/endpoint differences, validate the initial OpenRouter allowlist,
then enable default-model canaries. No full schedule is enabled while any catalog is
partial or any artifact redaction check is unresolved.

### Phase 3: Full Manual Qualification

Run one provider at a time with preflight budgets. Reconcile every result and fix nib
adapter defects. Provider outages and account blockers are recorded but do not cause
models to be removed from coverage.

### Phase 4: Scheduled Monitoring

Enable the weekly selected workflow only after one exact-revision aggregate pass and the
external credential/budget/approval gates. Keep full qualification manual. Review catalog
additions/removals, selected-matrix and budget changes, and OpenRouter allowlist expiry
through ordinary repository review. Live failures alert through the workflow result and
summary; automatic runtime fallback remains prohibited.

## Alternatives Considered

### Test Only Registry Models

Rejected. It would verify the current suggestions but miss new account-visible models
and silently preserve stale support assumptions.

### Hard-Code Every Provider Catalog

Rejected. Direct-provider catalogs and aliases change too often, differ by account and
region, and cannot support the requirement for automatic current coverage.

### Test Every OpenRouter Model

Rejected. OpenRouter exposes hundreds of heterogeneous models and routing variants.
Running all of them would create unbounded cost, rate pressure, noisy failures, and an
unreviewable product support claim. Exact reviewed IDs provide intentional coverage.

### Use OpenRouter to Test Other Providers

Rejected. A routed OpenRouter success exercises OpenRouter's adapter and routing, not
the direct OpenAI, Anthropic, Gemini, xAI, or Meta credentials, endpoints, errors, and
continuation behavior.

### Use Only Mocked Provider Fixtures

Rejected as the complete solution. Fixtures are essential deterministic evidence but
cannot detect current hosted catalog and model/transport compatibility drift.

### Run Live Tests on Every Pull Request

Rejected. Fork security, secret exposure, cost, rate limits, provider incidents, and
model nondeterminism make paid external calls unsuitable as a PR merge gate. Offline
harness logic and fixtures remain PR gates; protected scheduled/manual runs provide
hosted evidence.

### Treat Every 4xx as Unsupported

Rejected. Authentication, billing, region, quota, safety, malformed requests, and
adapter bugs frequently surface as 4xx responses. Only documented structured evidence
can classify a transport as unsupported.

## Risks and Tradeoffs

- **Cost growth:** Direct catalogs may expand suddenly. Mitigation: preflight the whole
  matrix, use tiny bounded scenarios, enforce ceilings, fail incomplete, and use hard
  provider account budgets.
- **Provider and model nondeterminism:** A valid model may occasionally ignore a nonce
  or tool instruction. Mitigation: use trivial fixed prompts and forced tool choice when
  supported, never compare prose, do not hide semantic failures with retries, and
  inspect trends before changing assertions.
- **Rate limits and outages:** An exhaustive run can be throttled. Mitigation: serial
  provider-local defaults, production retry hints, isolated provider jobs, explicit
  blocked states, and manual reruns without relabeling failures as passes.
- **Catalog ambiguity:** Some catalogs do not expose endpoint/tool capabilities.
  Mitigation: bounded live probes, documented structured classifications, and `unknown`
  fail-closed outcomes instead of name heuristics.
- **Meta preview and regional access:** The public service or catalog contract may be
  unavailable to the runner. Mitigation: require an explicit verified endpoint and
  supported-region account/runner; keep the aggregate result blocked until both exist.
- **Private model metadata exposure:** Account catalogs can include customer-owned IDs.
  Mitigation: dedicated empty test accounts where possible, pseudonymized artifacts,
  bounded in-memory mapping, and whole-artifact sensitive-value scans.
- **Live suite false authority:** A green run can encourage removal of fixtures.
  Mitigation: state evidence expiry, keep T022 gates release-authoritative, and prohibit
  live success as the sole protocol/safety proof.
- **OpenRouter list staleness:** A reviewed entry may disappear or change price.
  Mitigation: catalog validation, expiry dates, projected-cost ceilings, and hard failure
  rather than silent substitution.
- **Long workflow duration:** Full matrices can exceed hosted runner limits. Mitigation:
  independent provider jobs, bounded requests, resumable diagnosis through artifacts,
  and no claim of success for truncated jobs.

## Acceptance Criteria

### Discovery and Accounting

- [ ] OpenAI, Anthropic, Gemini, xAI/Grok, Meta, and OpenRouter catalog clients have
  bounded deterministic fixtures for success, pagination where applicable, repeated
  cursors/tokens, conflicting duplicates, malformed fields, HTTP-safe errors,
  cancellation, deadline, and response/item/page limits.
- [ ] A full direct-provider run accounts for every unique entry in the exact
  account-visible catalog snapshot; no entry disappears through filtering or a cap.
- [ ] Gemini executes every entry advertising `generateContent` and records all other
  entries as evidence-backed `not_applicable`.
- [ ] xAI canonical IDs execute once and aliases do not create duplicate paid calls.
- [ ] OpenAI and Meta capability gaps are resolved by bounded probes, never model-name
  prefixes or remote free-form error text.
- [ ] Private/fine-tuned visible models are assessed and pseudonymized in artifacts.
- [ ] Catalog drift between discovery and generation is explicit and makes the run
  incomplete.

### OpenRouter Restriction

- [ ] `openrouter_models.toml` has a strict tested schema with exact canonical IDs,
  transports, required scenarios/capabilities, rationale, owner, review/expiry dates,
  and optional cost ceilings.
- [ ] The initial reviewed allowlist is validated against the live catalog and contains
  no wildcard, family, auto-router, latest, duplicate, expired, or silently normalized
  entry.
- [ ] Every allowlist entry passes its required live scenarios; missing or incompatible
  entries fail the job.
- [ ] Newly discovered non-allowlisted OpenRouter models are reported but never
  automatically executed or added.

### Production-Path Qualification

- [ ] Every generation request uses the production provider registry, configuration
  resolution, factory, typed request/response contract, adapter, stream decoder, retry,
  safe terminal mapping, redaction, and native continuation path.
- [ ] Every eligible profile passes complete text and streamed text with distinct nonce
  proofs, bounded output, and validated private terminal authority.
- [ ] Every tool-capable profile passes one inert structured tool call, exact neutral
  result correlation, native continuation, and final receipt without invoking
  ToolExecutor.
- [ ] Profiles claiming parallel tools pass the two-call correlation scenario.
- [ ] Every advertised model exists or resolves through documented canonical metadata,
  qualifies on its default transport, and passes the agent tool profile.
- [ ] No live assertion depends on exact prose, cross-request content equality, model
  quality, latency ranking, or a provider-supplied free-form error message.

### Safety, Bounds, and Reporting

- [ ] Local catalog execution requires explicit live-network acknowledgement; local
  canary/selected/full execution additionally requires paid-cost acknowledgement. Ordinary
  `task check`, `task test`, coverage, PR, and fork workflows make zero live LLM calls.
- [ ] Dedicated test credentials, safe endpoint validation, request/token/attempt/
  concurrency/deadline/cost ceilings, and no-semantic-retry behavior are enforced.
- [ ] A budget, auth, quota, billing, region, rate-limit, catalog, or configuration
  blocker cannot be classified as model incompatibility or a passing skip.
- [ ] Versioned JSON and Markdown reports are complete, bounded, atomically published,
  and contain no raw bodies, remote messages, headers, prompts, nonces, reasoning,
  private provider state, or private raw model IDs.
- [ ] Raw and encoded credentials plus configured sensitive endpoint/model values are
  absent from test output, logs, reports, persisted session state, and uploaded
  artifacts; a detected value suppresses upload and fails the run.
- [ ] Partial, killed, timed-out, and artifact-truncated runs cannot report success.

### Automation and Evidence

- [ ] The five documented Task targets exist, are stable, and are described in
  `workspace/instructions/tech/task.md`.
- [ ] `selected_models.toml` strictly defines all six providers, exact model IDs, the
  three mandatory nib task scenarios, conditional parallel-tool coverage, ownership,
  review/expiry dates, and no wildcard or implicit fallback.
- [ ] Selected mode fails before generation when the matrix is invalid/expired, a
  selected model is absent from the live catalog, an OpenRouter selection is not
  separately approved, or the complete request budget cannot cover the matrix.
- [ ] Selected reports include the suite ID and matrix fingerprint; the aggregate job
  rejects missing/mismatched provenance and reports every provider/model/task result.
- [ ] The protected manual/scheduled workflow uses isolated provider jobs, fail-fast
  disabled, read-only repository permissions, environment secrets, concurrency and
  timeout bounds, no PR/fork trigger, sanitized short-retention artifacts, and a strict
  aggregate result.
- [ ] Catalog, canary, and full modes have deterministic dry-run tests that prove their
  planned denominators and maximum request/token/attempt counts before I/O.
- [ ] One exact implementation revision has a complete full pass for OpenAI, Anthropic,
  Gemini, xAI/Grok, Meta, and the OpenRouter reviewed allowlist.
- [ ] Exact provider/model/catalog hashes, timestamps, source revision, runner platform,
  scenario counts, and bounded cost/usage evidence are recorded in this spec before it
  moves to done.
- [ ] `task check`, `task test`, `task docs:check`, `task check:all-targets`,
  `task coverage`, `task build`, and `git diff --check` pass on the exact implementation
  revision.
- [ ] Independent spec-compliance and technical/security reviews have no unresolved
  blocker.

## Closure Classification (2026-09-02)

The implementation and external evidence boundaries are now explicit:

- Offline implementation evidence is green. The normal suite passed 66 credential-free
  live-harness tests (with the paid test ignored), covering catalog parsing and bounds,
  scenario planning, matrix/report provenance, typed outcomes, cost accounting, privacy,
  and workflow contracts. `task verify`, `task docs:check`, host and Windows-target
  all-target checks, 85.87 percent runtime coverage, and the locked release build also
  passed locally.
- No catalog, canary, selected, or full live run was authorized in this work session.
  No provider credentials, spending acknowledgement, approved OpenRouter-model decision,
  or protected environment authority was inferred. Consequently none of the acceptance
  checkboxes above is promoted solely from offline evidence.
- Closure requires an owner-approved current OpenRouter exact-ID allowlist, dedicated
  provider credentials and budgets, protected-workflow approval, then catalog/canary/
  selected/full execution. The resulting complete reports must be inspected for all six
  provider groups, privacy scans, exact revision and matrix/catalog fingerprints,
  denominators, blockers, and bounded usage/cost evidence before this spec can move to
  `done/`.

### External Authority Audit (2026-09-17)

The remaining work was revalidated against the repository, local environment, and
GitHub Actions state after T041 integration at development revision `dbd350f`:

- The six `llm-live-*` GitHub environments exist. On 2026-09-17 they were aligned with
  the existing `release-prod` convention by adding `ejrav` as the required reviewer;
  the resulting protection rules were reread from GitHub after each update. Their
  secret and variable inventories are still empty, and the repository has no
  live-qualification variables. The local environment has none of the six provider
  credentials, `NIB_LIVE_META_BASE_URL`, or live/cost acknowledgements.
- Scheduled catalog run
  [35078889158](https://github.com/skills-yaml/nib/actions/runs/35078889158) at source
  revision `1537f2cc78eb2178d85c9d686646e4b32334c297` attempted every provider on
  2026-09-16. Each provider job failed safely during credential preflight with its
  provider key missing. No sanitized report artifact was produced, so the strict
  aggregate job also failed. This is blocker evidence, not catalog qualification.
- Every checked-in OpenRouter entry remains `approved = false`; each rationale still
  says that authenticated catalog, capability, regional availability, and price review
  are pending. No source change can truthfully convert those entries into an
  owner-approved support and spending decision.
- The T041-integrated implementation tree at `dbd350f` passed `task verify`, including
  all 66 credential-free live harness tests with the paid entrypoint ignored. No
  additional repository-side implementation gap was found by this audit.

Closure now requires these external actions in order:

1. Create or designate six dedicated low-privilege provider accounts with hard spend
   and rate limits, and choose a supported-region Meta catalog root.
2. Configure `LLM_API_KEY` in each matching `llm-live-*` environment, configure the
   Meta root as the `llm-live-meta` environment variable `NIB_LIVE_META_BASE_URL`,
   configure all nine provider-scoped paid ceilings, and use the installed required
   reviewer gate for live deployments.
3. Run catalog mode from the intended exact revision. Review the retained catalogs,
   model capabilities, pricing, regions, privacy scan, and planned denominators.
4. Approve the exact OpenRouter IDs in `openrouter_models.toml` with current rationale,
   owner, review/expiry dates, and cost ceilings; update selected IDs only when the
   catalog evidence requires it.
5. Run canary, selected, and full modes on that same exact revision, retain the six
   sanitized reports, inspect their aggregate evidence, and record the results here.

Provider secrets must be installed through GitHub environment secret management or an
equivalent local secret channel; they must not be pasted into this spec, chat, command
arguments, repository files, or ordinary workflow variables.

### Historical authority snapshots (2026-09-25)

The following audits record what was known at each point that day. The live qualification follow-up below supersedes their then-current status.

### External Authority Audit (2026-09-25)

Live catalog/canary/selected/full was re-attempted on Linux host
`ej-assistant-001` against HEAD `c7797c689f68de5c5c3940aeb3708b45107bebb5`.
Classification: **unverifiable**. T023 remains in `development/`. No acceptance
checkbox is promoted.

- Process environment: `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GOOGLE_API_KEY`,
  `XAI_API_KEY`, `META_API_KEY`, `OPENROUTER_API_KEY`, `NIB_LIVE_TESTS`,
  `NIB_LIVE_ACK_COSTS`, and `NIB_LIVE_META_BASE_URL` are all unset. No local
  `.env` exists at the documented harness inputs. The harness was not pointed at
  user or production keys.
- GitHub `skills-yaml/nib`: repository secrets and variables are empty. Each of
  the six `llm-live-*` environments still has zero secrets and zero variables.
- `tests/fixtures/llm_live/openrouter_models.toml` still has every entry
  `approved = false`.
- Scheduled workflow `llm-live.yml` run
  [35078889158](https://github.com/skills-yaml/nib/actions/runs/35078889158)
  remains a credential-preflight failure. Run
  [35842462022](https://github.com/skills-yaml/nib/actions/runs/35842462022)
  is still waiting on environment protection and has produced no reports.
- Real Task verdicts, not a dry-run substitute:
  - `task test:llm-live:catalog` without `NIB_LIVE_TESTS` exits 201 at the
    network-acknowledgement precondition.
  - `NIB_LIVE_TESTS=1 NIB_LIVE_PROVIDER=all task test:llm-live:catalog` runs the
    ignored production-path entrypoint and fails safely:
    `provider 'openai' is blocked_auth because OPENAI_API_KEY is missing`.
  - `task test:llm-live:{canary,selected,full}` without `NIB_LIVE_ACK_COSTS`
    exit 201 at the paid-cost precondition.
  - Paid canary with both acknowledgements but no ceilings/keys fails safely:
    `blocked_configuration: paid live generation requires an explicit
    NIB_LIVE_MAX_REQUESTS ceiling`.
  - `task test:llm-live:offline` passed 66 credential-free tests with the paid
    entrypoint ignored. That is not live qualification.

No sanitized catalog/canary/selected/full report was published. The external
closure sequence recorded on 2026-09-17 is unchanged.

A later same-day provision attempt confirmed the six `llm-live-*` GitHub
environment secret and variable inventories are still empty, repository
Actions secrets are empty, and organization secret listing is forbidden
(`admin:org` missing). A personal `~/.nib/config.toml` OpenAI `api_key`
exists; it was not exported, not copied into GitHub, and not used, because
T023 requires dedicated low-privilege test credentials in process or
environment-scoped secrets and forbids loading user config. OpenRouter
entries remain `approved = false` pending an authenticated catalog review.

### External Authority Audit (2026-09-25 catalog retry)

GitHub Actions catalog on `88a80d47c3fa6c079a84f426fea57892fb3a5017`
([run 36113356974](https://github.com/skills-yaml/nib/actions/runs/36113356974)):

- `LLM_API_KEY` was present on all six `llm-live-*` environments.
- `NIB_LIVE_META_BASE_URL` is the `llm-live-meta` environment variable
  `https://api.meta.ai/v1` (workflow reads `vars`, not secrets).
- Passed catalogs: OpenAI 138 models, Anthropic 12, Grok 8, Meta 8.
- Failed catalogs: Google and OpenRouter, 0 pages, `blocker_classification=unknown`,
  `safe_error_class=catalog_or_plan_failure` (not `blocked_auth`).
- Aggregate failed. OpenRouter allowlist is still `approved = false`.
- Canary/selected/full were not run. T023 remains in `development/`.

### External Authority Audit (2026-09-25 catalog pass)

After parser fixes, catalog aggregate succeeded on
`5b95533379bee0986848ce4456105117f2342da6`
([run 36116388282](https://github.com/skills-yaml/nib/actions/runs/36116388282)):

- OpenAI 138, Anthropic 12, Gemini 61, Grok 8, Meta 8, OpenRouter 625 models.
- Gemini live ListModels omits `baseModelId`; generation target is the `models/` suffix.
- OpenRouter `-1` prices are unpriced; catalog identity is unique `id` (not shared `canonical_slug`).
- Allowlist exact ids were present with text+tools and were approved for paid modes.

### External Authority Audit (2026-09-25 canary)

Catalog on `bdaecaa3ecfaf8cac10e6e86d719be386cdef145` passed
([run 36118865398](https://github.com/skills-yaml/nib/actions/runs/36118865398)).

Canary on the same revision
([run 36119828512](https://github.com/skills-yaml/nib/actions/runs/36119828512))
now publishes reports. It does not pass:

- OpenAI/Anthropic/Gemini/Meta/Grok/OpenRouter complete+stream often succeed.
- `single_tool_continuation` fails as `response_mismatch`, `unsupported_request`,
  or `provider_rejected` on every advertised transport except OpenRouter
  `x-ai/grok-4.5`.
- Unpriced catalogs require `NIB_LIVE_ALLOW_UNPRICED=1` plus a spend cap.
- Report publication no longer dies on aggregate inconsistency after the
  `blocked_budget` truncation accounting fix.

T023 remains in `development/` until canary, selected, and full pass.

### Live qualification follow-up (2026-09-25)

The six-provider catalog passed in [run 36116388282](https://github.com/skills-yaml/nib/actions/runs/36116388282).
The OpenRouter allowlist now records reviewed exact IDs and cost ceilings. The
same-revision six-provider canary in [run 36119828512](https://github.com/skills-yaml/nib/actions/runs/36119828512)
published sanitized reports but failed. Later bounded, protected canaries have
isolated Anthropic: at `8206220`, [run 36129038781](https://github.com/skills-yaml/nib/actions/runs/36129038781)
passed `complete_text` and `streamed_text`, while
`single_tool_continuation` failed with `provider_rejected` before a tool result.

Anthropic documents that forced tool choice is unavailable with adaptive
thinking, and that `output_config.effort` can steer tool use on supported
models ([tool-use guidance](https://platform.claude.com/docs/en/claude_api_primer),
[effort compatibility](https://platform.claude.com/docs/en/build-with-claude/effort)).
The `e2500bc` candidate omits forced choice and sends low effort only for an
explicit `ToolChoice::Required` qualification request. Ordinary `Auto` tool
requests keep their prior system and effort fields. Its protected
[run 36182823666](https://github.com/skills-yaml/nib/actions/runs/36182823666)
passed text completion and streaming. The tool scenario made two successful
requests, then failed a `response_mismatch` check on its continuation response.
The sanitized report does not distinguish the final response's finish class,
tool state, or receipt text, so the next candidate emits only fixed, content-free
error classes for those checks. The complete local gate also exposed a
one-connection localhost fixture that could consume an unrelated probe; its
test now verifies that unrelated requests receive 404 while the expected
Responses request remains available. The plain CLI recovery fixture likewise
filters unrelated requests and waits for the next prompt before sending its
second goal. The protected [run 36190856434](https://github.com/skills-yaml/nib/actions/runs/36190856434)
at `1449b4b` passed text completion and streaming. Its first tool request
completed, but the continuation response returned Anthropic's refusal terminal
status (`response_refused` in the sanitized report). The fixed benign probe
therefore fails this selected model on the current account and revision. Per
the refusal policy above, the harness does not retry a different prompt or
count the first tool call as a pass. A reviewed selected-model decision and a
fresh exact-revision live pass are still required. Unsupported effort on older
account-visible models remains a full-matrix risk and must not be misclassified
as model tool incompatibility.

### Historical Anthropic replacement proposal (superseded on 2026-10-01)

The following proposal is retained as historical context and is not the active
implementation direction. The user selected fixing the current default on
2026-10-01; no replacement is approved.

Previously proposed: replace only the Anthropic selected-suite entry
`claude-opus-5` with `claude-sonnet-5` after owner review. Anthropic identifies `claude-sonnet-5` as
a pinned Claude API model ID, lists tool use and adaptive thinking for Sonnet 5,
and documents `thinking: {type: "disabled"}` for text requests. The existing
Anthropic adapter's low-effort tool request and bounded text request therefore
have documented parameter support on this candidate. Published standard rates
are $2 per million input tokens and $10 per million output tokens, versus
$5 and $25 for Opus 5. These are list prices, not an observed qualification cost.
See [Sonnet 5 specifications](https://platform.claude.com/docs/en/models/sonnet-5/overview),
[Sonnet 5 thinking behavior](https://platform.claude.com/docs/en/models/sonnet-5/whats-new-sonnet-5),
[Opus 5 specifications](https://platform.claude.com/docs/en/models/opus-5/overview), and
[model ID stability](https://platform.claude.com/docs/en/about-claude/models/model-ids-and-versions).

This is a candidate, not qualification evidence. Sonnet 5 can also refuse some
requests, and account visibility has not been established from the sanitized
catalog report. The proposed owner is `nib-maintainers`, with review dated
2026-09-25 and expiry on 2027-03-25 if approved now. Keep the protected
Anthropic environment's current $50 run cost ceiling and 200-request,
600-attempt, 4,096-output-token-per-request limits; do not raise them for this
candidate. The previous canary reported unknown actual cost because catalog
pricing was incomplete, so the owner must also confirm the provider-side hard
spend cap required by the existing unpriced allowance before another paid run.
The selected-suite fixture currently has one review date and expiry for all
providers; changing those fields requires a review of the whole suite or a
per-provider metadata extension. The owner must approve the exact ID, rationale,
limits, review scope, and expiry before the fixture changes. Then capture account
catalog visibility, review the resulting dry-run budget, and run protected canary,
selected, and full exact-revision qualification. Keep the failed Opus 5 result
in the evidence record. See [Anthropic refusal behavior](https://platform.claude.com/docs/en/build-with-claude/refusals-and-fallback)
and the [Sonnet 5 migration guide](https://platform.claude.com/docs/en/models/sonnet-5/migration-guide).


### Current remediation decision (2026-10-01)

Retain the current Anthropic default and selected model, `claude-opus-5`, and
investigate and fix the failing tool-continuation path. Do not replace it with
`claude-sonnet-5` to bypass the failed qualification. The observed final refusal
remains failed evidence; do not suppress refusal handling, loosen the scenario's
pass criteria, or retry alternate prompts until a pass appears.

Inspect the production request, tool-result continuation, terminal classification,
and deterministic fixture coverage to distinguish an adapter defect from actual
model/account refusal. Implement a supported correction only when that evidence
establishes the defect. If the provider still refuses a valid benign continuation,
retain the blocker and report the limitation rather than declaring qualification.

Canary selects the registry default independently of the selected-suite fixture;
changing the fixture alone would not fix that canary. Full qualification also
retains its advertised-model and account-visible catalog obligations. Closure
requires passing canary, selected, and full reports on the exact corrected
revision under the existing protected approvals, ceilings, and privacy checks.
This documentation update authorizes no additional paid run and changes no model
fixture, provider default, or production adapter.

Documentation reconciliation passed `task docs:check` (five checks),
`git diff --check`, and the unrestricted `task verify` gate on 2026-10-01
(1,252 library tests, 93 CLI tests, all integration suites, and doctests).
The index and memory now reflect the newer live evidence. These local checks
do not establish a live-provider pass or close the continuation failure.


### Offline continuation investigation (2026-10-06)

User-authorized continuation of the offline investigation found a separately confirmed streamed native-content defect: private thinking/signature/redacted blocks were dropped, and assistant blocks were reconstructed in a different order. Linked [T068](../../done/llm-providers/T068_anthropic_stream_continuation_preservation.md) owns the compatible patch reservation and deterministic repair. The retained failed canary used completion for both requests, whose raw native blocks are preserved, so this finding does not establish its refusal's cause. Its hosted artifact listing is now empty; preserve the historical classification instead of claiming a fresh live result. T023's canary, selected and full acceptance remains unresolved.

The source-level completion-path audit confirms that the live `tool_continuation` scenario uses `ScenarioContext::complete` for both requests. The first explicit Required request retains its existing low-effort hint and omits the fallback system message; the final Auto request retains the existing fallback system message and ordinary effort behavior. The completion adapter clones native assistant content and appends correlated tool results with their encoded payloads and error classification. These existing phase-specific request fields were not changed without causal evidence.

The local round-trip fixtures support the adapter's native replay and correlation contracts, including completion/stream parity. They do not recover the expired historical wire artifact or establish the cause of its retained refusal. A controlled protected run on the exact corrected revision is still needed to distinguish any remaining adapter issue from model/account behavior. Retain `claude-opus-5`, the original pass criteria and explicit refusal handling.

## Affected Areas

- `tests/llm_live.rs` and live-only support modules/fixtures
- `tests/fixtures/llm_live/openrouter_models.toml`
- `tests/fixtures/llm_live/selected_models.toml`
- provider catalog fixtures and report/redaction fixtures
- `src/llm/registry.rs`, `src/llm/factory.rs`, and T022 provider interfaces only where
  minimal testable catalog/override hooks are required
- `Cargo.toml` ignored-test/feature configuration
- `Taskfile.yml`
- `.github/workflows/llm-live.yml`
- `workspace/instructions/tech/task.md`, `workspace/instructions/tech/ci.md`, `workspace/instructions/tech/backend_rust.md`,
  `workspace/docs/user/guide.md`, and provider support documentation
- T021/T022 implementation evidence and `workspace/specs/README.md`

## Validation Gates

- Deterministic catalog and pagination fixtures for all six providers
- Deterministic model/profile classification and completeness matrices
- Deterministic OpenRouter allowlist schema/catalog reconciliation tests
- Deterministic selected-suite schema, exact-model/catalog, scenario, expiry, and
  fingerprint tests
- Deterministic dry-run budget/request/token/attempt planning tests
- Deterministic report bounds, pseudonymization, atomic-write, redaction, and artifact
  suppression tests
- Prohibition tests proving ordinary Task/CI targets cannot select live tests
- `task test:llm-live:offline`
- Manual catalog and canary runs for each provider
- Exact-revision full live matrix for every direct-provider catalog plus the OpenRouter
  allowlist
- `task check`
- `task test`
- `task docs:check`
- `task check:all-targets`
- `task coverage`
- `task build`
- `git diff --check`
- Independent spec-compliance review followed by technical/security review

## Implementation Reconciliation (2026-08-06)

The first implementation slice is present and intentionally remains in development:

- `tests/llm_live.rs` is ignored for network execution while its catalog decoders,
  planner, allowlist schema, reporting, redaction, and scenario helpers are exercised by
  ordinary credential-free tests.
- Catalog discovery is implemented for the six provider entries with HTTPS-only roots,
  redirects disabled, bounded bodies/items/pages/deadlines, Anthropic and Gemini
  pagination, canonical-ID deduplication, and safe status-only failures.
- Canary/full plans are computed before generation with exact logical-request,
  maximum-attempt, output-token, and projected-cost bounds. Full direct-provider plans
  fail when a bundled advertised ID or alias is missing. OpenRouter joins only exact
  approved allowlist IDs; non-allowlisted catalog entries remain accounted for but are
  never executed.
- Completion, streaming, single-tool continuation, and parallel-tool continuation use
  synthetic nonces and the production provider registry, `NibConfig` validation,
  diagnostics, factory, adapters, stream terminal envelope, and private continuation.
  The inert qualification tools are never registered with or passed to `ToolExecutor`.
- `LlmRequest::with_max_output_tokens` now maps to each native provider transport so
  live output is bounded without changing existing callers that omit the option.
- Reports are versioned, bounded, pseudonymize private catalog IDs, record catalog
  hashes and plan ceilings, detect post-generation catalog drift, scan raw and encoded
  configured secrets, and publish atomically without replacing prior evidence.
- The original three explicit Task targets and the separate protected GitHub Actions workflow
  are implemented. The workflow has no pull-request trigger, scopes one credential to
  one provider execution step, disables fail-fast, uploads only harness-published
  sanitized artifacts (including failed semantic evidence), and strictly aggregates
  their JSON results. Paid scheduling remains
  disabled.

The selected-suite slice added on 2026-08-17 also remains in development:

- `task test:llm-live:selected` validates the strict external
  `selected_models.toml` matrix and executes the three core nib tasks on every exact
  configured model/production transport, with conditional parallel-tool coverage;
- `task test:llm-live:offline` provides a credential-free focused gate for the parsers,
  matrix, planner, reports, and protected workflow contract;
- the initial matrix selects one bundled default for every direct provider and four
  OpenRouter family representatives, and records ownership plus review/expiry dates;
- exact live catalog membership is mandatory and selected OpenRouter IDs remain subject
  to the separate approved allowlist, so current unapproved entries still fail closed;
- JSON report schema 2 and Markdown summaries record suite/fingerprint/task provenance,
  while the aggregate workflow rejects mismatched fingerprints and lists each selected
  model/transport/task result; and
- the paid Wednesday selected schedule is externally enableable only through
  `NIB_LIVE_SCHEDULE_MODE=selected` after the existing manual-pass, credential, budget,
  Meta endpoint, and OpenRouter approval gates. Catalog remains the default.

Credential-free validation for this slice on 2026-08-17:

- `task test:llm-live:offline` passed 32 tests with the live network entrypoint ignored;
- `task docs:check`, `task check:all-targets`, `task build`, strict TOML/YAML parsing,
  the selected paid-cost precondition, and `git diff --check` passed;
- An earlier `task test` attempt reached 734 passing library tests before two assertions
  in the concurrently developed T026 scheduled-provider-failure reporting slice failed;
  those assertions were subsequently corrected.
- An earlier `task check` attempt reached three T026-only Clippy findings in
  `src/llm/error.rs` and `src/llm/mod.rs`; those findings were corrected without lint
  suppression, and the combined-tree `task check` passed on 2026-08-17. No
  selected-suite lint finding was emitted.

Credential-free evidence-fidelity reconciliation on 2026-08-23:

- Gemini catalog normalization now preserves the returned `name` as the canonical
  accounting identity, requires the documented unprefixed `baseModelId`, and uses that
  separate target for production generation configuration. Canary/selected matching
  accepts the documented target only when it resolves to exactly one catalog entry.
- OpenRouter catalog discovery now requests
  `/api/v1/models?output_modalities=all`, with an exact URL fixture, so accounting does
  not inherit the endpoint's default output-modality filter.
- Whole-artifact sensitive-value scans now include standard and URL-safe Base64, both
  padded and unpadded, in addition to the existing raw, percent-encoded, and
  JSON-escaped variants.
- `task test:llm-live:offline` passed 33 tests with the live network entrypoint ignored.
  These credential-free corrections do not satisfy the remaining live-provider,
  exact-revision, or independent-review acceptance gates.

Catalog boundary fixture reconciliation on 2026-08-24:

- All six catalog clients now execute deterministic localhost success fixtures. The
  Anthropic and Gemini fixtures exercise exact cursor/token pagination and request
  headers; negative fixtures cover repeated pagination state, page/model limits,
  conflicting duplicates, malformed JSON, declared response oversize, status-only
  remote failures, request deadlines, and cancellation-driven socket closure.
- Fixture observation channels are deliberately non-authoritative so a negative test
  that discards captured request text cannot turn a correctly served response into a
  background-thread failure. The cancellation fixture uses a multi-thread Tokio
  runtime so its synchronous server observation cannot starve the request future.
- `cargo test --test llm_live catalog::tests -- --test-threads=1` passed 12 tests with
  loopback access. No provider endpoint, credential, or paid generation request was
  used. Live completeness, exact-revision evidence, and independent review remain
  open, so no acceptance checkbox changed.

Typed scenario-failure reconciliation on 2026-08-23:

- Complete, stream-open, stream-finish, and both native continuation
  requests now preserve T022's typed `LlmError`; the harness no longer stringifies and
  searches provider error text.
- A separate finite harness-failure code identifies local configuration, deadline,
  scope, response, and tool-correlation failures. Adapter stream-contract and output
  bounds remain typed provider failures rather than harness-invented classifications. Its
  optional diagnostic is escaped and bounded to 256 bytes and is never used to infer a
  provider capability.
- Blocked auth, rate, quota, billing, region, and configuration classifications derive
  deterministically from `LlmErrorClass` and bounded HTTP status. `unsupported_transport`
  requires a typed HTTP `UnsupportedRequest` from the complete-text basic probe;
  provider prose, local pre-I/O rejection, and tool-scenario rejection remain failures.
- `task test:llm-live:offline` passed 36 tests with the live network entrypoint ignored.
  Live-provider results and the broader T022/exact-revision/review gates remain open.

Artifact-publication and aggregate-evidence hardening on 2026-08-23:

- JSON and Markdown reports are serialized, byte-bounded, and sensitive-scanned before
  publication. A component-by-component `cap_std` walk creates or validates the results
  directory without accepting symlink components, retains its file identity, and
  revalidates the visible directory identity after both publications.
- Each report is staged with no-replace directory-relative creation, durably synced,
  published with a platform no-replace primitive, read back through an open ownership
  receipt, compared byte-for-byte, and sensitive-scanned again. Linux/Android, Apple,
  and Windows use their native handle/directory-relative primitives; other targets fail
  closed rather than reverting to an overwrite-prone path operation.
- Pair rollback quarantines and identity-checks aliases before deletion. If Markdown
  publication fails, only the owned JSON final is removed; a raced replacement is
  restored or otherwise preserved and the publication fails. Staging cleanup follows
  the same ownership rule.
- Passing publication now rejects inconsistent completion state, unsupported or
  duplicate provider identities, catalog/accounting denominator drift, duplicate
  accounting identities, empty or duplicate generation profiles, non-qualified
  profiles, and failed, duplicated, or overlapping scenario evidence. Complete and
  streamed text are required for every passing generation profile; selected mode also
  requires the persisted single-tool scenario and exactly one passed/not-applicable
  parallel disposition. Canary/full validation deliberately accepts text-only and
  non-parallel profiles when that is the scenario set the real planner persisted.
- Deterministic fault hooks cover existing regular files/directories, existing and
  broken target symlinks, results-directory and parent-component symlinks, directory
  replacement before and between publication, second-file collision, raced first-file
  replacement, truncation, and oversize/sensitive suppression. Incomplete evidence can
  publish only with `passed = false`; forged or truncated green evidence is rejected.
- The protected aggregate job independently requires the exact requested provider set,
  unique run IDs, the exact workflow source revision, identical complete selected-suite
  provenance, three mandatory passed scenarios per selected profile, and exactly one
  passed/not-applicable parallel disposition.
- `task test:llm-live:offline` passed 46 tests with the paid live entrypoint ignored;
  `task check:all-targets` and its `x86_64-pc-windows-msvc` cross-target form passed on
  the final tree. The installed Apple target was also attempted, but this Linux host has
  no Apple C cross-compiler, so `ring` stopped on unsupported `-arch`/
  `-mmacosx-version-min` flags before compiling nib. No live/provider request was made.
  These credential-free checks do not satisfy the remaining live-provider,
  exact-revision, artifact-retention, or independent-review gates, so no acceptance
  checkbox changed.

Credential-free validation completed on 2026-08-06:

- `task check`, `task test`, `task docs:check`, and `task check:all-targets` passed;
- `task coverage` passed with 83.98% runtime line coverage (63,244 / 75,310 lines). The
  command required the repository's normal unrestricted test sandbox because its
  pre-existing HTTP and special-file fixtures cannot run inside a network-denied
  filesystem sandbox;
- `task build` completed the locked optimized release build;
- `git diff --check` and a strict YAML parse of `.github/workflows/llm-live.yml` passed;
  and
- both catalog-without-network-acknowledgement and canary-without-cost-acknowledgement
  Task invocations failed at their preconditions before Cargo or network execution.

Completion evidence is still blocked on external and prerequisite work, so no unchecked
acceptance item is being claimed prematurely:

- no provider credentials, dedicated budget-capped accounts, or supported-region Meta
  endpoint were available in this workspace, so no catalog/canary/selected/full live result was
  generated;
- every initial OpenRouter entry is `approved = false` pending an authenticated catalog,
  capability, regional-availability, and price review; paid OpenRouter modes therefore
  fail closed; and
- T022 now supplies typed provider errors, bounded actual-attempt metadata, and
  provider-neutral usage on successful complete/private-stream outcomes. The complete
  deterministic conformance matrix required for release-authoritative evidence remains
  open. The harness consequently keeps ambiguous model rejections as adapter failures
  rather than inferring unsupported capability from remote prose.

Provider-neutral usage prerequisite reconciliation on 2026-08-23:

- Production `LlmResponse` values now expose optional, bounded, strictly validated
  input/output/total usage and documented cached/reasoning breakdowns for Chat
  Completions, Responses, Anthropic, and Gemini; Mock explicitly reports no usage.
  Checked aggregation is available for two-request tool-continuation scenarios and
  fails rather than saturating or guessing through overflow or absent optional details.
- Canonical OpenAI Chat waits privately through its optional usage chunk and `[DONE]`
  after the sole public terminal event. Responses consumes `response.completed`,
  Anthropic combines the start baseline with cumulative deltas, and Gemini includes
  thought tokens in normalized output. Malformed returned usage is a protocol failure;
  absent usage does not fail a valid qualification response.
- The mappings are backed by the official
  [OpenAI Chat](https://developers.openai.com/api/reference/resources/chat),
  [OpenAI Responses](https://developers.openai.com/api/reference/resources/responses/methods/retrieve),
  [Anthropic Messages](https://platform.claude.com/docs/en/api/messages/create),
  [Anthropic streaming](https://platform.claude.com/docs/en/build-with-claude/streaming),
  and [Gemini GenerateContent](https://ai.google.dev/api/generate-content) references.
  Persisting actual attempts/usage in live scenario reports and enforcing aggregate
  live token ceilings remain T023 work; no live or paid request was made for this slice.

Typed live-evidence and cumulative-budget reconciliation on 2026-08-24:

- Scenario execution now returns a typed evidence record instead of discarding a
  successful result. Every production complete request, stream open/terminal failure,
  and private stream completion contributes its typed T022 attempt metadata; successful
  usage is aggregated with `LlmUsage::checked_add`. The single- and parallel-tool
  continuation scenarios persist two logical requests and checked combined usage.
- Schema 2 remains compatible and adds bounded scenario, provider, and run actuals:
  logical requests, optional actual attempts, usage totals plus complete/partial/unknown
  state, failure-only HTTP status, checked actual cost when both pricing and required
  usage exist, and elapsed/budget-completion evidence. Required scenarios are persisted
  independently from observed results so a missing execution cannot rewrite its own
  denominator.
- One shared run ledger and one provider ledger admit each generation request only when
  the worst-case next request still fits the logical-request, three-attempt,
  output-token, elapsed/deadline, and priced-cost ceilings. Returned actual metadata is
  charged after the request; absent attempts or usage are conservatively charged at the
  bounded maximum when complete pricing is available, without inventing report
  actuals. Incomplete pricing remains unknown and still requires the existing explicit
  unpriced allowance plus provider-side hard spend cap. A ceiling or checked-arithmetic
  failure produces `blocked_budget`, explicitly reports every remaining required
  scenario as blocked, and makes provider/run completion and pass false.
- Report validation recomputes every aggregate and rejects plan/config overruns,
  missing or contradictory request/attempt evidence, invalid usage completeness,
  inconsistent cost claims, success-side HTTP status, absent required scenarios,
  elapsed mismatches, and any complete/passing claim on budget-truncated evidence.
  Markdown renders only bounded aggregate counts, usage, cost, elapsed time, and local
  classifications; prompts, nonces, remote bodies, headers, request IDs, continuation
  state, and private tool correlation remain absent.
- The focused Task-compatible offline gate passed all 12 planner, 12 scenario, and 18
  report tests after implementation. The tests cover two-request aggregation, typed
  success/error retry attempts, complete/partial/unknown usage, checked usage overflow,
  each pre-I/O cumulative budget blocker, provider/run ledger separation, checked
  actual cost, and forged/incomplete report rejection. No live or paid provider request
  was made, and no live acceptance checkbox changes in this reconciliation.

Catalog origin and identifier privacy reconciliation on 2026-08-26:

- Every live catalog endpoint is now resolved before request construction, rejects an
  empty, loopback, private, carrier-grade NAT, link-local, documentation, multicast,
  transition, special-purpose, non-global-allocation, or mixed public/private address
  set, disables ambient proxies, and pins the exact validated host/port/address set into
  the no-redirect client. IPv6 is admitted only from the global-unicast `2000::/3`
  allocation after explicit IANA special-purpose exclusions; reserved top-level,
  benchmarking, both documentation, 6to4/ORCHID/Teredo, NAT64, and mapped/compatible
  IPv4 fixtures fail closed. Failure text omits the configured host and resolved
  addresses. Local fixture clients remain a separate credential-free path and cannot
  be selected by the live entrypoint.
- `NIB_LIVE_META_BASE_URL` is rejected during settings preflight unless it is a bounded
  absolute HTTPS catalog root without credentials, query, or fragment. The complete
  configured value remains in the sensitive-value corpus and is never rendered.
- Account-visible Anthropic and Gemini catalog entries no longer gain public ownership
  merely from the parser used for their endpoint. Because those response schemas carry
  no ownership discriminator, persisted reports pseudonymize their identifiers by
  default; OpenAI-compatible and xAI identifiers require an exact provider-owned field,
  while reviewed public OpenRouter canonical slugs retain their existing policy.
- Deterministic coverage now includes private and mixed DNS answers, every relevant
  literal address family/class, repeated Gemini pagination tokens, and malformed
  top-level evidence for all six providers. `task test:llm-live:offline` passed 62/62
  credential-free tests with the paid live entrypoint intentionally ignored;
  `task check:all-targets`, `task fmt`, and `git diff --check` were green before this
  reconciliation text. No live/provider request was made and no acceptance checkbox
  changed.

All-provider admission, accounting, and blocker reconciliation on 2026-08-26:

- Paid modes now require explicit values for all nine request, attempt, per-request
  output-token, total-output-token, actual-cost, concurrency, scenario-timeout,
  provider-timeout, and run-timeout ceilings. The protected workflow supplies these as
  provider-scoped environment variables and fails before Cargo or network execution if
  any reviewed paid ceiling is absent.
- A multi-provider invocation fetches and plans the complete requested provider set
  before the first generation request. Any catalog, configuration, matrix, deadline,
  or budget blocker prevents generation for every provider and atomically publishes a
  complete blocked report covering every provider instead of leaving partial paid
  evidence. Catalog and generation work share the same whole-run deadline; every
  request/stream phase is additionally bounded by the remaining scenario and provider
  duration.
- Actual T022 attempts, usage, elapsed time, and checked price-derived cost are charged
  to provider and run ledgers after every request. Missing accounting is charged
  conservatively for admission while remaining explicitly incomplete in evidence;
  ceiling exhaustion reports every unexecuted required scenario as `blocked_budget`.
- Private model identifiers use an ephemeral random per-run HMAC key and a provider
  domain separator. Reports retain stable correlation only within one run and cannot
  be joined across runs through a repository or environment-held privacy secret.
- Meta catalog execution carries the exact preflighted no-proxy, no-redirect,
  DNS-pinned client through the production adapter rather than re-resolving a merely
  text-equal URL after validation. The protected workflow sources its explicit Meta
  catalog root only from the provider environment's protected secret.
- `task test:llm-live:offline` passed 63 credential-free tests with the paid entrypoint
  ignored. The combined `task check`, `task check:all-targets`, and 85.51% coverage
  gates passed; no provider credential was read and no paid request was made.

The external catalog, credential, cost-account, supported-region Meta, retained hosted
artifact, and exact-revision live matrix criteria remain open. No live acceptance item
is claimed by this reconciliation.

Windows report-publication remediation on 2026-09-02:

- Exact revision `f7b1212050bf7bc4878d60fbf69fcb6759344b9e` passed the complete
  Linux and macOS jobs in hosted run `33660307444`, but the Windows offline live-report
  fixture exposed two Windows-specific assumptions. The retained `cap_std` directory
  handle lacked the write access required by `NtFlushBuffersFile`, and the raced-file
  fixture used ordinary Windows deferred deletion while an ownership handle remained
  open. Five report tests failed before the Windows release qualification step, so the
  run is not closure evidence for any native-matrix criterion.
- Windows directory durability now opens a second no-follow, share-safe, write-capable
  handle to the already anchored visible directory, verifies its file identity against
  the retained anchor, and flushes that exact handle. It does not accept a path-only
  replacement or weaken a failed durability barrier into success.
- The raced-replacement fixture now removes the exact opened regular file with
  `FileDispositionInfoEx` POSIX semantics before creating the replacement. This makes
  the intended immediate namespace transition explicit instead of depending on
  deferred `DeleteFile` behavior; the production no-replace publication and
  identity-bound rollback paths are unchanged.
- The credential-free offline gate passed 66 tests with one paid live entrypoint
  intentionally ignored. `task check`, Windows MSVC all-target compilation, and
  `git diff --check` passed. Replacement native hosted evidence remains required, and
  no provider credential was read or paid request made.

## Open Questions

- Which exact current OpenRouter models should replace any advertised entries that fail
  canonical catalog validation? The policy and schema are decided here, but the initial
  IDs require a live catalog snapshot and human support/cost review.
- Which dedicated provider projects/accounts, hard spend limits, and supported-region
  runner will own scheduled credentials, especially for the Meta public preview?
- What request and projected-cost ceilings fit the first observed full catalog sizes?
  Implementation must collect catalog/dry-run counts before enabling paid schedules;
  incomplete lower ceilings remain a failure, not reduced coverage.

## External References

Verified on 2026-08-06:

- [OpenAI Models API](https://platform.openai.com/docs/api-reference/models)
- [Anthropic Models API](https://platform.claude.com/docs/en/api/models/list)
- [Gemini Models API](https://ai.google.dev/api/models)
- [xAI language-model catalog](https://docs.x.ai/developers/rest-api-reference/inference/models)
- [OpenRouter Models API](https://openrouter.ai/docs/api/api-reference/models/get-models)
- [Meta Model API public-preview announcement](https://ai.meta.com/blog/introducing-muse-spark-meta-model-api/)

The Meta reference establishes the direct public-preview service and OpenAI-compatible
developer surface, but not yet a stable catalog endpoint in the accessible public
reference. The explicit-base-URL blocker above is intentional until implementation can
record authoritative catalog documentation and a bounded fixture.

## Final Offline Native Matrix Reconciliation (2026-09-02)

PR [#25](https://github.com/skills-yaml/nib/pull/25) exact implementation run
[33683995100](https://github.com/skills-yaml/nib/actions/runs/33683995100) passed
Validate, macOS Tests, and Windows Tests for head
`c3b88564da4f6f654a8618e4fa544b353ece86f5` at clean merge checkout
`0479b72ad3d11fd7221632f042736b8489b6443b`. This includes the complete
credential-free offline live-harness suite on every native job; the paid live entrypoint
remained explicitly ignored by ordinary CI. No provider credential was read and no paid
request was made.

This evidence closes the offline implementation and portability risk, but it does not
close T023. Completion still requires owner-approved exact OpenRouter IDs with rationale
and review/expiry dates; dedicated provider credentials and accounts; explicit per-request,
provider, and run budgets plus hard spend caps; protected environment approvals; catalog
and dry-run review; then canary, selected, and full exact-revision runs with retained
privacy-reviewed reports for all six provider groups. The live acceptance items remain
unchecked and T023 remains in `development/` until that external authority and evidence
exist.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Qualification-only diagnostics, tests and evidence records do not change the shipped binary; future shipped-code fixes must reserve their own impact before implementation. |

## Memory Impact

Status: pending
Rationale: Live qualification and its final durable compatibility outcome remain unresolved; this migration does not run paid tests.

## 2026-10-06 Catalog Upgrade Boundary

The user subsequently requested the bundled catalog upgrade and explicitly included
the bounded Anthropic compatibility repair in
[T069](../../done/llm-providers/T069_current_model_catalog_refresh.md). Its local candidate changes the
Anthropic picker/default to direct API ID `claude-opus-5-5` and stops forcing
thinking off on capped text requests. This newer authorization supersedes the
2026-10-01 instruction to retain the older bundled default for that investigation;
it does not replace the selected qualification model `claude-opus-5` or erase its
refusal evidence. The protected selected matrix and OpenRouter allowlist remain
unchanged. Canary still follows the registry default independently, so a future
authorized canary uses the refreshed model after T069 delivery. Token ceilings,
approvals and qualification criteria remain authoritative; public catalog
inspection and offline fixtures establish no live-provider pass.

## Read-Only Readiness Audit (2026-10-26)

All six protected provider environments exist with reviewer gates and an
`LLM_API_KEY` secret name. Secret presence does not establish validity, dedicated
accounts or hard spend caps. The OpenRouter allowlist now has four approved exact
IDs with review date 2026-09-25 and expiry 2027-03-25; the selected matrix expires
2027-02-17. Earlier missing-secret/allowlist observations are historical.

The configured ceilings are $50 per provider, 200 requests, 600 attempts,
4096 output tokens per request, 250000 total tokens, concurrency one, 3600 seconds
per provider and 14400 seconds per run. Unpriced models are allowed in current
configuration; these settings do not themselves authorize spend. Meta lacks the
explicit scenario-timeout variable present at 120 seconds in the other five
environments. No environment settings were changed by this audit.

> **Correction (2026-12-27):** The statement about Meta is wrong. The Meta
> environment has `NIB_LIVE_SCENARIO_TIMEOUT_SECS` set to 120, created
> 2026-09-25T09:08:40Z and not updated since, so it existed before this audit. All
> six environments have the same value. The likely cause, which is an inference, is
> paging: the GitHub API returns 10 variables per page by default, Meta has 11, and
> this one is not on the first page.

Catalog run 39576764413 targets the older main revision; run 36703091993 remains
waiting on protected environments. Review pending runs before dispatching new
qualification. Historical Anthropic run 36190856434 no longer has retained
artifacts. Its fixture had one tool batch and two requests, so T090's loss on the
third request does not explain that historical failure. Canary currently uses
`claude-opus-5-5`; selected qualification still uses `claude-opus-5`.

> **Update (2026-12-27):** Run
> [36703091993](https://github.com/skills-yaml/nib/actions/runs/36703091993) is no
> longer waiting. It ended as failed on 2026-10-30 without provider approval, and its
> provider jobs ran no steps. Catalog runs
> [45635233588](https://github.com/skills-yaml/nib/actions/runs/45635233588) and
> [51322614869](https://github.com/skills-yaml/nib/actions/runs/51322614869), both at
> `643a9b6`, were cancelled on 2026-12-27 with the user's approval. Neither had
> provider approval, made provider calls or left artifacts. No run of this workflow
> was waiting after that. This authorizes no new run.

Next (timeout step removed by the 2026-12-27 correction): choose the reviewed
candidate revision, resolve pending-run ownership, establish approved account/spend
limits, review catalog and offline budget planning, then authorize bounded
canary/selected/full runs.
The workflow has provider/mode inputs, not a separate dry-run mode. No provider
calls or paid qualification were performed by this audit; live criteria remain open.


## 2026-10-26 Diagnostic Preparation Slice

Run proposal: [bounded diagnostic runs](../../../docs/work/t023-diagnostic-run-proposal.md).

Scope: add a typed, content-free failure phase to tool-scenario reports, preserve
seven-day hosted artifact retention, and prepare a bounded diagnostic run proposal.
No production adapter, model selection, prompt, acceptance threshold, provider
setting or paid-run authority changes in this slice.

Acceptance for this slice:

- Tool failures distinguish initial request/validation, tool-result construction,
  and continuation request/validation, including rejection before request admission.
- Successful and unexecuted scenarios carry no failure phase. The additive schema-2
  field is bounded by an enum and cannot contain provider content.
- Offline tests verify phase serialization, success omission and report validation;
  privacy scanning and existing accounting remain authoritative.
- The run proposal fixes models, mode, ceilings, source-identity requirements and
  evidence preservation before any paid dispatch. Unknown prices require confirmed
  provider-side hard caps; no configured ceiling implies approval.

Implementation order: report/scenario diagnostics and focused offline tests; run
proposal and catalog/memory reconciliation; independent exact-candidate review;
freeze and task verify plus task docs:check and task versions:check; reviewed PR.
T023 remains development while live qualification is unresolved. A later production
repair requires causal evidence, regression coverage and its own version impact.


The diagnostic preparation slice records its durable boundary in
[decisions](../../../agents/memory/decisions.md) and
[changelog](../../../agents/memory/changelog.md): Memory Impact updated for this
bounded slice. Overall qualification memory remains pending until its live outcome
is known. Focused offline validation passes 74 tests with the paid entrypoint ignored.
No provider requests or protected configuration changes were made.
