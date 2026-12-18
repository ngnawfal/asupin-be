//! End-to-end HTTP tests against a throwaway Postgres+PostGIS database per test (`#[sqlx::test]`).
//! Requires `DATABASE_URL` pointing at a superuser-capable server.

use std::sync::Arc;

use api::{app::build_app, config::Config, scan::Scanner, state::AppState};
use async_trait::async_trait;
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use vision::{Detector, RawDetection, SanitizedImage, VisionError};

// ---- harness ---------------------------------------------------------------------------------

struct Client {
    app: Router,
}

impl Client {
    async fn new(pool: PgPool) -> Self {
        Self::with_state(AppState::new(Config::for_tests(), pool).await.unwrap())
    }

    fn with_state(state: AppState) -> Self {
        Self {
            app: build_app(state),
        }
    }

    async fn raw(&self, req: Request<Body>) -> (StatusCode, Value) {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, v)
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut b = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(v) => b
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(v.to_string()))
                .unwrap(),
            None => b.body(Body::empty()).unwrap(),
        };
        self.raw(req).await
    }

    async fn get(&self, path: &str, token: &str) -> (StatusCode, Value) {
        self.call(Method::GET, path, Some(token), None).await
    }
    async fn post(&self, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, path, Some(token), Some(body)).await
    }

    /// Registers a GERD + peanut-allergy user and returns `(access_token, refresh_token, user_id)`.
    async fn register(&self, email: &str) -> (String, String, Uuid) {
        let (st, v) = self
            .call(
                Method::POST,
                "/api/v1/auth/register",
                None,
                Some(register_body(email)),
            )
            .await;
        assert_eq!(st, StatusCode::CREATED, "{v}");
        (
            v["data"]["access_token"].as_str().unwrap().to_string(),
            v["data"]["refresh_token"].as_str().unwrap().to_string(),
            v["data"]["user"]["id"].as_str().unwrap().parse().unwrap(),
        )
    }
}

fn register_body(email: &str) -> Value {
    json!({
        "name": "Nawfal", "email": email, "password": "rahasia123",
        "birth_date": "2005-03-14", "height_cm": 170, "weight_kg": 65,
        "gender": "male", "activity_level": "light",
        "medical_conditions": ["gerd"], "allergies": ["peanut"],
        "other_conditions_note": "sering pusing kalau telat makan"
    })
}

// ---- fixtures --------------------------------------------------------------------------------

const A: (f64, f64) = (-6.9825, 110.4093); // campus warung cluster
const B: (f64, f64) = (-6.9600, 110.4093); // ≈2.5 km north of A

async fn food(pool: &PgPool, name: &str, tags: &[&str], yolo: Option<&str>) -> Uuid {
    // names are unique (case-insensitive): reuse a row another fixture already created
    if let Some(id) =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM food_items WHERE lower(name) = lower($1)")
            .bind(name)
            .fetch_optional(pool)
            .await
            .unwrap()
    {
        return id;
    }
    let id = db::new_id();
    sqlx::query(
        "INSERT INTO food_items (id, name, yolo_label, default_portion_g, kcal_per_100g, protein_per_100g, carbs_per_100g, fat_per_100g)
         VALUES ($1, $2, $3, 100, 200, 10, 20, 5)",
    )
    .bind(id).bind(name).bind(yolo).execute(pool).await.unwrap();
    for t in tags {
        sqlx::query("INSERT INTO food_item_tags (food_item_id, tag_code) VALUES ($1, $2)")
            .bind(id)
            .bind(t)
            .execute(pool)
            .await
            .unwrap();
    }
    id
}

async fn vendor(pool: &PgPool, name: &str, (lat, lng): (f64, f64)) -> Uuid {
    let id = db::new_id();
    sqlx::query(
        "INSERT INTO vendors (id, name, type, location) VALUES ($1, $2, 'warteg', ST_SetSRID(ST_MakePoint($4, $3), 4326)::geography)",
    )
    .bind(id).bind(name).bind(lat).bind(lng).execute(pool).await.unwrap();
    id
}

async fn menu(
    pool: &PgPool,
    vendor: Uuid,
    name: &str,
    price: i64,
    kcal: i32,
    protein: f32,
    comps: &[Uuid],
) -> Uuid {
    let id = db::new_id();
    sqlx::query(
        "INSERT INTO menus (id, vendor_id, name, price_idr, calories, protein_g, carbs_g, fat_g) VALUES ($1,$2,$3,$4,$5,$6,50,10)",
    )
    .bind(id).bind(vendor).bind(name).bind(price).bind(kcal).bind(protein).execute(pool).await.unwrap();
    for c in comps {
        sqlx::query(
            "INSERT INTO menu_components (menu_id, food_item_id, grams) VALUES ($1, $2, 100)",
        )
        .bind(id)
        .bind(c)
        .execute(pool)
        .await
        .unwrap();
    }
    id
}

struct World {
    ayam: Uuid,
    pecel: Uuid,
    sambal_ayam: Uuid,
    no_data: Uuid,
    far: Uuid,
}

async fn world(pool: &PgPool) -> World {
    let nasi = food(pool, "Nasi", &[], None).await;
    let ayam_f = food(pool, "Ayam bakar", &[], None).await;
    let kacang = food(pool, "Bumbu kacang", &["contains_peanut"], None).await;
    let sambal = food(pool, "Sambal", &["spicy"], None).await;
    let va = vendor(pool, "Warteg Bahari", A).await;
    let vb = vendor(pool, "Warung Jauh", B).await;
    World {
        ayam: menu(
            pool,
            va,
            "Nasi Ayam Bakar",
            16_000,
            540,
            34.0,
            &[nasi, ayam_f],
        )
        .await,
        pecel: menu(
            pool,
            va,
            "Nasi Pecel Kacang",
            12_000,
            480,
            14.0,
            &[nasi, kacang],
        )
        .await,
        sambal_ayam: menu(
            pool,
            va,
            "Nasi Sambal Ayam",
            14_000,
            520,
            30.0,
            &[nasi, ayam_f, sambal],
        )
        .await,
        no_data: menu(pool, va, "Nasi Telur (tanpa data)", 10_000, 450, 15.0, &[]).await,
        far: menu(pool, vb, "Nasi Soto", 9_000, 430, 20.0, &[nasi]).await,
    }
}

// ---- auth & profile --------------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn register_login_refresh_flow(pool: PgPool) {
    let c = Client::new(pool).await;
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/register",
            None,
            Some(register_body("Nawfal@Example.com")),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let d = &v["data"];
    assert_eq!(v["status"], "success");
    // blueprint example corrected: BMR 1612.5 -> 1613 (rounded), TDEE 2217
    assert_eq!(d["nutrition_targets"]["bmr_kcal"], 1613);
    assert_eq!(d["nutrition_targets"]["tdee_kcal"], 2217);
    assert_eq!(d["nutrition_targets"]["target_kcal"], 2217);
    assert_eq!(
        d["nutrition_targets"]["target_macros"],
        json!({"carbs_g": 277, "protein_g": 111, "fat_g": 74})
    );
    let rules: Vec<&str> = d["medical_guard_rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(rules.contains(&"avoid_spicy") && rules.contains(&"exclude_peanut"));
    assert_eq!(d["user"]["email"], "nawfal@example.com");

    // duplicate email (case-insensitive) -> 409
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/register",
            None,
            Some(register_body("nawfal@example.com")),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "CONFLICT");

    // login ok / wrong password / unknown email
    let login = |pw: &str, email: &str| json!({"email": email, "password": pw});
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(login("rahasia123", "nawfal@example.com")),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let refresh = v["data"]["refresh_token"].as_str().unwrap().to_string();
    let access = v["data"]["access_token"].as_str().unwrap().to_string();
    assert_eq!(
        c.call(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(login("salah-banget", "nawfal@example.com"))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        c.call(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(login("rahasia123", "orang@lain.com"))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );

    // token works; refresh rotates and the old token dies
    assert_eq!(c.get("/api/v1/profile", &access).await.0, StatusCode::OK);
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/refresh",
            None,
            Some(json!({"refresh_token": refresh})),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let new_refresh = v["data"]["refresh_token"].as_str().unwrap().to_string();
    assert_ne!(new_refresh, refresh);
    assert_eq!(
        c.call(
            Method::POST,
            "/api/v1/auth/refresh",
            None,
            Some(json!({"refresh_token": refresh}))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    // logout revokes
    assert_eq!(
        c.call(
            Method::POST,
            "/api/v1/auth/logout",
            None,
            Some(json!({"refresh_token": new_refresh}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        c.call(
            Method::POST,
            "/api/v1/auth/refresh",
            None,
            Some(json!({"refresh_token": new_refresh}))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn register_validation_errors_use_the_envelope(pool: PgPool) {
    let c = Client::new(pool.clone()).await;
    let body = json!({
        "name": "", "email": "bukan-email", "password": "pendek", "birth_date": "2035-01-01",
        "height_cm": 20, "weight_kg": 65, "gender": "male", "activity_level": "light",
        "medical_conditions": ["zzz"], "allergies": ["peanut"]
    });
    let (st, v) = c
        .call(Method::POST, "/api/v1/auth/register", None, Some(body))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["status"], "error");
    assert_eq!(v["error"]["code"], "VALIDATION_ERROR");
    // email/name/password come from validator; the rest from the domain checks
    let f = &v["error"]["fields"];
    assert!(
        f["email"].is_string() && f["password"].is_string() && f["name"].is_string(),
        "{f}"
    );

    // domain-level fields (separate request so validator errors don't mask them)
    let body = json!({
        "name": "A", "email": "a@b.co", "password": "panjang123", "birth_date": "2035-01-01",
        "height_cm": 20, "weight_kg": 65, "gender": "male", "activity_level": "light",
        "medical_conditions": ["zzz"]
    });
    let (st, v) = c
        .call(Method::POST, "/api/v1/auth/register", None, Some(body))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let f = &v["error"]["fields"];
    assert!(
        f["birth_date"].is_string()
            && f["height_cm"].is_string()
            && f["medical_conditions"].is_string(),
        "{f}"
    );
    // nothing half-created
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);

    // malformed JSON is also a 422 envelope, not a 400 text body
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(json!("nope")),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["code"], "VALIDATION_ERROR");
}

#[sqlx::test(migrations = "../../migrations")]
async fn protected_routes_need_a_token_and_docs_are_off(pool: PgPool) {
    let c = Client::new(pool).await;
    for path in [
        "/api/v1/profile",
        "/api/v1/dashboard/summary",
        "/api/v1/tracker/logs",
        "/api/v1/education/tips",
    ] {
        let (st, v) = c.call(Method::GET, path, None, None).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(v["error"]["code"], "UNAUTHORIZED");
    }
    assert_eq!(
        c.call(Method::GET, "/api/v1/profile", Some("garbage"), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        c.call(Method::GET, "/docs", None, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        c.call(Method::GET, "/openapi.json", None, None).await.0,
        StatusCode::NOT_FOUND
    );
    // public endpoints
    assert_eq!(
        c.call(Method::GET, "/health", None, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        c.call(Method::GET, "/ready", None, None).await.0,
        StatusCode::OK
    );
    let (st, v) = c
        .call(Method::GET, "/api/v1/meta/register-options", None, None)
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["data"]["activity_levels"].as_array().unwrap().len(), 4);
    assert!(v["data"]["medical_conditions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["code"] == "gout"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn profile_patch_recomputes_targets_and_medical_replace(pool: PgPool) {
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("p@x.co").await;
    let (st, v) = c
        .call(
            Method::PATCH,
            "/api/v1/profile",
            Some(&tok),
            Some(json!({"goal": "bulking", "weight_kg": 70, "daily_budget_idr": 40000})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    // BMR = 10*70 + 6.25*170 - 5*age + 5 ; TDEE x1.375 ; +300
    let age = v["data"]["body"]["age"].as_i64().unwrap() as f64;
    let bmr = 700.0 + 1062.5 - 5.0 * age + 5.0;
    assert_eq!(
        v["data"]["nutrition_targets"]["bmr_kcal"],
        bmr.round() as i64
    );
    assert_eq!(
        v["data"]["nutrition_targets"]["target_kcal"],
        (bmr * 1.375 + 300.0).round() as i64
    );
    assert_eq!(v["data"]["daily_budget_idr"], 40000);

    let (st, v) = c
        .call(
            Method::PUT,
            "/api/v1/profile/medical",
            Some(&tok),
            Some(json!({"medical_conditions": ["hypertension", "diabetes"], "allergies": []})),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let rules: Vec<&str> = v["data"]["medical_guard_rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(
        rules.contains(&"limit_sodium")
            && rules.contains(&"avoid_high_sugar")
            && !rules.contains(&"exclude_peanut")
    );
    let (st, v) = c
        .call(
            Method::PUT,
            "/api/v1/profile/medical",
            Some(&tok),
            Some(json!({"medical_conditions": ["ghost"]})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"]["fields"]["medical_conditions"].is_string());

    // out-of-range body values are rejected on patch too
    let (st, _) = c
        .call(
            Method::PATCH,
            "/api/v1/profile",
            Some(&tok),
            Some(json!({"weight_kg": 900})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // reminders
    let (st, v) = c
        .call(Method::PUT, "/api/v1/profile/reminders", Some(&tok), Some(json!({"reminders": [{"slot": "Siang", "local_time": "12:30", "enabled": true}, {"slot": "Pagi", "local_time": "07:00", "enabled": false}]})))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["reminders"][0]["slot"], "Pagi");
    let (st, _) = c
        .call(
            Method::PUT,
            "/api/v1/profile/reminders",
            Some(&tok),
            Some(json!({"reminders": [{"slot": "Subuh", "local_time": "99:00", "enabled": true}]})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrations = "../../migrations")]
async fn birthday_triggers_target_recalculation(pool: PgPool) {
    let c = Client::new(pool.clone()).await;
    let (tok, _, uid) = c.register("bd@x.co").await;
    // pretend the stored targets were computed for an older age with stale numbers
    sqlx::query("UPDATE nutri_profiles SET computed_age = computed_age - 1, bmr_kcal = 1, tdee_kcal = 1, target_kcal = 1 WHERE user_id = $1")
        .bind(uid).execute(&pool).await.unwrap();
    let (st, v) = c.get("/api/v1/profile", &tok).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        v["data"]["nutrition_targets"]["target_kcal"]
            .as_i64()
            .unwrap()
            > 1500
    );
}

// ---- recommendations -------------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn budget_search_applies_guard_budget_and_ranking(pool: PgPool) {
    let w = world(&pool).await;
    // two more clean warung close by so the 1.5 km result set is full without widening
    let nasi: Uuid = sqlx::query_scalar("SELECT id FROM food_items WHERE name = 'Nasi'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let vc = vendor(&pool, "Warung C", (-6.9830, 110.4093)).await;
    let vd = vendor(&pool, "Warung D", (-6.9835, 110.4098)).await;
    menu(&pool, vc, "Nasi Goreng", 15_000, 600, 18.0, &[nasi]).await;
    menu(&pool, vd, "Mie Ayam", 13_000, 550, 22.0, &[nasi]).await;

    let c = Client::new(pool.clone()).await;
    let (tok, _, _) = c.register("r@x.co").await;
    let (st, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": A.0, "lng": A.1, "meal_slot": "Siang"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    let items = d["items"].as_array().unwrap();
    let ids: Vec<String> = items
        .iter()
        .map(|i| i["menu_id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        !ids.contains(&w.pecel.to_string()),
        "peanut menu must be excluded"
    );
    assert!(!ids.contains(&w.far.to_string()), "outside 1.5 km radius");
    assert!(items
        .iter()
        .all(|i| i["price_idr"].as_i64().unwrap() <= 20000));
    // diversification: search returns at most 1 menu per vendor (Warteg Bahari has 3 eligible)
    assert_eq!(
        items
            .iter()
            .filter(|i| i["vendor_name"] == "Warteg Bahari")
            .count(),
        1
    );
    let vendors: std::collections::HashSet<_> =
        items.iter().map(|i| i["vendor_name"].clone()).collect();
    assert_eq!(vendors.len(), items.len(), "one menu per vendor");
    assert!(d["fallback"].is_null());
    let by = |id: Uuid| items.iter().find(|i| i["menu_id"] == id.to_string());
    let ayam = by(w.ayam).expect("high-protein clean menu is recommended");
    assert_eq!(ayam["medical_safe"], true);
    assert!(ayam["tags"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t == "Aman Maag"));
    assert_eq!(ayam["budget_left_idr"], 4000);
    assert!(ayam["reason"].as_str().unwrap().contains("Rp4.000"));
    assert!(items
        .iter()
        .all(|i| (0.0..=1.0).contains(&i["score"].as_f64().unwrap())));
    let ranks: Vec<i64> = items.iter().map(|i| i["rank"].as_i64().unwrap()).collect();
    let expected: Vec<i64> = (1..=items.len() as i64).collect();
    assert_eq!(ranks, expected);
    let scores: Vec<f64> = items.iter().map(|i| i["score"].as_f64().unwrap()).collect();
    assert!(
        scores.windows(2).all(|p| p[0] >= p[1]),
        "sorted by score: {scores:?}"
    );
    assert_eq!(d["context"]["meal_slot"], "Siang");
    assert_eq!(d["context"]["needs_this_meal"]["calories"], 1109); // 2217 kcal / 2 slots left
    assert!(d["disclaimer"]
        .as_str()
        .unwrap()
        .contains("bukan pengganti saran dokter"));
    // request persisted
    let rid = d["request_id"].as_str().unwrap();
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM recommendation_requests WHERE id = $1::uuid")
            .bind(rid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 1);

    // budget 14.000 removes the 16.000 menu. Search keeps one menu per vendor, so Warteg Bahari
    // shows either the spicy menu (GERD warning, penalised but not excluded) or the unverified one.
    let (_, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 14000, "lat": A.0, "lng": A.1, "meal_slot": "Siang"}),
        )
        .await;
    let items = v["data"]["items"].as_array().unwrap();
    let bahari: Vec<_> = items
        .iter()
        .filter(|i| i["vendor_name"] == "Warteg Bahari")
        .collect();
    assert_eq!(bahari.len(), 1, "one menu per vendor");
    let id = bahari[0]["menu_id"].as_str().unwrap();
    if id == w.sambal_ayam.to_string() {
        assert_eq!(bahari[0]["medical_warnings"][0]["rule_key"], "avoid_spicy");
        assert_eq!(bahari[0]["medical_safe"], true, "penalised, not excluded");
    } else {
        assert_eq!(id, w.no_data.to_string());
        assert!(bahari[0]["medical_safe"].is_null());
    }

    // budget 10.000 leaves only the unverified menu: it is never reported as safe
    let (_, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 10000, "lat": A.0, "lng": A.1, "meal_slot": "Siang"}),
        )
        .await;
    let items = v["data"]["items"].as_array().unwrap();
    let nd = items
        .iter()
        .find(|i| i["menu_id"] == w.no_data.to_string())
        .expect("the unverified 10k menu is offered");
    assert!(
        nd["medical_safe"].is_null(),
        "unverified is never reported as safe"
    );
    assert!(nd["tags"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t != "Aman Maag"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn search_falls_back_to_wider_radius_then_budget_too_low(pool: PgPool) {
    let w = world(&pool).await;
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("f@x.co").await;
    // standing next to the far warung: 1 hit within 1.5 km (<3) => widen to 3 km, which adds the cluster
    let (_, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": B.0, "lng": B.1, "meal_slot": "Siang"}),
        )
        .await;
    assert_eq!(v["data"]["fallback"], "radius_expanded", "{v}");
    // one menu per vendor: only 2 vendors exist within 3 km (< 3 wanted), so it widens to 5 km
    assert_eq!(v["data"]["context"]["searched_radius_m"], 5000);
    assert!(v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["menu_id"] == w.far.to_string()));

    // nothing affordable: no recipes seeded in this DB => budget_too_low + cheapest safe price
    let (st, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 3000, "lat": A.0, "lng": A.1}),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 0);
    assert_eq!(v["data"]["fallback"], "budget_too_low");
    assert_eq!(v["data"]["min_price_nearby_idr"], 9000);
}

#[sqlx::test(migrations = "../../migrations")]
async fn too_cheap_budget_offers_home_recipes(pool: PgPool) {
    world(&pool).await;
    sqlx::query("INSERT INTO recipes (id, title, cost_idr, calories, protein_g, carbs_g, fat_g, needs_rice_cooker) VALUES ($1, 'Telur rebus + nasi', 4000, 400, 18, 50, 10, true)")
        .bind(db::new_id()).execute(&pool).await.unwrap();
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("h@x.co").await;
    let (_, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 5000, "lat": A.0, "lng": A.1}),
        )
        .await;
    assert_eq!(v["data"]["fallback"], "home_recipes", "{v}");
    assert_eq!(v["data"]["home_recipes"][0]["title"], "Telur rebus + nasi");
}

#[sqlx::test(migrations = "../../migrations")]
async fn search_validates_input_and_requires_profile(pool: PgPool) {
    let c = Client::new(pool.clone()).await;
    let (tok, _, _) = c.register("v@x.co").await;
    let (st, v) = c
        .post("/api/v1/recommendations/search", &tok, json!({"budget_idr": 100, "lat": 50.0, "lng": 0.0, "meal_slot": "Brunch", "radius_m": 99999, "limit": 99}))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let f = v["error"]["fields"].as_object().unwrap();
    for k in ["budget_idr", "lat", "lng", "meal_slot", "radius_m", "limit"] {
        assert!(f.contains_key(k), "missing {k}: {f:?}");
    }
    // account without a nutrition profile (Google-style) -> PROFILE_REQUIRED
    let id = db::new_id();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'np@x.co')")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let state = AppState::new(Config::for_tests(), pool).await.unwrap();
    let token = state.jwt.issue_access(id).unwrap();
    let c2 = Client::with_state(state);
    let (st, v) = c2
        .post(
            "/api/v1/recommendations/search",
            &token,
            json!({"budget_idr": 20000, "lat": A.0, "lng": A.1}),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "PROFILE_REQUIRED");
}

#[sqlx::test(migrations = "../../migrations")]
async fn recommendation_request_rate_limit_is_30_per_minute(pool: PgPool) {
    world(&pool).await;
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("rl@x.co").await;
    let body = json!({"budget_idr": 20000, "lat": A.0, "lng": A.1});
    for i in 0..30 {
        assert_eq!(
            c.post("/api/v1/recommendations/search", &tok, body.clone())
                .await
                .0,
            StatusCode::OK,
            "request {i}"
        );
    }
    let (st, v) = c.post("/api/v1/recommendations/search", &tok, body).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(v["error"]["code"], "RATE_LIMITED");
}

// ---- LokaMakan -------------------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn lokamakan_nearby_detail_and_filters(pool: PgPool) {
    let w = world(&pool).await;
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("l@x.co").await;
    let url = format!("/api/v1/lokamakan/nearby?lat={}&lng={}", A.0, A.1);
    let (st, v) = c.get(&url, &tok).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let items = v["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "only the cluster is within 1.5 km");
    assert_eq!(items[0]["name"], "Warteg Bahari");
    assert_eq!(items[0]["menu_count"], 3, "peanut menu is hidden");
    assert_eq!(items[0]["safe_menu_count"], 2); // ayam + sambal ayam (warning but not excluded); no_data unverified
    assert_eq!(items[0]["min_price_idr"], 10_000);
    // safe_only drops unverified menus
    let (_, v) = c
        .get(&format!("{url}&safe_only=true&max_price=15000"), &tok)
        .await;
    // the only menu <= 15k is spicy (GERD penalty 0.6 >= 0.5): safe_only drops it
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 0, "{v}");
    let (_, v) = c.get(&format!("{url}&safe_only=true"), &tok).await;
    let kept = v["data"]["items"][0]["menu_count"].as_i64().unwrap();
    assert!(
        (1..3).contains(&kept),
        "safe_only keeps only clean menus: {v}"
    );
    // wider radius & pagination
    let (_, v) = c.get(&format!("{url}&radius_m=3000&limit=1"), &tok).await;
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 1);
    let cur = v["data"]["next_cursor"].as_str().unwrap().to_string();
    let (_, v2) = c
        .get(&format!("{url}&radius_m=3000&limit=1&cursor={cur}"), &tok)
        .await;
    assert_eq!(v2["data"]["items"][0]["name"], "Warung Jauh");
    assert!(v2["data"]["next_cursor"].is_null());
    // bad filter
    assert_eq!(
        c.get(&format!("{url}&tags=nonsense"), &tok).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let vid: String = {
        let (_, v) = c.get(&url, &tok).await;
        v["data"]["items"][0]["vendor_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (st, v) = c
        .get(
            &format!("/api/v1/lokamakan/vendors/{vid}?lat={}&lng={}", A.0, A.1),
            &tok,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(v["data"]["distance_m"].as_i64().unwrap() < 5);
    assert_eq!(v["data"]["menus"].as_array().unwrap().len(), 4);
    let pecel = v["data"]["menus"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["menu_id"] == w.pecel.to_string())
        .unwrap()
        .clone();
    assert_eq!(
        pecel["medical_safe"], false,
        "detail view still labels it unsafe"
    );
    let (st, v) = c
        .get(&format!("/api/v1/lokamakan/menus/{}", w.sambal_ayam), &tok)
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["data"]["components"].as_array().unwrap().len(), 3);
    assert_eq!(
        c.get(&format!("/api/v1/lokamakan/menus/{}", Uuid::now_v7()), &tok)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

// ---- tracker & dashboard ---------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn tracker_server_side_nutrition_isolation_and_dashboard(pool: PgPool) {
    let w = world(&pool).await;
    let c = Client::new(pool.clone()).await;
    let (tok, _, _) = c.register("t@x.co").await;
    let (tok2, _, _) = c.register("t2@x.co").await;

    // recommendation -> choose -> log
    let (_, rec) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": A.0, "lng": A.1}),
        )
        .await;
    let rid = rec["data"]["request_id"].as_str().unwrap().to_string();
    let (st, v) = c
        .post("/api/v1/tracker/log", &tok, json!({
            "source": "menu", "menu_id": w.ayam, "recommendation_id": rid, "portion_multiplier": 2,
            "nutrition": {"calories": 1, "protein_g": 1, "carbs_g": 1, "fat_g": 1}
        }))
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let log = &v["data"]["log"];
    assert_eq!(
        log["nutrition"]["calories"], 1080,
        "client nutrition ignored, 2x menu"
    );
    assert_eq!(log["price_idr"], 16000);
    let chosen: Option<Uuid> = sqlx::query_scalar(
        "SELECT chosen_menu_id FROM recommendation_requests WHERE id = $1::uuid",
    )
    .bind(&rid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(chosen, Some(w.ayam));
    let log_id = log["id"].as_str().unwrap().to_string();

    // manual needs nutrition + title; future eaten_at rejected
    assert_eq!(
        c.post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "Roti"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (st, _) = c.post("/api/v1/tracker/log", &tok, json!({"source": "manual", "title": "Roti", "price_idr": 3000, "nutrition": {"calories": 250, "protein_g": 6, "carbs_g": 45, "fat_g": 4}})).await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = c.post("/api/v1/tracker/log", &tok, json!({"source": "manual", "title": "Roti", "eaten_at": "2099-01-01T00:00:00Z", "nutrition": {"calories": 250, "protein_g": 6, "carbs_g": 45, "fat_g": 4}})).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (_, v) = c.get("/api/v1/dashboard/summary", &tok).await;
    let d = &v["data"];
    assert_eq!(d["consumed"]["calories"], 1330);
    assert_eq!(d["consumed"]["spent_idr"], 19000);
    assert_eq!(d["budget"]["remaining_today_idr"], 11000);
    assert_eq!(d["budget"]["weekly_budget_idr"], 210000);
    assert_eq!(d["budget"]["spent_week_idr"], 19000);
    assert_eq!(d["remaining"]["calories"], 2217 - 1330);
    assert!(d["top_recommendation"].is_null(), "no location given");
    assert!(d["tip"].is_null(), "no tips seeded in this DB");
    let (_, v) = c
        .get(
            &format!("/api/v1/dashboard/summary?lat={}&lng={}", A.0, A.1),
            &tok,
        )
        .await;
    assert!(v["data"]["top_recommendation"]["menu_id"].is_string());
    assert!(
        v["data"]["top_recommendation"]["price_idr"]
            .as_i64()
            .unwrap()
            <= 11000
    );

    // another user cannot see, edit or delete it
    let (_, other) = c.get("/api/v1/tracker/logs", &tok2).await;
    assert_eq!(other["data"]["logs"].as_array().unwrap().len(), 0);
    assert_eq!(
        c.call(
            Method::PATCH,
            &format!("/api/v1/tracker/logs/{log_id}"),
            Some(&tok2),
            Some(json!({"title": "hack"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        c.call(
            Method::DELETE,
            &format!("/api/v1/tracker/logs/{log_id}"),
            Some(&tok2),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // owner can correct then delete
    let (st, v) = c.call(Method::PATCH, &format!("/api/v1/tracker/logs/{log_id}"), Some(&tok), Some(json!({"price_idr": 15000, "nutrition": {"calories": 700, "protein_g": 40, "carbs_g": 60, "fat_g": 10}}))).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["data"]["day_totals"]["calories"], 950);
    assert_eq!(
        c.call(
            Method::DELETE,
            &format!("/api/v1/tracker/logs/{log_id}"),
            Some(&tok),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (_, v) = c.get("/api/v1/tracker/logs", &tok).await;
    assert_eq!(v["data"]["logs"].as_array().unwrap().len(), 1);
}

// ---- survival mode ---------------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn survival_plan_feasible_and_infeasible(pool: PgPool) {
    world(&pool).await;
    for (i, (title, cost)) in [
        ("Nasi telur", 5000),
        ("Mie telur sayur", 6000),
        ("Nasi tempe orek", 4500),
        ("Oatmeal pisang", 5500),
        ("Nasi tahu", 4000),
        ("Bubur kacang hijau", 5000),
        ("Nasi sarden", 7000),
    ]
    .iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO recipes (id, title, cost_idr, calories, protein_g, carbs_g, fat_g, needs_rice_cooker) VALUES ($1,$2,$3,650,22,80,15,$4)")
            .bind(db::new_id()).bind(*title).bind(*cost as i64).bind(i % 2 == 0).execute(&pool).await.unwrap();
    }
    sqlx::query("UPDATE recipes SET steps = '[\"Masak nasi\", \"Sajikan hangat\"]'::jsonb")
        .execute(&pool)
        .await
        .unwrap();
    let c = Client::new(pool.clone()).await;
    let (tok, _, _) = c.register("s@x.co").await;
    let req = |budget: i64, rc: bool| json!({"remaining_budget_idr": budget, "days_count": 3, "has_rice_cooker": rc, "lat": A.0, "lng": A.1});
    let (st, v) = c
        .post("/api/v1/planner/survival-mode", &tok, req(60_000, true))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    assert_eq!(d["days"].as_array().unwrap().len(), 3);
    assert!(d["total_cost_idr"].as_i64().unwrap() <= 60_000);
    assert_eq!(
        d["budget_left_idr"].as_i64().unwrap(),
        60_000 - d["total_cost_idr"].as_i64().unwrap()
    );
    for day in d["days"].as_array().unwrap() {
        assert_eq!(day["meals"].as_array().unwrap().len(), 3);
        assert!(
            day["total_calories"].as_i64().unwrap() >= 1613,
            "never below BMR"
        );
    }
    // allergen-excluded pecel never appears
    assert!(!d.to_string().contains("Pecel"));
    // recipe meals carry their cooking steps and the rice-cooker flag; warung menus carry none
    let meals: Vec<&Value> = d["days"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|day| day["meals"].as_array().unwrap())
        .collect();
    let recipe_meals: Vec<&&Value> = meals.iter().filter(|m| m["kind"] == "recipe").collect();
    assert!(!recipe_meals.is_empty(), "{d}");
    for m in &recipe_meals {
        assert_eq!(m["steps"], json!(["Masak nasi", "Sajikan hangat"]), "{m}");
        assert!(m["needs_rice_cooker"].is_boolean(), "{m}");
    }
    for m in meals.iter().filter(|m| m["kind"] == "menu") {
        assert_eq!(m["steps"], json!([]), "{m}");
    }
    // latest returns the stored plan
    let (st, latest) = c.get("/api/v1/planner/survival-mode/latest", &tok).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(latest["data"]["plan_id"], d["plan_id"]);

    // no rice cooker: those recipes are not offered
    let (_, v) = c
        .post("/api/v1/planner/survival-mode", &tok, req(60_000, false))
        .await;
    let titles = v["data"].to_string();
    for t in ["Nasi telur", "Nasi tempe orek", "Nasi tahu", "Nasi sarden"] {
        assert!(
            !titles.contains(&format!("\"title\":\"{t}\"")),
            "{t} needs a rice cooker"
        );
    }

    // far too little money
    let (st, v) = c
        .post("/api/v1/planner/survival-mode", &tok, req(5_000, true))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["error"]["code"], "INFEASIBLE_PLAN");
    assert!(
        v["error"]["details"]["min_budget_needed_idr"]
            .as_i64()
            .unwrap()
            > 5_000
    );
    assert_eq!(
        c.post(
            "/api/v1/planner/survival-mode",
            &tok,
            json!({"remaining_budget_idr": 60000, "days_count": 99, "lat": A.0, "lng": A.1})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

// ---- education & reports ---------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn education_is_personalised_and_bookmarkable(pool: PgPool) {
    for (title, cat, conds) in [
        ("Tips umum", "umum", "{}"),
        ("Tips maag", "maag_gerd", "{gerd}"),
        ("Tips diabetes", "diabetes", "{diabetes}"),
    ] {
        sqlx::query("INSERT INTO tips (id, category, title, body_md, relevant_conditions) VALUES ($1,$2,$3,'isi',$4::text[])")
            .bind(db::new_id()).bind(cat).bind(title).bind(conds).execute(&pool).await.unwrap();
    }
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("e@x.co").await; // GERD user
    let (_, v) = c.get("/api/v1/education/tips", &tok).await;
    assert_eq!(
        v["data"]["items"][0]["title"], "Tips maag",
        "condition match ranks first"
    );
    assert_eq!(v["data"]["items"][0]["relevance"], 2);
    let (_, v) = c.get("/api/v1/education/tips?limit=1", &tok).await;
    assert!(v["data"]["next_cursor"].is_string());
    let (_, v) = c
        .get("/api/v1/education/tips?category=diabetes", &tok)
        .await;
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 1);

    let tip = v["data"]["items"][0]["id"].as_str().unwrap().to_string();
    let path = format!("/api/v1/education/tips/{tip}/bookmark");
    assert_eq!(
        c.call(Method::POST, &path, Some(&tok), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        c.call(Method::POST, &path, Some(&tok), None).await.0,
        StatusCode::NO_CONTENT,
        "idempotent"
    );
    let (_, b) = c.get("/api/v1/education/bookmarks", &tok).await;
    assert_eq!(b["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(b["data"]["items"][0]["bookmarked"], true);
    assert_eq!(
        c.call(Method::DELETE, &path, Some(&tok), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        c.get("/api/v1/education/bookmarks", &tok).await.1["data"]["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        c.call(
            Method::POST,
            &format!("/api/v1/education/tips/{}/bookmark", Uuid::now_v7()),
            Some(&tok),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn weekly_report_scores_and_advises(pool: PgPool) {
    let c = Client::new(pool.clone()).await;
    let (tok, _, uid) = c.register("w@x.co").await;
    // five logged days, low protein, calories on target: 2 entries/day
    for back in 0..5 {
        for (i, kcal) in [1100, 1100].iter().enumerate() {
            let (st, _) = c
                .post("/api/v1/tracker/log", &tok, json!({
                    "source": "manual", "title": format!("m{back}{i}"), "price_idr": 20000,
                    "eaten_at": (chrono::Utc::now() - chrono::Duration::days(back)).to_rfc3339(),
                    "nutrition": {"calories": kcal, "protein_g": 30, "carbs_g": 150, "fat_g": 30}
                }))
                .await;
            assert_eq!(st, StatusCode::CREATED);
        }
    }
    let _ = uid;
    // use a week window that surely contains the last 5 days: start 6 days back
    let start =
        (chrono::Utc::now() + chrono::Duration::hours(7) - chrono::Duration::days(6)).date_naive();
    let (st, v) = c
        .get(&format!("/api/v1/reports/weekly?week_start={start}"), &tok)
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    assert_eq!(d["logged_days"], 5);
    assert_eq!(d["avg_calories"], 2200);
    assert_eq!(d["total_spent_idr"], 200_000);
    assert!(d["consistency_score"].as_i64().unwrap() > 0);
    let advice = d["advice"].as_array().unwrap();
    assert!(!advice.is_empty() && advice.len() <= 3);
    assert!(
        advice
            .iter()
            .any(|a| a.as_str().unwrap().contains("telur atau tempe")),
        "{advice:?}"
    );
}

// ---- food scan -------------------------------------------------------------------------------

struct FakeDetector;

#[async_trait]
impl Detector for FakeDetector {
    async fn detect(&self, img: &SanitizedImage) -> Result<Vec<RawDetection>, VisionError> {
        let (w, h) = (img.width as f32, img.height as f32);
        let det = |label: &str, conf: f32, b: [f32; 4]| RawDetection {
            class_id: 0,
            label: label.into(),
            confidence: conf,
            bbox: b,
            alternatives: Vec::new(),
        };
        Ok(vec![
            det("plate", 0.95, [0.0, 0.0, w, h]),
            // 25 % of the plate -> besar; the runner-ups are the "Bukan ini?" choices
            RawDetection {
                alternatives: vec![
                    vision::Alternative {
                        label: "sambal".into(),
                        confidence: 0.41,
                    },
                    vision::Alternative {
                        label: "nasi_putih".into(),
                        confidence: 0.4,
                    },
                    vision::Alternative {
                        label: "tidak_ada_di_tabel".into(),
                        confidence: 0.3,
                    },
                ],
                ..det("nasi_putih", 0.9, [0.0, 0.0, w * 0.5, h * 0.5])
            },
            det("sambal", 0.8, [w * 0.6, 0.0, w * 0.7, h * 0.1]), // 1 % -> kecil
            det("benda_aneh", 0.9, [0.0, 0.0, 5.0, 5.0]),
        ])
    }
    fn model_version(&self) -> String {
        "fake-0.1".into()
    }
    async fn health(&self) -> Result<(), VisionError> {
        Ok(())
    }
}

fn jpeg() -> Vec<u8> {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        64,
        64,
        image::Rgb([200, 120, 40]),
    ));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn multipart(field: &str, filename: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----asupintest";
    let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: image/jpeg\r\n\r\n").into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[sqlx::test(migrations = "../../migrations")]
async fn google_login_is_503_until_a_client_id_is_configured(pool: PgPool) {
    let c = Client::new(pool).await;
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/google",
            None,
            Some(json!({"id_token": "a.b.c"})),
        )
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(v["error"]["code"], "UNAVAILABLE");
}

#[sqlx::test(migrations = "../../migrations")]
async fn google_login_rejects_tokens_that_are_not_google_id_tokens(pool: PgPool) {
    let mut cfg = Config::for_tests();
    cfg.google_client_ids = vec!["123456789012-test.apps.googleusercontent.com".into()];
    let c = Client::with_state(AppState::new(cfg, pool.clone()).await.unwrap());
    // Not a JWT, a JWT with no key id, and an empty token must all be refused as 401/422
    // without ever creating an account.
    for token in ["garbage", "eyJhbGciOiJSUzI1NiJ9.e30.c2ln"] {
        let (st, v) = c
            .call(
                Method::POST,
                "/api/v1/auth/google",
                None,
                Some(json!({"id_token": token})),
            )
            .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{token}: {v}");
    }
    let (st, _) = c
        .call(
            Method::POST,
            "/api/v1/auth/google",
            None,
            Some(json!({"id_token": ""})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(users, 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn food_scan_then_confirm_creates_a_log(pool: PgPool) {
    let nasi = food(&pool, "Nasi putih", &[], Some("nasi_putih")).await;
    let _sambal = food(&pool, "Sambal", &["spicy"], Some("sambal")).await;
    let mut state = AppState::new(Config::for_tests(), pool.clone())
        .await
        .unwrap();
    state.scanner = Some(Arc::new(Scanner::with_parts(
        Arc::new(FakeDetector),
        Arc::new(object_store::memory::InMemory::new()),
        2,
        0.35,
    )));
    let c = Client::with_state(state);
    let (tok, _, _) = c.register("sc@x.co").await; // GERD + peanut

    let scan = |ct: String, body: Vec<u8>, tok: String| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/ai/food-scan")
            .header(header::AUTHORIZATION, format!("Bearer {tok}"))
            .header(header::CONTENT_TYPE, ct)
            .body(Body::from(body))
            .unwrap()
    };
    let (ct, body) = multipart("image", "makan.jpg", &jpeg());
    let (st, v) = c.raw(scan(ct, body, tok.clone())).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    assert_eq!(d["needs_confirmation"], true);
    assert_eq!(d["plate_detected"], true);
    assert_eq!(d["model_version"], "fake-0.1");
    assert_eq!(d["unrecognized_labels"], json!(["benda_aneh"]));
    let items = d["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["portion"], "besar");
    assert_eq!(items[0]["estimated_grams"], 140.0);
    // alternatives: the chosen label and labels missing from the table are dropped; Medical Guard
    // is evaluated for the alternative too (spicy sambal vs this GERD user)
    let alts = items[0]["alternatives"].as_array().unwrap();
    assert_eq!(alts.len(), 1, "{alts:?}");
    assert_eq!(alts[0]["name"], "Sambal");
    assert_eq!(alts[0]["confidence"], 0.41);
    assert_eq!(alts[0]["per_100g"]["calories"], 200);
    assert_eq!(alts[0]["medical_warnings"][0]["rule_key"], "avoid_spicy");
    assert_eq!(items[1]["portion"], "kecil");
    // GERD user + spicy sambal -> warning, still "safe"
    assert_eq!(d["medical"]["safe"], true);
    assert_eq!(d["medical"]["warnings"][0]["rule_key"], "avoid_spicy");
    let scan_id = d["scan_id"].as_str().unwrap().to_string();

    // confirm with a corrected portion (200 g rice only)
    let (st, v) = c
        .post(
            &format!("/api/v1/ai/food-scan/{scan_id}/confirm"),
            &tok,
            json!({"items": [{"item_id": nasi, "grams": 200}], "price_idr": 8000}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["data"]["log"]["source"], "scan");
    assert_eq!(v["data"]["log"]["nutrition"]["calories"], 400);
    assert_eq!(v["data"]["log"]["price_idr"], 8000);
    // corrections kept for retraining; second confirm is a conflict
    let corr: Value = sqlx::query_scalar("SELECT corrections FROM food_scans WHERE id = $1::uuid")
        .bind(&scan_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(corr["confirmed"][0]["grams"], 200.0);
    let (st, _) = c
        .post(
            &format!("/api/v1/ai/food-scan/{scan_id}/confirm"),
            &tok,
            json!({"items": [{"item_id": nasi, "grams": 200}]}),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // another user cannot confirm it; bad uploads are 422
    let (tok2, _, _) = c.register("sc2@x.co").await;
    assert_eq!(
        c.post(
            &format!("/api/v1/ai/food-scan/{scan_id}/confirm"),
            &tok2,
            json!({"items": [{"item_id": nasi, "grams": 50}]})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (ct, body) = multipart("image", "x.jpg", b"definitely not an image");
    assert_eq!(
        c.raw(scan(ct, body, tok.clone())).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (ct, body) = multipart("wrong_field", "x.jpg", &jpeg());
    assert_eq!(
        c.raw(scan(ct, body, tok.clone())).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (st, _) = c
        .post(
            &format!("/api/v1/ai/food-scan/{}/confirm", Uuid::now_v7()),
            &tok,
            json!({"items": []}),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrations = "../../migrations")]
async fn food_scan_is_503_when_disabled(pool: PgPool) {
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("off@x.co").await;
    let (ct, body) = multipart("image", "x.jpg", &jpeg());
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/ai/food-scan")
        .header(header::AUTHORIZATION, format!("Bearer {tok}"))
        .header(header::CONTENT_TYPE, ct)
        .body(Body::from(body))
        .unwrap();
    let (st, v) = c.raw(req).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(v["error"]["code"], "UNAVAILABLE");
}

// ---- account deletion ------------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn deleting_the_account_removes_all_user_data(pool: PgPool) {
    let w = world(&pool).await;
    let c = Client::new(pool.clone()).await;
    let (tok, rt, uid) = c.register("d@x.co").await;
    c.post(
        "/api/v1/tracker/log",
        &tok,
        json!({"source": "menu", "menu_id": w.ayam}),
    )
    .await;
    c.post(
        "/api/v1/recommendations/search",
        &tok,
        json!({"budget_idr": 20000, "lat": A.0, "lng": A.1}),
    )
    .await;
    assert_eq!(
        c.call(Method::DELETE, "/api/v1/account", Some(&tok), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    for table in [
        "users",
        "nutri_profiles",
        "user_conditions",
        "user_allergies",
        "food_logs",
        "recommendation_requests",
        "refresh_tokens",
        "weight_history",
    ] {
        let col = if table == "users" { "id" } else { "user_id" };
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table} WHERE {col} = $1"))
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }
    // vendors/menus (shared data) survive; the old token no longer maps to a user
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM menus")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 5);
    assert_eq!(
        c.call(
            Method::POST,
            "/api/v1/auth/refresh",
            None,
            Some(json!({"refresh_token": rt}))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        c.get("/api/v1/profile", &tok).await.0,
        StatusCode::UNAUTHORIZED
    );
}

// ---- AI assistant (mock LLM) -----------------------------------------------------------------

/// Serves an OpenAI-compatible `/chat/completions` that always answers `content` with `status`.
async fn mock_llm(status: u16, content: String) -> String {
    let app = Router::new().route(
        "/chat/completions",
        axum::routing::post(move || {
            let content = content.clone();
            async move {
                (
                    StatusCode::from_u16(status).unwrap(),
                    axum::Json(json!({"choices": [{"message": {"role": "assistant", "content": content}}]})),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

async fn client_with_llm(pool: PgPool, base_url: String) -> Client {
    let mut cfg = Config::for_tests();
    cfg.llm_enabled = true;
    cfg.llm_api_key = Some("test-key".into());
    cfg.llm_base_url = base_url;
    Client::with_state(AppState::new(cfg, pool).await.unwrap())
}

#[sqlx::test(migrations = "../../migrations")]
async fn food_text_prefers_the_nutrition_table_and_flags_ai_estimates(pool: PgPool) {
    food(&pool, "Nasi putih", &[], None).await; // 200 kcal / 100 g in the fixture
    food(&pool, "Sambal terasi", &["spicy"], None).await;
    let reply = json!({"items": [
        {"name": "nasi putih", "grams": 150, "calories": 999, "protein_g": 1, "carbs_g": 1, "fat_g": 1},
        {"name": "sambal", "grams": 20, "calories": 30},
        {"name": "Boba brown sugar", "grams": 300, "calories": 350, "protein_g": 3, "carbs_g": 70, "fat_g": 5},
        {"name": "Hantu", "grams": 100, "calories": 123456}
    ]})
    .to_string();
    let c = client_with_llm(
        pool,
        mock_llm(200, format!("Berikut hasilnya: {reply}")).await,
    )
    .await;
    let (tok, _, _) = c.register("ft@x.co").await; // GERD + peanut
    let (st, v) = c
        .post(
            "/api/v1/ai/food-text",
            &tok,
            json!({"text": "nasi, sambal, dan boba"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    let items = d["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "implausible item dropped");
    // table wins over the model's own (wrong) numbers
    assert_eq!(items[0]["source"], "database");
    assert_eq!(items[0]["matched_food"], "Nasi putih");
    assert_eq!(items[0]["nutrition"]["calories"], 300);
    // "sambal" resolves to the table entry "Sambal terasi"; GERD warning comes from the rule engine
    assert_eq!(items[1]["matched_food"], "Sambal terasi");
    assert_eq!(items[1]["medical_warnings"][0]["rule_key"], "avoid_spicy");
    // unknown food: model estimate, flagged, never reported as safe
    assert_eq!(items[2]["source"], "ai_estimate");
    assert_eq!(items[2]["nutrition"]["calories"], 350);
    assert!(items[2]["medical_safe"].is_null());
    assert_eq!(d["total_nutrition"]["calories"], 300 + 40 + 350);
    assert_eq!(d["needs_confirmation"], true);
}

#[sqlx::test(migrations = "../../migrations")]
async fn food_text_failure_modes(pool: PgPool) {
    // AI disabled (default test config)
    let off = Client::new(pool.clone()).await;
    let (tok, _, _) = off.register("fo@x.co").await;
    let (st, v) = off
        .post("/api/v1/ai/food-text", &tok, json!({"text": "nasi goreng"}))
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(v["error"]["code"], "UNAVAILABLE");

    let none = client_with_llm(pool.clone(), mock_llm(200, "{\"items\":[]}".into()).await).await;
    let (tok, _, _) = none.register("fo2@x.co").await;
    let (st, v) = none
        .post("/api/v1/ai/food-text", &tok, json!({"text": "asdfgh"}))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"]["fields"]["text"].is_string());
    assert_eq!(
        none.post("/api/v1/ai/food-text", &tok, json!({"text": "x"}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let garbage = client_with_llm(
        pool.clone(),
        mock_llm(200, "maaf, saya tidak bisa".into()).await,
    )
    .await;
    let (tok, _, _) = garbage.register("fo3@x.co").await;
    assert_eq!(
        garbage
            .post("/api/v1/ai/food-text", &tok, json!({"text": "nasi goreng"}))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );

    let down = client_with_llm(pool, mock_llm(500, "boom".into()).await).await;
    let (tok, _, _) = down.register("fo4@x.co").await;
    assert_eq!(
        down.post("/api/v1/ai/food-text", &tok, json!({"text": "nasi goreng"}))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn chat_only_returns_menus_from_the_filtered_candidates(pool: PgPool) {
    let w = world(&pool).await;
    let rogue = Uuid::now_v7();
    let reply = json!({
        "reply": "Coba Nasi Ayam Bakar: tinggi protein dan aman buat maagmu.",
        "menu_ids": [rogue.to_string(), w.pecel.to_string(), w.ayam.to_string(),
                     w.sambal_ayam.to_string(), w.no_data.to_string()]
    })
    .to_string();
    let c = client_with_llm(pool, mock_llm(200, reply).await).await;
    let (tok, _, _) = c.register("ch@x.co").await; // GERD + peanut allergy
    let (st, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "carikan makan dong", "lat": A.0, "lng": A.1, "budget_idr": 20000}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    assert_eq!(d["ai_used"], true);
    assert!(d["reply"].as_str().unwrap().contains("Ayam Bakar"));
    let items = d["items"].as_array().unwrap();
    // chat offers one menu per vendor; whatever the model names, only those candidates can come
    // back: the invented id and the allergen (peanut) menu never reach the user
    assert_eq!(d["candidates_count"], 2, "{d}");
    assert!(!items.is_empty(), "{d}");
    let allowed = [
        w.ayam.to_string(),
        w.sambal_ayam.to_string(),
        w.no_data.to_string(),
    ];
    for (n, it) in items.iter().enumerate() {
        let id = it["menu_id"].as_str().unwrap();
        assert_ne!(id, rogue.to_string());
        assert_ne!(id, w.pecel.to_string(), "peanut menu is excluded");
        assert!(allowed.iter().any(|a| a == id), "unexpected menu {id}");
        assert_eq!(it["rank"], n + 1, "ranks are renumbered 1..n");
        assert_ne!(it["medical_safe"], false);
    }

    // no location: general answer, no menus; half a location is invalid
    let (_, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "tips sarapan hemat"}),
        )
        .await;
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 0);
    assert_eq!(
        c.post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "halo", "lat": A.0})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        c.post("/api/v1/ai/chat", &tok, json!({"message": ""}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn chat_falls_back_to_plain_recommendations_when_the_model_fails(pool: PgPool) {
    world(&pool).await;
    let c = client_with_llm(pool, mock_llm(500, "boom".into()).await).await;
    let (tok, _, _) = c.register("cf@x.co").await;
    let (st, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "makan apa ya", "lat": A.0, "lng": A.1, "budget_idr": 20000}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["ai_used"], false);
    let n = v["data"]["items"].as_array().unwrap().len();
    assert!((1..=3).contains(&n));
    // without a location there is nothing to fall back to
    let (st, _) = c
        .post("/api/v1/ai/chat", &tok, json!({"message": "makan apa ya"}))
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
}

#[sqlx::test(migrations = "../../migrations")]
async fn chat_with_no_vendors_nearby_answers_honestly_without_calling_the_model(pool: PgPool) {
    world(&pool).await;
    // a model that always fails: the answer must not depend on it
    let c = client_with_llm(pool, mock_llm(500, "boom".into()).await).await;
    let (tok, _, _) = c.register("empty@x.co").await;
    let (st, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "makan apa ya", "lat": KUDUS.0, "lng": KUDUS.1, "budget_idr": 20000}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    assert_eq!(d["items"].as_array().unwrap().len(), 0);
    assert_eq!(d["ai_used"], false);
    assert_eq!(d["has_location"], true);
    assert_eq!(d["candidates_count"], 0);
    assert_eq!(d["empty_reason"], "no_vendors_nearby");
    let reply = d["reply"].as_str().unwrap();
    assert!(reply.contains("Belum ada warung"), "{reply}");
    assert!(!reply.contains("kandidat"), "{reply}");
}

// ---- area discovery (mock Overpass) ----------------------------------------------------------

const KUDUS: (f64, f64) = (-6.8167, 110.8584); // far from every fixture vendor

/// Serves a fixed Overpass JSON on `/` and counts requests.
async fn mock_overpass(body: Value) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let h = hits.clone();
    let app = Router::new().route(
        "/",
        axum::routing::post(move || {
            let body = body.clone();
            h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move { axum::Json(body) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/"), hits)
}

fn osm_fixture() -> Value {
    json!({"elements": [
        {"type":"node","id":101,"lat":-6.8170,"lon":110.8590,"tags":{"name":"Warung Makan Bu Kus","amenity":"restaurant","opening_hours":"24/7"}},
        {"type":"node","id":102,"lat":-6.8160,"lon":110.8575,"tags":{"name":"Soto Kudus Pak No","amenity":"restaurant","opening_hours":"24/7"}},
        {"type":"node","id":103,"lat":-6.8180,"lon":110.8600,"tags":{"name":"Ayam Geprek Mantap","amenity":"fast_food","opening_hours":"24/7"}},
        {"type":"node","id":104,"lat":-6.8150,"lon":110.8570,"tags":{"name":"KFC Kudus","amenity":"fast_food","opening_hours":"24/7"}}
    ]})
}

async fn seed_foods_for_templates(pool: &PgPool) {
    for (name, tags, yolo) in [
        ("Nasi putih", &["refined_carb"][..], None),
        ("Ayam goreng", &["fried"][..], None),
        ("Tumis kangkung", &[][..], None),
        ("Ayam bakar", &[][..], None),
        ("Sayuran rebus (lalap)", &[][..], None),
        ("Telur dadar", &["fried", "contains_egg"][..], None),
        ("Tumis buncis", &[][..], None),
        ("Orek tempe", &["fried"][..], None),
        ("Tahu goreng", &["fried"][..], None),
        ("Kuah soto", &["high_sodium"][..], None),
        ("Ayam suwir", &[][..], None),
        ("Telur rebus", &["contains_egg"][..], None),
        ("Ayam geprek", &["fried", "spicy"][..], None),
        ("Sambal bawang", &["spicy"][..], None),
        ("Sayur bayam bening", &[][..], None),
        ("Ikan lele goreng", &["fried", "contains_seafood"][..], None),
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM food_items WHERE lower(name) = lower($1))",
        )
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
        if !exists {
            food(pool, name, tags, yolo).await;
        }
    }
}

async fn client_with_osm(pool: PgPool, url: String) -> Client {
    let mut cfg = Config::for_tests();
    cfg.area_sync_enabled = true;
    cfg.overpass_url = url;
    Client::with_state(AppState::new(cfg, pool).await.unwrap())
}

#[sqlx::test(migrations = "../../migrations")]
async fn empty_area_is_discovered_from_osm_with_estimated_menus(pool: PgPool) {
    seed_foods_for_templates(&pool).await;
    world(&pool).await; // verified data far away in Semarang
    let (url, hits) = mock_overpass(osm_fixture()).await;
    let c = client_with_osm(pool.clone(), url).await;
    let (tok, _, _) = c.register("osm@x.co").await; // GERD + peanut allergy

    let (st, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": KUDUS.0, "lng": KUDUS.1, "meal_slot": "Siang"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    let items = d["items"].as_array().unwrap();
    assert!(
        !items.is_empty(),
        "the empty area must now have recommendations: {d}"
    );
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    for i in items {
        assert_eq!(i["is_estimate"], true);
        assert_eq!(i["data_source"], "osm");
        assert!(
            i["medical_safe"].is_null(),
            "an estimate is never reported as safe"
        );
        assert!(i["maps_url"]
            .as_str()
            .unwrap()
            .starts_with("https://www.google.com/maps/search/?api=1&query=-6.8"));
        assert!(i["price_idr"].as_i64().unwrap() <= 20000);
        assert!(i["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "Estimasi"));
        assert!(i["tags"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t != "Aman Maag"));
        assert!(i["reason"].as_str().unwrap().contains("perkiraan"));
        // peanut allergy: the user must be told to confirm with the seller
        assert!(i["medical_warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["rule_key"] == "estimate_allergy_check"));
    }
    assert!(d["attribution"].as_str().unwrap().contains("OpenStreetMap"));
    // KFC is not something we can estimate: skipped, and no seafood-allergy style leakage either
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM vendors WHERE source = 'osm'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 3);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM vendors WHERE name = 'KFC Kudus'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // vendors are unverified; menus come with grounded components
    let unverified: i64 =
        sqlx::query_scalar("SELECT count(*) FROM vendors WHERE source = 'osm' AND NOT verified")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unverified, 3);
    let comps: i64 = sqlx::query_scalar("SELECT count(*) FROM menu_components mc JOIN menus m ON m.id = mc.menu_id WHERE m.is_estimate").fetch_one(&pool).await.unwrap();
    assert!(comps > 10);

    // second search in the same cell: no new fetch, same data
    let (_, again) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": KUDUS.0, "lng": KUDUS.1}),
        )
        .await;
    assert!(!again["data"]["items"].as_array().unwrap().is_empty());
    assert_eq!(
        hits.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "a discovered cell is not fetched again"
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM vendors WHERE source = 'osm'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 3);

    // nearby / vendor detail expose the same labelling
    let (_, nb) = c
        .get(
            &format!("/api/v1/lokamakan/nearby?lat={}&lng={}", KUDUS.0, KUDUS.1),
            &tok,
        )
        .await;
    let first = &nb["data"]["items"][0];
    assert_eq!(first["data_source"], "osm");
    assert_eq!(first["verified"], false);
    assert!(first["maps_url"]
        .as_str()
        .unwrap()
        .contains("google.com/maps"));
    assert!(nb["data"]["attribution"].is_string());
    let vid = first["vendor_id"].as_str().unwrap();
    let (_, vd) = c
        .get(&format!("/api/v1/lokamakan/vendors/{vid}"), &tok)
        .await;
    assert!(vd["data"]["menus"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["is_estimate"] == true));
}

#[sqlx::test(migrations = "../../migrations")]
async fn verified_menus_outrank_estimates_and_dense_areas_are_not_fetched(pool: PgPool) {
    seed_foods_for_templates(&pool).await;
    let w = world(&pool).await; // 2 vendors; min_vendors is 8 so the area still counts as sparse
    let (url, hits) = mock_overpass(json!({"elements": [
        {"type":"node","id":201,"lat":-6.9826,"lon":110.4094,"tags":{"name":"Warung Estimasi","amenity":"restaurant","opening_hours":"24/7"}}
    ]})).await;
    let c = client_with_osm(pool.clone(), url).await;
    let (tok, _, _) = c.register("rank@x.co").await;
    let (_, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": A.0, "lng": A.1, "meal_slot": "Siang", "limit": 10}),
        )
        .await;
    let items = v["data"]["items"].as_array().unwrap();
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    let est_rank: Vec<i64> = items
        .iter()
        .filter(|i| i["is_estimate"] == true)
        .map(|i| i["rank"].as_i64().unwrap())
        .collect();
    let ver_rank: Vec<i64> = items
        .iter()
        .filter(|i| i["is_estimate"] == false)
        .map(|i| i["rank"].as_i64().unwrap())
        .collect();
    assert!(!est_rank.is_empty() && !ver_rank.is_empty(), "{v}");
    let ayam = items
        .iter()
        .find(|i| i["menu_id"] == w.ayam.to_string())
        .unwrap();
    assert_eq!(
        ayam["medical_safe"], true,
        "verified data keeps its verified status"
    );
    assert_eq!(ayam["data_source"], "manual");

    // enough vendors nearby => no discovery at all
    let mut cfg = Config::for_tests();
    cfg.area_sync_enabled = true;
    cfg.area_sync_min_vendors = 1;
    let (url2, hits2) = mock_overpass(osm_fixture()).await;
    cfg.overpass_url = url2;
    let c2 = Client::with_state(AppState::new(cfg, pool).await.unwrap());
    c2.post(
        "/api/v1/recommendations/search",
        &tok,
        json!({"budget_idr": 20000, "lat": A.0, "lng": A.1}),
    )
    .await;
    assert_eq!(hits2.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn discovery_failure_never_breaks_the_request_and_retries_later(pool: PgPool) {
    seed_foods_for_templates(&pool).await;
    // a server that always fails
    let app = Router::new().route(
        "/",
        axum::routing::post(|| async { StatusCode::BAD_GATEWAY }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let c = client_with_osm(pool.clone(), format!("http://{addr}/")).await;
    let (tok, _, _) = c.register("fail@x.co").await;
    let (st, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": KUDUS.0, "lng": KUDUS.1}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["items"].as_array().unwrap().len(), 0);
    let (ok, secs): (bool, f64) = sqlx::query_as(
        "SELECT ok, extract(epoch FROM fresh_until - synced_at)::float8 FROM area_syncs",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!ok);
    assert!(
        secs < 3600.0,
        "failures are retried soon, not after a month"
    );
    // discovery disabled (default): nothing is recorded or fetched
    let off = Client::new(pool.clone()).await;
    let (tok2, _, _) = off.register("off2@x.co").await;
    off.post(
        "/api/v1/recommendations/search",
        &tok2,
        json!({"budget_idr": 20000, "lat": -3.3, "lng": 102.3}),
    )
    .await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM area_syncs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn chat_in_a_discovered_area_can_use_estimated_menus(pool: PgPool) {
    seed_foods_for_templates(&pool).await;
    let (url, _) = mock_overpass(osm_fixture()).await;
    let mut cfg = Config::for_tests();
    cfg.area_sync_enabled = true;
    cfg.overpass_url = url;
    cfg.llm_enabled = true;
    cfg.llm_api_key = Some("k".into());
    // the model picks whichever id appears first in the prompt candidates
    let llm_app = Router::new().route(
        "/chat/completions",
        axum::routing::post(|axum::Json(b): axum::Json<Value>| async move {
            let user = b["messages"][1]["content"]
                .as_str()
                .unwrap_or("{}")
                .to_string();
            let v: Value = serde_json::from_str(&user).unwrap_or(Value::Null);
            let id = v["candidates"][0]["menu_id"].clone();
            let reply = json!({"reply": "Coba menu ini ya.", "menu_ids": [id]}).to_string();
            axum::Json(json!({"choices": [{"message": {"role": "assistant", "content": reply}}]}))
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    cfg.llm_base_url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, llm_app).await.unwrap() });
    let c = Client::with_state(AppState::new(cfg, pool).await.unwrap());
    let (tok, _, _) = c.register("chatosm@x.co").await;
    let (st, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "yang murah", "lat": KUDUS.0, "lng": KUDUS.1, "budget_idr": 20000}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["ai_used"], true);
    let items = v["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["is_estimate"], true);
    assert!(items[0]["maps_url"]
        .as_str()
        .unwrap()
        .contains("google.com/maps"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn discovery_falls_back_to_the_next_overpass_mirror(pool: PgPool) {
    seed_foods_for_templates(&pool).await;
    // mirror 1 is overloaded and answers HTML with 200; mirror 2 works
    let busy = Router::new().route(
        "/",
        axum::routing::post(|| async { "<html>at capacity</html>" }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let busy_url = format!("http://{}/", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, busy).await.unwrap() });
    let (good_url, hits) = mock_overpass(osm_fixture()).await;
    let c = client_with_osm(pool.clone(), format!("{busy_url}, {good_url}")).await;
    let (tok, _, _) = c.register("mirror@x.co").await;
    let (_, v) = c
        .post(
            "/api/v1/recommendations/search",
            &tok,
            json!({"budget_idr": 20000, "lat": KUDUS.0, "lng": KUDUS.1}),
        )
        .await;
    assert!(!v["data"]["items"].as_array().unwrap().is_empty(), "{v}");
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
}

// ---- wellbeing, crisis protocol, guest access -------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn crisis_messages_get_the_safety_reply_even_when_the_model_is_down_or_off(pool: PgPool) {
    // model failing
    let c = client_with_llm(pool.clone(), mock_llm(500, "boom".into()).await).await;
    let (tok, _, _) = c.register("crisis@x.co").await;
    let (st, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "aku capek hidup, pengen bunuh diri"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let d = &v["data"];
    assert_eq!(d["crisis"], true);
    assert_eq!(d["ai_used"], false);
    assert_eq!(d["items"].as_array().unwrap().len(), 0);
    let reply = d["reply"].as_str().unwrap();
    assert!(
        reply.contains("119") && reply.contains("ekstensi 8"),
        "{reply}"
    );
    assert!(reply.starts_with("Nawfal, "), "{reply}");

    // assistant switched off entirely: still answered, never a 503
    let off = Client::new(pool.clone()).await;
    let (st, v) = off
        .post("/api/v1/ai/chat", &tok, json!({"message": "i want to die"}))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["crisis"], true);

    // an everyday idiom is not a crisis (here: the failing model answers 503)
    let (st, v) = c
        .post(
            "/api/v1/ai/chat",
            &tok,
            json!({"message": "lapar setengah mati nih"}),
        )
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");

    // the turn is stored in the history like any other
    let (_, h) = c.get("/api/v1/ai/chat/history", &tok).await;
    assert!(h["data"].to_string().contains("ekstensi 8"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn mood_checkins_feed_the_weekly_wellbeing_score_and_stay_private(pool: PgPool) {
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("mood@x.co").await;
    let (tok2, _, _) = c.register("mood2@x.co").await;

    // validation
    let (st, _) = c
        .post("/api/v1/wellbeing/mood", &tok, json!({"mood": 6}))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (st, v) = c
        .post(
            "/api/v1/wellbeing/mood",
            &tok,
            json!({"mood": 4, "stress": 2, "note": "  lega habis ujian "}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["data"]["note"], "lega habis ujian");
    let id = v["data"]["id"].as_str().unwrap().to_string();

    let (_, l) = c.get("/api/v1/wellbeing/mood?days=7", &tok).await;
    assert_eq!(l["data"]["checkins"].as_array().unwrap().len(), 1);
    assert_eq!(l["data"]["checked_in_today"], true);
    assert_eq!(l["data"]["avg_mood"], 4.0);

    // the weekly report now carries a wellbeing block that includes mood
    let (_, r) = c.get("/api/v1/reports/weekly", &tok).await;
    let w = &r["data"]["wellbeing"];
    assert_eq!(w["mood_logged_days"], 1, "{w}");
    assert_eq!(w["components"]["mood"], 80);
    // a mood check-in alone is not scored (no meals yet: a 0 % would punish a new user)
    assert!(w["score"].is_null(), "{w}");

    // one meal logged today is still "in progress": no judgement yet, so still no score
    let (st, _) = c
        .post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "Nasi telur", "price_idr": 12000,
                   "nutrition": {"calories": 600, "protein_g": 25, "carbs_g": 80, "fat_g": 18}}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let (_, r) = c.get("/api/v1/reports/weekly", &tok).await;
    assert!(r["data"]["wellbeing"]["score"].is_null(), "{r}");
    assert!(r["data"]["wellbeing"]["components"]["regularity"].is_null());

    // a second meal makes today qualify; the score appears and includes the mood component
    let (st, _) = c
        .post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "Pisang", "price_idr": 5000,
                   "nutrition": {"calories": 100, "protein_g": 1, "carbs_g": 25, "fat_g": 0}}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let (_, r) = c.get("/api/v1/reports/weekly", &tok).await;
    let w = &r["data"]["wellbeing"];
    assert_eq!(w["components"]["regularity"], 100, "{w}");
    assert!(w["score"].is_number(), "{w}");

    // another account sees nothing and cannot delete it
    let (_, l2) = c.get("/api/v1/wellbeing/mood", &tok2).await;
    assert_eq!(l2["data"]["checkins"].as_array().unwrap().len(), 0);
    let (st, _) = c
        .call(
            Method::DELETE,
            &format!("/api/v1/wellbeing/mood/{id}"),
            Some(&tok2),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = c
        .call(
            Method::DELETE,
            &format!("/api/v1/wellbeing/mood/{id}"),
            Some(&tok),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // a fresh user without any data has no score yet
    let (_, r2) = c.get("/api/v1/reports/weekly", &tok2).await;
    assert!(r2["data"]["wellbeing"]["score"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
async fn guest_access_is_opt_in_and_hands_out_the_sample_profile(pool: PgPool) {
    let off = Client::new(pool.clone()).await;
    let (st, _) = off
        .call(Method::POST, "/api/v1/auth/guest", None, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let mut cfg = Config::for_tests();
    cfg.guest_enabled = true;
    let c = Client::with_state(AppState::new(cfg, pool.clone()).await.unwrap());
    let (st, v) = c.call(Method::POST, "/api/v1/auth/guest", None, None).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let tok = v["data"]["access_token"].as_str().unwrap().to_string();
    assert!(v["data"]["notice"].as_str().unwrap().contains("24 jam"));
    let (_, p) = c.get("/api/v1/profile", &tok).await;
    assert_eq!(p["data"]["medical_conditions"], json!(["gerd"]));
    assert_eq!(p["data"]["allergies"], json!(["peanut"]));

    // each call is a separate account; password login is impossible for guests
    let (_, v2) = c.call(Method::POST, "/api/v1/auth/guest", None, None).await;
    assert_ne!(v["data"]["user"]["id"], v2["data"]["user"]["id"]);
    let email = v["data"]["user"]["email"].as_str().unwrap().to_string();
    let (st, _) = c
        .call(
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(json!({"email": email, "password": "apapun12345"})),
        )
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // cleanup picks up only guests older than the TTL
    assert!(db::users::expired_guest_ids(&pool, 24)
        .await
        .unwrap()
        .is_empty());
    sqlx::query(
        "UPDATE users SET created_at = now() - interval '30 hours' WHERE email LIKE 'guest-%'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        db::users::expired_guest_ids(&pool, 24).await.unwrap().len(),
        2
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn push_subscription_lifecycle_and_vapid_key(pool: PgPool) {
    // off: nothing to subscribe to
    let off = Client::new(pool.clone()).await;
    let (tok, _, _) = off.register("push@x.co").await;
    let (st, _) = off.get("/api/v1/push/vapid-key", &tok).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);

    // on: public example key pair from the web-push docs
    let mut cfg = Config::for_tests();
    cfg.vapid_private_key = Some("RS0WdYWWo1HajXg3NZR1olzCf31i-ZBGDkFyCs7j1jw".into());
    let c = Client::with_state(AppState::new(cfg, pool.clone()).await.unwrap());
    let (st, v) = c.get("/api/v1/push/vapid-key", &tok).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let key = v["data"]["public_key"].as_str().unwrap();
    assert!(key.starts_with('B') && key.len() > 80, "{key}"); // uncompressed P-256 point

    let good = json!({
        "endpoint": "https://push.example.com/send/abc123",
        "keys": {
            "p256dh": "BLn9b-VR0ca83knDNZ32dCHGyjJp-1riX9ZTN40MqV8K_LpQmLqxC_DoHvqvFXO_nGdAB4W9dogZb_sM-uV4JbY",
            "auth": "_ordMnz7uTCmrpBTeUV4Bw"
        }
    });
    let (st, _) = c.post("/api/v1/push/subscribe", &tok, good.clone()).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    // idempotent for the same endpoint
    let (st, _) = c.post("/api/v1/push/subscribe", &tok, good.clone()).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM push_subscriptions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);

    // garbage keys and non-https endpoints are rejected
    let bad = json!({"endpoint": "https://push.example.com/x", "keys": {"p256dh": "nope", "auth": "nope"}});
    let (st, _) = c.post("/api/v1/push/subscribe", &tok, bad).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let http = json!({"endpoint": "http://push.example.com/x", "keys": good["keys"].clone()});
    let (st, _) = c.post("/api/v1/push/subscribe", &tok, http).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // a reminder inside the window is found only for subscribed users
    let after = chrono::NaiveTime::from_hms_opt(11, 59, 0).unwrap();
    let upto = chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap();
    sqlx::query("INSERT INTO meal_reminders (id, user_id, slot, local_time, enabled) SELECT gen_random_uuid(), user_id, 'Siang', '12:00', true FROM push_subscriptions")
        .execute(&pool)
        .await
        .unwrap();
    let due = db::push::due_reminders(&pool, after, upto).await.unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].1, "Siang");
    assert!(db::push::due_reminders(&pool, upto, upto)
        .await
        .unwrap()
        .is_empty());

    // unsubscribe removes it and the reminder is no longer due
    let (st, _) = c
        .call(
            Method::DELETE,
            "/api/v1/push/subscribe",
            Some(&tok),
            Some(json!({"endpoint": "https://push.example.com/send/abc123"})),
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert!(db::push::due_reminders(&pool, after, upto)
        .await
        .unwrap()
        .is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn register_account_first_then_onboarding(pool: PgPool) {
    let c = Client::new(pool.clone()).await;
    // step 1: account only
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/register",
            None,
            Some(json!({"name": "Rara", "email": "rara@x.co", "password": "rahasia123"})),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert!(v["data"]["nutrition_targets"].is_null(), "no profile yet");
    let tok = v["data"]["access_token"].as_str().unwrap().to_string();

    // medical data without a body profile is refused (it belongs to onboarding)
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/register",
            None,
            Some(json!({"name": "X", "email": "x@x.co", "password": "rahasia123", "allergies": ["peanut"]})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // half a body profile names exactly the missing fields
    let (st, v) = c
        .call(
            Method::POST,
            "/api/v1/auth/register",
            None,
            Some(
                json!({"name": "Y", "email": "y@x.co", "password": "rahasia123", "height_cm": 170}),
            ),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let f = &v["error"]["fields"];
    assert!(
        f["birth_date"].is_string() && f["gender"].is_string() && f["height_cm"].is_null(),
        "{f}"
    );

    // step 2: onboarding fills the profile; targets appear
    let (st, v) = c
        .post(
            "/api/v1/profile/nutri-setup",
            &tok,
            json!({"height_cm": 160, "weight_kg": 52, "birth_date": "2005-06-01", "gender": "female",
                   "activity_level": "light", "medical_conditions": ["gerd"], "allergies": ["peanut"]}),
        )
        .await;
    assert!(st.is_success(), "{v}");
    let (_, p) = c.get("/api/v1/profile", &tok).await;
    assert_eq!(p["data"]["medical_conditions"], json!(["gerd"]));
    assert!(
        p["data"]["nutrition_targets"]["target_kcal"]
            .as_i64()
            .unwrap()
            > 0
    );

    // only the two valid sign-ups exist
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn rate_limit_uses_the_cloudflare_visitor_ip_behind_the_web_proxy(pool: PgPool) {
    let mut cfg = Config::for_tests();
    cfg.trust_proxy = true;
    cfg.auth_rate_limit_per_min = 2;
    let c = Client::with_state(AppState::new(cfg, pool).await.unwrap());
    // every request arrives through the Next.js proxy: same last X-Forwarded-For hop
    let login = |visitor: &'static str| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-forwarded-for", format!("{visitor}, 127.0.0.1"))
            .header("cf-connecting-ip", visitor)
            .body(Body::from(
                json!({"email": "nobody@x.co", "password": "salah123"}).to_string(),
            ))
            .unwrap()
    };
    assert_eq!(
        c.raw(login("203.0.113.7")).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        c.raw(login("203.0.113.7")).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        c.raw(login("203.0.113.7")).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    // a different visitor behind the same proxy has its own bucket
    assert_eq!(
        c.raw(login("198.51.100.9")).await.0,
        StatusCode::UNAUTHORIZED
    );
}

// ---- custom avoided foods --------------------------------------------------------------------

#[sqlx::test(migrations = "../../migrations")]
async fn avoided_foods_are_normalised_and_hide_matching_menus(pool: PgPool) {
    let w = world(&pool).await;
    let c = Client::new(pool.clone()).await;
    let (tok, _, _) = c.register("avoid@x.co").await;
    let (st, v) = c
        .call(
            Method::PUT,
            "/api/v1/profile/medical",
            Some(&tok),
            Some(json!({"medical_conditions": ["gerd"], "allergies": [], "avoid_foods": ["Ayam!", "ayam", "  ", "bayam"]})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["avoid_foods"], json!(["ayam", "bayam"]));
    let (_, v) = c.get("/api/v1/profile", &tok).await;
    assert_eq!(v["data"]["avoid_foods"], json!(["ayam", "bayam"]));
    assert_eq!(v["data"]["role"], "user");

    let vid: Uuid = sqlx::query_scalar("SELECT vendor_id FROM menus WHERE id = $1")
        .bind(w.ayam)
        .fetch_one(&pool)
        .await
        .unwrap();
    let (st, v) = c
        .get(
            &format!("/api/v1/lokamakan/vendors/{vid}?lat={}&lng={}", A.0, A.1),
            &tok,
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let menus = v["data"]["menus"].as_array().unwrap();
    let by_id = |id: Uuid| {
        menus
            .iter()
            .find(|m| m["menu_id"] == id.to_string())
            .unwrap()
    };
    assert_eq!(
        by_id(w.ayam)["medical_safe"],
        false,
        "\"Nasi Ayam Bakar\" names ayam"
    );
    // the peanut menu is not affected: the allergy was removed and it does not contain ayam
    assert_ne!(by_id(w.pecel)["medical_safe"], false);

    // omitting avoid_foods keeps the list; more than 15 is rejected
    let (_, v) = c
        .call(
            Method::PUT,
            "/api/v1/profile/medical",
            Some(&tok),
            Some(json!({"medical_conditions": [], "allergies": []})),
        )
        .await;
    assert_eq!(v["data"]["avoid_foods"], json!(["ayam", "bayam"]));
    let many: Vec<String> = (0..16).map(|i| format!("makanan{i}")).collect();
    let (st, v) = c
        .call(
            Method::PUT,
            "/api/v1/profile/medical",
            Some(&tok),
            Some(json!({"medical_conditions": [], "allergies": [], "avoid_foods": many})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v["error"]["fields"]["avoid_foods"].is_string());
}

// ---- admin panel -----------------------------------------------------------------------------

async fn admin_client(pool: PgPool, deploy_dir: Option<std::path::PathBuf>) -> Client {
    let mut cfg = Config::for_tests();
    cfg.admin_emails = vec!["boss@x.co".into()];
    cfg.deploy_dir = deploy_dir;
    Client::with_state(AppState::new(cfg, pool).await.unwrap())
}

#[sqlx::test(migrations = "../../migrations")]
async fn admin_routes_require_the_admin_role(pool: PgPool) {
    let c = admin_client(pool, None).await;
    let (admin, _, admin_id) = c.register("Boss@x.co").await;
    let (user, _, user_id) = c.register("user@x.co").await;

    assert_eq!(
        c.call(Method::GET, "/api/v1/admin/overview", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        c.get("/api/v1/admin/overview", &user).await.0,
        StatusCode::FORBIDDEN
    );
    let (st, v) = c.get("/api/v1/admin/overview", &admin).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["users"]["total"], 2);
    assert_eq!(v["data"]["users"]["admins"], 1);
    assert_eq!(v["data"]["daily"].as_array().unwrap().len(), 14);

    // ADMIN_EMAILS applies at sign-up (case-insensitive) and is visible to the client
    let (_, v) = c.get("/api/v1/profile", &admin).await;
    assert_eq!(v["data"]["role"], "admin");

    let (st, v) = c.get("/api/v1/admin/users?kind=admin", &admin).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["total"], 1);
    assert_eq!(v["data"]["items"][0]["email"], "boss@x.co");
    assert_eq!(
        c.get("/api/v1/admin/users?kind=nope", &admin).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // an admin cannot demote or delete themself
    let me = format!("/api/v1/admin/users/{admin_id}");
    assert_eq!(
        c.call(
            Method::PATCH,
            &me,
            Some(&admin),
            Some(json!({"role": "user"}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        c.call(Method::DELETE, &me, Some(&admin), None).await.0,
        StatusCode::CONFLICT
    );

    // promoting takes effect on the next request; demoting removes access immediately
    let other = format!("/api/v1/admin/users/{user_id}");
    let (st, v) = c
        .call(
            Method::PATCH,
            &other,
            Some(&admin),
            Some(json!({"role": "admin"})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["role"], "admin");
    assert_eq!(
        c.get("/api/v1/admin/overview", &user).await.0,
        StatusCode::OK
    );
    c.call(
        Method::PATCH,
        &other,
        Some(&admin),
        Some(json!({"role": "user"})),
    )
    .await;
    assert_eq!(
        c.get("/api/v1/admin/overview", &user).await.0,
        StatusCode::FORBIDDEN
    );

    let (st, _) = c.call(Method::DELETE, &other, Some(&admin), None).await;
    assert_eq!(st, StatusCode::OK);
    let (_, v) = c.get("/api/v1/admin/audit", &admin).await;
    let actions: Vec<&str> = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["user.delete", "user.role", "user.role"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn admin_edits_vendors_menus_tips_and_rules(pool: PgPool) {
    let w = world(&pool).await;
    let c = admin_client(pool.clone(), None).await;
    let (admin, _, _) = c.register("boss@x.co").await;
    let vid: Uuid = sqlx::query_scalar("SELECT vendor_id FROM menus WHERE id = $1")
        .bind(w.ayam)
        .fetch_one(&pool)
        .await
        .unwrap();

    let (st, v) = c.get("/api/v1/admin/vendors?q=bahari", &admin).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["total"], 1);
    assert_eq!(v["data"]["items"][0]["menus"], 4);

    let path = format!("/api/v1/admin/vendors/{vid}");
    let (st, v) = c
        .call(
            Method::PATCH,
            &path,
            Some(&admin),
            Some(json!({"verified": true, "category": "Warteg", "address": ""})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["verified"], true);
    assert_eq!(v["data"]["category"], "Warteg");
    assert!(v["data"]["address"].is_null(), "empty string clears");
    assert_eq!(
        c.call(
            Method::PATCH,
            &path,
            Some(&admin),
            Some(json!({"name": "  "}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let (st, v) = c
        .call(
            Method::PATCH,
            &format!("/api/v1/admin/menus/{}", w.ayam),
            Some(&admin),
            Some(json!({"price_idr": 17000, "is_available": false})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["price_idr"], 17000);
    assert_eq!(v["data"]["is_available"], false);
    let (_, v) = c.get(&path, &admin).await;
    assert_eq!(v["data"]["menu_items"].as_array().unwrap().len(), 4);

    // tips: create validates condition codes, edit merges
    let (st, v) = c
        .post("/api/v1/admin/tips", &admin, json!({"category": "Gizi Umum", "title": "Minum air", "body_md": "Cukup minum.", "relevant_conditions": ["zzz"]}))
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (st, v) = c
        .post("/api/v1/admin/tips", &admin, json!({"category": "Gizi Umum", "title": "Minum air", "body_md": "Cukup minum.", "relevant_conditions": ["gerd"]}))
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["data"]["read_seconds"], 30);
    let tip = v["data"]["id"].as_str().unwrap().to_string();
    let (st, v) = c
        .call(
            Method::PATCH,
            &format!("/api/v1/admin/tips/{tip}"),
            Some(&admin),
            Some(json!({"title": "Minum air putih"})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["title"], "Minum air putih");
    assert_eq!(v["data"]["relevant_conditions"], json!(["gerd"]));

    // rules: allergen rules stay exclude; an edit is applied to the running rule set at once
    let (_, v) = c.get("/api/v1/admin/guard-rules", &admin).await;
    let rules = v["data"].as_array().unwrap();
    let peanut = rules
        .iter()
        .find(|r| r["rule_key"] == "exclude_peanut")
        .unwrap();
    let (st, _) = c
        .call(
            Method::PATCH,
            &format!("/api/v1/admin/guard-rules/{}", peanut["id"]),
            Some(&admin),
            Some(json!({"action": "warn"})),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let spicy = rules
        .iter()
        .find(|r| r["rule_key"] == "avoid_spicy")
        .unwrap();
    let (st, v) = c
        .call(
            Method::PATCH,
            &format!("/api/v1/admin/guard-rules/{}", spicy["id"]),
            Some(&admin),
            Some(json!({"message": "Pedas bikin perih lambung."})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (_, v) = c
        .get(
            &format!("/api/v1/lokamakan/menus/{}", w.sambal_ayam),
            &admin,
        )
        .await;
    assert!(v.to_string().contains("Pedas bikin perih lambung."), "{v}");

    // bulk delete removes vendors and their menus
    let (st, v) = c
        .post(
            "/api/v1/admin/vendors/bulk-delete",
            &admin,
            json!({"ids": [vid]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["deleted"], 1);
    assert_eq!(c.get(&path, &admin).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
async fn deploy_requests_are_queued_for_the_updater(pool: PgPool) {
    let dir = std::env::temp_dir().join(format!("asupin-deploy-{}", Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("state")).unwrap();
    let c = admin_client(pool.clone(), Some(dir.clone())).await;
    let (admin, _, _) = c.register("boss@x.co").await;

    let (st, v) = c.get("/api/v1/admin/system", &admin).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["deploy"]["enabled"], true);
    assert!(v["data"]["deploy"]["job"].is_null());

    // branches must come from the updater's list
    let (st, _) = c
        .post(
            "/api/v1/admin/deploy",
            &admin,
            json!({"target": "fe", "fe_branch": "main"}),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    std::fs::write(
        dir.join("state/branches.json"),
        json!({"fe": [{"name": "main", "commit": "aaa"}], "be": [{"name": "main", "commit": "bbb"}],
               "repos": {"fe": "o/fe", "be": "o/be"}})
        .to_string(),
    )
    .unwrap();
    let (st, v) = c
        .post(
            "/api/v1/admin/deploy",
            &admin,
            json!({"target": "both", "fe_branch": "main"}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "be_branch missing: {v}"
    );
    let (st, v) = c
        .post(
            "/api/v1/admin/deploy",
            &admin,
            json!({"target": "both", "fe_branch": "main", "be_branch": "main"}),
        )
        .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{v}");
    let id = v["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["data"]["state"], "queued");
    assert_eq!(v["data"]["steps"].as_array().unwrap().len(), 8);
    assert!(dir.join("requests").join(&id).exists());
    assert!(dir.join("jobs").join(format!("{id}.json")).exists());

    // one job at a time
    let (st, _) = c
        .post(
            "/api/v1/admin/deploy/rollback",
            &admin,
            json!({"target": "fe"}),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    std::fs::create_dir_all(dir.join("logs")).unwrap();
    std::fs::write(
        dir.join("logs").join(format!("{id}.log")),
        "baris 1\nbaris 2\n",
    )
    .unwrap();
    let (st, v) = c
        .get(&format!("/api/v1/admin/deploy/jobs/{id}/log"), &admin)
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["lines"], json!(["baris 1", "baris 2"]));
    assert_eq!(
        c.get("/api/v1/admin/deploy/jobs/..%2F..%2Fetc/log", &admin)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let (_, v) = c.get("/api/v1/admin/system", &admin).await;
    assert_eq!(v["data"]["deploy"]["job"]["id"], id);
    assert_eq!(v["data"]["deploy"]["repos"]["fe"], "o/fe");
    let _ = std::fs::remove_dir_all(&dir);

    // without the updater the page is read-only (same admin token, server without DEPLOY_DIR)
    let c = admin_client(pool, None).await;
    let (_, v) = c.get("/api/v1/admin/system", &admin).await;
    assert_eq!(v["data"]["deploy"]["enabled"], false);
    let (st, _) = c
        .post("/api/v1/admin/deploy/branches", &admin, json!({}))
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
}

#[sqlx::test(migrations = "../../migrations")]
async fn food_search_finds_dishes_before_raw_ingredients_and_applies_guard(pool: PgPool) {
    food(&pool, "Soto ayam", &["high_sodium"], Some("soto_ayam")).await;
    food(&pool, "Ayam goreng", &["fried"], Some("ayam_goreng")).await;
    food(&pool, "Ayam potong mentah", &[], None).await;
    food(
        &pool,
        "Sambal terasi",
        &["spicy", "contains_seafood"],
        Some("sambal_terasi"),
    )
    .await;
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("search@x.co").await; // GERD + peanut

    let (st, v) = c.get("/api/v1/foods/search?q=ayam", &tok).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let names: Vec<&str> = v["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert_eq!(
        names[2], "Ayam potong mentah",
        "raw ingredients come last: {names:?}"
    );
    assert_eq!(
        c.get("/api/v1/foods/search?q=a", &tok).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let (_, v) = c.get("/api/v1/foods/search?q=sambal", &tok).await;
    let item = &v["data"]["items"][0];
    assert_eq!(item["name"], "Sambal terasi");
    assert_eq!(item["per_100g"]["calories"], 200);
    assert_eq!(item["medical_warnings"][0]["rule_key"], "avoid_spicy");
    assert_eq!(
        c.call(Method::GET, "/api/v1/foods/search?q=sambal", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn meal_slot_and_kind_are_chosen_separately_and_reset_to_auto(pool: PgPool) {
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("slot@x.co").await;
    let nutrition = json!({"calories": 420, "protein_g": 20, "carbs_g": 50, "fat_g": 12});

    // Nothing chosen: both stay null so the client derives them.
    let (st, v) = c
        .post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "Nasi ayam", "nutrition": nutrition}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert!(v["data"]["log"]["meal_slot"].is_null());
    assert!(v["data"]["log"]["meal_kind"].is_null());

    // A snack eaten at lunchtime: the slot and the kind are independent.
    let (st, v) = c
        .post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "Pisang goreng", "nutrition": nutrition,
                   "meal_slot": "siang", "meal_kind": "camilan"}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["data"]["log"]["meal_slot"], "siang");
    assert_eq!(v["data"]["log"]["meal_kind"], "camilan");
    let id = v["data"]["log"]["id"].as_str().unwrap().to_string();

    // `auto` on create means "derive", same as omitting it.
    let (st, v) = c
        .post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "Soto", "nutrition": nutrition,
                   "meal_slot": "auto", "meal_kind": "auto"}),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert!(v["data"]["log"]["meal_slot"].is_null());

    // Patch: omitted = unchanged, `auto` = back to derived, a value = set.
    let url = format!("/api/v1/tracker/logs/{id}");
    let (st, v) = c
        .call(Method::PATCH, &url, Some(&tok), Some(json!({"title": "Pisang goreng 2"})))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["log"]["meal_slot"], "siang");
    assert_eq!(v["data"]["log"]["meal_kind"], "camilan");
    let (st, v) = c
        .call(Method::PATCH, &url, Some(&tok), Some(json!({"meal_slot": "auto", "meal_kind": "berat"})))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v["data"]["log"]["meal_slot"].is_null());
    assert_eq!(v["data"]["log"]["meal_kind"], "berat");

    // Unknown values are refused.
    let (st, _) = c
        .post(
            "/api/v1/tracker/log",
            &tok,
            json!({"source": "manual", "title": "X", "nutrition": nutrition, "meal_slot": "subuh"}),
        )
        .await;
    assert!(st.is_client_error());
}

#[sqlx::test(migrations = "../../migrations")]
async fn budget_stays_marked_default_until_the_user_sets_it(pool: PgPool) {
    let c = Client::new(pool).await;
    let (tok, _, _) = c.register("budget@x.co").await;

    // Registration never asks for a budget: it is the Rp30.000 default and is reported as such.
    let (_, v) = c.get("/api/v1/dashboard/summary", &tok).await;
    assert_eq!(v["data"]["budget"]["daily_budget_idr"], 30000);
    assert_eq!(v["data"]["budget"]["is_default"], true);
    let (_, v) = c.get("/api/v1/profile", &tok).await;
    assert_eq!(v["data"]["daily_budget_set"], false);

    // Saving other profile fields does not turn the default into a chosen budget.
    let (st, v) = c
        .call(Method::PATCH, "/api/v1/profile", Some(&tok), Some(json!({"weight_kg": 66})))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["daily_budget_set"], false);

    // Choosing one does, even when it equals the default.
    let (st, v) = c
        .call(Method::PATCH, "/api/v1/profile", Some(&tok), Some(json!({"daily_budget_idr": 30000})))
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["data"]["daily_budget_set"], true);
    let (_, v) = c.get("/api/v1/dashboard/summary", &tok).await;
    assert_eq!(v["data"]["budget"]["is_default"], false);
}
