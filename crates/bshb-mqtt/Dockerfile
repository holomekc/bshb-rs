# Build from the repository root:
#   docker build -f crates/bshb-mqtt/Dockerfile -t bshb-mqtt .
# Multi-arch: docker buildx build --platform linux/amd64,linux/arm64 ...

FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p bshb-mqtt \
    && install -D target/release/bshb-mqtt /out/bshb-mqtt \
    && mkdir -p /out/data

# Static binary only; the Bosch root CA and the public CA roots for MQTT over TLS are built in.
FROM scratch
COPY --from=build /out/bshb-mqtt /bshb-mqtt
COPY --from=build --chown=65534:65534 /out/data /data
USER 65534:65534
WORKDIR /data
VOLUME /data
ENTRYPOINT ["/bshb-mqtt"]
CMD ["run"]
