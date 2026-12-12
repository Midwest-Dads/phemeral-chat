# syntax=docker/dockerfile:1
FROM --platform=linux/amd64 rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS build
WORKDIR /app
ENV CARGO_BUILD_JOBS=2
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p phemeral-relay

FROM --platform=linux/amd64 debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
ARG SOURCE_REVISION
LABEL org.opencontainers.image.source="https://github.com/Midwest-Dads/phemeral-chat" \
      org.opencontainers.image.revision="${SOURCE_REVISION}" \
      org.opencontainers.image.title="Phemeral relay (synthetic v0)"
COPY --from=build /app/target/release/phemeral-relay /usr/local/bin/phemeral-relay
USER 65532:65532
EXPOSE 8080
STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/local/bin/phemeral-relay"]
