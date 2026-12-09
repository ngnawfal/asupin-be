#!/usr/bin/env bash
# Idempotent first-time setup on Ubuntu 24.04 (run as root: sudo bash setup-server.sh).
# Needs: postgresql-16 and postgresql-16-postgis-3 installed. Secrets are generated on the server.
#   LLM_API_KEY / LLM_BASE_URL / LLM_MODEL  optional, enable the AI assistant
#   GRAB_API_URL / GRAB_API_TOKEN            standalone grab.nawf.dev API + Bearer auth
#   APP_PORT                                 default 8091 (bound to 127.0.0.1 only)
set -euo pipefail

APP=asupin
PORT="${APP_PORT:-8091}"
ENVF=/etc/asupin/asupin.env

id "$APP" >/dev/null 2>&1 || useradd --system --home-dir /opt/asupin --shell /usr/sbin/nologin "$APP"
install -d -o "$APP" -g "$APP" /opt/asupin /opt/asupin/bin /opt/asupin/seed /var/lib/asupin /var/lib/asupin/scans
install -d -o root -g "$APP" -m 750 /etc/asupin

if [ ! -f "$ENVF" ]; then
  DBPW="$(openssl rand -hex 24)"
  JWT="$(openssl rand -hex 48)"
  sudo -u postgres psql -v ON_ERROR_STOP=1 -q <<SQL
DO \$\$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '$APP') THEN CREATE ROLE $APP LOGIN; END IF;
END \$\$;
ALTER ROLE $APP PASSWORD '$DBPW';
SQL
  sudo -u postgres psql -Atc "SELECT 1 FROM pg_database WHERE datname = '$APP'" | grep -q 1 \
    || sudo -u postgres createdb -O "$APP" "$APP"
  # extensions need superuser; the migration's CREATE EXTENSION IF NOT EXISTS is then a no-op
  sudo -u postgres psql -d "$APP" -v ON_ERROR_STOP=1 -q -c 'CREATE EXTENSION IF NOT EXISTS postgis; CREATE EXTENSION IF NOT EXISTS pg_trgm;'
  umask 077
  cat > "$ENVF" <<ENV
APP_ENV=production
APP_HOST=127.0.0.1
APP_PORT=$PORT
DATABASE_URL=postgres://$APP:$DBPW@127.0.0.1:5432/$APP
JWT_SECRET=$JWT
ENABLE_DOCS=false
TRUST_PROXY=true
RUN_MIGRATIONS=true
LOG_FORMAT=json
RUST_LOG=info
DETECTOR=none
SCAN_UPLOAD_DIR=/var/lib/asupin/scans
LLM_ENABLED=$([ -n "${LLM_API_KEY:-}" ] && echo true || echo false)
LLM_PROVIDER=openai
LLM_API_KEY=${LLM_API_KEY:-}
LLM_BASE_URL=${LLM_BASE_URL:-https://api.groq.com/openai/v1}
LLM_MODEL=${LLM_MODEL:-llama-3.3-70b-versatile}
GRAB_API_URL=${GRAB_API_URL:-https://grab.nawf.dev}
GRAB_API_TOKEN=${GRAB_API_TOKEN:-}
ENV
  chown root:"$APP" "$ENVF"
  chmod 640 "$ENVF"
fi

# Env files created before grab.nawf.dev extraction need the keys appended once.
if ! grep -q '^GRAB_API_URL=' "$ENVF"; then
  cat >> "$ENVF" <<ENV
GRAB_API_URL=${GRAB_API_URL:-https://grab.nawf.dev}
GRAB_API_TOKEN=${GRAB_API_TOKEN:-}
ENV
fi

install -m 644 "$(dirname "$0")/asupin-api.service" /etc/systemd/system/asupin-api.service
systemctl daemon-reload
systemctl enable asupin-api >/dev/null
echo "setup done; env file: $ENVF"
