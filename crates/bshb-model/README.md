# bshb-model

Typed models of the Bosch Smart Home Controller API: devices, services and their states,
rooms, scenarios, messages and events. Generated from the schema and tolerant when reading:
unknown enum values, fields, services and `@type`s never fail decoding.

Used with the client [`bosch-smart-home-bridge`](https://crates.io/crates/bosch-smart-home-bridge):

```sh
cargo add bosch-smart-home-bridge bshb-model
```

Project: [github.com/holomekc/bshb-rs](https://github.com/holomekc/bshb-rs). Not affiliated with
Bosch. MIT licensed.
