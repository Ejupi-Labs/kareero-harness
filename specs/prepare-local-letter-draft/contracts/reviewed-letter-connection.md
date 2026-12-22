# Keep the local letter on the reviewed connection

A person reviews exactly what the local model would receive. If that model restarts, its configuration changes or the reviewed session expires, the old review cannot send their words. The existing deterministic letter remains available. This is the controlled sender portion of [the local receiver contract](local-letter-preparation.md#supported-local-receiver).

## One inspected sender

1. Inspect one explicitly chosen numeric IPv4 loopback port using the fixed, applicant-free metadata requests. Retain the single HTTP/1 sender that answered them. Give this inspection its own native identity. Two inspections with the same model name, port, settings and clock values are distinct. Do not copy a sender or reconstruct a connection from a proof.
2. Keep the receiver's native owner and the measured request with that inspection. The owner establishes the exact listener, process start and executable, fixed loaded weights, effective template, tokenizer, resolved settings, context, effective generation bounds and validity interval. Its evidence is specific to the retained connection. A model name, metadata fingerprint or a successful readiness check alone cannot establish that ownership. An unproved or mutable configuration holds.
3. Accept the original frozen request bytes measured for that session. Match the inspection, current worker proof, model and request, including the exact template, source revisions, schema, request digest and complete input count. Keep the [existing byte and token limits](local-letter-preparation.md#disclosure-and-exact-request). No model-dependent counting or preapproval request can transmit any of the chosen text. Check the original measured bytes without a JSON round trip.

## First handoff

The dedicated session owns one possible completion. Prepare the bounded request and await sender readiness before the final synchronous check. Do not use the proposal or goal-agent completion path. Metadata may be checked again without applicant text only on the same connection. Never redial or fall back.

Under the same native ordering protection that excludes changes to the worker or approval, recheck all current evidence after any wait. A closed connection, expiry at the boundary, any change including replacement followed by restoration, or a failed check leaves zero applicant bytes enqueued. The owner retains protection through the call that can first enqueue the request. With the locked HTTP/1 client, invoking `send_request` already attempts dispatch. There is no intervening await, unlocked callback or unchecked future poll. The approval and dispatch owners must have established an exclusive durable claim before permitting any such call in ordinary use.

Consume the reviewed session. Use exactly one fixed `POST /v1/chat/completions` without redirects, alternate hosts, tools, retries or streaming. Bound the completion, including readiness, by 60 seconds. Once the call may have enqueued data, a timeout or transport failure cannot establish absence. Return an uncertain result without replay. Collect at most 16 KiB on a successful response. Transport only returns untrusted bytes. It never makes a draft reviewable, infers the output token count, saves a file or reports delivery to an employer.

## Independent comparison

Use an isolated loopback receiver with a synthetic worker owner. Observe the actual request path, accepted connection identity, exact bytes and number of receipts independently of the sender. Distinguish a pre-handoff refusal, a possible handoff and a complete receipt. Include these controls.

- Send the real frozen Swiss French example after a successful inspection and local measurement. Compare the literal accents, escaped text, source labels, model, template, settings and the 512-token request field. Require that both metadata requests and the completion arrive on one connection.
- Compare 24,576 and 24,577 serialized bytes and 7,680 and 7,681 measured prompt tokens at 8,192 context. Refuse a different request with the same length or a count from a second inspection. The larger controls must not reach the receiver.
- Hold sender readiness, change the owner before resumption, or let validity expire. Repeat with the same visible endpoint after replacement. Exercise the opposite order while the sender holds the guard. Observe the first possible dispatch separately from receiver arrival.
- Close the original socket while a second listener or connection could accept on that port. Check refusal or uncertainty at the actual cut and zero replacement attempts. Check a dropped reply, oversized reply, redirect and completion timeout. No outcome may cause a second request.

This comparison uses an injected native owner and synthetic data only. It adds no renderer command, capability, ordinary worker authority, profile access or application action. Keep the ordinary worker observation, applicant binding, approval, durable claim, response qualification, separate Save and installed journey open until independently observed.
