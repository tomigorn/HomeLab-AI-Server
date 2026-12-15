# Static musl binary on scratch. The unit tests (stage test) gate every build.
FROM rust:1.100-alpine@sha256:2f8c15e04967a212aa08ed42123f793030e0db65b3d5da840b54cc48ef4bd51b AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY tests tests
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target,id=ai-status-target \
    CARGO_BUILD_JOBS=2 cargo build --release --locked && cp target/release/ai-status /ai-status

FROM build AS test
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target,id=ai-status-target \
    CARGO_BUILD_JOBS=2 cargo test --release --locked

FROM scratch
COPY --from=test /ai-status /ai-status
# uid of the owner of Docker/Llama-Cpp/secrets/api-keys (mode 600), the only file it needs
USER 1000:1000
ENTRYPOINT ["/ai-status"]
