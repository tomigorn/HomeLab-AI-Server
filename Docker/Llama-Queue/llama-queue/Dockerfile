# Static musl binary on scratch. The unit tests (stage test) gate every build.
FROM rust:1.100-alpine@sha256:2f8c15e04967a212aa08ed42123f793030e0db65b3d5da840b54cc48ef4bd51b AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY tests tests
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target,id=llama-queue-target \
    CARGO_BUILD_JOBS=2 cargo build --release --locked && cp target/release/llama-queue /llama-queue

# The private image-block rules and cases come in as build secrets (never in a layer); without them the build fails unless --build-arg IMAGEBLOCK_REQUIRE_PRIVATE=0.
FROM build AS test
COPY imageblock.example.toml ./
ARG IMAGEBLOCK_REQUIRE_PRIVATE=1
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target,id=llama-queue-target \
    --mount=type=secret,id=imageblock_rules --mount=type=secret,id=imageblock_cases \
    IMAGEBLOCK_RULES=/run/secrets/imageblock_rules IMAGEBLOCK_CASES=/run/secrets/imageblock_cases IMAGEBLOCK_REQUIRE_PRIVATE=$IMAGEBLOCK_REQUIRE_PRIVATE \
    CARGO_BUILD_JOBS=2 cargo test --release --locked

FROM scratch
COPY --from=test /llama-queue /llama-queue
# uid of the owner of Docker/Llama-Cpp/secrets/api-keys (mode 600); it also reads models.ini
USER 1000:1000
ENTRYPOINT ["/llama-queue"]
