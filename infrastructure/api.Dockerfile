# syntax=docker/dockerfile:1
FROM rust:1.99-bookworm@sha256:e6f2cff35d0f309acf8433b4f05878ed77092602c5065cc81801177da0bb3a9c AS builder
WORKDIR /workspace
COPY Cargo.toml Cargo.lock ./
COPY apps apps
COPY crates crates
COPY migrations migrations
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/workspace/target \
    cargo build --release --locked -p lumina-api --bins && cp target/release/lumina-api target/release/lumina-admit /usr/local/bin/

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
WORKDIR /app
COPY --from=builder /usr/local/bin/lumina-api /app/lumina-api
COPY --from=builder /usr/local/bin/lumina-admit /app/lumina-admit
COPY apps/api/config/production.yaml apps/api/config/staging.yaml ./config/
ENV LOCO_ENV=production
USER 65532:65532
EXPOSE 5150
ENTRYPOINT ["/app/lumina-api"]
CMD ["start","--no-banner"]
