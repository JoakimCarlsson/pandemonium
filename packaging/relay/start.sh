#!/bin/sh
# Writes the relay's settings from its environment and runs it.
#
# RELAY_DOMAIN    The name phones and computers reach the relay by.
# RELAY_PASSWORD  What they must know to use it.
# RELAY_EMAIL     Where Let's Encrypt writes about the certificate. Not needed with PORT.
# PORT            Set only behind a proxy that has the certificate: the port to
#                 answer plain HTTP on. No straight connections are set up then.
#
# Exit status: that of the relay, or 1 when a variable is missing.
set -eu

: "${RELAY_DOMAIN:?set it to the name of the relay, such as relay.example.com}"
: "${RELAY_PASSWORD:?set it to a long random password}"

SETTINGS=/etc/relay.toml

if [ -n "${PORT:-}" ]; then
    cat >"$SETTINGS" <<EOF
http_bind_addr = "[::]:$PORT"
relay_urls = ["https://$RELAY_DOMAIN/"]
enable_metrics = false
access.shared_token = ["from the environment"]
EOF
else
    : "${RELAY_EMAIL:?set it to your email address}"
    cat >"$SETTINGS" <<EOF
enable_quic_addr_discovery = true
enable_metrics = false
access.shared_token = ["from the environment"]

[tls]
cert_mode = "LetsEncrypt"
hostname = "$RELAY_DOMAIN"
contact = "$RELAY_EMAIL"
cert_dir = "/certificates"
EOF
fi

export IROH_RELAY_ACCESS_TOKEN="$RELAY_PASSWORD"
export RUST_LOG="${RUST_LOG:-warn}"
exec /iroh-relay --config-path "$SETTINGS"
