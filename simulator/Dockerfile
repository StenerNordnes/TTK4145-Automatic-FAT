FROM dlang2/dmd-ubuntu:latest

RUN apt-get update && apt-get install -y tmux && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY simulator.con /app/simulator.con

COPY src/ ./src/

RUN dmd -w -g src/sim_server.d src/timer_event.d -of/usr/local/bin/SimElevatorServer

ENTRYPOINT ["bash", "-c", "tmux new-session -d -s sim \"SimElevatorServer $*\" && exec tmux attach -t sim", "--"]
CMD ["--port", "15657", "--externalPort", "12346"]
