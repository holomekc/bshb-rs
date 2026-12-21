# bshb (Python)

Client of the Bosch Smart Home Controller (SHC) for the native Home Assistant integration,
implemented in Rust: pairing, devices and entity descriptions, push updates and commands.

```python
import bshb

certificate = await bshb.generate_certificate()
await bshb.pair(host, certificate, system_password)  # press the button on the controller
hub = await bshb.Hub.connect(host, certificate)
snapshot = hub.snapshot()  # controller, devices, entity descriptions
async for update in hub.updates():
    for unique_id in update.changed:
        print(unique_id, hub.value(unique_id))
await hub.command(unique_id, {"command": "turn_on"})
await hub.close()
```

Store `certificate.certificate_pem` and `certificate.private_key_pem`: the controller only
accepts the certificate it was paired with (`bshb.Certificate(cert_pem, key_pem)`).

`bshb.testing.FakeController` runs the same code against an in-memory controller, for tests.
