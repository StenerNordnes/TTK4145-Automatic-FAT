FROM dlang2/dmd-ubuntu:latest AS builder

WORKDIR /app

COPY simulator.con /app/simulator.con

COPY src/ ./src/

RUN dmd -w -g src/sim_server.d src/timer_event.d -of/usr/local/bin/SimElevatorServer

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends tmux \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=builder /app/simulator.con /app/simulator.con
COPY --from=builder /usr/local/bin/SimElevatorServer /usr/local/bin/SimElevatorServer

ENTRYPOINT ["bash", "-c", "tmux new-session -d -s sim \"SimElevatorServer $*\" && exec tmux attach -t sim", "--"]
CMD ["--port", "15657", "--externalPort", "12346"]
