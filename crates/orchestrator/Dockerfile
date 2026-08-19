FROM rust:slim-bookworm AS builder

WORKDIR /app
COPY . .

RUN cargo build --release --bin elevator-orchestrator

FROM debian:bookworm-slim

LABEL name="elevator-orchestrator"
LABEL org.opencontainers.image.title="elevator-orchestrator"
LABEL org.opencontainers.image.description="Elevator orchestrator for the automatic FAT"

RUN groupadd -r appuser && useradd -r -g appuser appuser

WORKDIR /app

COPY --from=builder /app/target/release/elevator-orchestrator /usr/local/bin/elevator-orchestrator

RUN chown appuser:appuser /usr/local/bin/elevator-orchestrator \
    && chown -R appuser:appuser /app

USER appuser

CMD ["elevator-orchestrator"]
