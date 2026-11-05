FROM rust:slim-bookworm AS builder

WORKDIR /app
COPY . .

RUN cargo build --release --bin elevator-orchestrator

FROM debian:bookworm-slim

LABEL name="elevator-orchestrator"
LABEL org.opencontainers.image.title="elevator-orchestrator"
LABEL org.opencontainers.image.description="Elevator orchestrator for the automatic FAT"

WORKDIR /app

COPY --from=builder /app/target/release/elevator-orchestrator /usr/local/bin/elevator-orchestrator

CMD ["elevator-orchestrator"]
