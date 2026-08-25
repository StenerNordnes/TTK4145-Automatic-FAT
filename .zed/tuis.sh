#!/usr/bin/env bash

S=elevators
q() { echo "docker exec -it $(docker ps -q -f label=com.docker.compose.service=simulator-$1) sh -c 'tmux list-clients|cut -d: -f1|grep -vx /dev/pts/0|xargs -r -n1 tmux detach-client -t; exec tmux attach -t sim'"; }

tmux has-session -t $S 2>/dev/null || {

  tmux new-session -d -s $S -x "$(tput cols 2>/dev/null||echo 200)" \
    -y "$(tput lines 2>/dev/null||echo 50)" "$(q 1)"

  for n in 2 3;
    do tmux split-window -h -t $S "$(q $n)";
  done
  tmux select-layout -t $S even-horizontal
}
exec tmux attach -t $S
