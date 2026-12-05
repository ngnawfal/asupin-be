# Asupin API — request dan response

Dokumen ini dibuat otomatis oleh `docs/gen_api_md.py`. Tabel field diambil dari `docs/openapi.json`; contoh request dan response adalah **hasil panggilan nyata** ke API (data seed demo). Token dipersingkat, daftar panjang dipotong menjadi 2 item.

Base URL: `https://asupinbe.nawf.dev/api/v1` (dev). Kontrak lengkap: `docs/openapi.json`.

## Konvensi

- **Auth:** semua endpoint kecuali `/auth/*`, `/meta/*`, dan `/health` memakai header `Authorization: Bearer <access_token>` (JWT, 15 menit). Saat 401, panggil `/auth/refresh` sekali lalu ulangi.
- **Sukses:** `{ "status": "success", "data": ... }`. **Error:** `{ "status": "error", "error": { "code", "message", "fields"?, "details"? } }`.
- JSON `snake_case`; uang integer Rupiah (`*_idr`); tanggal `YYYY-MM-DD`; waktu RFC 3339; ID berupa UUID.
- **Kode error:** `VALIDATION_ERROR` 422, `UNAUTHORIZED` 401, `FORBIDDEN` 403, `NOT_FOUND` 404, `CONFLICT` 409, `PROFILE_REQUIRED` 409, `RATE_LIMITED` 429, `INFEASIBLE_PLAN` 422, `UNAVAILABLE` 503, `INTERNAL` 500.
- **Batas:** `/auth/*` 10/menit/IP · rekomendasi 30/menit/user · AI 30/jam/user · scan 20/jam/user.
- `medical_safe`: `true` aman · `false` melanggar aturan · `null` belum terverifikasi (jangan ditampilkan sebagai aman).

## Daftar isi

- [Auth](#auth)
- [Meta](#meta)
- [Profil](#profil)
- [Dashboard](#dashboard)
- [LokaMakan](#lokamakan)
- [Rekomendasi](#rekomendasi)
- [Tracker](#tracker)
- [Planner · Mode Tanggal Tua](#planner--mode-tanggal-tua)
- [AI](#ai)
- [Edukasi](#edukasi)
- [Laporan](#laporan)
- [Infrastruktur](#infrastruktur)
- [Akun](#akun)

## Auth

Register satu langkah membuat akun, profil tubuh, dan riwayat penyakit dalam satu transaksi.

### `POST /auth/register`

Daftar akun baru. Respons memuat token dan target gizi.

- **Auth:** tidak perlu

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| activity_level | enum: sedentary \| light \| moderate \| active \| very_active | ya | Code from `/meta/register-options`. |
| allergies | array<string> | tidak | - |
| birth_date | string (date) | ya | `YYYY-MM-DD` |
| email | string | ya | - |
| gender | enum: male \| female | ya | - |
| height_cm | number (double) | ya | - |
| medical_conditions | array<string> | tidak | - |
| name | string | ya | - |
| other_conditions_note | string | tidak | Free text; stored only, never processed. |
| password | string | ya | - |
| weight_kg | number (double) | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/auth/register
```

**Sukses**

Request body:

```json
{
  "name": "Budi",
  "email": "budi.7a6519@example.com",
  "password": "rahasia123",
  "birth_date": "2005-03-14",
  "height_cm": 170,
  "weight_kg": 65,
  "gender": "male",
  "activity_level": "light",
  "medical_conditions": [
    "gerd"
  ],
  "allergies": [
    "peanut"
  ],
  "other_conditions_note": "sering pusing kalau telat makan"
}
```

Response `201`:

```json
{
  "status": "success",
  "data": {
    "access_token": "eyJ…(JWT access token)",
    "refresh_token": "rt_…(refresh token)",
    "expires_in": 900,
    "user": {
      "id": "01a2453d-ae28-75da-ac9b-2e94185bb7b7",
      "name": "Budi",
      "email": "budi.7a6519@example.com"
    },
    "nutrition_targets": {
      "bmr_kcal": 1613,
      "tdee_kcal": 2217,
      "target_kcal": 2217,
      "target_macros": {
        "carbs_g": 277,
        "protein_g": 111,
        "fat_g": 74
      }
    },
    "medical_guard_rules": [
      "avoid_spicy",
      "avoid_high_acid",
      "limit_fried",
      "exclude_peanut"
    ],
    "notice": null
  }
}
```

**Email sudah terdaftar (`POST /auth/register`)**

Request body:

```json
{
  "name": "Budi",
  "email": "budi.7a6519@example.com",
  "password": "rahasia123",
  "birth_date": "2005-03-14",
  "height_cm": 170,
  "weight_kg": 65,
  "gender": "male",
  "activity_level": "light",
  "medical_conditions": [
    "gerd"
  ],
  "allergies": [
    "peanut"
  ],
  "other_conditions_note": "sering pusing kalau telat makan"
}
```

Response `409`:

```json
{
  "error": {
    "code": "CONFLICT",
    "message": "Email sudah terdaftar"
  },
  "status": "error"
}
```

**Input tidak valid (`POST /auth/register`)**

Request body:

```json
{
  "name": "Budi",
  "email": "bukan-email",
  "password": "pendek",
  "birth_date": "2005-03-14",
  "height_cm": 20,
  "weight_kg": 65,
  "gender": "male",
  "activity_level": "light",
  "medical_conditions": [
    "zzz"
  ],
  "allergies": [
    "peanut"
  ],
  "other_conditions_note": "sering pusing kalau telat makan"
}
```

Response `422`:

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "fields": {
      "email": "format email tidak valid",
      "password": "minimal 8 karakter"
    },
    "message": "Data yang dikirim tidak valid"
  },
  "status": "error"
}
```

> Field yang gagal ada di `error.fields`; tampilkan pesannya di bawah input.

### `POST /auth/login`

Login email + password.

- **Auth:** tidak perlu

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| email | string | ya | - |
| password | string | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/auth/login
```

**Sukses**

Request body:

```json
{
  "email": "budi.7a6519@example.com",
  "password": "rahasia123"
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "access_token": "eyJ…(JWT access token)",
    "refresh_token": "rt_…(refresh token)",
    "expires_in": 900,
    "user": {
      "id": "01a2453d-ae28-75da-ac9b-2e94185bb7b7",
      "name": "Budi",
      "email": "budi.7a6519@example.com"
    },
    "nutrition_targets": {
      "bmr_kcal": 1613,
      "tdee_kcal": 2217,
      "target_kcal": 2217,
      "target_macros": {
        "carbs_g": 277,
        "protein_g": 111,
        "fat_g": 74
      }
    },
    "medical_guard_rules": [
      "avoid_spicy",
      "avoid_high_acid",
      "limit_fried",
      "exclude_peanut"
    ],
    "notice": null
  }
}
```

**Password salah (`POST /auth/login`)**

Request body:

```json
{
  "email": "budi.7a6519@example.com",
  "password": "salah-banget"
}
```

Response `401`:

```json
{
  "error": {
    "code": "UNAUTHORIZED",
    "message": "Token tidak valid atau kedaluwarsa"
  },
  "status": "error"
}
```

### `POST /auth/refresh`

Tukar refresh token (sekali pakai) dengan pasangan token baru.

- **Auth:** tidak perlu

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| refresh_token | string | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/auth/refresh
```

**Sukses**

Request body:

```json
{
  "refresh_token": "rt_…(refresh token)"
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "access_token": "eyJ…(JWT access token)",
    "refresh_token": "rt_…(refresh token)",
    "expires_in": 900
  }
}
```

**Refresh token yang sama dipakai lagi (`POST /auth/refresh`)**

Request body:

```json
{
  "refresh_token": "rt_…(refresh token)"
}
```

Response `401`:

```json
{
  "error": {
    "code": "UNAUTHORIZED",
    "message": "Token tidak valid atau kedaluwarsa"
  },
  "status": "error"
}
```

### `POST /auth/google`

Login dengan Google ID token (verifikasi JWKS). Contoh di bawah dari server tanpa `GOOGLE_CLIENT_IDS`.

- **Auth:** tidak perlu

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| id_token | string | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/auth/google
```

**Respons 503**

Request body:

```json
{
  "id_token": "<google id token>"
}
```

Response `503`:

```json
{
  "error": {
    "code": "UNAVAILABLE",
    "message": "Login Google belum dikonfigurasi"
  },
  "status": "error"
}
```

### `POST /auth/logout`

Cabut refresh token. Idempoten.

- **Auth:** tidak perlu

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| refresh_token | string | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/auth/logout
```

**Sukses**

Request body:

```json
{
  "refresh_token": "rt_…(refresh token)"
}
```

Response `204`:

_(tanpa body)_

## Meta

Daftar pilihan untuk form register dan chip Medical Guard. Publik.

### `GET /meta/register-options`

Pilihan jenis kelamin, kegiatan harian, riwayat penyakit, alergi.

- **Auth:** tidak perlu

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/meta/register-options
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "genders": [
      {
        "code": "male",
        "label": "Laki-laki"
      },
      {
        "code": "female",
        "label": "Perempuan"
      }
    ],
    "activity_levels": [
      {
        "code": "sedentary",
        "label": "Kebanyakan duduk (kuliah/kerja di depan laptop, jarang olahraga)",
        "factor": 1.2
      },
      {
        "code": "light",
        "label": "Aktivitas ringan (jalan kaki ke kampus, olahraga 1–3×/minggu)",
        "factor": 1.375
      },
      "… (+2 item lainnya)"
    ],
    "medical_conditions": [
      {
        "code": "gerd",
        "label": "Maag / GERD"
      },
      {
        "code": "diabetes",
        "label": "Diabetes"
      },
      "… (+3 item lainnya)"
    ],
    "allergies": [
      {
        "code": "peanut",
        "label": "Kacang"
      },
      {
        "code": "seafood",
        "label": "Seafood"
      },
      "… (+2 item lainnya)"
    ]
  }
}
```

### `GET /meta/medical-options`

Hanya chip riwayat penyakit dan alergi.

- **Auth:** tidak perlu

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/meta/medical-options
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "medical_conditions": [
      {
        "code": "gerd",
        "label": "Maag / GERD"
      },
      {
        "code": "diabetes",
        "label": "Diabetes"
      },
      "… (+3 item lainnya)"
    ],
    "allergies": [
      {
        "code": "peanut",
        "label": "Kacang"
      },
      {
        "code": "seafood",
        "label": "Seafood"
      },
      "… (+2 item lainnya)"
    ]
  }
}
```

## Profil

Profil tubuh, target gizi, riwayat medis, dan pengingat makan.

### `GET /profile`

Profil lengkap dengan riwayat dan target gizi.

- **Auth:** `Authorization: Bearer <access_token>`

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/profile
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "name": "Budi",
    "email": "budi.7a6519@example.com",
    "body": {
      "height_cm": 170.0,
      "weight_kg": 65.0,
      "birth_date": "2005-03-14",
      "age": 21,
      "gender": "male",
      "activity_level": "light"
    },
    "goal": "maintain",
    "daily_budget_idr": 30000,
    "other_conditions_note": "sering pusing kalau telat makan",
    "consent_training": false,
    "medical_conditions": [
      "gerd"
    ],
    "allergies": [
      "peanut"
    ],
    "nutrition_targets": {
      "bmr_kcal": 1613,
      "tdee_kcal": 2217,
      "target_kcal": 2217,
      "target_macros": {
        "carbs_g": 277,
        "protein_g": 111,
        "fat_g": 74
      }
    },
    "medical_guard_rules": [
      "avoid_spicy",
      "avoid_high_acid",
      "limit_fried",
      "exclude_peanut"
    ],
    "notice": null
  }
}
```

### `PATCH /profile`

Ubah sebagian profil; target dihitung ulang.

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| activity_level | enum: sedentary \| light \| moderate \| active \| very_active | tidak | - |
| birth_date | string (date) | tidak | - |
| consent_training | boolean | tidak | Allow food-scan photos to be used for model training. |
| daily_budget_idr | integer (int64) | tidak | - |
| goal | enum: cutting \| maintain \| bulking | tidak | - |
| height_cm | number (double) | tidak | - |
| name | string | tidak | - |
| other_conditions_note | string | tidak | - |
| weight_kg | number (double) | tidak | - |

**Contoh** (diambil dari panggilan nyata)

```http
PATCH /api/v1/profile
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "weight_kg": 66,
  "daily_budget_idr": 40000
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "name": "Budi",
    "email": "budi.7a6519@example.com",
    "body": {
      "height_cm": 170.0,
      "weight_kg": 66.0,
      "birth_date": "2005-03-14",
      "age": 21,
      "gender": "male",
      "activity_level": "light"
    },
    "goal": "maintain",
    "daily_budget_idr": 40000,
    "other_conditions_note": "sering pusing kalau telat makan",
    "consent_training": false,
    "medical_conditions": [
      "gerd"
    ],
    "allergies": [
      "peanut"
    ],
    "nutrition_targets": {
      "bmr_kcal": 1623,
      "tdee_kcal": 2231,
      "target_kcal": 2231,
      "target_macros": {
        "carbs_g": 279,
        "protein_g": 112,
        "fat_g": 74
      }
    },
    "medical_guard_rules": [
      "avoid_spicy",
      "avoid_high_acid",
      "limit_fried",
      "exclude_peanut"
    ],
    "notice": null
  }
}
```

### `POST /profile/nutri-setup`

Buat atau hitung ulang profil gizi sekaligus (dipakai akun Google yang belum punya profil).

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| activity_level | enum: sedentary \| light \| moderate \| active \| very_active | ya | - |
| allergies | array<string> | tidak | - |
| birth_date | string (date) | ya | - |
| daily_budget_idr | integer (int64) | tidak | Defaults to the current value, or Rp30.000 for new profiles. |
| gender | enum: male \| female | ya | - |
| goal | enum: cutting \| maintain \| bulking | tidak | - |
| height_cm | number (double) | ya | - |
| medical_conditions | array<string> | tidak | When given, replaces the medical history; when omitted it is left untouched. |
| other_conditions_note | string | tidak | - |
| weight_kg | number (double) | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/profile/nutri-setup
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "height_cm": 170,
  "weight_kg": 66,
  "birth_date": "2005-03-14",
  "gender": "male",
  "activity_level": "light",
  "goal": "maintain"
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "name": "Budi",
    "email": "budi.7a6519@example.com",
    "body": {
      "height_cm": 170.0,
      "weight_kg": 66.0,
      "birth_date": "2005-03-14",
      "age": 21,
      "gender": "male",
      "activity_level": "light"
    },
    "goal": "maintain",
    "daily_budget_idr": 40000,
    "other_conditions_note": "sering pusing kalau telat makan",
    "consent_training": false,
    "medical_conditions": [
      "gerd"
    ],
    "allergies": [
      "peanut"
    ],
    "nutrition_targets": {
      "bmr_kcal": 1623,
      "tdee_kcal": 2231,
      "target_kcal": 2231,
      "target_macros": {
        "carbs_g": 279,
        "protein_g": 112,
        "fat_g": 74
      }
    },
    "medical_guard_rules": [
      "avoid_spicy",
      "avoid_high_acid",
      "limit_fried",
      "exclude_peanut"
    ],
    "notice": null
  }
}
```

### `PUT /profile/medical`

Ganti daftar kondisi dan alergi.

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| allergies | array<string> | tidak | - |
| medical_conditions | array<string> | tidak | - |

**Contoh** (diambil dari panggilan nyata)

```http
PUT /api/v1/profile/medical
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "medical_conditions": [
    "gerd"
  ],
  "allergies": [
    "peanut"
  ]
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "medical_conditions": [
      "gerd"
    ],
    "allergies": [
      "peanut"
    ],
    "medical_guard_rules": [
      "avoid_spicy",
      "avoid_high_acid",
      "limit_fried",
      "exclude_peanut"
    ]
  }
}
```

**Kode tidak dikenal (`PUT /profile/medical`)**

Request body:

```json
{
  "medical_conditions": [
    "ghost"
  ],
  "allergies": []
}
```

Response `422`:

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "fields": {
      "medical_conditions": "kode tidak dikenal: ghost"
    },
    "message": "Data yang dikirim tidak valid"
  },
  "status": "error"
}
```

### `PUT /profile/reminders`

Ganti pengingat makan (satu per slot: Pagi, Siang, Malam).

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| reminders | array<ReminderDto> | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
PUT /api/v1/profile/reminders
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "reminders": [
    {
      "slot": "Pagi",
      "local_time": "07:00",
      "enabled": true
    },
    {
      "slot": "Siang",
      "local_time": "12:30",
      "enabled": true
    }
  ]
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "reminders": [
      {
        "slot": "Pagi",
        "local_time": "07:00",
        "enabled": true
      },
      {
        "slot": "Siang",
        "local_time": "12:30",
        "enabled": true
      }
    ]
  }
}
```

### `GET /profile/reminders`

Pengingat saat ini.

- **Auth:** `Authorization: Bearer <access_token>`

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/profile/reminders
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "reminders": [
      {
        "slot": "Pagi",
        "local_time": "07:00",
        "enabled": true
      },
      {
        "slot": "Siang",
        "local_time": "12:30",
        "enabled": true
      }
    ]
  }
}
```

## Dashboard

### `GET /dashboard/summary`

Konsumsi hari ini vs target, sisa budget harian dan mingguan, satu rekomendasi (jika `lat`/`lng` dikirim), satu tips.

- **Auth:** `Authorization: Bearer <access_token>`

**Parameter**

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| lat | query | number (double) | tidak | Optional location; when both are given the top recommendation is included. |
| lng | query | number (double) | tidak | - |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/dashboard/summary?lat=-6.9825&lng=110.4093
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "date": "2026-12-05",
    "name": "Budi",
    "targets": {
      "calories": 2231,
      "protein_g": 112.0,
      "carbs_g": 279.0,
      "fat_g": 74.0
    },
    "consumed": {
      "entries": 0,
      "calories": 0,
      "protein_g": 0.0,
      "carbs_g": 0.0,
      "fat_g": 0.0,
      "spent_idr": 0
    },
    "remaining": {
      "calories": 2231,
      "protein_g": 112.0,
      "carbs_g": 279.0,
      "fat_g": 74.0
    },
    "budget": {
      "daily_budget_idr": 40000,
      "spent_today_idr": 0,
      "remaining_today_idr": 40000,
      "weekly_budget_idr": 280000,
      "spent_week_idr": 0,
      "remaining_week_idr": 280000
    },
    "top_recommendation": {
      "rank": 1,
      "score": 0.41,
      "menu_id": "0098d187-04cc-5fd1-b812-9b9854d81dee",
      "menu_name": "Es Teh Manis",
      "vendor_id": "46588b2a-6994-5a2f-a89f-79809c7993b1",
      "vendor_name": "Warteg Bahari Mas",
      "vendor_type": "warteg",
      "distance_m": 90,
      "walk_minutes": 1,
      "lat": -6.981881,
      "lng": 110.409824,
      "is_open_now": true,
      "price_idr": 5000,
      "budget_left_idr": 35000,
      "nutrition": {
        "calories": 99,
        "protein_g": 0.0,
        "carbs_g": 25.5,
        "fat_g": 0.0
      },
      "medical_safe": true,
      "medical_warnings": [],
      "tags": [
        "Ramah Budget",
        "Aman Maag"
      ],
      "reason": "Hanya Rp5.000, sisa Rp35.000; aman untuk GERD."
    },
    "tip": {
      "id": "28463a57-4f01-514d-ab61-c38f956197a1",
      "category": "warteg_hacks",
      "title": "Pilih Lauk Panggang atau Rebus",
      "body_md": "Di warteg, pilih ayam bakar, telur rebus, atau tempe bacem daripada yang digoreng. Kalori dan minyaknya biasanya lebih rendah. Minta sambal dipisah supaya kamu bisa mengatur sendiri porsinya.",
      "read_seconds": 25,
      "bookmarked": false,
      "relevance": 3
    }
  }
}
```

## LokaMakan

Warung dan menu terdekat, dengan label Medical Guard per menu.

### `GET /lokamakan/nearby`

Warung terdekat (terdekat dulu).

- **Auth:** `Authorization: Bearer <access_token>`

**Parameter**

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| lat | query | number (double) | ya | - |
| lng | query | number (double) | ya | - |
| radius_m | query | integer (int32) | tidak | Search radius in metres (default from config, max 5000). |
| max_price | query | integer (int64) | tidak | Only vendors with a menu at or below this price (Rupiah). |
| safe_only | query | boolean | tidak | Only menus verified safe for the caller's medical profile. |
| tags | query | string | tidak | Comma-separated filters: `high_protein` (≥20 g), `budget` (≤ Rp15.000), or a vendor type (`warteg`, `penyetan`, `warung_makan`, `katering`, `lainnya`). |
| q | query | string | tidak | Case-insensitive search in vendor and menu names. |
| limit | query | integer | tidak | 1–50, default 20. |
| cursor | query | string | tidak | Opaque cursor from `next_cursor`. |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/lokamakan/nearby?lat=-6.9825&lng=110.4093&radius_m=1500&limit=2
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "items": [
      {
        "vendor_id": "46588b2a-6994-5a2f-a89f-79809c7993b1",
        "name": "Warteg Bahari Mas",
        "vendor_type": "warteg",
        "lat": -6.981881,
        "lng": 110.409824,
        "distance_m": 90,
        "walk_minutes": 1,
        "is_open_now": true,
        "address": "Jl. Pemuda No. 12, Semarang",
        "photo_url": null,
        "verified": true,
        "min_price_idr": 5000,
        "menu_count": 5,
        "safe_menu_count": 5,
        "tags": [
          "Tinggi Protein",
          "Ramah Budget",
          "Aman Maag"
        ]
      },
      {
        "vendor_id": "7b2af4dd-c98a-51a9-8c64-fc172c0fb2eb",
        "name": "Warung Makan Bu Siti",
        "vendor_type": "warung_makan",
        "lat": -6.983366,
        "lng": 110.41034,
        "distance_m": 150,
        "walk_minutes": 2,
        "is_open_now": true,
        "address": "Jl. Pandanaran No. 45, Semarang",
        "photo_url": null,
        "verified": true,
        "min_price_idr": 5000,
        "menu_count": 4,
        "safe_menu_count": 4,
        "tags": [
          "Tinggi Protein",
          "Ramah Budget",
          "Aman Maag"
        ]
      }
    ],
    "next_cursor": "Mg",
    "searched_radius_m": 1500,
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

**Dengan filter (tag `high_protein`, maks harga Rp15.000, hanya yang terverifikasi aman) (`GET /lokamakan/nearby`)**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "items": [
      {
        "vendor_id": "168b33dc-b5bf-5490-8d69-0589b2ee321f",
        "name": "Penyetan Cak Eko",
        "vendor_type": "penyetan",
        "lat": -6.984357,
        "lng": 110.408619,
        "distance_m": 219,
        "walk_minutes": 3,
        "is_open_now": true,
        "address": "Jl. Gajah Mada No. 8, Semarang",
        "photo_url": null,
        "verified": true,
        "min_price_idr": 12500,
        "menu_count": 1,
        "safe_menu_count": 1,
        "tags": [
          "Tinggi Protein",
          "Ramah Budget"
        ]
      }
    ],
    "next_cursor": "MQ",
    "searched_radius_m": 1500,
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

### `GET /lokamakan/vendors/{id}`

Detail warung dan semua menu yang tersedia, lengkap dengan label Medical Guard.

- **Auth:** `Authorization: Bearer <access_token>`

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| id | path | string (uuid) | ya | Vendor id |
| lat | query | number (double) | tidak | Optional: adds `distance_m` / `walk_minutes` to the response. |
| lng | query | number (double) | tidak | - |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/lokamakan/vendors/46588b2a-6994-5a2f-a89f-79809c7993b1?lat=-6.9825&lng=110.4093
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "vendor_id": "46588b2a-6994-5a2f-a89f-79809c7993b1",
    "name": "Warteg Bahari Mas",
    "vendor_type": "warteg",
    "lat": -6.981881,
    "lng": 110.409824,
    "address": "Jl. Pemuda No. 12, Semarang",
    "photo_url": null,
    "verified": true,
    "is_open_now": true,
    "open_hours": {
      "fri": [
        [
          "07:00",
          "21:00"
        ]
      ],
      "mon": [
        [
          "07:00",
          "21:00"
        ]
      ],
      "sat": [
        [
          "07:00",
          "21:00"
        ]
      ],
      "sun": [
        [
          "07:00",
          "21:00"
        ]
      ],
      "thu": [
        [
          "07:00",
          "21:00"
        ]
      ],
      "tue": [
        [
          "07:00",
          "21:00"
        ]
      ],
      "wed": [
        [
          "07:00",
          "21:00"
        ]
      ]
    },
    "distance_m": 90,
    "walk_minutes": 1,
    "menus": [
      {
        "menu_id": "0098d187-04cc-5fd1-b812-9b9854d81dee",
        "name": "Es Teh Manis",
        "price_idr": 5000,
        "nutrition": {
          "calories": 99,
          "protein_g": 0.0,
          "carbs_g": 25.5,
          "fat_g": 0.0
        },
        "photo_url": null,
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Ramah Budget",
          "Aman Maag"
        ]
      },
      {
        "menu_id": "a661fa03-3123-5a9d-8c6e-f501ad5d8bde",
        "name": "Nasi Orek Tempe + Tahu + Sayur",
        "price_idr": 8500,
        "nutrition": {
          "calories": 503,
          "protein_g": 17.1,
          "carbs_g": 77.1,
          "fat_g": 14.2
        },
        "photo_url": null,
        "medical_safe": true,
        "medical_warnings": [
          {
            "rule_key": "limit_fried",
            "condition": "gerd",
            "message": "Gorengan memperlambat pengosongan lambung; batasi porsinya.",
            "action": "penalize"
          }
        ],
        "tags": [
          "Ramah Budget"
        ]
      },
      "… (+3 item lainnya)"
    ],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

### `GET /lokamakan/menus/{id}`

Detail satu menu beserta komposisi bahan.

- **Auth:** `Authorization: Bearer <access_token>`

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/lokamakan/menus/0098d187-04cc-5fd1-b812-9b9854d81dee
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "menu_id": "0098d187-04cc-5fd1-b812-9b9854d81dee",
    "name": "Es Teh Manis",
    "price_idr": 5000,
    "nutrition": {
      "calories": 99,
      "protein_g": 0.0,
      "carbs_g": 25.5,
      "fat_g": 0.0
    },
    "photo_url": null,
    "medical_safe": true,
    "medical_warnings": [],
    "tags": [
      "Ramah Budget",
      "Aman Maag"
    ],
    "vendor_id": "46588b2a-6994-5a2f-a89f-79809c7993b1",
    "vendor_name": "Warteg Bahari Mas",
    "components": [
      {
        "name": "Es teh manis",
        "grams": 300.0
      }
    ],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

## Rekomendasi

Endpoint utama dashboard: budget diketik user, lokasi dari GPS.

### `POST /recommendations/search`

Rekomendasi menu dari budget yang diketik user.

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| budget_idr | integer (int64) | ya | Budget for this meal in Rupiah (3.000–500.000). |
| lat | number (double) | ya | - |
| limit | integer | tidak | Default 5, max 20. |
| lng | number (double) | ya | - |
| meal_slot | string | tidak | `Pagi` \| `Siang` \| `Malam`; guessed from the user's local time when omitted. |
| radius_m | integer (int32) | tidak | Default 1500, max 5000. |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/recommendations/search
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "budget_idr": 20000,
  "lat": -6.9825,
  "lng": 110.4093,
  "meal_slot": "Siang",
  "radius_m": 1500,
  "limit": 3
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "request_id": "01a2453e-8c39-71cd-82ef-c1fd90c3ba80",
    "context": {
      "budget_idr": 20000,
      "meal_slot": "Siang",
      "needs_this_meal": {
        "calories": 1116,
        "protein_g": 56
      },
      "remaining_today": {
        "calories": 2231,
        "protein_g": 112
      },
      "searched_radius_m": 1500,
      "active_guard_rules": [
        "avoid_spicy",
        "avoid_high_acid",
        "limit_fried",
        "exclude_peanut"
      ]
    },
    "items": [
      {
        "rank": 1,
        "score": 0.42,
        "menu_id": "44332c59-f55f-5f56-9aae-a02dbdc05eac",
        "menu_name": "Paket Katering Ayam Bakar",
        "vendor_id": "3232e591-1cc6-5309-b024-8c1c15882a9d",
        "vendor_name": "Katering Dapur Ibu Rini",
        "vendor_type": "katering",
        "distance_m": 320,
        "walk_minutes": 4,
        "lat": -6.982001,
        "lng": 110.412152,
        "is_open_now": true,
        "price_idr": 19000,
        "budget_left_idr": 1000,
        "nutrition": {
          "calories": 645,
          "protein_g": 31.7,
          "carbs_g": 100.1,
          "fat_g": 14.0
        },
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Tinggi Protein",
          "Aman Maag"
        ],
        "reason": "Protein 32 g, aman untuk maag, harga Rp19.000 masih sisa Rp1.000 dari budget."
      },
      {
        "rank": 2,
        "score": 0.42,
        "menu_id": "bcad20b5-c84f-5233-85cf-94708a5fd856",
        "menu_name": "Bakso Sapi Mie Kuning",
        "vendor_id": "4ee41041-6b62-542b-a42b-1c1c2678cea9",
        "vendor_name": "Soto & Bakso Pak Jono",
        "vendor_type": "lainnya",
        "distance_m": 360,
        "walk_minutes": 4,
        "lat": -6.983606,
        "lng": 110.406238,
        "is_open_now": true,
        "price_idr": 13500,
        "budget_left_idr": 6500,
        "nutrition": {
          "calories": 480,
          "protein_g": 25.0,
          "carbs_g": 48.0,
          "fat_g": 20.6
        },
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Tinggi Protein",
          "Ramah Budget",
          "Aman Maag"
        ],
        "reason": "Protein 25 g, aman untuk maag, harga Rp13.500 sisa Rp6.500."
      },
      "… (+1 item lainnya)"
    ],
    "fallback": null,
    "min_price_nearby_idr": null,
    "home_recipes": [],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

**Budget terlalu rendah (tidak ada menu terjangkau) (`POST /recommendations/search`)**

Request body:

```json
{
  "budget_idr": 3000,
  "lat": -6.9825,
  "lng": 110.4093
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "request_id": "01a2453e-947e-7647-b4f7-30f71e064166",
    "context": {
      "budget_idr": 3000,
      "meal_slot": "Malam",
      "needs_this_meal": {
        "calories": 2231,
        "protein_g": 112
      },
      "remaining_today": {
        "calories": 2231,
        "protein_g": 112
      },
      "searched_radius_m": 5000,
      "active_guard_rules": [
        "avoid_spicy",
        "avoid_high_acid",
        "limit_fried",
        "exclude_peanut"
      ]
    },
    "items": [],
    "fallback": "budget_too_low",
    "min_price_nearby_idr": 5000,
    "home_recipes": [],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

> `fallback` bisa `radius_expanded`, `home_recipes`, atau `budget_too_low` (dengan `min_price_nearby_idr`).

**Input tidak valid (`POST /recommendations/search`)**

Request body:

```json
{
  "budget_idr": 100,
  "lat": 50,
  "lng": 0,
  "meal_slot": "Brunch"
}
```

Response `422`:

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "fields": {
      "budget_idr": "harus 3000–500000",
      "lat": "harus −11 sampai 6 (wilayah Indonesia)",
      "lng": "harus 95 sampai 141 (wilayah Indonesia)",
      "meal_slot": "harus Pagi, Siang, atau Malam"
    },
    "message": "Data yang dikirim tidak valid"
  },
  "status": "error"
}
```

### `GET /recommendations/today`

Rekomendasi otomatis memakai sisa budget harian dari profil.

- **Auth:** `Authorization: Bearer <access_token>`

**Parameter**

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| lat | query | number (double) | ya | - |
| lng | query | number (double) | ya | - |
| limit | query | integer | tidak | Default 5, max 20. |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/recommendations/today?lat=-6.9825&lng=110.4093&limit=2
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "request_id": "01a2453e-ab69-719a-89aa-2b110218e1e1",
    "context": {
      "budget_idr": 40000,
      "meal_slot": "Malam",
      "needs_this_meal": {
        "calories": 2231,
        "protein_g": 112
      },
      "remaining_today": {
        "calories": 2231,
        "protein_g": 112
      },
      "searched_radius_m": 1500,
      "active_guard_rules": [
        "avoid_spicy",
        "avoid_high_acid",
        "limit_fried",
        "exclude_peanut"
      ]
    },
    "items": [
      {
        "rank": 1,
        "score": 0.4,
        "menu_id": "44332c59-f55f-5f56-9aae-a02dbdc05eac",
        "menu_name": "Paket Katering Ayam Bakar",
        "vendor_id": "3232e591-1cc6-5309-b024-8c1c15882a9d",
        "vendor_name": "Katering Dapur Ibu Rini",
        "vendor_type": "katering",
        "distance_m": 320,
        "walk_minutes": 4,
        "lat": -6.982001,
        "lng": 110.412152,
        "is_open_now": true,
        "price_idr": 19000,
        "budget_left_idr": 21000,
        "nutrition": {
          "calories": 645,
          "protein_g": 31.7,
          "carbs_g": 100.1,
          "fat_g": 14.0
        },
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Tinggi Protein",
          "Ramah Budget",
          "Aman Maag"
        ],
        "reason": "Protein 32 g, aman untuk maag, harga Rp19.000 dan sisa Rp21.000."
      },
      {
        "rank": 2,
        "score": 0.41,
        "menu_id": "0098d187-04cc-5fd1-b812-9b9854d81dee",
        "menu_name": "Es Teh Manis",
        "vendor_id": "46588b2a-6994-5a2f-a89f-79809c7993b1",
        "vendor_name": "Warteg Bahari Mas",
        "vendor_type": "warteg",
        "distance_m": 90,
        "walk_minutes": 1,
        "lat": -6.981881,
        "lng": 110.409824,
        "is_open_now": true,
        "price_idr": 5000,
        "budget_left_idr": 35000,
        "nutrition": {
          "calories": 99,
          "protein_g": 0.0,
          "carbs_g": 25.5,
          "fat_g": 0.0
        },
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Ramah Budget",
          "Aman Maag"
        ],
        "reason": "Hanya Rp5.000, aman untuk maag, dan sisa Rp35.000."
      }
    ],
    "fallback": null,
    "min_price_nearby_idr": null,
    "home_recipes": [],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

## Tracker

Catatan makan. Untuk `source=menu`, gizi dan harga default diambil server dari menu.

### `POST /tracker/log`

Catat menu dari rekomendasi (gizi dikali `portion_multiplier`).

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| eaten_at | string (date-time) | tidak | RFC 3339; defaults to now. |
| menu_id | string (uuid) | tidak | Required for `source=menu`; nutrition and default price come from the menu. |
| nutrition | NutritionInput | tidak | - |
| portion_multiplier | number (float) | tidak | Portions eaten for `source=menu` (0.25–5, default 1). |
| price_idr | integer (int64) | tidak | Price actually paid; defaults to the menu price. |
| recommendation_id | string (uuid) | tidak | `request_id` of the recommendation this came from (records the user's choice). |
| scan_id | string (uuid) | tidak | Required for `source=scan`. |
| source | enum: manual \| menu \| scan \| plan | ya | - |
| title | string | tidak | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/tracker/log
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "source": "menu",
  "menu_id": "44332c59-f55f-5f56-9aae-a02dbdc05eac",
  "recommendation_id": "01a2453e-8c39-71cd-82ef-c1fd90c3ba80",
  "portion_multiplier": 1
}
```

Response `201`:

```json
{
  "status": "success",
  "data": {
    "log": {
      "id": "01a2453e-b374-71db-8a2d-69863615449b",
      "eaten_at": "2026-12-05T08:07:46.803298Z",
      "local_date": "2026-12-05",
      "source": "menu",
      "menu_id": "44332c59-f55f-5f56-9aae-a02dbdc05eac",
      "scan_id": null,
      "title": "Paket Katering Ayam Bakar",
      "price_idr": 19000,
      "nutrition": {
        "calories": 645,
        "protein_g": 31.7,
        "carbs_g": 100.1,
        "fat_g": 14.0
      }
    },
    "day_totals": {
      "entries": 1,
      "calories": 645,
      "protein_g": 31.7,
      "carbs_g": 100.1,
      "fat_g": 14.0,
      "spent_idr": 19000
    }
  }
}
```

**Catat manual (`nutrition` dan `title` wajib) (`POST /tracker/log`)**

Request body:

```json
{
  "source": "manual",
  "title": "Roti + susu",
  "price_idr": 9000,
  "nutrition": {
    "calories": 320,
    "protein_g": 9,
    "carbs_g": 48,
    "fat_g": 10
  }
}
```

Response `201`:

```json
{
  "status": "success",
  "data": {
    "log": {
      "id": "01a2453e-bb99-7606-8e00-f994bf94ebf7",
      "eaten_at": "2026-12-05T08:07:48.889673Z",
      "local_date": "2026-12-05",
      "source": "manual",
      "menu_id": null,
      "scan_id": null,
      "title": "Roti + susu",
      "price_idr": 9000,
      "nutrition": {
        "calories": 320,
        "protein_g": 9.0,
        "carbs_g": 48.0,
        "fat_g": 10.0
      }
    },
    "day_totals": {
      "entries": 2,
      "calories": 965,
      "protein_g": 40.7,
      "carbs_g": 148.1,
      "fat_g": 24.0,
      "spent_idr": 28000
    }
  }
}
```

### `GET /tracker/logs`

Catatan satu hari dan totalnya (default hari ini).

- **Auth:** `Authorization: Bearer <access_token>`

**Parameter**

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| date | query | string (date) | tidak | `YYYY-MM-DD` in the user's timezone; defaults to today. |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/tracker/logs
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "date": "2026-12-05",
    "logs": [
      {
        "id": "01a2453e-b374-71db-8a2d-69863615449b",
        "eaten_at": "2026-12-05T08:07:46.803298Z",
        "local_date": "2026-12-05",
        "source": "menu",
        "menu_id": "44332c59-f55f-5f56-9aae-a02dbdc05eac",
        "scan_id": null,
        "title": "Paket Katering Ayam Bakar",
        "price_idr": 19000,
        "nutrition": {
          "calories": 645,
          "protein_g": 31.7,
          "carbs_g": 100.1,
          "fat_g": 14.0
        }
      },
      {
        "id": "01a2453e-bb99-7606-8e00-f994bf94ebf7",
        "eaten_at": "2026-12-05T08:07:48.889673Z",
        "local_date": "2026-12-05",
        "source": "manual",
        "menu_id": null,
        "scan_id": null,
        "title": "Roti + susu",
        "price_idr": 9000,
        "nutrition": {
          "calories": 320,
          "protein_g": 9.0,
          "carbs_g": 48.0,
          "fat_g": 10.0
        }
      }
    ],
    "totals": {
      "entries": 2,
      "calories": 965,
      "protein_g": 40.7,
      "carbs_g": 148.1,
      "fat_g": 24.0,
      "spent_idr": 28000
    }
  }
}
```

### `PATCH /tracker/logs/{id}`

Koreksi catatan (judul, harga, gizi, waktu).

- **Auth:** `Authorization: Bearer <access_token>`

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| eaten_at | string (date-time) | tidak | - |
| nutrition | NutritionInput | tidak | - |
| price_idr | integer (int64) | tidak | - |
| title | string | tidak | - |

```http
PATCH /api/v1/tracker/logs/01a2453e-bb99-7606-8e00-f994bf94ebf7
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "price_idr": 8500,
  "title": "Roti + susu (koreksi)"
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "log": {
      "id": "01a2453e-bb99-7606-8e00-f994bf94ebf7",
      "eaten_at": "2026-12-05T08:07:48.889673Z",
      "local_date": "2026-12-05",
      "source": "manual",
      "menu_id": null,
      "scan_id": null,
      "title": "Roti + susu (koreksi)",
      "price_idr": 8500,
      "nutrition": {
        "calories": 320,
        "protein_g": 9.0,
        "carbs_g": 48.0,
        "fat_g": 10.0
      }
    },
    "day_totals": {
      "entries": 2,
      "calories": 965,
      "protein_g": 40.7,
      "carbs_g": 148.1,
      "fat_g": 24.0,
      "spent_idr": 27500
    }
  }
}
```

### `DELETE /tracker/logs/{id}`

Hapus catatan (hanya milik sendiri; milik orang lain menjawab 404).

- **Auth:** `Authorization: Bearer <access_token>`

```http
DELETE /api/v1/tracker/logs/01a2453e-bb99-7606-8e00-f994bf94ebf7
Authorization: Bearer <access_token>
```

**Sukses**

Response `204`:

_(tanpa body)_

## Planner · Mode Tanggal Tua

Rencana menu hemat beberapa hari dari warung terdekat dan resep masak kos.

### `POST /planner/survival-mode`

Susun rencana 1–14 hari dengan sisa uang tertentu.

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| days_count | integer (int32) | ya | 1–14. |
| has_rice_cooker | boolean | tidak | Enables rice-cooker recipes. |
| lat | number (double) | ya | - |
| lng | number (double) | ya | - |
| radius_m | integer (int32) | tidak | Search radius for warung menus; default 2000, max 5000. |
| remaining_budget_idr | integer (int64) | ya | Money left to live on (Rupiah). |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/planner/survival-mode
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "remaining_budget_idr": 60000,
  "days_count": 3,
  "has_rice_cooker": true,
  "lat": -6.9825,
  "lng": 110.4093
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "plan_id": "01a2453e-e4c1-70a8-b97e-54bbc008d725",
    "created_at": "2026-12-05T08:07:59.425412900Z",
    "remaining_budget_idr": 60000,
    "days": [
      {
        "day": 1,
        "meals": [
          {
            "slot": "Pagi",
            "kind": "recipe",
            "id": "8633d10f-7b71-550b-b2eb-907eea059a6c",
            "title": "Nasi Orek Tempe Telur",
            "price_idr": 6000,
            "nutrition": {
              "calories": 640,
              "protein_g": 21.0,
              "carbs_g": 85.0,
              "fat_g": 20.0
            }
          },
          {
            "slot": "Siang",
            "kind": "recipe",
            "id": "c8753ece-ea07-586a-bb56-0c57c1e97d54",
            "title": "Nasi Ayam Suwir Kecap",
            "price_idr": 6500,
            "nutrition": {
              "calories": 650,
              "protein_g": 26.0,
              "carbs_g": 85.0,
              "fat_g": 20.0
            }
          },
          "… (+1 item lainnya)"
        ],
        "total_cost_idr": 18500,
        "total_calories": 1930,
        "total_protein_g": 68.0
      },
      {
        "day": 2,
        "meals": [
          {
            "slot": "Pagi",
            "kind": "recipe",
            "id": "f48335fe-3d60-5063-85b6-d8f52b93fa8c",
            "title": "Nasi Kornet Telur",
            "price_idr": 6500,
            "nutrition": {
              "calories": 660,
              "protein_g": 22.0,
              "carbs_g": 84.0,
              "fat_g": 24.0
            }
          },
          {
            "slot": "Siang",
            "kind": "recipe",
            "id": "c8753ece-ea07-586a-bb56-0c57c1e97d54",
            "title": "Nasi Ayam Suwir Kecap",
            "price_idr": 6500,
            "nutrition": {
              "calories": 650,
              "protein_g": 26.0,
              "carbs_g": 85.0,
              "fat_g": 20.0
            }
          },
          "… (+1 item lainnya)"
        ],
        "total_cost_idr": 19000,
        "total_calories": 1930,
        "total_protein_g": 68.0
      },
      "… (+1 item lainnya)"
    ],
    "total_cost_idr": 56000,
    "budget_left_idr": 4000,
    "min_nutrition_score": 93.3,
    "relaxed": false,
    "notes": [],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

**Budget tidak cukup (`POST /planner/survival-mode`)**

Request body:

```json
{
  "remaining_budget_idr": 5000,
  "days_count": 3,
  "has_rice_cooker": true,
  "lat": -6.9825,
  "lng": 110.4093
}
```

Response `422`:

```json
{
  "error": {
    "code": "INFEASIBLE_PLAN",
    "details": {
      "min_budget_needed_idr": 45000
    },
    "message": "Budget tidak cukup untuk 3 hari. Perkiraan minimal Rp45.000."
  },
  "status": "error"
}
```

> `details.min_budget_needed_idr` = perkiraan budget minimal.

### `GET /planner/survival-mode/latest`

Rencana terakhir yang dibuat.

- **Auth:** `Authorization: Bearer <access_token>`

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/planner/survival-mode/latest
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "plan_id": "01a2453e-e4c1-70a8-b97e-54bbc008d725",
    "created_at": "2026-12-05T08:07:59.425412900Z",
    "remaining_budget_idr": 60000,
    "days": [
      {
        "day": 1,
        "meals": [
          {
            "slot": "Pagi",
            "kind": "recipe",
            "id": "8633d10f-7b71-550b-b2eb-907eea059a6c",
            "title": "Nasi Orek Tempe Telur",
            "price_idr": 6000,
            "nutrition": {
              "calories": 640,
              "protein_g": 21.0,
              "carbs_g": 85.0,
              "fat_g": 20.0
            }
          },
          {
            "slot": "Siang",
            "kind": "recipe",
            "id": "c8753ece-ea07-586a-bb56-0c57c1e97d54",
            "title": "Nasi Ayam Suwir Kecap",
            "price_idr": 6500,
            "nutrition": {
              "calories": 650,
              "protein_g": 26.0,
              "carbs_g": 85.0,
              "fat_g": 20.0
            }
          },
          "… (+1 item lainnya)"
        ],
        "total_cost_idr": 18500,
        "total_calories": 1930,
        "total_protein_g": 68.0
      },
      {
        "day": 2,
        "meals": [
          {
            "slot": "Pagi",
            "kind": "recipe",
            "id": "f48335fe-3d60-5063-85b6-d8f52b93fa8c",
            "title": "Nasi Kornet Telur",
            "price_idr": 6500,
            "nutrition": {
              "calories": 660,
              "protein_g": 22.0,
              "carbs_g": 84.0,
              "fat_g": 24.0
            }
          },
          {
            "slot": "Siang",
            "kind": "recipe",
            "id": "c8753ece-ea07-586a-bb56-0c57c1e97d54",
            "title": "Nasi Ayam Suwir Kecap",
            "price_idr": 6500,
            "nutrition": {
              "calories": 650,
              "protein_g": 26.0,
              "carbs_g": 85.0,
              "fat_g": 20.0
            }
          },
          "… (+1 item lainnya)"
        ],
        "total_cost_idr": 19000,
        "total_calories": 1930,
        "total_protein_g": 68.0
      },
      "… (+1 item lainnya)"
    ],
    "total_cost_idr": 56000,
    "budget_left_idr": 4000,
    "min_nutrition_score": 93.3,
    "relaxed": false,
    "notes": [],
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

## AI

Butuh `LLM_ENABLED` (food-text, chat) atau detector (food-scan); jika tidak aktif menjawab 503 `UNAVAILABLE`.

### `POST /ai/food-text`

Uraikan teks bebas menjadi item makanan dengan estimasi gizi. `source: database` (tabel TKPI) lebih andal dari `ai_estimate`.

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| text | string | ya | What the user ate, e.g. "nasi goreng telur sama es teh manis". |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/ai/food-text
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "text": "1 piring nasi goreng pakai telur ceplok, sambal, dan es teh manis"
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "items": [
      {
        "name": "nasi goreng",
        "matched_food": null,
        "grams": 250.0,
        "nutrition": {
          "calories": 400,
          "protein_g": 8.0,
          "carbs_g": 55.0,
          "fat_g": 15.0
        },
        "source": "ai_estimate",
        "medical_safe": null,
        "medical_warnings": []
      },
      {
        "name": "telur ceplok",
        "matched_food": "Telur ceplok",
        "grams": 55.0,
        "nutrition": {
          "calories": 108,
          "protein_g": 7.2,
          "carbs_g": 0.6,
          "fat_g": 8.3
        },
        "source": "database",
        "medical_safe": true,
        "medical_warnings": [
          {
            "rule_key": "limit_fried",
            "condition": "gerd",
            "message": "Gorengan memperlambat pengosongan lambung; batasi porsinya.",
            "action": "penalize"
          }
        ]
      },
      "… (+2 item lainnya)"
    ],
    "total_nutrition": {
      "calories": 609,
      "protein_g": 15.5,
      "carbs_g": 78.1,
      "fat_g": 24.7
    },
    "needs_confirmation": true,
    "notice": "Perkiraan dari teks. Item bersumber ai_estimate kurang akurat; cek porsinya sebelum disimpan.",
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

### `POST /ai/chat`

Minta rekomendasi dengan bahasa natural. Menu hanya dipilih dari kandidat yang sudah lolos filter.

- **Auth:** `Authorization: Bearer <access_token>`

**Request body** (`application/json`)

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| budget_idr | integer (int64) | tidak | Defaults to today's remaining daily budget (min Rp3.000). |
| lat | number (double) | tidak | With `lng`: lets the assistant recommend nearby menus. |
| lng | number (double) | tidak | - |
| message | string | ya | - |

**Contoh** (diambil dari panggilan nyata)

```http
POST /api/v1/ai/chat
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "message": "lagi pengen yang berkuah dan hangat, murah ya",
  "lat": -6.9825,
  "lng": 110.4093,
  "budget_idr": 20000
}
```

Response `200`:

```json
{
  "status": "success",
  "data": {
    "reply": "Untuk yang berkuah dan hangat, Bakso Sapi Mie Kuning (Rp13.500) atau Mie Ayam Suwir (Rp12.500) bisa jadi pilihan hemat. Karena ada GERD, sebaiknya hindari porsi besar atau terlalu pedas, dan konsultasikan ke dokter/ahli gizi bila keluhan berlanjut.",
    "items": [
      {
        "rank": 1,
        "score": 0.37,
        "menu_id": "bcad20b5-c84f-5233-85cf-94708a5fd856",
        "menu_name": "Bakso Sapi Mie Kuning",
        "vendor_id": "4ee41041-6b62-542b-a42b-1c1c2678cea9",
        "vendor_name": "Soto & Bakso Pak Jono",
        "vendor_type": "lainnya",
        "distance_m": 360,
        "walk_minutes": 4,
        "lat": -6.983606,
        "lng": 110.406238,
        "is_open_now": true,
        "price_idr": 13500,
        "budget_left_idr": 6500,
        "nutrition": {
          "calories": 480,
          "protein_g": 25.0,
          "carbs_g": 48.0,
          "fat_g": 20.6
        },
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Tinggi Protein",
          "Ramah Budget",
          "Aman Maag"
        ],
        "reason": "Protein 25 g menutup 31% kebutuhan makan malammu, aman untuk maag, dan masih sisa Rp6.500."
      },
      {
        "rank": 2,
        "score": 0.36,
        "menu_id": "85dab753-fde1-5121-a8ae-8ef589dfc5bb",
        "menu_name": "Mie Ayam Suwir",
        "vendor_id": "4ee41041-6b62-542b-a42b-1c1c2678cea9",
        "vendor_name": "Soto & Bakso Pak Jono",
        "vendor_type": "lainnya",
        "distance_m": 360,
        "walk_minutes": 4,
        "lat": -6.983606,
        "lng": 110.406238,
        "is_open_now": true,
        "price_idr": 12500,
        "budget_left_idr": 7500,
        "nutrition": {
          "calories": 375,
          "protein_g": 23.3,
          "carbs_g": 48.3,
          "fat_g": 9.4
        },
        "medical_safe": true,
        "medical_warnings": [],
        "tags": [
          "Tinggi Protein",
          "Ramah Budget",
          "Aman Maag"
        ],
        "reason": "Protein 23 g menutup 29% kebutuhan makan malammu, aman untuk maag, dan masih sisa Rp7.500."
      }
    ],
    "ai_used": true,
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

### `POST /ai/food-scan`

Upload foto (`multipart/form-data`, field `image`, JPEG/PNG/WebP, maks 5 MB). Contoh di bawah memakai detector tiruan; pemetaan porsi, gizi, dan Medical Guard dijalankan oleh pipeline asli.

- **Auth:** `Authorization: Bearer <access_token>`

```http
POST /api/v1/ai/food-scan
Authorization: Bearer <access_token>
Content-Type: multipart/form-data; boundary=…

(field image = file foto)
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "scan_id": "01a2453f-2f79-720d-a1ee-8e24faa5cc74",
    "model_version": "http-sidecar",
    "plate_detected": true,
    "items": [
      {
        "item_id": "7a0ef0f0-1dd1-5b01-85f2-e5603917be53",
        "name": "Nasi putih",
        "label": "nasi_putih",
        "confidence": 0.93,
        "low_confidence": false,
        "bbox": [40.0, 60.0, 340.0, 330.0],
        "portion": "besar",
        "estimated_grams": 210.0,
        "nutrition": {
          "calories": 367,
          "protein_g": 6.3,
          "carbs_g": 83.6,
          "fat_g": 0.6
        },
        "medical_safe": true,
        "medical_warnings": []
      },
      {
        "item_id": "a820e508-61c4-5614-8b71-7ff2e1618bd8",
        "name": "Telur ceplok",
        "label": "telur_ceplok",
        "confidence": 0.88,
        "low_confidence": false,
        "bbox": [360.0, 80.0, 500.0, 200.0],
        "portion": "kecil",
        "estimated_grams": 38.5,
        "nutrition": {
          "calories": 75,
          "protein_g": 5.0,
          "carbs_g": 0.4,
          "fat_g": 5.8
        },
        "medical_safe": true,
        "medical_warnings": [
          {
            "rule_key": "limit_fried",
            "condition": "gerd",
            "message": "Gorengan memperlambat pengosongan lambung; batasi porsinya.",
            "action": "penalize"
          }
        ]
      },
      "… (+1 item lainnya)"
    ],
    "unrecognized_labels": [],
    "total_nutrition": {
      "calories": 650,
      "protein_g": 32.1,
      "carbs_g": 88.0,
      "fat_g": 18.4
    },
    "medical": {
      "safe": true,
      "warnings": [
        {
          "rule_key": "limit_fried",
          "condition": "gerd",
          "message": "Gorengan memperlambat pengosongan lambung; batasi porsinya.",
          "action": "penalize"
        }
      ]
    },
    "needs_confirmation": true,
    "limitations": "Porsi diperkirakan dari foto 2D dan bisa meleset (tinggi nasi atau kuah tidak terukur). Cek dan koreksi sebelum disimpan.",
    "disclaimer": "Informasi ini bukan pengganti saran dokter atau ahli gizi."
  }
}
```

### `POST /ai/food-scan/{scan_id}/confirm`

Konfirmasi (dan koreksi) hasil scan; membuat catatan makan. Hanya sekali per scan.

- **Auth:** `Authorization: Bearer <access_token>`

| Field | Tipe | Wajib | Keterangan |
|---|---|---|---|
| eaten_at | string (date-time) | tidak | - |
| items | array<ConfirmItem> | ya | - |
| price_idr | integer (int64) | tidak | Price paid (Rupiah); default 0. |
| title | string | tidak | - |

```http
POST /api/v1/ai/food-scan/01a2453f-2f79-720d-a1ee-8e24faa5cc74/confirm
Authorization: Bearer <access_token>
```

**Sukses**

Request body:

```json
{
  "items": [
    {
      "item_id": "7a0ef0f0-1dd1-5b01-85f2-e5603917be53",
      "grams": 210.0
    },
    {
      "item_id": "a820e508-61c4-5614-8b71-7ff2e1618bd8",
      "grams": 38.5
    }
  ],
  "price_idr": 12000
}
```

Response `201`:

```json
{
  "status": "success",
  "data": {
    "log": {
      "id": "01a2453f-37b6-75c2-a7ac-70971fc9596d",
      "eaten_at": "2026-12-05T08:08:20.648722Z",
      "local_date": "2026-12-05",
      "source": "scan",
      "menu_id": null,
      "scan_id": "01a2453f-2f79-720d-a1ee-8e24faa5cc74",
      "title": "Scan: Nasi putih, Telur ceplok",
      "price_idr": 12000,
      "nutrition": {
        "calories": 442,
        "protein_g": 11.3,
        "carbs_g": 84.0,
        "fat_g": 6.4
      }
    },
    "day_totals": {
      "entries": 2,
      "calories": 1087,
      "protein_g": 43.0,
      "carbs_g": 184.1,
      "fat_g": 20.4,
      "spent_idr": 31000
    }
  }
}
```

**Dikonfirmasi dua kali**

Request body:

```json
{
  "items": [
    {
      "item_id": "7a0ef0f0-1dd1-5b01-85f2-e5603917be53",
      "grams": 210.0
    },
    {
      "item_id": "a820e508-61c4-5614-8b71-7ff2e1618bd8",
      "grams": 38.5
    }
  ],
  "price_idr": 12000
}
```

Response `409`:

```json
{
  "error": {
    "code": "CONFLICT",
    "message": "Scan ini sudah dikonfirmasi"
  },
  "status": "error"
}
```

## Edukasi

Tips gizi yang dipersonalisasi (kondisi medis +2, tujuan +1, terbaru).

### `GET /education/tips`

Daftar tips; `next_cursor` untuk halaman berikutnya.

- **Auth:** `Authorization: Bearer <access_token>`

**Parameter**

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| category | query | string | tidak | e.g. `warteg_hacks`, `maag_gerd`, `diet_hemat`. |
| limit | query | integer (int64) | tidak | 1–50, default 10. |
| cursor | query | string | tidak | - |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/education/tips?limit=2
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "items": [
      {
        "id": "28463a57-4f01-514d-ab61-c38f956197a1",
        "category": "warteg_hacks",
        "title": "Pilih Lauk Panggang atau Rebus",
        "body_md": "Di warteg, pilih ayam bakar, telur rebus, atau tempe bacem daripada yang digoreng. Kalori dan minyaknya biasanya lebih rendah. Minta sambal dipisah supaya kamu bisa mengatur sendiri porsinya.",
        "read_seconds": 25,
        "bookmarked": false,
        "relevance": 3
      },
      {
        "id": "3e0f3c7b-2833-5e60-a512-73533f45af4b",
        "category": "maag_gerd",
        "title": "Kurangi Pedas dan Asam Saat Maag Kambuh",
        "body_md": "Sambal, sayur asem, dan minuman asam bisa memperberat gejala pada sebagian orang. Saat maag terasa, pilih makanan yang tidak pedas dan tidak terlalu asam. Setiap orang berbeda, jadi kenali pemicumu sendiri.",
        "read_seconds": 25,
        "bookmarked": false,
        "relevance": 3
      }
    ],
    "next_cursor": "Mg"
  }
}
```

### `POST /education/tips/{id}/bookmark`

Simpan tips. Idempoten.

- **Auth:** `Authorization: Bearer <access_token>`

```http
POST /api/v1/education/tips/28463a57-4f01-514d-ab61-c38f956197a1/bookmark
Authorization: Bearer <access_token>
```

**Sukses**

Response `204`:

_(tanpa body)_

### `GET /education/bookmarks`

Tips yang disimpan.

- **Auth:** `Authorization: Bearer <access_token>`

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/education/bookmarks
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "items": [
      {
        "id": "28463a57-4f01-514d-ab61-c38f956197a1",
        "category": "warteg_hacks",
        "title": "Pilih Lauk Panggang atau Rebus",
        "body_md": "Di warteg, pilih ayam bakar, telur rebus, atau tempe bacem daripada yang digoreng. Kalori dan minyaknya biasanya lebih rendah. Minta sambal dipisah supaya kamu bisa mengatur sendiri porsinya.",
        "read_seconds": 25,
        "bookmarked": true,
        "relevance": 3
      }
    ]
  }
}
```

### `DELETE /education/tips/{id}/bookmark`

Hapus bookmark. Idempoten.

- **Auth:** `Authorization: Bearer <access_token>`

```http
DELETE /api/v1/education/tips/28463a57-4f01-514d-ab61-c38f956197a1/bookmark
Authorization: Bearer <access_token>
```

**Sukses**

Response `204`:

_(tanpa body)_

## Laporan

### `GET /reports/weekly`

Rata-rata kalori dan protein vs target, belanja vs budget, skor konsistensi, saran.

- **Auth:** `Authorization: Bearer <access_token>`

**Parameter**

| Nama | Di | Tipe | Wajib | Keterangan |
|---|---|---|---|---|
| week_start | query | string (date) | tidak | First day of the 7-day window (`YYYY-MM-DD`); defaults to this week's Monday. |

**Contoh** (diambil dari panggilan nyata)

```http
GET /api/v1/reports/weekly
Authorization: Bearer <access_token>
```

**Sukses**

Response `200`:

```json
{
  "status": "success",
  "data": {
    "week_start": "2026-11-30",
    "week_end": "2026-12-06",
    "days": [
      {
        "date": "2026-12-05",
        "entries": 2,
        "calories": 1087,
        "protein_g": 43.0,
        "spent_idr": 31000
      }
    ],
    "target_kcal": 2231,
    "target_protein_g": 112,
    "avg_calories": 1087,
    "avg_protein_g": 43.0,
    "avg_calories_pct_of_target": 49,
    "total_spent_idr": 31000,
    "weekly_budget_idr": 280000,
    "consistency_score": 0,
    "logged_days": 1,
    "advice": [
      "Kalori rata-rata di bawah target. Tambah porsi nasi atau camilan sehat seperti pisang.",
      "Catat makanan lebih rutin (minimal 4 hari) supaya laporan lebih akurat."
    ]
  }
}
```

## Infrastruktur

Di root server (bukan di bawah `/api/v1`).

### `GET /health`

Liveness.

```http
GET /health
```

**Sukses**

Response `200`:

```json
{
  "data": {
    "status": "ok"
  },
  "status": "success"
}
```

### `GET /ready`

Readiness: database dan food scan.

```http
GET /ready
```

**Sukses**

Response `200`:

```json
{
  "data": {
    "database": "ok",
    "food_scan": "ok"
  },
  "status": "success"
}
```

## Akun

### `DELETE /account`

Hapus akun dan seluruh datanya (catatan, scan, token). Tidak bisa dibatalkan.

- **Auth:** `Authorization: Bearer <access_token>`

**Contoh** (diambil dari panggilan nyata)

```http
DELETE /api/v1/account
Authorization: Bearer <access_token>
```

**Sukses**

Response `204`:

_(tanpa body)_

**Token lama setelah akun dihapus (`GET /profile`)**

Response `401`:

```json
{
  "error": {
    "code": "UNAUTHORIZED",
    "message": "Token tidak valid atau kedaluwarsa"
  },
  "status": "error"
}
```
