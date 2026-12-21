---
name: bshb-client
description: Client crate bosch-smart-home-bridge - TLS verification, ports, certificates, pairing, REST, long polling, errors. Read for work on the client or code talking to the controller.
---

# bshb-client (`crates/bosch-smart-home-bridge`)

rustls + ring only (no OpenSSL, no aws-lc: builds without cmake/nasm, cross-compiles). reqwest with `rustls-no-provider`. Does not depend on `bshb-model`: every getter is generic over the response type.

## Ports (`Ports`, default)
| Port | Use | TLS |
|---|---|---|
| 8443 | pairing (`POST /smarthome/clients`) | server-auth only |
| 8444 | API + long polling | mutual TLS (client certificate) |
| 8446 | public info (`GET /smarthome/public/information`) | server-auth only, works before pairing |

## TLS verification (`tls.rs`, `ServerVerification`)
The controller certificate never names the host it is reached by (LAN IP / local DNS), so hostname verification would always fail. Decision:
- `BoschRootCa` (default): chain must be valid now and lead to the bundled public `BOSCH_SHC_ROOT_CA_PEM` (valid until 2035-08-14); key usage must allow server auth; handshake signatures verified; **only the name check is skipped**. Proves "a genuine controller", not "your controller" - pair over a trusted network, keep the address stable.
- `CustomRoots(Vec<CertificateDer>)` / `custom_roots_from_pem`: same, other roots (tests use a local test CA).
- `Insecure`: no certificate check (handshake signatures still verified); opt-out for a controller whose certificate expired while offline. Client auth unaffected.

## Client certificate (`cert.rs`, `ClientCertificate`)
- `generate()` = RSA 2048 / SHA-256, self-signed, `CA:TRUE`, client-auth usage, valid 10 years from one day in the past. `KeyAlgorithm::EcdsaP256` exists but controller acceptance is unverified. The controller checks neither CN nor validity.
- `from_pem` / `from_pem_files`: key PKCS#1, PKCS#8 or SEC1; fails if key and certificate do not match. `Debug` never prints the key.
- Pairing sends the leaf as PEM with CRLF and 64-char lines (`pairing_pem`).

## Pairing (`pairing.rs`)
- `Pairing::new(name, identifier, system_password)`: registered as id `oss_<identifier>`, name `OSS <name>` (prefixes not doubled), role `ROLE_RESTRICTED_CLIENT`; `generate_identifier()` = UUID v4. Defaults 50 attempts, 5 s apart (`attempts`, `delay`).
- `pair`: `POST` on 8443 with header `Systempassword` (base64). Accepted only while the controller is in pairing mode (button held until the lights flash); retries until then, returns the last error. Any success body (even odd) = paired.
- `pair_if_needed`: probes `GET /rooms`; `Ok(None)` if already paired; pairs only on TLS alert or HTTP 401/403; other probe errors (timeouts, …) are returned unchanged.
- Persist certificate + key before pairing so the key is never lost once the controller knows it.

## REST (`api.rs`, `client.rs`)
- `BshcClient::builder(host)` (IP, IPv6 bracketed automatically, or name) `.client_certificate()`, `.server_verification()`, `.ports()`, `.api_version()` (header `api-version`, default `3.12`), `.request_timeout()` (10 s), `.connect_timeout()` (10 s), `.pool_idle_timeout()` (15 s, short because the controller drops idle keep-alives silently). Clones share connections.
- Typed methods: `information`, `public_information`, `devices`, `device`, `services`, `device_services`, `device_service`, `device_service_state`, `put_device_service_state` (body must carry `@type`, only changed fields), `device_service_operation` (args as JSON array), `rooms`, `room`, `scenarios`, `trigger_scenario`, `messages`, `delete_messages`, `intrusion_system_state`, `arm_intrusion_system(profile)` (`"0"` full, `"1"` partial, `"2"` individual, `None` = last), `disarm_intrusion_system`, `mute_intrusion_system`.
- `request(method, path, body)`: escape hatch on 8444; `path` absolute, already percent-encoded, incl. prefix (`/smarthome/...`, `/remote/json-rpc`). Typed methods percent-encode each id segment but keep `:` (device ids). Empty body decodes like JSON `null`; POST/PUT without payload send `Content-Length: 0`.

Long polling and errors: [references/polling-errors.md](references/polling-errors.md).

## Tests
Local mock controller (`tests/support/mod.rs`: hyper + test CA, optional/mandatory client certs, scripted responses, request log). No real controllers in tests. Live checks: skill `bshb-ops`.

## Open questions
- ECDSA P-256 client certificates: accepted by the controller? (RSA is the default until verified.)
- `api-version` `3.12` is fixed; behaviour with other values untested.
