#!/usr/bin/env python3
"""Asupin updater: runs the deploy jobs the admin panel queues.

The API (inside its container) only writes `requests/<id>` and `jobs/<id>.json` into the spool
directory. systemd (`asupin-updater.path`) starts this script as root when a request appears.
It builds the chosen branch in a throwaway container, swaps the new build in, restarts the
service, checks that it answers, and rolls back automatically when it does not.

Settings come from the environment (see `updater.env.example`); nothing secret lives here.
"""

from __future__ import annotations

import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ENV = os.environ.get
SPOOL = Path(ENV("SPOOL_DIR", "/var/lib/asupin/deploy"))
SRC = Path(ENV("SRC_DIR", "/var/lib/asupin-src"))
FE_REPO = ENV("FE_REPO", "git@github.com:Nareswara05/Asupin-NextJS.git")
FE_REPO_NAME = ENV("FE_REPO_NAME", "Nareswara05/Asupin-NextJS")
FE_KEY = ENV("FE_DEPLOY_KEY", "/etc/asupin/fe_deploy_key")
BE_REPO = ENV("BE_REPO", "https://github.com/ngnawfal/asupin-be.git")
BE_REPO_NAME = ENV("BE_REPO_NAME", "ngnawfal/asupin-be")
FE_DIR = Path(ENV("FE_DIR", "/opt/asupin/fe"))
BE_BIN = Path(ENV("BE_BIN", "/opt/asupin/bin/api"))
FE_CONTAINER = ENV("FE_CONTAINER", "mig-asupin-fe")
API_CONTAINER = ENV("API_CONTAINER", "mig-asupin-api")
FE_HEALTH = ENV("FE_HEALTH", "http://127.0.0.1:18092/login")
BE_HEALTH = ENV("BE_HEALTH", "http://127.0.0.1:18091/ready")
BACKEND_ORIGIN = ENV("BACKEND_ORIGIN", "http://127.0.0.1:18091")
NODE_IMAGE = ENV("NODE_IMAGE", "node:22-slim")
RUST_IMAGE = ENV("RUST_IMAGE", "rust:1-bookworm")
SERVICES = [s for s in ENV("WATCH_CONTAINERS", "mig-asupin-api,mig-asupin-fe,mig-asupin-postgres,mig-asupin-detector").split(",") if s]
WATCH_UNITS = [s for s in ENV("WATCH_UNITS", "cloudflared-asupin-grab").split(",") if s]

BRANCH_RE = re.compile(r"^[A-Za-z0-9._/-]{1,100}$")
JOB_RE = re.compile(r"^[A-Za-z0-9-]{1,40}$")


class StepFailed(Exception):
    pass


def now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def write_json(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False))
    os.replace(tmp, path)


def read_json(path: Path, default):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return default


class Job:
    def __init__(self, job_id: str):
        self.path = SPOOL / "jobs" / f"{job_id}.json"
        self.data = read_json(self.path, None)
        if self.data is None:
            raise StepFailed(f"job {job_id} tidak ditemukan")
        self.log_path = SPOOL / "logs" / f"{job_id}.log"
        self.log_path.parent.mkdir(parents=True, exist_ok=True)

    def save(self) -> None:
        write_json(self.path, self.data)

    def log(self, line: str) -> None:
        stamp = datetime.now().strftime("%H:%M:%S")
        with self.log_path.open("a", encoding="utf-8") as f:
            for part in line.rstrip("\n").splitlines() or [""]:
                f.write(f"[{stamp}] {part}\n")

    def step(self, name: str, state: str) -> None:
        for s in self.data["steps"]:
            if s["name"] == name:
                s["state"] = state
        self.save()

    def run(self, cmd: list[str], *, env: dict | None = None, cwd: Path | None = None) -> str:
        """Runs a command, streaming its output into the job log; raises on failure."""
        self.log("$ " + " ".join(redact(c) for c in cmd))
        proc = subprocess.Popen(
            cmd, cwd=cwd, env={**os.environ, **(env or {})},
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace",
        )
        out = []
        assert proc.stdout
        for line in proc.stdout:
            out.append(line)
            self.log(line)
        if proc.wait() != 0:
            raise StepFailed(f"perintah gagal (kode {proc.returncode}): {cmd[0]} {cmd[1] if len(cmd) > 1 else ''}")
        return "".join(out)


def redact(arg: str) -> str:
    return re.sub(r"(://[^:/@]+:)[^@]+@", r"\1***@", arg)


def git_env(fe: bool) -> dict:
    if not fe:
        return {"GIT_TERMINAL_PROMPT": "0"}
    return {
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_SSH_COMMAND": f"ssh -i {FE_KEY} -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new -o BatchMode=yes",
    }


def ls_remote(repo: str, fe: bool) -> list[dict]:
    out = subprocess.run(
        ["git", "ls-remote", "--heads", repo], env={**os.environ, **git_env(fe)},
        capture_output=True, text=True, timeout=60,
    )
    if out.returncode != 0:
        raise RuntimeError(out.stderr.strip() or "git ls-remote gagal")
    branches = []
    for line in out.stdout.splitlines():
        sha, ref = line.split("\t", 1)
        branches.append({"name": ref.removeprefix("refs/heads/"), "commit": sha})
    return sorted(branches, key=lambda b: (b["name"] != "main", b["name"]))


def refresh_branches() -> dict:
    data = {"repos": {"fe": FE_REPO_NAME, "be": BE_REPO_NAME}, "refreshed_at": now(),
            "fe": [], "be": [], "fe_error": None, "be_error": None}
    try:
        data["fe"] = ls_remote(FE_REPO, True)
    except Exception as e:  # noqa: BLE001 - shown to the admin as is
        data["fe_error"] = ("Akses ke repo FE belum diberikan (deploy key)."
                            if "Permission denied" in str(e) or "publickey" in str(e) else f"Gagal membaca repo FE: {e}")
    try:
        data["be"] = ls_remote(BE_REPO, False)
    except Exception as e:  # noqa: BLE001
        data["be_error"] = f"Gagal membaca repo BE: {e}"
    write_json(SPOOL / "state" / "branches.json", data)
    return data


def refresh_services() -> None:
    states = []
    for name in SERVICES:
        r = subprocess.run(["docker", "inspect", "-f", "{{.State.Running}}", name], capture_output=True, text=True)
        states.append({"name": name, "active": r.stdout.strip() == "true"})
    for unit in WATCH_UNITS:
        r = subprocess.run(["systemctl", "is-active", unit], capture_output=True, text=True)
        states.append({"name": unit, "active": r.stdout.strip() == "active"})
    write_json(SPOOL / "state" / "services.json", states)


def healthy(url: str, job: Job, seconds: int = 90) -> bool:
    deadline = time.time() + seconds
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(url, timeout=5) as r:
                if r.status == 200:
                    job.log(f"{url} menjawab 200")
                    return True
        except Exception:  # noqa: BLE001 - keep polling until the deadline
            pass
        time.sleep(3)
    job.log(f"{url} tidak menjawab 200 dalam {seconds} detik")
    return False


def fetch(job: Job, repo: str, mirror: Path, branch: str, fe: bool) -> str:
    if not BRANCH_RE.match(branch):
        raise StepFailed(f"nama branch tidak valid: {branch}")
    env = git_env(fe)
    if not (mirror / "HEAD").exists() and not (mirror / ".git").exists():
        mirror.parent.mkdir(parents=True, exist_ok=True)
        job.run(["git", "clone", "--no-checkout", repo, str(mirror)], env=env)
    job.run(["git", "-C", str(mirror), "fetch", "--prune", "origin", f"+refs/heads/{branch}:refs/remotes/origin/{branch}"], env=env)
    sha = job.run(["git", "-C", str(mirror), "rev-parse", f"refs/remotes/origin/{branch}"]).strip().splitlines()[-1]
    job.log(f"{branch} -> {sha}")
    return sha


def set_current(part: str, branch: str | None, commit: str | None, previous: str | None) -> None:
    path = SPOOL / "state" / "current.json"
    cur = read_json(path, {})
    cur[part] = {"branch": branch, "commit": commit, "deployed_at": now(), "previous_commit": previous}
    write_json(path, cur)


# ---- front end ---------------------------------------------------------------------------------

def deploy_fe(job: Job, branch: str) -> None:
    mirror = SRC / "fe"
    step = "Ambil kode FE"
    job.step(step, "running")
    sha = fetch(job, FE_REPO, mirror, branch, True)
    nxt = FE_DIR.with_name(FE_DIR.name + "-next")
    shutil.rmtree(nxt, ignore_errors=True)
    nxt.mkdir(parents=True)
    archive = subprocess.run(["git", "-C", str(mirror), "archive", sha], capture_output=True, check=True).stdout
    subprocess.run(["tar", "-x", "-C", str(nxt)], input=archive, check=True)
    job.step(step, "done")

    step = "Build FE"
    job.step(step, "running")
    same_lock = (FE_DIR / "package-lock.json").exists() and (nxt / "package-lock.json").read_bytes() == (FE_DIR / "package-lock.json").read_bytes()
    if same_lock and (FE_DIR / "node_modules").exists():
        job.log("package-lock.json sama: memakai ulang node_modules")
        job.run(["cp", "-a", str(FE_DIR / "node_modules"), str(nxt / "node_modules")])
        install = "true"
    else:
        install = "npm ci --no-audit --no-fund"
    job.run([
        "docker", "run", "--rm", "--memory", "3g", "--cpus", "3", "--network", "host",
        "-v", f"{nxt}:/app", "-w", "/app",
        "-e", "NODE_ENV=production", "-e", "NEXT_TELEMETRY_DISABLED=1",
        "-e", f"ASUPIN_BACKEND_ORIGIN={BACKEND_ORIGIN}", "-e", "NODE_OPTIONS=--max-old-space-size=2048",
        NODE_IMAGE, "sh", "-c", f"{install} && ./node_modules/.bin/next build",
    ])
    job.step(step, "done")

    step = "Pasang versi FE"
    job.step(step, "running")
    prev = FE_DIR.with_name(FE_DIR.name + "-prev")
    previous = read_json(SPOOL / "state" / "current.json", {}).get("fe") or {}
    job.run(["docker", "stop", FE_CONTAINER])
    shutil.rmtree(prev, ignore_errors=True)
    os.replace(FE_DIR, prev)
    os.replace(nxt, FE_DIR)
    job.run(["docker", "start", FE_CONTAINER])
    job.step(step, "done")

    step = "Cek kesehatan FE"
    job.step(step, "running")
    if not healthy(FE_HEALTH, job):
        job.log("Build baru tidak sehat: mengembalikan versi sebelumnya")
        job.run(["docker", "stop", FE_CONTAINER])
        shutil.rmtree(nxt, ignore_errors=True)
        os.replace(FE_DIR, nxt)
        os.replace(prev, FE_DIR)
        job.run(["docker", "start", FE_CONTAINER])
        raise StepFailed("FE baru tidak menjawab; versi sebelumnya dipulihkan otomatis")
    set_current("fe", branch, sha, previous.get("commit"))
    job.step(step, "done")


def rollback_fe(job: Job) -> None:
    prev = FE_DIR.with_name(FE_DIR.name + "-prev")
    tmp = FE_DIR.with_name(FE_DIR.name + "-swap")
    step = "Kembalikan build FE"
    job.step(step, "running")
    if not prev.exists():
        raise StepFailed("tidak ada build FE sebelumnya")
    job.run(["docker", "stop", FE_CONTAINER])
    shutil.rmtree(tmp, ignore_errors=True)
    os.replace(FE_DIR, tmp)
    os.replace(prev, FE_DIR)
    os.replace(tmp, prev)
    job.step(step, "done")
    job.step("Mulai ulang FE", "running")
    job.run(["docker", "start", FE_CONTAINER])
    job.step("Mulai ulang FE", "done")
    job.step("Cek kesehatan FE", "running")
    if not healthy(FE_HEALTH, job):
        raise StepFailed("FE tidak menjawab setelah dikembalikan")
    cur = read_json(SPOOL / "state" / "current.json", {}).get("fe") or {}
    set_current("fe", None, cur.get("previous_commit"), cur.get("commit"))
    job.step("Cek kesehatan FE", "done")


# ---- back end ----------------------------------------------------------------------------------

def deploy_be(job: Job, branch: str) -> None:
    work = SRC / "be"
    step = "Ambil kode BE"
    job.step(step, "running")
    if not BRANCH_RE.match(branch):
        raise StepFailed(f"nama branch tidak valid: {branch}")
    if not (work / ".git").exists():
        work.parent.mkdir(parents=True, exist_ok=True)
        job.run(["git", "clone", BE_REPO, str(work)], env=git_env(False))
    job.run(["git", "-C", str(work), "fetch", "--prune", "origin", f"+refs/heads/{branch}:refs/remotes/origin/{branch}"], env=git_env(False))
    job.run(["git", "-C", str(work), "checkout", "--force", "--detach", f"refs/remotes/origin/{branch}"])
    job.run(["git", "-C", str(work), "clean", "-fdq", "-e", "target"])
    sha = job.run(["git", "-C", str(work), "rev-parse", "HEAD"]).strip().splitlines()[-1]
    job.step(step, "done")

    step = "Build BE"
    job.step(step, "running")
    job.run([
        "docker", "run", "--rm", "--memory", "4g", "--cpus", "3",
        "-v", f"{work}:/src", "-v", "asupin-cargo-registry:/usr/local/cargo/registry", "-w", "/src",
        "-e", f"ASUPIN_GIT_SHA={sha[:7]}", "-e", "CARGO_TERM_COLOR=never", "-e", "CARGO_BUILD_JOBS=3",
        RUST_IMAGE, "cargo", "build", "--release", "--locked", "-p", "api", "--bin", "api",
    ])
    job.step(step, "done")

    step = "Pasang versi BE"
    job.step(step, "running")
    previous = read_json(SPOOL / "state" / "current.json", {}).get("be") or {}
    new_bin = BE_BIN.with_name("api.next")
    shutil.copy2(work / "target" / "release" / "api", new_bin)
    os.chmod(new_bin, 0o755)
    shutil.copy2(BE_BIN, BE_BIN.with_name("api.prev"))
    os.replace(new_bin, BE_BIN)
    job.log("Server API dimulai ulang; panel bisa terputus beberapa detik.")
    job.run(["docker", "restart", API_CONTAINER])
    job.step(step, "done")

    step = "Cek kesehatan BE"
    job.step(step, "running")
    if not healthy(BE_HEALTH, job):
        job.log("Binary baru tidak sehat: mengembalikan binary sebelumnya")
        shutil.copy2(BE_BIN.with_name("api.prev"), BE_BIN)
        job.run(["docker", "restart", API_CONTAINER])
        raise StepFailed("BE baru tidak menjawab; binary sebelumnya dipulihkan otomatis")
    set_current("be", branch, sha, previous.get("commit"))
    job.step(step, "done")


def rollback_be(job: Job) -> None:
    prev = BE_BIN.with_name("api.prev")
    step = "Kembalikan binary BE"
    job.step(step, "running")
    if not prev.exists():
        raise StepFailed("tidak ada binary BE sebelumnya")
    tmp = BE_BIN.with_name("api.swap")
    shutil.copy2(BE_BIN, tmp)
    shutil.copy2(prev, BE_BIN)
    os.replace(tmp, prev)
    job.step(step, "done")
    job.step("Mulai ulang BE", "running")
    job.run(["docker", "restart", API_CONTAINER])
    job.step("Mulai ulang BE", "done")
    job.step("Cek kesehatan BE", "running")
    if not healthy(BE_HEALTH, job):
        raise StepFailed("BE tidak menjawab setelah dikembalikan")
    cur = read_json(SPOOL / "state" / "current.json", {}).get("be") or {}
    set_current("be", None, cur.get("previous_commit"), cur.get("commit"))
    job.step("Cek kesehatan BE", "done")


# ---- job loop ----------------------------------------------------------------------------------

def process(job_id: str) -> None:
    job = Job(job_id)
    d = job.data
    d.update(state="running", started_at=now())
    job.save()
    job.log(f"Mulai {d['action']} ({d['target']}) oleh {d.get('requested_by')}")
    try:
        if d["action"] == "branches":
            job.step("Muat daftar branch", "running")
            b = refresh_branches()
            job.log(f"FE: {len(b['fe'])} branch, BE: {len(b['be'])} branch")
            for err in (b["fe_error"], b["be_error"]):
                if err:
                    job.log(err)
            job.step("Muat daftar branch", "done")
        elif d["action"] == "rollback":
            (rollback_fe if d["target"] == "fe" else rollback_be)(job)
        elif d["action"] == "deploy":
            if d["target"] in ("fe", "both"):
                deploy_fe(job, d["fe_branch"])
            if d["target"] in ("be", "both"):
                deploy_be(job, d["be_branch"])
        else:
            raise StepFailed(f"aksi tidak dikenal: {d['action']}")
        job.step("Cek layanan", "running")
        refresh_services()
        job.step("Cek layanan", "done")
        d.update(state="success", finished_at=now(), message="Selesai.")
        job.log("Selesai.")
    except Exception as e:  # noqa: BLE001 - every failure must end the job visibly
        for s in d["steps"]:
            if s["state"] == "running":
                s["state"] = "failed"
            elif s["state"] == "pending":
                s["state"] = "skipped"
        d.update(state="failed", finished_at=now(), message=str(e))
        job.log(f"GAGAL: {e}")
        refresh_services()
    job.save()


def main() -> int:
    (SPOOL / "requests").mkdir(parents=True, exist_ok=True)
    with open(SPOOL / ".lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if "--refresh" in sys.argv:
            refresh_branches()
            refresh_services()
            return 0
        while True:
            pending = sorted(p for p in (SPOOL / "requests").iterdir() if JOB_RE.match(p.name))
            stray = [p for p in (SPOOL / "requests").iterdir() if not JOB_RE.match(p.name)]
            for p in stray:
                p.unlink(missing_ok=True)
            if not pending:
                return 0
            req = pending[0]
            req.unlink(missing_ok=True)
            try:
                process(req.name)
            except StepFailed as e:
                print(f"skip {req.name}: {e}", file=sys.stderr)


if __name__ == "__main__":
    sys.exit(main())
