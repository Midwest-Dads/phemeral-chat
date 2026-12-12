FROM rust:1.91.1-bookworm@sha256:c1e5f19e773b7878c3f7a805dd00a495e747acbdc76fb2337a4ebf0418896b33 AS build
WORKDIR /app
ENV CARGO_BUILD_JOBS=2
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p phemeral-relay

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
ARG SOURCE_REVISION
LABEL service="phemeral_relay"
LABEL org.opencontainers.image.source="https://github.com/Midwest-Dads/phemeral-chat" \
      org.opencontainers.image.revision="${SOURCE_REVISION}" \
      org.opencontainers.image.title="Phemeral authenticated relay (qualification candidate)"
COPY --from=build /app/target/release/phemeral-relay /usr/local/bin/phemeral-relay
USER 65532:65532
EXPOSE 8080
STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/local/bin/phemeral-relay"]
