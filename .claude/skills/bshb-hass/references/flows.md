# custom_components/bshb: flows, repairs, diagnostics

Code: `config_flow.py`, `__init__.py`, `hub.py`, `diagnostics.py`, constants in `const.py`. Tests: `tests/test_config_flow.py`, `tests/test_init.py`, `tests/test_diagnostics.py`.

## Config flow (VERSION 1.1)
0. `zeroconf` (`_http._tcp`, name `bosch shc*`): reads `/public/information`, sets the unique id (known controller → host updated, abort), then shows `user` prefilled with the host.
1. `user`: `host` + `verify_certificate` (default on). Reads `/public/information`; errors `tls_error`, `cannot_connect`, `not_a_controller` (no `macAddress`), `unknown`. Sets `unique_id = format_mac(macAddress)`; an existing entry for that controller gets the new host and the flow aborts `already_configured`.
2. `credentials` menu: `pair` | `certificate`.
3. `pair`: `system_password` (never stored) + `client_name` (default "Home Assistant") → `pair_wait` progress step (`press_button`): generate a certificate, pair with 24 attempts × 5 s while the user presses the controller button. Errors `pairing_failed`, `tls_error`, `cannot_connect`, `unknown` return to `pair`. Then `finish` connects once with the new certificate.
4. `certificate` (existing certificate path): PEM `certificate` + `private_key` of a client certificate the controller already accepts (e.g. one paired by another integration). Errors `invalid_certificate` (unparsable PEM), `certificate_not_accepted` (controller says not paired), `tls_error`, `cannot_connect`, `unknown`.
5. Entry: data `host`, `certificate`, `private_key`; options `verify_certificate`.

## Reauth
- Triggered when setup gets `NotPaired` or an invalid stored certificate (`ConfigEntryAuthFailed`), or when the update stream reports `not_paired` (once per session).
- Aborts `wrong_controller` if a different controller (MAC) answers at the stored host; then menu `reauth_confirm` (`pair` | `certificate`), same steps as above; success replaces only the certificate data and reloads (`reauth_successful`).

## Reconfigure
Host only; the controller at the new host must have the entry's MAC (else `wrong_controller`); updates the host and reloads (`reconfigure_successful`).

## Options
`verify_certificate` only (`OptionsFlowWithReload`). Off only for a controller whose certificate expired (skill `bshb-client`).

## Repairs
One issue `controller_offline_<entry id>` (translation key `controller_offline`, severity error, not fixable): raised after the controller has been unreachable for 30 min (also when setup keeps failing that long), deleted on recovery, setup, unload and entry removal.

Controller messages: one issue per `hub.repair_issues()` entry (prefix per entry, severity from the library, translations from bshb-ha `issues`), synced on every update. Fixable: `MessageRepairFlow` confirms, then `fix_issue` deletes the message on the controller and the issue goes with it.

## Setup / unload
`async_setup` registers the climate entity service `set_temporary_temperature` (`duration` or `until`).
Setup connects (`ConfigEntryNotReady` while unreachable), registers controller + devices (removing devices no longer in the snapshot), starts the update task, forwards the 12 platforms; HA stop closes the hub. The controller device cannot be removed by the user.

## Diagnostics
Redacts `host`, `certificate`, `private_key`, `unique_id` (host also replaced inside `last_error`). Contains entry data/options, `online`, `last_error` and `Hub.diagnostics()` (device ids → `device_<n>`, controller id → `controller`; per entity platform/service/role/value; service states). Not loaded → entry only.
