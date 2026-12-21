# Changelog

## [0.2.0](https://github.com/holomekc/bshb-rs/compare/v0.1.0...v0.2.0) (2026-12-21)


### Features

* **ha:** entity and integration texts in 12 more languages ([a8102b5](https://github.com/holomekc/bshb-rs/commit/a8102b5b3e26b3011179c318ffff6cd63ffea7dc))
* **ha:** next change falls back to the next switch point of the active schedule ([d7f163a](https://github.com/holomekc/bshb-rs/commit/d7f163a9d773592c73a54e8751598b2330334c40))


### Bug Fixes

* **ha:** heat demand reads Heating/No demand instead of Hot/Normal ([3783659](https://github.com/holomekc/bshb-rs/commit/3783659346757c87f61f399448ada3879bb98cfa))
* **ha:** next setpoint shows the current setpoint when no change is planned ([5bfc9b2](https://github.com/holomekc/bshb-rs/commit/5bfc9b2a34c2e5889ac02cd36905aea9f6773890))

## 0.1.0 (2026-12-21)


### Features

* **client:** client certificate generation and PEM loading ([9f40249](https://github.com/holomekc/bshb-rs/commit/9f40249ed98fa8420392d2d91ddc3f54ffc669a0))
* **client:** long polling event stream ([10fa20c](https://github.com/holomekc/bshb-rs/commit/10fa20c3e1b17b9e8b5ccef64282c2be974f9c22))
* **client:** mTLS client, REST API and pairing ([544c479](https://github.com/holomekc/bshb-rs/commit/544c4795047e20814ad54cb1ae01726251ff81e9))
* **client:** read and pair examples, crate docs ([baa8da9](https://github.com/holomekc/bshb-rs/commit/baa8da992f6b38528b819b96d87815fb25d0b4de))
* English entity ids and device hierarchy from parentDeviceId ([c4c12da](https://github.com/holomekc/bshb-rs/commit/c4c12da52727c7281e576c80ba9e86c94fa78222))
* **ha:** add bshb-ha crate with schema access, output model and device mapping ([32f072c](https://github.com/holomekc/bshb-rs/commit/32f072c7e628612cc8affe234ee26c9f0979819a))
* **ha:** look up entity names and state labels from the translations ([f0bb9e0](https://github.com/holomekc/bshb-rs/commit/f0bb9e05ed863e60039ae764a99e6bd22f7a6600))
* **ha:** map SHC services to Home Assistant entities, values and commands ([b545b96](https://github.com/holomekc/bshb-rs/commit/b545b96de80c47eb8eb8c9b52c7aa9fa80dcf3fd))
* **ha:** motion binary sensor with hold time, smoke from the smoke detection system, presence simulation switch ([e273103](https://github.com/holomekc/bshb-rs/commit/e2731036e9509a76a82fd2247aeb06454f0060c6))
* **hass:** add the bshb Home Assistant integration ([f0be31c](https://github.com/holomekc/bshb-rs/commit/f0be31cf5543d5ac3096ed37696290173b290b8a))
* **hass:** integration icon ([7596b28](https://github.com/holomekc/bshb-rs/commit/7596b28873ddd993f85805d96bf273ccf01150a6))
* **hass:** system layer in the integration ([e75dfed](https://github.com/holomekc/bshb-rs/commit/e75dfed9749c9925926bb9d2a3996ad8aa8ef931))
* **ha:** system layer (open windows, intrusion, alarms, firmware, messages, heating extras, automations) ([8d9850d](https://github.com/holomekc/bshb-rs/commit/8d9850df52a3a052875e1cccc40559d3064223c8))
* **hub:** add bshb-hub, a live controller view for Home Assistant ([3c084f1](https://github.com/holomekc/bshb-rs/commit/3c084f11d4a8f68f86affe7b903efe1770e3b0a2))
* **hub:** expire time-dependent values on a timer; remove entities that moved platform ([ae0342b](https://github.com/holomekc/bshb-rs/commit/ae0342b69cfc7d1a9625694192908bfe1a5f035b))
* **hub:** flag updates that reload all states ([d16ba4e](https://github.com/holomekc/bshb-rs/commit/d16ba4e6a3dc1c2888b8716c397fbbdf4fa7fc6c))
* **hub:** system layer runtime (sources, events, periodic refresh, repairs, triggers) ([489c91a](https://github.com/holomekc/bshb-rs/commit/489c91a50f60646a2b6f8dff97451c0cbf2c1bb4))
* **model:** typed, tolerant models of the controller API ([81405d2](https://github.com/holomekc/bshb-rs/commit/81405d2497d3a1e993f9be3705bd1d9523073da2))
* **mqtt:** add bshb-mqtt bridge with Home Assistant discovery ([ee83180](https://github.com/holomekc/bshb-rs/commit/ee83180b199570033f91ae11dd4b80b1b8d7a80d))
* **py:** add the bshb Python package (PyO3) ([021a575](https://github.com/holomekc/bshb-rs/commit/021a575dcf8a820d75e597a0ffea38ec1e7e92f9))
* **py:** expose Update.refreshed ([9a059ac](https://github.com/holomekc/bshb-rs/commit/9a059ac38a034120ca8a6bf10041e60bbbc6c985))
* **xtask:** generate bshb-model code from the schema ([0acdab0](https://github.com/holomekc/bshb-rs/commit/0acdab0efeb5e8904660f1719769de8e42abe08b))
* **xtask:** generate the integration's translation files ([bd4289e](https://github.com/holomekc/bshb-rs/commit/bd4289ea797c436d354d17c77873b5ab7b30a995))


### Bug Fixes

* **client:** review findings ([466b3f0](https://github.com/holomekc/bshb-rs/commit/466b3f046e942aff88da98499ad89d8278686b3f))
* **ha:** address review findings ([9ef6cb1](https://github.com/holomekc/bshb-rs/commit/9ef6cb1e181994b7880839225f22b64e23672e38))
* **hass:** harden events, outages, reloads and reauthentication ([749eb97](https://github.com/holomekc/bshb-rs/commit/749eb973d86f0ec7acf765c3937f7763d08d4136))
* **hass:** stubs match the extension (stubtest clean) ([68616fb](https://github.com/holomekc/bshb-rs/commit/68616fb26c414ed1c86990ac262299d091b0121a))
* **ha:** whole-number counts, RFC 3339 timestamps in attributes; mqtt prints integral numbers without .0 ([c0ceadf](https://github.com/holomekc/bshb-rs/commit/c0ceadfe00e2a2de24e6db6f77193dbb9414283d))
* **hub:** controllers without user-defined states (404) connect ([0a7fc5e](https://github.com/holomekc/bshb-rs/commit/0a7fc5e5f85f9206aacf7b02779755af83280883))
* **hub:** forget a fixed message at once. Drop unused energy statistics helpers. ([e75dfed](https://github.com/holomekc/bshb-rs/commit/e75dfed9749c9925926bb9d2a3996ad8aa8ef931))
* **hub:** log status changes after releasing the lock ([10bca69](https://github.com/holomekc/bshb-rs/commit/10bca691fb75e4219dabe57de1d150ed773df4fd))
* **hub:** re-read non-live system sources right after a command writes them ([640f0af](https://github.com/holomekc/bshb-rs/commit/640f0af070be5478466cf43b72414d2fee522f44))
* **model:** keep misfit lists, decode list elements one by one, tag typed objects ([b4ebf18](https://github.com/holomekc/bshb-rs/commit/b4ebf1867521f9dca6ef804c9cf99c62cb91a641))
* **mqtt:** harden the engine against flaky reads, replays and collisions ([2e329e7](https://github.com/holomekc/bshb-rs/commit/2e329e7cc239948e06437a3f02ed19f4598ec533))
* **py:** release the interpreter lock while reading the hub ([a74d4ba](https://github.com/holomekc/bshb-rs/commit/a74d4ba192d2a824586107d7a1c3f88139b248f9))

## Changelog
