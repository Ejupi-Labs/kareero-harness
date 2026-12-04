# Configurable campaign discovery budget

A campaign authorizes a bounded search rather than a fixed search configuration. Its review shows the effective limits for each provider request and for the campaign. The worker and the interactive CLI consume the same native authority. The diagnostic receipt and historical discovery qualification remain separate.

## Native contract

The version 1 review request may include `searchBudget` with both `maxWebCalls` and `maxOutputTokens`. The proposed ranges are 1 to 8 hosted web calls and 256 to 16,384 output tokens per request. `maxRuns` continues to cap admitted provider requests over the campaign, from 1 to 64. One due occurrence authorizes one request. A deeper search can give that request more hosted web calls or schedule more bounded occurrences within the reviewed ceiling. These numbers limit capacity and do not guarantee that the provider will use it.

An omitted `searchBudget` uses the existing effective values of one hosted web call and 2,048 output tokens. Existing stored plans, pending reviews and request replays keep their original serialized identity and digest. New review receipts show the effective values whether explicit or defaulted. Changing either per-request limit or `maxRuns` requires a new review, current connection generation and authorization. Editing a campaign cannot resolve an uncertain prior request or reset a debit within a revision. The worker can choose a smaller budget only where the connector implements that rule explicitly. It cannot change the approved upper bounds or expand discovery into another capability.

A claimed OpenAI request maps the reviewed per-request limits to `max_tool_calls` and `max_output_tokens`, preserves the reviewed domain scope and requires hosted web search. The adapter checks response evidence against the exact admitted bounds. One or more completed web calls within the limit can support a completed result. Missing, unfinished or excess calls, incompatible validated usage and a provider stop before completion receive closed outcomes and no partial leads. The existing diagnostic continues to expose observed status, limit and usage independently. A demonstrated per-route capacity restriction stays explicit. There is no fallback to another route, model or larger budget.

## Implementation and verification

1. Extend native validation and review projection. Verify that absent, partial, valid and out-of-range budgets result in the expected fixed outcomes. Reopen a legacy ledger and confirm its prior review can be authorized with its original digest and effective limits.
2. Bind authority and dispatch to the chosen budget. Compare two synthetic plans with different budgets, inspect the actual captured connector requests and verify that a stale review cannot change either bound. Exercise the native CLI and headless worker through the same admission path.
3. Check one and multiple valid completed hosted calls, a provider stop, a search outside each admitted cap, and absent optional usage. Every attempt consumes at most one claim and emits no lead from an incomplete result. Review, status, exhausted budget and uncertain replay initiate no request.
