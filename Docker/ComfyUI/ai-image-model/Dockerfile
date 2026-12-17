# Static musl binary for the host (/usr/local/bin); the unit tests gate the build. Built by ../install-cli.sh.
FROM rust:1.100-alpine@sha256:2f8c15e04967a212aa08ed42123f793030e0db65b3d5da840b54cc48ef4bd51b AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
RUN --mount=type=cache,target=/usr/local/cargo/registry cargo test --release --locked && cargo build --release --locked && cp target/release/ai-image-model /ai-image-model

FROM scratch
COPY --from=build /ai-image-model /ai-image-model
