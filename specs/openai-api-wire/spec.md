# OpenAI API request verification

## Behavior

The saved OpenAI API-key connection sends each explicitly authorized agent round to the fixed OpenAI Chat Completions endpoint. Both ordinary and final rounds require a model that supports Structured Outputs with a strict JSON Schema on Chat Completions; a model offering only JSON mode does not satisfy this path. A final round cannot propose actions. The native parser still enforces the application limits and rejects malformed, refused, incomplete, or unexpected output.

## Acceptance criteria

- The production endpoint remains `https://api.openai.com/v1/chat/completions`; neither renderer input nor an environment variable can replace it. The selected key is loaded through the vault and sent only as a sensitive Bearer header.
- Requests use the documented `max_completion_tokens` limit and explicitly set `store: false`. Both rounds use `json_schema` with `strict: true`, required fields and closed objects. The API schema uses the documented JSON Schema subset; native validation retains the existing text, proposal and output limits.
- For an OpenAI alias, accept only an exact documented alias/snapshot pair: [gpt-4.1](https://developers.openai.com/api/docs/models/gpt-4.1) or [gpt-4.1-mini](https://developers.openai.com/api/docs/models/gpt-4.1-mini) with its listed 2025-04-14 snapshot, or [gpt-5.4-mini](https://developers.openai.com/api/docs/models/gpt-5.4-mini) with its listed 2026-03-17 snapshot. The GPT-4.1 pairs are deprecated test fixtures, not defaults. Other responses must exactly match the requested model. A plausible date or matching prefix alone does not establish a real snapshot; other aliases need an explicit documented mapping. Local-server model matching remains exact.
- A test-only controlled HTTP transport receives a request built by the production path after positively checking its original fixed HTTPS destination. It may redirect that request only to an owned loopback listener. No endpoint override is compiled into, or exposed by, the production interface.
- With a synthetic vault key and synthetic payloads, tests cover the outgoing method, path, sensitive authorization header, ordinary and final schemas, token bound, successful parsing, malformed output, refusal, HTTP 401 and server error. Test failures and logs must not print secret bytes. No external API request or personal credential is used.
- Local-server and Copilot behavior, including their established schemas and token limits, remains unchanged. A passing controlled transport test does not demonstrate an authenticated paid OpenAI call or provider entitlement.

## Plan

1. Compare the existing request and response path with the official [Chat Completions reference](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create) and [Structured Outputs guide](https://developers.openai.com/api/docs/guides/structured-outputs?api-mode=chat).
2. Isolate a private transport seam and build API-specific request formatting using the documented subset. Preserve the fixed production destination and native validation.
3. Exercise positive and negative wire cases offline with a synthetic vault and loopback listener, then run focused Rust tests and lint. Keep packaging and terminal-helper distribution in their separately owned work.

## Choosing a model

Use the [OpenAI model catalog](https://developers.openai.com/api/docs/models) and the account's [models list](https://developers.openai.com/api/reference/resources/models/methods/list) to find an identifier available to that account. The list alone does not establish feature support: consult that model's official page for Chat Completions and Structured Outputs support, current availability, pricing, and any restrictions. Where the page and the account both list a dated snapshot, entering that exact snapshot in Connections avoids depending on an unmapped alias. Do not put an API key in command arguments or logs. A configured connection or a documented model is not proof that the account can make an authenticated request.
