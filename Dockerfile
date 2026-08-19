FROM rust:slim-bookworm AS builder

WORKDIR /app

RUN cargo init --bin

COPY ./Cargo.lock ./Cargo.lock
COPY ./Cargo.toml ./Cargo.toml
RUN cargo build --release
RUN rm src/*.rs target/release/deps/*

COPY ./src ./src

RUN cargo install --path . --root /out

FROM debian:bookworm-slim

LABEL name="automatic-fat-orchestrator"
LABEL org.opencontainers.image.title="automatic-fat-orchestrator"
LABEL org.opencontainers.image.description="Automatic Factory Acceptance Test (FAT) Orchestrator"

RUN groupadd -r appuser && useradd -r -g appuser appuser

WORKDIR /app

COPY --from=builder /out/bin/* /usr/local/bin/app

RUN chown appuser:appuser /usr/local/bin/app \
    && chown -R appuser:appuser /app

USER appuser

CMD ["app"]
