"""Generates docs/API.md: every endpoint with its request fields and a REAL request/response
captured from a running API (so the examples never drift from the code).

Prerequisites
  * API running against a seeded database (`cargo run -p seeder`), with the food scan pointed at
    the mock detector this script starts:   DETECTOR=http DETECTOR_URL=http://127.0.0.1:9100
    (set LLM_* too if you want the AI examples to come from a real model)
  * docs/openapi.json up to date (`cargo run -p api --bin export_openapi > docs/openapi.json`)
  * pip install pillow

    API_BASE=http://localhost:8091/api/v1 python docs/gen_api_md.py
"""
import io
import json
import os
import re
import sys
import threading
import urllib.error
import urllib.parse
import urllib.request
import uuid
from http.server import BaseHTTPRequestHandler, HTTPServer

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = os.environ.get("API_BASE", "http://localhost:8091/api/v1").rstrip("/")
ROOT = BASE.rsplit("/api/v1", 1)[0]
OPENAPI = json.load(open(os.path.join(HERE, "openapi.json"), encoding="utf-8"))
OUT = os.path.join(HERE, "API.md")
LAT, LNG = -6.9825, 110.4093

# ---- mock detector (stands in for the YOLO sidecar so the scan response comes from the real pipeline)
DETECTIONS = [
    {"label": "plate", "confidence": 0.97, "bbox": [0, 0, 640, 480]},
    {"label": "nasi_putih", "confidence": 0.93, "bbox": [40, 60, 340, 330]},
    {"label": "telur_ceplok", "confidence": 0.88, "bbox": [360, 80, 500, 200]},
    {"label": "ayam_goreng", "confidence": 0.81, "bbox": [360, 230, 560, 420]},
]


class Detector(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"status":"ok"}')

    def do_POST(self):
        n = int(self.headers.get("content-length", 0))
        self.rfile.read(n)
        body = json.dumps(DETECTIONS).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.end_headers()
        self.wfile.write(body)


def start_detector():
    srv = HTTPServer(("127.0.0.1", 9100), Detector)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


# ---- http helpers -------------------------------------------------------------------------
def http(method, url, token=None, body=None, raw=None, content_type=None, timeout=90):
    data, headers = None, {}
    if body is not None:
        data = json.dumps(body).encode()
        headers["content-type"] = "application/json"
    if raw is not None:
        data, headers["content-type"] = raw, content_type
    if token:
        headers["authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            status, text = r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        status, text = e.code, e.read().decode()
    try:
        return status, (json.loads(text) if text else None)
    except json.JSONDecodeError:
        return status, text


def redact(v):
    if isinstance(v, dict):
        return {k: redact(x) for k, x in v.items()}
    if isinstance(v, list):
        return [redact(x) for x in v]
    if isinstance(v, str):
        if v.startswith("eyJ") and v.count(".") == 2:
            return "eyJ…(JWT access token)"
        if v.startswith("rt_"):
            return "rt_…(refresh token)"
    return v


def trunc(v, keep=2):
    """Cut long lists of objects to `keep` items; lists of plain values (bbox, tags) stay whole."""
    if isinstance(v, dict):
        return {k: trunc(x, keep) for k, x in v.items()}
    if isinstance(v, list):
        if len(v) > keep and all(isinstance(x, (dict, list)) for x in v):
            return [trunc(x, keep) for x in v[:keep]] + [f"… (+{len(v) - keep} item lainnya)"]
        return [trunc(x, keep) for x in v]
    return v


_SCALAR = r'(?:"(?:[^"\\]|\\.)*"|-?\d[\d.eE+-]*|true|false|null)'
_SCALAR_ARRAY = re.compile(r"\[\n\s+(" + _SCALAR + r"(?:,\n\s+" + _SCALAR + r")*)\n\s*\]")


def pretty(v):
    text = json.dumps(redact(trunc(v)), indent=2, ensure_ascii=False)
    # short arrays of plain values (tags, rule keys, bbox) on one line
    text = _SCALAR_ARRAY.sub(lambda m: "[" + ", ".join(re.split(r",\n\s+", m.group(1))) + "]" if len(m.group(0)) < 200 else m.group(0), text)
    return text


# ---- schema → field tables ----------------------------------------------------------------
SCHEMAS = OPENAPI.get("components", {}).get("schemas", {})


def resolve(s):
    while isinstance(s, dict) and "$ref" in s:
        s = SCHEMAS[s["$ref"].rsplit("/", 1)[1]]
    return s


def type_of(s):
    if "$ref" in s:
        r = resolve(s)
        if "enum" in r:
            return "enum: " + " | ".join(map(str, r["enum"]))
        return s["$ref"].rsplit("/", 1)[1]
    for k in ("oneOf", "anyOf"):
        if k in s:
            parts = [type_of(x) for x in s[k] if x.get("type") != "null"]
            return " | ".join(parts) or "null"
    if "enum" in s:
        return "enum: " + " | ".join(map(str, s["enum"]))
    t = s.get("type", "object")
    if isinstance(t, list):
        t = " | ".join(x for x in t if x != "null")
    if t == "array":
        return f"array<{type_of(s.get('items', {}))}>"
    if s.get("format"):
        return f"{t} ({s['format']})"
    return t


def nullable(s):
    if "$ref" in s:
        return False
    t = s.get("type")
    if isinstance(t, list) and "null" in t:
        return True
    return any(x.get("type") == "null" for k in ("oneOf", "anyOf") for x in s.get(k, []))


def body_fields(op):
    rb = op.get("requestBody")
    if not rb:
        return None, []
    content = rb["content"]
    ctype = next(iter(content))
    schema = resolve(content[ctype]["schema"])
    req = set(schema.get("required", []))
    rows = []
    for name, prop in schema.get("properties", {}).items():
        r = resolve(prop) if "$ref" in prop else prop
        desc = (prop.get("description") or r.get("description") or "").replace("\n", " ")
        rows.append((name, type_of(prop), "ya" if name in req and not nullable(prop) else "tidak", desc))
    return ctype, rows


def query_fields(op):
    rows = []
    for p in op.get("parameters", []):
        sch = p.get("schema", {})
        rows.append((p["name"], p["in"], type_of(sch), "ya" if p.get("required") else "tidak", (p.get("description") or "").replace("\n", " ")))
    return rows


# ---- markdown builder ---------------------------------------------------------------------
md = []
toc = []


def table(headers, rows):
    md.append("| " + " | ".join(headers) + " |")
    md.append("|" + "|".join("---" for _ in headers) + "|")
    for r in rows:
        md.append("| " + " | ".join(str(c).replace("|", "\\|") or "-" for c in r) + " |")
    md.append("")


def group(title, blurb=""):
    md.append(f"## {title}\n")
    toc.append(f"- [{title}](#{title.lower().replace(' ', '-').replace('/', '').replace('·', '').replace('&', '')})")
    if blurb:
        md.append(blurb + "\n")


def case_block(label, status, req_body, resp, note=None, curl_hint=None):
    md.append(f"**{label}**\n")
    if req_body is not None:
        md.append("Request body:\n")
        md.append("```json\n" + pretty(req_body) + "\n```\n")
    md.append(f"Response `{status}`:\n")
    if resp is None or resp == "":
        md.append("_(tanpa body)_\n")
    elif isinstance(resp, str):
        md.append("```\n" + resp[:400] + "\n```\n")
    else:
        md.append("```json\n" + pretty(resp) + "\n```\n")
    if note:
        md.append(f"> {note}\n")


def endpoint(method, path, summary, auth=True, token=None, query=None, body=None, label=None, note=None, raw=None, ctype=None,
             doc_body=None, capture=True):
    """Calls the endpoint, documents it, returns (status, response)."""
    op = OPENAPI["paths"].get("/api/v1" + path, {}).get(method.lower(), {})
    md.append(f"### `{method} {path}`\n")
    md.append(f"{summary}\n")
    md.append(f"- **Auth:** {'`Authorization: Bearer <access_token>`' if auth else 'tidak perlu'}")
    md.append("")
    qrows = query_fields(op)
    if qrows:
        md.append("**Parameter**\n")
        table(["Nama", "Di", "Tipe", "Wajib", "Keterangan"], qrows)
    ctype_doc, brows = body_fields(op)
    if brows:
        md.append(f"**Request body** (`{ctype_doc}`)\n")
        table(["Field", "Tipe", "Wajib", "Keterangan"], brows)
    url = BASE + path
    if query:
        url += "?" + urllib.parse.urlencode(query)
    status, resp = http(method, url, token=token if auth else None, body=body, raw=raw, content_type=ctype)
    shown_path = path + (("?" + urllib.parse.urlencode(query)) if query else "")
    md.append("**Contoh** (diambil dari panggilan nyata)\n")
    md.append("```http\n" + f"{method} /api/v1{shown_path}" + ("\nAuthorization: Bearer <access_token>" if auth else "") + "\n```\n")
    case_block("Sukses" if status < 300 else label or f"Respons {status}", status, doc_body if doc_body is not None else body, resp, note)
    return status, resp


def extra(method, path, label, token=None, query=None, body=None, note=None, raw=None, ctype=None, auth=True, doc_body=None):
    url = BASE + path
    if query:
        url += "?" + urllib.parse.urlencode(query)
    status, resp = http(method, url, token=token if auth else None, body=body, raw=raw, content_type=ctype)
    case_block(f"{label} (`{method} {path}`)", status, doc_body if doc_body is not None else body, resp, note)
    return status, resp


def jpeg():
    img = Image.new("RGB", (640, 480), (222, 205, 170))
    out = io.BytesIO()
    img.save(out, "JPEG", quality=80)
    return out.getvalue()


def multipart(field, filename, data):
    b = "----asupinapi"
    body = (f"--{b}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\n"
            f"Content-Type: image/jpeg\r\n\r\n").encode() + data + f"\r\n--{b}--\r\n".encode()
    return body, f"multipart/form-data; boundary={b}"


def main():
    start_detector()
    email = f"budi.{uuid.uuid4().hex[:6]}@example.com"
    register = {
        "name": "Budi", "email": email, "password": "rahasia123", "birth_date": "2005-03-14",
        "height_cm": 170, "weight_kg": 65, "gender": "male", "activity_level": "light",
        "medical_conditions": ["gerd"], "allergies": ["peanut"],
        "other_conditions_note": "sering pusing kalau telat makan",
    }

    md.append("# Asupin API — request dan response\n")
    md.append("Dokumen ini dibuat otomatis oleh `docs/gen_api_md.py`. Tabel field diambil dari `docs/openapi.json`; "
              "contoh request dan response adalah **hasil panggilan nyata** ke API (data seed demo). "
              "Token dipersingkat, daftar panjang dipotong menjadi 2 item.\n")
    md.append("Base URL: `https://asupinbe.nawf.dev/api/v1` (dev). Kontrak lengkap: `docs/openapi.json`.\n")
    md.append("## Konvensi\n")
    md.append("- **Auth:** semua endpoint kecuali `/auth/*`, `/meta/*`, dan `/health` memakai header `Authorization: Bearer <access_token>` (JWT, 15 menit). Saat 401, panggil `/auth/refresh` sekali lalu ulangi.")
    md.append("- **Sukses:** `{ \"status\": \"success\", \"data\": ... }`. **Error:** `{ \"status\": \"error\", \"error\": { \"code\", \"message\", \"fields\"?, \"details\"? } }`.")
    md.append("- JSON `snake_case`; uang integer Rupiah (`*_idr`); tanggal `YYYY-MM-DD`; waktu RFC 3339; ID berupa UUID.")
    md.append("- **Kode error:** `VALIDATION_ERROR` 422, `UNAUTHORIZED` 401, `FORBIDDEN` 403, `NOT_FOUND` 404, `CONFLICT` 409, `PROFILE_REQUIRED` 409, `RATE_LIMITED` 429, `INFEASIBLE_PLAN` 422, `UNAVAILABLE` 503, `INTERNAL` 500.")
    md.append("- **Batas:** `/auth/*` 10/menit/IP · rekomendasi 30/menit/user · AI 30/jam/user · scan 20/jam/user.")
    md.append("- `medical_safe`: `true` aman · `false` melanggar aturan · `null` belum terverifikasi (jangan ditampilkan sebagai aman).\n")
    md.append("@@TOC@@")

    # ---------------- auth ----------------
    group("Auth", "Register satu langkah membuat akun, profil tubuh, dan riwayat penyakit dalam satu transaksi.")
    endpoint("POST", "/auth/register", "Daftar akun baru. Respons memuat token dan target gizi.", auth=False, body=register)
    extra("POST", "/auth/register", "Email sudah terdaftar", auth=False, body=register)
    extra("POST", "/auth/register", "Input tidak valid", auth=False, body={**register, "email": "bukan-email", "password": "pendek", "height_cm": 20, "medical_conditions": ["zzz"]},
          note="Field yang gagal ada di `error.fields`; tampilkan pesannya di bawah input.")
    _, login = endpoint("POST", "/auth/login", "Login email + password.", auth=False, body={"email": email, "password": "rahasia123"})
    extra("POST", "/auth/login", "Password salah", auth=False, body={"email": email, "password": "salah-banget"})
    token = login["data"]["access_token"]
    refresh = login["data"]["refresh_token"]
    _, rf = endpoint("POST", "/auth/refresh", "Tukar refresh token (sekali pakai) dengan pasangan token baru.", auth=False, body={"refresh_token": refresh},
                     doc_body={"refresh_token": "rt_…"})
    extra("POST", "/auth/refresh", "Refresh token yang sama dipakai lagi", auth=False, body={"refresh_token": refresh}, doc_body={"refresh_token": "rt_…"})
    token = rf["data"]["access_token"]
    endpoint("POST", "/auth/google", "Login dengan Google ID token (verifikasi JWKS). Contoh di bawah dari server tanpa `GOOGLE_CLIENT_IDS`.",
             auth=False, body={"id_token": "<google id token>"})
    endpoint("POST", "/auth/logout", "Cabut refresh token. Idempoten.", auth=False, body={"refresh_token": rf["data"]["refresh_token"]},
             doc_body={"refresh_token": "rt_…"})

    # ---------------- meta ----------------
    group("Meta", "Daftar pilihan untuk form register dan chip Medical Guard. Publik.")
    endpoint("GET", "/meta/register-options", "Pilihan jenis kelamin, kegiatan harian, riwayat penyakit, alergi.", auth=False)
    endpoint("GET", "/meta/medical-options", "Hanya chip riwayat penyakit dan alergi.", auth=False)

    # ---------------- profile ----------------
    group("Profil", "Profil tubuh, target gizi, riwayat medis, dan pengingat makan.")
    endpoint("GET", "/profile", "Profil lengkap dengan riwayat dan target gizi.", token=token)
    endpoint("PATCH", "/profile", "Ubah sebagian profil; target dihitung ulang.", token=token, body={"weight_kg": 66, "daily_budget_idr": 40000})
    endpoint("POST", "/profile/nutri-setup", "Buat atau hitung ulang profil gizi sekaligus (dipakai akun Google yang belum punya profil).", token=token,
             body={"height_cm": 170, "weight_kg": 66, "birth_date": "2005-03-14", "gender": "male", "activity_level": "light", "goal": "maintain"})
    endpoint("PUT", "/profile/medical", "Ganti daftar kondisi dan alergi.", token=token, body={"medical_conditions": ["gerd"], "allergies": ["peanut"]})
    extra("PUT", "/profile/medical", "Kode tidak dikenal", token=token, body={"medical_conditions": ["ghost"], "allergies": []})
    endpoint("PUT", "/profile/reminders", "Ganti pengingat makan (satu per slot: Pagi, Siang, Malam).", token=token,
             body={"reminders": [{"slot": "Pagi", "local_time": "07:00", "enabled": True}, {"slot": "Siang", "local_time": "12:30", "enabled": True}]})
    endpoint("GET", "/profile/reminders", "Pengingat saat ini.", token=token)

    # ---------------- dashboard ----------------
    group("Dashboard")
    endpoint("GET", "/dashboard/summary", "Konsumsi hari ini vs target, sisa budget harian dan mingguan, satu rekomendasi (jika `lat`/`lng` dikirim), satu tips.",
             token=token, query={"lat": LAT, "lng": LNG})

    # ---------------- lokamakan ----------------
    group("LokaMakan", "Warung dan menu terdekat, dengan label Medical Guard per menu.")
    _, nearby = endpoint("GET", "/lokamakan/nearby", "Warung terdekat (terdekat dulu).", token=token, query={"lat": LAT, "lng": LNG, "radius_m": 1500, "limit": 2})
    vid = nearby["data"]["items"][0]["vendor_id"]
    extra("GET", "/lokamakan/nearby", "Dengan filter (tag `high_protein`, maks harga Rp15.000, hanya yang terverifikasi aman)", token=token,
          query={"lat": LAT, "lng": LNG, "max_price": 15000, "safe_only": "true", "tags": "high_protein", "limit": 1})
    # path parameters need a concrete id: call with the real id but document the template path
    op = OPENAPI["paths"]["/api/v1/lokamakan/vendors/{id}"]["get"]
    md.append("### `GET /lokamakan/vendors/{id}`\n")
    md.append("Detail warung dan semua menu yang tersedia, lengkap dengan label Medical Guard.\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    table(["Nama", "Di", "Tipe", "Wajib", "Keterangan"], query_fields(op))
    s, vend = http("GET", f"{BASE}/lokamakan/vendors/{vid}?lat={LAT}&lng={LNG}", token=token)
    md.append("**Contoh** (diambil dari panggilan nyata)\n")
    md.append(f"```http\nGET /api/v1/lokamakan/vendors/{vid}?lat={LAT}&lng={LNG}\nAuthorization: Bearer <access_token>\n```\n")
    case_block("Sukses", s, None, vend)
    menu_id = vend["data"]["menus"][0]["menu_id"]
    md.append("### `GET /lokamakan/menus/{id}`\n")
    md.append("Detail satu menu beserta komposisi bahan.\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    s, menu = http("GET", f"{BASE}/lokamakan/menus/{menu_id}", token=token)
    md.append("**Contoh** (diambil dari panggilan nyata)\n")
    md.append(f"```http\nGET /api/v1/lokamakan/menus/{menu_id}\nAuthorization: Bearer <access_token>\n```\n")
    case_block("Sukses", s, None, menu)

    # ---------------- recommendations ----------------
    group("Rekomendasi", "Endpoint utama dashboard: budget diketik user, lokasi dari GPS.")
    _, rec = endpoint("POST", "/recommendations/search", "Rekomendasi menu dari budget yang diketik user.", token=token,
                      body={"budget_idr": 20000, "lat": LAT, "lng": LNG, "meal_slot": "Siang", "radius_m": 1500, "limit": 3})
    extra("POST", "/recommendations/search", "Budget terlalu rendah (tidak ada menu terjangkau)", token=token,
          body={"budget_idr": 3000, "lat": LAT, "lng": LNG},
          note="`fallback` bisa `radius_expanded`, `home_recipes`, atau `budget_too_low` (dengan `min_price_nearby_idr`).")
    extra("POST", "/recommendations/search", "Input tidak valid", token=token, body={"budget_idr": 100, "lat": 50, "lng": 0, "meal_slot": "Brunch"})
    endpoint("GET", "/recommendations/today", "Rekomendasi otomatis memakai sisa budget harian dari profil.", token=token, query={"lat": LAT, "lng": LNG, "limit": 2})
    first = rec["data"]["items"][0]

    # ---------------- tracker ----------------
    group("Tracker", "Catatan makan. Untuk `source=menu`, gizi dan harga default diambil server dari menu.")
    _, logm = endpoint("POST", "/tracker/log", "Catat menu dari rekomendasi (gizi dikali `portion_multiplier`).", token=token,
                       body={"source": "menu", "menu_id": first["menu_id"], "recommendation_id": rec["data"]["request_id"], "portion_multiplier": 1})
    extra("POST", "/tracker/log", "Catat manual (`nutrition` dan `title` wajib)", token=token,
          body={"source": "manual", "title": "Roti + susu", "price_idr": 9000, "nutrition": {"calories": 320, "protein_g": 9, "carbs_g": 48, "fat_g": 10}})
    endpoint("GET", "/tracker/logs", "Catatan satu hari dan totalnya (default hari ini).", token=token)
    _, logs = http("GET", f"{BASE}/tracker/logs", token=token)
    manual_id = [l for l in logs["data"]["logs"] if l["source"] == "manual"][0]["id"]
    md.append("### `PATCH /tracker/logs/{id}`\n")
    md.append("Koreksi catatan (judul, harga, gizi, waktu).\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    _, brows = body_fields(OPENAPI["paths"]["/api/v1/tracker/logs/{id}"]["patch"])
    table(["Field", "Tipe", "Wajib", "Keterangan"], brows)
    pb = {"price_idr": 8500, "title": "Roti + susu (koreksi)"}
    s, r = http("PATCH", f"{BASE}/tracker/logs/{manual_id}", token=token, body=pb)
    md.append(f"```http\nPATCH /api/v1/tracker/logs/{manual_id}\nAuthorization: Bearer <access_token>\n```\n")
    case_block("Sukses", s, pb, r)
    md.append("### `DELETE /tracker/logs/{id}`\n")
    md.append("Hapus catatan (hanya milik sendiri; milik orang lain menjawab 404).\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    s, r = http("DELETE", f"{BASE}/tracker/logs/{manual_id}", token=token)
    md.append(f"```http\nDELETE /api/v1/tracker/logs/{manual_id}\nAuthorization: Bearer <access_token>\n```\n")
    case_block("Sukses", s, None, r)

    # ---------------- planner ----------------
    group("Planner · Mode Tanggal Tua", "Rencana menu hemat beberapa hari dari warung terdekat dan resep masak kos.")
    endpoint("POST", "/planner/survival-mode", "Susun rencana 1–14 hari dengan sisa uang tertentu.", token=token,
             body={"remaining_budget_idr": 60000, "days_count": 3, "has_rice_cooker": True, "lat": LAT, "lng": LNG})
    extra("POST", "/planner/survival-mode", "Budget tidak cukup", token=token,
          body={"remaining_budget_idr": 5000, "days_count": 3, "has_rice_cooker": True, "lat": LAT, "lng": LNG},
          note="`details.min_budget_needed_idr` = perkiraan budget minimal.")
    endpoint("GET", "/planner/survival-mode/latest", "Rencana terakhir yang dibuat.", token=token)

    # ---------------- AI ----------------
    group("AI", "Butuh `LLM_ENABLED` (food-text, chat) atau detector (food-scan); jika tidak aktif menjawab 503 `UNAVAILABLE`.")
    endpoint("POST", "/ai/food-text", "Uraikan teks bebas menjadi item makanan dengan estimasi gizi. `source: database` (tabel TKPI) lebih andal dari `ai_estimate`.",
             token=token, body={"text": "1 piring nasi goreng pakai telur ceplok, sambal, dan es teh manis"})
    endpoint("POST", "/ai/chat", "Minta rekomendasi dengan bahasa natural. Menu hanya dipilih dari kandidat yang sudah lolos filter.", token=token,
             body={"message": "lagi pengen yang berkuah dan hangat, murah ya", "lat": LAT, "lng": LNG, "budget_idr": 20000})
    img, ct = multipart("image", "makan.jpg", jpeg())
    md.append("### `POST /ai/food-scan`\n")
    md.append("Upload foto (`multipart/form-data`, field `image`, JPEG/PNG/WebP, maks 5 MB). Contoh di bawah memakai detector tiruan; "
              "pemetaan porsi, gizi, dan Medical Guard dijalankan oleh pipeline asli.\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    s, scan = http("POST", f"{BASE}/ai/food-scan", token=token, raw=img, content_type=ct)
    md.append("```http\nPOST /api/v1/ai/food-scan\nAuthorization: Bearer <access_token>\nContent-Type: multipart/form-data; boundary=…\n\n(field image = file foto)\n```\n")
    case_block("Sukses" if s < 300 else f"Respons {s}", s, None, scan)
    if s < 300:
        sid = scan["data"]["scan_id"]
        items = [{"item_id": i["item_id"], "grams": i["estimated_grams"]} for i in scan["data"]["items"][:2]]
        md.append("### `POST /ai/food-scan/{scan_id}/confirm`\n")
        md.append("Konfirmasi (dan koreksi) hasil scan; membuat catatan makan. Hanya sekali per scan.\n")
        md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
        _, brows = body_fields(OPENAPI["paths"]["/api/v1/ai/food-scan/{scan_id}/confirm"]["post"])
        table(["Field", "Tipe", "Wajib", "Keterangan"], brows)
        cb = {"items": items, "price_idr": 12000}
        s2, r2 = http("POST", f"{BASE}/ai/food-scan/{sid}/confirm", token=token, body=cb)
        md.append(f"```http\nPOST /api/v1/ai/food-scan/{sid}/confirm\nAuthorization: Bearer <access_token>\n```\n")
        case_block("Sukses", s2, cb, r2)
        s3, r3 = http("POST", f"{BASE}/ai/food-scan/{sid}/confirm", token=token, body=cb)
        case_block("Dikonfirmasi dua kali", s3, cb, r3)

    # ---------------- education ----------------
    group("Edukasi", "Tips gizi yang dipersonalisasi (kondisi medis +2, tujuan +1, terbaru).")
    _, tips = endpoint("GET", "/education/tips", "Daftar tips; `next_cursor` untuk halaman berikutnya.", token=token, query={"limit": 2})
    tid = tips["data"]["items"][0]["id"]
    md.append("### `POST /education/tips/{id}/bookmark`\n")
    md.append("Simpan tips. Idempoten.\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    s, r = http("POST", f"{BASE}/education/tips/{tid}/bookmark", token=token)
    md.append(f"```http\nPOST /api/v1/education/tips/{tid}/bookmark\nAuthorization: Bearer <access_token>\n```\n")
    case_block("Sukses", s, None, r)
    endpoint("GET", "/education/bookmarks", "Tips yang disimpan.", token=token)
    md.append("### `DELETE /education/tips/{id}/bookmark`\n")
    md.append("Hapus bookmark. Idempoten.\n")
    md.append("- **Auth:** `Authorization: Bearer <access_token>`\n")
    s, r = http("DELETE", f"{BASE}/education/tips/{tid}/bookmark", token=token)
    md.append(f"```http\nDELETE /api/v1/education/tips/{tid}/bookmark\nAuthorization: Bearer <access_token>\n```\n")
    case_block("Sukses", s, None, r)

    # ---------------- reports ----------------
    group("Laporan")
    endpoint("GET", "/reports/weekly", "Rata-rata kalori dan protein vs target, belanja vs budget, skor konsistensi, saran.", token=token)

    # ---------------- infra ----------------
    group("Infrastruktur", "Di root server (bukan di bawah `/api/v1`).")
    for p, d in (("/health", "Liveness."), ("/ready", "Readiness: database dan food scan.")):
        md.append(f"### `GET {p}`\n")
        md.append(f"{d}\n")
        s, r = http("GET", ROOT + p)
        md.append(f"```http\nGET {p}\n```\n")
        case_block("Sukses" if s < 300 else f"Respons {s}", s, None, r)

    # ---------------- account ----------------
    group("Akun")
    endpoint("DELETE", "/account", "Hapus akun dan seluruh datanya (catatan, scan, token). Tidak bisa dibatalkan.", token=token)
    extra("GET", "/profile", "Token lama setelah akun dihapus", token=token)

    out = "\n".join(md).replace("@@TOC@@", "## Daftar isi\n\n" + "\n".join(toc) + "\n")
    open(OUT, "w", encoding="utf-8").write(out)
    print("wrote", OUT, len(out), "bytes")


if __name__ == "__main__":
    main()
