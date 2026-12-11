# Updater (admin "Update aplikasi")

The API never runs deploy commands. It writes a job into `DEPLOY_DIR` (`/var/lib/asupin/deploy`,
mounted into the API container); `asupin-updater.path` starts `asupin_updater.py` as root on the
host, which:

1. fetches the chosen branch (FE over SSH with a read-only deploy key, BE over HTTPS),
2. builds it in a throwaway container (`node:22-slim` / `rust:1-bookworm`, memory-capped),
3. swaps the build in (`fe-prev` / `api.prev` are kept), restarts the container,
4. checks `FE_HEALTH` / `BE_HEALTH` and restores the previous build automatically if it fails,
5. writes `state/current.json`, `state/branches.json`, `state/services.json` and the job log.

Install (root):

```sh
install -d /opt/asupin-updater /var/lib/asupin/deploy/{requests,jobs,logs,state}
install -m 755 asupin_updater.py /opt/asupin-updater/
install -m 600 updater.env.example /etc/asupin/updater.env    # adjust if needed
install -m 600 <private key> /etc/asupin/fe_deploy_key         # public key: GitHub → Deploy keys (read-only)
install -m 644 asupin-updater.service asupin-updater.path /etc/systemd/system/
systemctl daemon-reload && systemctl enable --now asupin-updater.path
python3 /opt/asupin-updater/asupin_updater.py --refresh        # first branch list
echo DEPLOY_DIR=/var/lib/asupin/deploy >> /etc/asupin/asupin.env  # then restart the API
```

Rollback after a schema change works because the API ignores migrations newer than itself
(`db::pool::migrate`); migrations are additive.
