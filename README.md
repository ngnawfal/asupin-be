# Asupin Backend (Rust)

REST API `/api/v1` untuk aplikasi Asupin. Rencana lengkap: `plan.md` (di luar repo). Handoff frontend: `README-frontend.md`.

```bash
docker compose up -d                 # postgis:16 + minio (atau Postgres+PostGIS lokal)
cp .env.example .env                 # sesuaikan DATABASE_URL, JWT_SECRET
cargo run -p seeder                  # migrasi + data demo + akun demo
cargo run -p api                     # http://localhost:8080  (/docs bila ENABLE_DOCS=true)
cargo test --workspace               # butuh DATABASE_URL (Postgres+PostGIS, superuser) untuk tes HTTP
cargo run -p api --bin export_openapi > docs/openapi.json
```

Workspace: `crates/domain` (logika murni: gizi, Medical Guard, rekomendasi, survival ILP, laporan), `crates/db` (repository sqlx), `crates/vision` (YOLO pre/post-processing, detector), `crates/api` (Axum), `tools/seeder`.
Food scan: `DETECTOR=http` (sidecar Python, `POST /detect`) atau `DETECTOR=onnx` (`cargo run -p api --features onnx`, butuh ONNX Runtime di mesin).
