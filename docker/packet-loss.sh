#!/bin/sh
# Script for packet loss simulation
set -eu

# Script input
percent=$1
ip=$2
chain=FAT_PACKET_LOSS

# Interface that owns $ip
dev=$(ip -o -4 addr show to "$ip" | awk '{ print $2 }')

if [ -z "$dev" ]; then
    echo "packet-loss: no interface with address $ip" >&2
    exit 1
fi

# Create the chain once and route this interface's input through it
iptables -N "$chain" 2>/dev/null || true

if ! iptables -C INPUT -i "$dev" -j "$chain" 2>/dev/null; then
    iptables -I INPUT -i "$dev" -j "$chain"
fi

# Replace the current rate
iptables -F "$chain"

if [ "$percent" -gt 0 ]; then
    probability=$(awk -v p="$percent" 'BEGIN { printf "%.2f", p / 100 }')

    iptables -A "$chain" -m statistic --mode random --probability "$probability" -j DROP
fi
