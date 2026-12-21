# Codegen (`cargo xtask codegen`)

Input `schema/schema.json`: `devices` (model → expected services), `services` (id → `stateType`, `writable`, `fields`, `operations`), `types` (`@type` → `fields`), `endpoints` (`"METHOD /path"`, read by `bshb-ha` tests). A field has `type` (`string|integer|number|boolean|enum|object|array`; anything else fails codegen), `access` (`r`, `rw` or `null`) and optional `enum` values (also given for some plain strings, which then become enums).

Output `crates/bshb-model/src/generated/{mod,devices,services,types}.rs`, header `@generated … Do not edit`, formatted with the toolchain `rustfmt` (edition 2024, `RUSTFMT` env var honoured) so `cargo fmt` leaves it unchanged. CRLF is normalised when comparing; files not produced by the generator are deleted (write) or reported (check).

## Generated items
- `services`: one `<Service>State` struct per service (`SERVICE_ID`, `STATE_TYPE`, `WRITABLE`, `with_<field>` builders, `extra`), `ServiceState` enum, `service_ids::<SHOUTY>` consts, `SERVICES`, `service_meta(id)`.
- `types`: one struct per `@type` (implements `TypeModel`) and `TypedObject` (discriminated by `@type`).
- `devices`: `DeviceModel` string enum; `expected_services()` is a hint only, the real services are a device's `deviceServiceIds`.
- Field type mapping: string → `String`, integer → `i64` (read via `take_int`), number → `f64`, boolean → `bool`, enum → shared string enum, object → typed struct or `Value`, array → `Value`.

## Naming (`naming.rs`)
- Types: `UpperCamelCase` (`smoke:SystemState` → `SmokeSystemState`, `HSBColorActuator` → `HsbColorActuator`); leading digit → `T` prefix; empty → `Unnamed`.
- Variants: `UpperCamelCase` of the wire value; leading digit → `V` prefix; `Unknown`/`Self` → `UnknownValue`/`SelfValue` (the fallback variant is `Unknown(String)`); empty → `Empty`.
- Fields: `snake_case` of the trimmed wire name; keywords → `r#`; `self`/`crate`/`super`/`extra` → trailing `_`; leading digit → `f_`.
- Collisions: types/variants `<name>`, `<name>Value`, `<name>2`, …; fields `<name>_2`, …. Clean wire names claim first, so an odd duplicate like `" instantOfLastImpulse"` gets the suffix.
- Builders: `with_<field>` without `r#`.

## Enum sharing
An enum is named `<Owner><Field>` (e.g. `PowerSwitchSwitchState`). Within one module, the first field with a given value list defines the enum; every later field with the identical list gets a `pub type <Owner><Field> = <First>;` alias. Wire values differing only in case collapse to one variant.

## Typed nested objects
The schema has no explicit references. An object field is typed as the `types` entry of the same name only for compound names containing an uppercase letter (e.g. `comfortZone`); single-word names (`configuration`, `actuators`) stay `Value` because they are reused for unrelated objects. Edges that would close a reference cycle stay untyped.
