#!/usr/bin/env bash
# The Cantara server, on the temporary database.
exec env DATABASE_URL="postgres://cantara@localhost:5499/cantara?host=$SOCKET_DIR" CANTARA_LISTEN=0.0.0.0:80 \
    CANTARA_PUBLIC_URL=http://cantara.example.org CANTARA_WEB_DIR="$W/web" CANTARA_BLOB_DIR="$W/blobs" \
    CANTARA_SERVER_NAME="Cantara Server" CANTARA_TENANT_NAME="Grace Church" \
    CANTARA_BOOTSTRAP_ADMIN_EMAIL=media@example.org CANTARA_BOOTSTRAP_ADMIN_PASSWORD="$(cat "$W/run/demo-pass")" \
    RUST_LOG=info "$W/app/cantara-server"
