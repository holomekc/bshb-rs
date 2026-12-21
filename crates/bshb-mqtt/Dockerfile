# Runtime image only: the static binaries are built in CI (see .github/workflows/release.yml)
# and copied in per platform, so no emulation is needed. They are named after the Docker
# platform: dist/bshb-mqtt-linux-amd64 and -arm64. CI artifacts lose the executable bit,
# hence --chmod. Local build from the repository root:
#   cargo build --release --locked -p bshb-mqtt --target x86_64-unknown-linux-musl
#   install -D target/x86_64-unknown-linux-musl/release/bshb-mqtt dist/bshb-mqtt-linux-amd64
#   docker build -f crates/bshb-mqtt/Dockerfile -t bshb-mqtt .

# The writable data directory (scratch has no mkdir); runs on the build platform.
FROM --platform=$BUILDPLATFORM alpine:3 AS data
RUN mkdir -p /out/data

# Static binary only; the Bosch root CA and the public CA roots for MQTT over TLS are built in.
FROM scratch
ARG TARGETARCH
COPY --chmod=0755 dist/bshb-mqtt-linux-${TARGETARCH} /bshb-mqtt
COPY --from=data --chown=65534:65534 /out/data /data
USER 65534:65534
WORKDIR /data
VOLUME /data
ENTRYPOINT ["/bshb-mqtt"]
CMD ["run"]
