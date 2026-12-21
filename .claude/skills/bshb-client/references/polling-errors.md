# Long polling and errors

## JSON-RPC (`polling.rs`, `POST /remote/json-rpc` on 8444)
- `subscribe()` → `RE/subscribe` to all topics, returns the poll id (string, else `UnexpectedResponse`).
- `long_poll(id, timeout)` → `RE/longPoll`; timeout sent in whole seconds (≥ 1); HTTP timeout = poll timeout + grace. `null` result = no events.
- `unsubscribe(id)` → `RE/unsubscribe`.
- Responses: `result` taken from the object or from the first element of a batch-shaped array; an `error` member → `Error::JsonRpc { code, message }`. A poll id dies on controller restart or expiry; the next poll fails with a JSON-RPC error (`-32001`, unknown poll id).

## `EventStream` (`events()` / `events_with(LongPollConfig)`)
Endless `Stream<Item = PollItem>`; never ends on errors.
- `PollItem::Subscribed { poll_id }`: at start and after every resubscribe → consumers must refresh cached state (events may be lost).
- `PollItem::Event(Value)`: one raw event (decode with `bshb_model::Event::from_value`).
- `PollItem::Error(Error)`: informational; the stream retries.
- `LongPollConfig` defaults: `poll_timeout` 30 s, `grace` 5 s, `initial_backoff` 1 s doubling up to `max_backoff` 60 s.
- Any JSON-RPC error → resubscribe. The first one resubscribes immediately (controller is reachable, only the id is invalid), repeated ones back off. Transport/HTTP/subscribe failures back off exponentially and keep the poll id.
- Drop unsubscribes in the background if a Tokio runtime exists; `close().await` unsubscribes and waits (5 s timeout, errors only logged). `poll_id()` shows the current id.

## `Error` (`error.rs`, `#[non_exhaustive]`)
| Variant | Meaning |
|---|---|
| `Http { status, shc, body }` | non-2xx; `shc: Option<ShcError>` decoded from `@type: JsonRestExceptionResponseEntity` (`error_code`, `status_code`, `other`); helpers `error_code()`, `status()` |
| `JsonRpc { code, message }` | JSON-RPC error object |
| `Tls(rustls::Error)` | untrusted controller cert or rejected client cert (found by walking the source chain, incl. inside `io::Error`) |
| `Timeout` / `Transport` | reqwest timeout / other connection failure |
| `Io`, `Json`, `Certificate(String)`, `InvalidUrl(String)` | local failures |
| `MissingClientCertificate` | API call on a client built without certificate |
| `UnexpectedResponse(String)` | protocol mismatch |

"Not paired" = `Tls(AlertReceived(_))` or `Http` 401/403 (used by `pair_if_needed`).
