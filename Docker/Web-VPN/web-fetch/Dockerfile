# Static musl binary on scratch. The unit tests (stage test) gate every build.
FROM rust:1.100-alpine@sha256:2f8c15e04967a212aa08ed42123f793030e0db65b3d5da840b54cc48ef4bd51b AS build
RUN apk add --no-cache musl-dev ca-certificates
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target,id=web-fetch-target \
    CARGO_BUILD_JOBS=2 cargo build --release --locked && cp target/release/web-fetch /web-fetch

FROM build AS test
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target,id=web-fetch-target \
    CARGO_BUILD_JOBS=2 cargo test --release --locked

FROM scratch
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=test /web-fetch /web-fetch
USER 65060:65060
ENTRYPOINT ["/web-fetch"]
