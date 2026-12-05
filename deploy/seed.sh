#!/usr/bin/env bash
# Runs migrations and loads the demo data (idempotent). Run on the server as root.
set -euo pipefail
sudo -u asupin bash -c 'set -a; . /etc/asupin/asupin.env; set +a; /opt/asupin/bin/seeder --dir /opt/asupin/seed'
