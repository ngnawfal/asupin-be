//! Area coverage: turning raw map data (OpenStreetMap, CSV) into vendor candidates with
//! *estimated* menus. Pure functions only; HTTP and SQL live in `api` and `db`.
//!
//! Estimated menus are composed from foods in our own nutrition table, so nutrition and Medical
//! Guard tags are grounded, but the composition and price are a guess for the vendor type and are
//! therefore never reported as verified-safe (see `medical::assess_estimated_menu`).

use serde_json::{json, Value};

/// Kinds of vendor we can estimate a menu for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archetype {
    /// Warteg / warung makan / rumah makan: rice with side dishes.
    Warung,
    Penyetan,
    AyamGeprek,
    Bakso,
    Soto,
    MieAyam,
    Padang,
    NasiGoreng,
    Seafood,
    Pecel,
    Bubur,
    Sate,
    Seblak,
    /// General restaurant / eatery whose exact dishes are unknown: represented honestly by
    /// the restaurant's own name and an estimated meal price.
    Restoran,
}

#[derive(Debug, Clone, Copy)]
pub struct MenuTemplate {
    pub name: &'static str,
    /// Typical upper-end price in Rupiah (used for budget filtering, so it errs on the high side).
    pub price_idr: i64,
    /// `(food name in the nutrition table, grams)`.
    pub components: &'static [(&'static str, f32)],
}

const WARUNG: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Nasi + Ayam Goreng + Tumis Kangkung",
        price_idr: 15_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ayam goreng", 80.0),
            ("Tumis kangkung", 80.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Ayam Bakar + Lalapan",
        price_idr: 16_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ayam bakar", 90.0),
            ("Sayuran rebus (lalap)", 60.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Telur Dadar + Tumis Buncis",
        price_idr: 11_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Telur dadar", 60.0),
            ("Tumis buncis", 80.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Orek Tempe + Tahu + Sayur",
        price_idr: 9_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Orek tempe", 50.0),
            ("Tahu goreng", 50.0),
            ("Tumis kangkung", 80.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Telur Rebus + Sayur Bayam",
        price_idr: 10_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Telur rebus", 55.0),
            ("Sayur bayam bening", 150.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Lele Goreng + Lalapan",
        price_idr: 15_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ikan lele goreng", 90.0),
            ("Sayuran rebus (lalap)", 60.0),
        ],
    },
];

const PENYETAN: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Ayam Penyet + Nasi + Sambal",
        price_idr: 16_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ayam goreng", 90.0),
            ("Sambal terasi", 15.0),
            ("Sayuran rebus (lalap)", 50.0),
        ],
    },
    MenuTemplate {
        name: "Lele Penyet + Nasi + Sambal",
        price_idr: 15_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ikan lele goreng", 90.0),
            ("Sambal terasi", 15.0),
            ("Sayuran rebus (lalap)", 50.0),
        ],
    },
    MenuTemplate {
        name: "Tempe Tahu Penyet + Nasi",
        price_idr: 11_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Tempe goreng", 40.0),
            ("Tahu goreng", 50.0),
            ("Sambal bawang", 15.0),
        ],
    },
    MenuTemplate {
        name: "Telur Penyet + Nasi",
        price_idr: 12_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Telur ceplok", 55.0),
            ("Sambal bawang", 15.0),
            ("Sayuran rebus (lalap)", 50.0),
        ],
    },
];

const AYAM_GEPREK: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Nasi + Ayam Geprek",
        price_idr: 15_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ayam geprek", 120.0),
            ("Sambal bawang", 15.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Ayam Geprek + Tahu",
        price_idr: 17_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ayam geprek", 120.0),
            ("Tahu goreng", 50.0),
        ],
    },
];

const BAKSO: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Bakso Sapi Mie Kuning",
        price_idr: 14_000,
        components: &[
            ("Bakso sapi", 100.0),
            ("Mie kuning rebus", 100.0),
            ("Kuah soto", 200.0),
        ],
    },
    MenuTemplate {
        name: "Bakso Bihun",
        price_idr: 14_000,
        components: &[
            ("Bakso sapi", 100.0),
            ("Bihun goreng", 80.0),
            ("Kuah soto", 200.0),
        ],
    },
];

const SOTO: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Soto Ayam + Nasi",
        price_idr: 13_000,
        components: &[
            ("Kuah soto", 200.0),
            ("Ayam suwir", 40.0),
            ("Nasi putih", 150.0),
        ],
    },
    MenuTemplate {
        name: "Soto Ayam + Nasi + Telur Rebus",
        price_idr: 16_000,
        components: &[
            ("Kuah soto", 200.0),
            ("Ayam suwir", 40.0),
            ("Nasi putih", 150.0),
            ("Telur rebus", 55.0),
        ],
    },
];

const MIE_AYAM: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Mie Ayam Suwir",
        price_idr: 13_000,
        components: &[
            ("Mie kuning rebus", 150.0),
            ("Ayam suwir", 50.0),
            ("Kuah soto", 200.0),
        ],
    },
    MenuTemplate {
        name: "Mie Ayam Bakso",
        price_idr: 16_000,
        components: &[
            ("Mie kuning rebus", 150.0),
            ("Ayam suwir", 50.0),
            ("Bakso sapi", 60.0),
            ("Kuah soto", 200.0),
        ],
    },
];

const PADANG: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Nasi Padang + Ayam Bakar + Sayur",
        price_idr: 18_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ayam bakar", 90.0),
            ("Sayur lodeh", 100.0),
        ],
    },
    MenuTemplate {
        name: "Nasi Padang + Telur Balado + Terong",
        price_idr: 14_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Telur balado", 60.0),
            ("Terong balado", 70.0),
        ],
    },
    MenuTemplate {
        name: "Nasi Padang + Daging Semur",
        price_idr: 20_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Semur daging sapi", 80.0),
            ("Sayuran rebus (lalap)", 60.0),
        ],
    },
];

const NASI_GORENG: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Nasi Goreng Telur",
        price_idr: 15_000,
        components: &[
            ("Nasi putih", 180.0),
            ("Telur ceplok", 55.0),
            ("Kerupuk putih", 15.0),
        ],
    },
    MenuTemplate {
        name: "Bihun Goreng Ayam Telur",
        price_idr: 15_000,
        components: &[
            ("Bihun goreng", 150.0),
            ("Ayam suwir", 40.0),
            ("Telur dadar", 55.0),
        ],
    },
];

const SEAFOOD: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Nasi + Ikan Nila Goreng + Lalapan",
        price_idr: 18_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Ikan nila goreng", 100.0),
            ("Sambal terasi", 15.0),
            ("Sayuran rebus (lalap)", 60.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Cumi Goreng Tepung",
        price_idr: 20_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Cumi goreng tepung", 90.0),
            ("Sambal bawang", 15.0),
        ],
    },
    MenuTemplate {
        name: "Nasi + Udang Goreng Tepung",
        price_idr: 20_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Udang goreng tepung", 90.0),
            ("Sambal bawang", 15.0),
        ],
    },
];

const PECEL: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Nasi Pecel + Tempe Tahu",
        price_idr: 12_000,
        components: &[
            ("Nasi putih", 150.0),
            ("Sayuran rebus (lalap)", 100.0),
            ("Sambal pecel kacang", 30.0),
            ("Tempe goreng", 40.0),
            ("Tahu goreng", 50.0),
        ],
    },
    MenuTemplate {
        name: "Lontong Pecel + Telur Rebus",
        price_idr: 13_000,
        components: &[
            ("Lontong", 150.0),
            ("Sayuran rebus (lalap)", 100.0),
            ("Sambal pecel kacang", 30.0),
            ("Telur rebus", 55.0),
        ],
    },
];

const BUBUR: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Bubur Ayam Suwir",
        price_idr: 12_000,
        components: &[
            ("Bubur nasi", 250.0),
            ("Ayam suwir", 45.0),
            ("Kerupuk putih", 15.0),
        ],
    },
    MenuTemplate {
        name: "Bubur Ayam + Telur Rebus",
        price_idr: 15_000,
        components: &[
            ("Bubur nasi", 250.0),
            ("Ayam suwir", 45.0),
            ("Telur rebus", 55.0),
        ],
    },
];

const SATE: &[MenuTemplate] = &[
    MenuTemplate {
        name: "Sate Ayam + Lontong",
        price_idr: 18_000,
        components: &[
            ("Ayam bakar", 90.0),
            ("Lontong", 150.0),
            ("Sambal pecel kacang", 30.0),
        ],
    },
    MenuTemplate {
        name: "Sate Ayam + Nasi",
        price_idr: 18_000,
        components: &[
            ("Ayam bakar", 90.0),
            ("Nasi putih", 150.0),
            ("Sambal pecel kacang", 30.0),
        ],
    },
];

const SEBLAK: &[MenuTemplate] = &[MenuTemplate {
    name: "Seblak Komplit",
    price_idr: 14_000,
    components: &[
        ("Mie kuning rebus", 100.0),
        ("Telur rebus", 55.0),
        ("Kerupuk putih", 30.0),
        ("Sambal bawang", 20.0),
    ],
}];

/// Single honest place-level estimate for general restaurants whose exact menu is unknown.
/// At import time, `db::coverage` labels this entry with the restaurant's own name and uses
/// Google Maps `price_range` when available.
const RESTORAN: &[MenuTemplate] = &[MenuTemplate {
    name: "Estimasi Menu Utama",
    price_idr: 18_000,
    components: &[
        ("Nasi putih", 150.0),
        ("Ayam bakar", 80.0),
        ("Sayuran rebus (lalap)", 60.0),
    ],
}];

impl Archetype {
    /// True when we don't know the place's exact dish, so the card should show the restaurant's
    /// own name instead of inventing a specific menu item.
    pub fn uses_place_name(self) -> bool {
        matches!(self, Archetype::Restoran)
    }

    /// Value of the `vendor_type` database enum.
    pub fn vendor_type(self) -> &'static str {
        match self {
            Archetype::Warung | Archetype::Padang | Archetype::Pecel | Archetype::Restoran => {
                "warung_makan"
            }
            Archetype::Penyetan | Archetype::AyamGeprek => "penyetan",
            Archetype::Bakso
            | Archetype::Soto
            | Archetype::MieAyam
            | Archetype::NasiGoreng
            | Archetype::Seafood
            | Archetype::Bubur
            | Archetype::Sate
            | Archetype::Seblak => "lainnya",
        }
    }

    pub fn menus(self) -> &'static [MenuTemplate] {
        match self {
            Archetype::Warung => WARUNG,
            Archetype::Penyetan => PENYETAN,
            Archetype::AyamGeprek => AYAM_GEPREK,
            Archetype::Bakso => BAKSO,
            Archetype::Soto => SOTO,
            Archetype::MieAyam => MIE_AYAM,
            Archetype::Padang => PADANG,
            Archetype::NasiGoreng => NASI_GORENG,
            Archetype::Seafood => SEAFOOD,
            Archetype::Pecel => PECEL,
            Archetype::Bubur => BUBUR,
            Archetype::Sate => SATE,
            Archetype::Seblak => SEBLAK,
            Archetype::Restoran => RESTORAN,
        }
    }
}

/// Names/hints that mean "not a main-meal eatery we can model": pure drink/coffee/dessert shops,
/// non-Indonesian chains, hotels, bars.
const EXCLUDE: &[&str] = &[
    "kfc",
    "mcdonald",
    "pizza",
    "burger",
    "starbucks",
    "kopi",
    "coffee",
    "kedai kopi",
    "bakery",
    "toko roti",
    "roti ",
    "sushi",
    "donut",
    "dunkin",
    "j.co",
    "martabak",
    "terang bulan",
    "wedang",
    "ronde",
    "susu",
    "ice cream",
    "es krim",
    "juice",
    "jus ",
    "boba",
    "tea house",
    "hotel",
    "angkringan kopi",
    "molen",
    "warung makanan kecil",
    "toko kue",
    "cake",
    "pastry",
    "toko kelontong",
    "minimarket",
    "supermarket",
    "indomaret",
    "alfamart",
    "apotek",
];

fn has_bar_hint(hints: &str) -> bool {
    hints
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "bar" || w == "pub" || w == "lounge")
}

/// Picks the vendor archetype from its name and Google Maps categories; bare OSM `cuisine=indonesian`
/// without a food keyword in the name still returns `None`.
pub fn classify(name: &str, hints: &str) -> Option<Archetype> {
    let n = name.to_lowercase();
    let h = hints.to_lowercase();
    let both = format!("{n} {h}");
    if EXCLUDE.iter().any(|x| both.contains(x)) || has_bar_hint(&h) {
        return None;
    }
    // Pure cafes (without "resto" or "rumah makan" or "warung") are excluded.
    if (both.contains("cafe") || both.contains("café") || both.contains("kafe"))
        && !both.contains("resto")
        && !both.contains("rumah makan")
        && !both.contains("warung")
    {
        return None;
    }
    let has_any = |text: &str, words: &[&str]| words.iter().any(|w| text.contains(w));

    // 1. Specific dish / cuisine matches (name or Google Maps category).
    if has_any(&both, &["seblak"]) {
        return Some(Archetype::Seblak);
    }
    if has_any(&both, &["padang", "minang"]) {
        return Some(Archetype::Padang);
    }
    if has_any(
        &both,
        &["seafood", "ikan bakar", "ikan goreng", "pemancingan"],
    ) {
        return Some(Archetype::Seafood);
    }
    if has_any(
        &both,
        &["geprek", "fried chicken", "ayam krispi", "ayam crispy"],
    ) {
        return Some(Archetype::AyamGeprek);
    }
    if has_any(&both, &["penyet", "lalapan", "pecel lele"]) {
        return Some(Archetype::Penyetan);
    }
    if has_any(
        &both,
        &["pecel", "gado-gado", "gado gado", "lotek", "ketoprak"],
    ) {
        return Some(Archetype::Pecel);
    }
    if has_any(
        &both,
        &[
            "nasi goreng",
            "nasgor",
            "kwetiau",
            "mie goreng",
            "mi goreng",
        ],
    ) {
        return Some(Archetype::NasiGoreng);
    }
    if has_any(&both, &["sate", "satay"]) {
        return Some(Archetype::Sate);
    }
    if has_any(&both, &["bubur"]) {
        return Some(Archetype::Bubur);
    }
    if has_any(&both, &["bakso", "baso"]) {
        return Some(Archetype::Bakso);
    }
    if has_any(
        &both,
        &["mie ayam", "mi ayam", "bakmi", "bakmie", "bakmi jowo"],
    ) {
        return Some(Archetype::MieAyam);
    }
    if has_any(&both, &["soto"]) {
        return Some(Archetype::Soto);
    }

    // 2. General warung / warteg / rumah makan names.
    if has_any(
        &n,
        &[
            "warteg",
            "warung",
            "rumah makan",
            "rm ",
            "depot",
            "nasi",
            "kantin",
            "katering",
            "catering",
            "ayam bakar",
            "ayam goreng",
            "ayam kremes",
            "kedai makan",
            "dapur",
        ],
    ) {
        return Some(Archetype::Warung);
    }

    // 3. Google Maps categories (warung / Indonesian restaurant / general restaurant).
    if has_any(
        &h,
        &[
            "warung makan",
            "rumah makan",
            "warteg",
            "warung nasi",
            "indonesian restaurant",
            "restoran indonesia",
            "restoran jawa",
            "javanese restaurant",
            "restoran sunda",
            "sundanese restaurant",
        ],
    ) {
        return Some(Archetype::Warung);
    }
    if has_any(
        &h,
        &[
            "restoran keluarga",
            "family restaurant",
            "restoran nusantara",
            "restoran ayam",
            "chicken restaurant",
            "kedai sarapan",
            "breakfast restaurant",
            "lunch restaurant",
            "diner",
            "food court",
            "pujasera",
            "kafetaria",
            "kedai",
            "restoran",
            "restaurant",
        ],
    ) {
        return Some(Archetype::Restoran);
    }
    None
}

/// A map place ready to be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lng: f64,
    pub address: Option<String>,
    pub archetype: Archetype,
    pub open_hours: Value,
    /// Stable id inside the source, e.g. `node/123`.
    pub source_ref: String,
    /// Google Maps hex feature id (`0x...:0x...`) when available, used to fetch the hero photo.
    pub data_id: Option<String>,
    /// Direct Google Maps link when the source has one.
    pub maps_url: Option<String>,
    /// Card extras the source may supply (Google Maps imports only).
    pub photo_url: Option<String>,
    pub rating: Option<f32>,
    pub reviews_count: Option<i32>,
    pub price_range: Option<String>,
    pub category: Option<String>,
    pub description: Option<String>,
}

impl Place {
    /// A place with only the fields every source provides.
    pub fn new(name: String, lat: f64, lng: f64, archetype: Archetype, source_ref: String) -> Self {
        Self {
            name,
            lat,
            lng,
            address: None,
            archetype,
            open_hours: default_hours(),
            source_ref,
            data_id: None,
            maps_url: None,
            photo_url: None,
            rating: None,
            reviews_count: None,
            price_range: None,
            category: None,
            description: None,
        }
    }

    /// Parses a Google Maps price bucket (e.g. `"Rp1–25.000"`, `"Rp 25–50 rb"`) into a midpoint
    /// estimate in Rupiah.
    pub fn estimated_price_idr(&self) -> Option<i64> {
        parse_price_range_idr(self.price_range.as_deref()?)
    }
}

/// Parses Indonesian Rupiah range strings like `"Rp1–25.000"` or `"Rp 25–50 rb"` into a realistic
/// midpoint in Rupiah (clamped to Rp5.000–Rp150.000).
pub fn parse_price_range_idr(s: &str) -> Option<i64> {
    let low = s.to_lowercase();
    let is_rb = low.contains("rb") || low.contains("ribu");
    let mut nums: Vec<i64> = Vec::new();
    let mut cur = String::new();
    for ch in low.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if ch == '.' || ch == ',' {
            // thousand separator inside a number
        } else if !cur.is_empty() {
            if let Ok(n) = cur.parse::<i64>() {
                nums.push(n);
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        if let Ok(n) = cur.parse::<i64>() {
            nums.push(n);
        }
    }
    if nums.is_empty() {
        return None;
    }
    let scale = |n: i64| -> i64 {
        if is_rb || n < 1_000 {
            n * 1_000
        } else {
            n
        }
    };
    let est = match nums.as_slice() {
        [a] => scale(*a),
        [a, b, ..] => {
            let lo = scale(*a);
            let hi = scale(*b);
            if lo <= 2_000 && hi >= 15_000 {
                // Google's lowest bucket is "Rp1–25.000" -> typical meal is ~Rp15.000
                (hi * 6) / 10
            } else {
                (lo + hi) / 2
            }
        }
        [] => return None,
    };
    Some(est.clamp(5_000, 150_000))
}

/// Extracts the first real Google Maps place photo URL (`grass-cs`, `gps-cs-s`, `gps-proxy`, `p/`)
/// from a `/maps/preview/place` response, skipping user avatars (`/a/`, `/a-/`, `/ogw/`).
pub fn extract_google_photo_url(raw: &str) -> Option<String> {
    let prefixes = [
        "https://lh3.googleusercontent.com/grass-cs/",
        "https://lh5.googleusercontent.com/grass-cs/",
        "https://lh3.googleusercontent.com/gps-cs-s/",
        "https://lh5.googleusercontent.com/gps-cs-s/",
        "https://lh3.googleusercontent.com/gps-proxy/",
        "https://lh5.googleusercontent.com/gps-proxy/",
        "https://lh5.googleusercontent.com/p/",
        "https://lh3.googleusercontent.com/p/",
    ];
    for prefix in prefixes {
        if let Some(start) = raw.find(prefix) {
            let tail = &raw[start..];
            let end = tail
                .find(|c: char| {
                    matches!(c, '"' | '\'' | '\\' | '<' | '>' | ')' | ' ' | '\n' | '\r')
                })
                .unwrap_or(tail.len());
            let mut url = tail[..end].to_string();
            if url.len() <= prefix.len() + 4 {
                continue;
            }
            if !url.contains("=w") && !url.contains("=s") {
                url.push_str("=w600-h400-k-no");
            }
            return Some(url);
        }
    }
    None
}

/// Overpass QL for eating places around a point (radius in metres).
pub fn overpass_query(lat: f64, lng: f64, radius_m: u32) -> String {
    let filter = r#"["amenity"~"^(restaurant|fast_food|food_court|canteen)$"]"#;
    format!(
        "[out:json][timeout:25];(node(around:{radius_m},{lat:.6},{lng:.6}){filter};way(around:{radius_m},{lat:.6},{lng:.6}){filter};);out center tags 500;"
    )
}

fn tag<'a>(tags: &'a Value, key: &str) -> Option<&'a str> {
    tags.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Parses an Overpass JSON response. Unnamed, unclassifiable or out-of-range places are dropped.
pub fn parse_overpass(v: &Value) -> Vec<Place> {
    let Some(elements) = v.get("elements").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    elements
        .iter()
        .filter_map(|e| {
            let tags = e.get("tags")?;
            let name = tag(tags, "name")?.to_string();
            let (lat, lng) = match (e.get("lat"), e.get("lon")) {
                (Some(a), Some(b)) => (a.as_f64()?, b.as_f64()?),
                _ => {
                    let c = e.get("center")?;
                    (c.get("lat")?.as_f64()?, c.get("lon")?.as_f64()?)
                }
            };
            if !valid_coordinates(lat, lng) {
                return None;
            }
            // amenity is deliberately left out: "indonesian" + "restaurant" would spell the
            // Google category "indonesian restaurant" and defeat the stricter OSM rule
            let hints = [tag(tags, "cuisine"), tag(tags, "description")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            let archetype = classify(&name, &hints)?;
            let source_ref = format!("{}/{}", e.get("type")?.as_str()?, e.get("id")?.as_i64()?);
            if !seen.insert(source_ref.clone()) {
                return None;
            }
            let address = {
                let parts: Vec<&str> = ["addr:street", "addr:housenumber", "addr:city"]
                    .iter()
                    .filter_map(|k| tag(tags, k))
                    .collect();
                (!parts.is_empty()).then(|| parts.join(" "))
            };
            let open_hours = tag(tags, "opening_hours")
                .and_then(parse_opening_hours)
                .unwrap_or_else(default_hours);
            Some(Place {
                name,
                lat,
                lng,
                address,
                archetype,
                open_hours,
                source_ref,
                data_id: None,
                maps_url: None,
                photo_url: tag(tags, "image").map(str::to_string),
                rating: None,
                reviews_count: None,
                price_range: None,
                category: tag(tags, "cuisine").map(str::to_string),
                description: tag(tags, "description").map(str::to_string),
            })
        })
        .collect()
}

/// Indonesia bounding box (same limits the API enforces for user locations).
pub fn valid_coordinates(lat: f64, lng: f64) -> bool {
    (-11.0..=6.0).contains(&lat) && (95.0..=141.0).contains(&lng)
}

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const OSM_DAYS: [&str; 7] = ["mo", "tu", "we", "th", "fr", "sa", "su"];

/// Typical warung hours, used when the source has none. This is an assumption, like the menus.
pub fn default_hours() -> Value {
    hours_for(&[0, 1, 2, 3, 4, 5, 6], &[("07:00", "21:00")])
}

fn hours_for(days: &[usize], ranges: &[(&str, &str)]) -> Value {
    let mut m = serde_json::Map::new();
    for &d in days {
        m.insert(
            DAYS[d].into(),
            json!(ranges
                .iter()
                .map(|(a, b)| json!([a, b]))
                .collect::<Vec<_>>()),
        );
    }
    Value::Object(m)
}

fn day_index(s: &str) -> Option<usize> {
    OSM_DAYS.iter().position(|d| *d == s.trim().to_lowercase())
}

fn clock(s: &str) -> Option<String> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// Parses the common OSM `opening_hours` shapes: `24/7`, `HH:MM-HH:MM`, `Mo-Su 07:00-21:00`,
/// `Mo-Fr 08:00-17:00; Sa 08:00-12:00`, several ranges with commas. Anything else → `None`.
pub fn parse_opening_hours(s: &str) -> Option<Value> {
    let s = s.trim();
    if s == "24/7" {
        return Some(hours_for(&[0, 1, 2, 3, 4, 5, 6], &[("00:00", "24:00")]));
    }
    let mut out = serde_json::Map::new();
    for rule in s.split(';').map(str::trim).filter(|r| !r.is_empty()) {
        let (days_part, times_part) = match rule.find(|c: char| c.is_ascii_digit()) {
            Some(0) => ("", rule),
            Some(i) => (rule[..i].trim(), rule[i..].trim()),
            None => return None,
        };
        let mut days: Vec<usize> = Vec::new();
        if days_part.is_empty() {
            days.extend(0..7);
        } else {
            for item in days_part
                .split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
            {
                match item.split_once('-') {
                    Some((a, b)) => {
                        let (a, b) = (day_index(a)?, day_index(b)?);
                        let mut d = a;
                        loop {
                            days.push(d);
                            if d == b {
                                break;
                            }
                            d = (d + 1) % 7;
                        }
                    }
                    None => days.push(day_index(item)?),
                }
            }
        }
        let mut ranges: Vec<(String, String)> = Vec::new();
        for r in times_part.split(',') {
            let (a, b) = r.trim().split_once('-')?;
            ranges.push((clock(a)?, clock(b)?));
        }
        let r: Vec<(&str, &str)> = ranges
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        if let Value::Object(m) = hours_for(&days, &r) {
            out.extend(m);
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// `"-6.98,110.41"`, `"-6.98 110.41"` or a JSON object with latitude/longitude keys.
pub fn parse_coordinates(s: &str) -> Option<(f64, f64)> {
    let s = s.trim();
    if s.starts_with('{') {
        let v: Value = serde_json::from_str(s).ok()?;
        let get = |k: &[&str]| k.iter().find_map(|k| v.get(*k)).and_then(Value::as_f64);
        return Some((
            get(&["latitude", "lat"])?,
            get(&["longitude", "lng", "lon"])?,
        ));
    }
    let mut it = s
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty());
    let (a, b) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    Some((a, b))
}

/// Coarse map cell (~2.2 km) used to remember which areas were already discovered.
pub fn cell_key(lat: f64, lng: f64) -> String {
    format!("{:.0}:{:.0}", (lat / 0.02).floor(), (lng / 0.02).floor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_indonesian_eateries_and_skips_what_we_cannot_model() {
        assert_eq!(classify("Warteg Bahari", ""), Some(Archetype::Warung));
        assert_eq!(
            classify("Rumah Makan Siliwangi", "restaurant"),
            Some(Archetype::Warung)
        );
        assert_eq!(
            classify("Ayam Geprek Bensu", ""),
            Some(Archetype::AyamGeprek)
        );
        assert_eq!(
            classify("SAHA Fried Chicken", "Kedai Sarapan"),
            Some(Archetype::AyamGeprek)
        );
        assert_eq!(classify("Pecel Lele Lela", ""), Some(Archetype::Penyetan));
        assert_eq!(classify("Bakso Solo Pak Min", ""), Some(Archetype::Bakso));
        assert_eq!(classify("Bakmi Jowo Pak Yit", ""), Some(Archetype::MieAyam));
        assert_eq!(classify("Soto Pak No", ""), Some(Archetype::Soto));
        assert_eq!(
            classify("Rumah Makan Padang Mutiara Baru", "Rumah Makan"),
            Some(Archetype::Padang)
        );
        assert_eq!(
            classify("Nasi Goreng Ortega", "Restoran Nasi Goreng"),
            Some(Archetype::NasiGoreng)
        );
        assert_eq!(
            classify("Shanji", "Restoran Seafood"),
            Some(Archetype::Seafood)
        );
        assert_eq!(classify("Nasi Pecel Bu Tin", ""), Some(Archetype::Pecel));
        assert_eq!(classify("Bubur Ayam Jakarta", ""), Some(Archetype::Bubur));
        assert_eq!(
            classify("Warung Sate & Gule Mbak Ida", "Restoran Sate"),
            Some(Archetype::Sate)
        );
        assert_eq!(
            classify("Omah Lombok Kudus", "Restoran"),
            Some(Archetype::Restoran)
        );
        // a bare OSM cuisine hint alone never justifies inventing a menu
        assert_eq!(classify("Mitra Makan", "indonesian"), None);
        assert_eq!(classify("Cocorio Taste (Halal)", "indonesian"), None);
        // Google Maps categories are specific enough
        assert_eq!(
            classify("Sidodadi", "Warung makan, Restoran"),
            Some(Archetype::Warung)
        );
        assert_eq!(
            classify("Bu Djatmi", "Indonesian restaurant"),
            Some(Archetype::Warung)
        );
        for skip in [
            "KFC Pandanaran",
            "Starbucks",
            "Panutz Cafe",
            "Super Sushi",
            "Aneka Molen",
            "Toko Roti Sari",
        ] {
            assert_eq!(classify(skip, ""), None, "{skip}");
        }
        assert_eq!(classify("Kwetiau bar", "Bar"), None);
        assert_eq!(classify("Toko Ini", ""), None);
    }

    #[test]
    fn every_template_component_exists_in_the_seed_nutrition_table() {
        // Guards against typos: templates are matched by food name at import time.
        let seed = include_str!("../../../seed/food_items.csv").to_lowercase();
        for a in [
            Archetype::Warung,
            Archetype::Penyetan,
            Archetype::AyamGeprek,
            Archetype::Bakso,
            Archetype::Soto,
            Archetype::MieAyam,
            Archetype::Padang,
            Archetype::NasiGoreng,
            Archetype::Seafood,
            Archetype::Pecel,
            Archetype::Bubur,
            Archetype::Sate,
            Archetype::Seblak,
            Archetype::Restoran,
        ] {
            assert!(!a.menus().is_empty());
            for m in a.menus() {
                assert!(m.price_idr >= 5_000 && m.price_idr <= 30_000, "{}", m.name);
                for (food, grams) in m.components {
                    assert!(*grams > 0.0);
                    assert!(
                        seed.contains(&format!("\n{},", food.to_lowercase())),
                        "missing food {food} in {}",
                        m.name
                    );
                }
            }
        }
    }

    #[test]
    fn extracts_seblak_price_range_and_google_hero_photo() {
        assert_eq!(
            classify("Seblak Nona Jeletet", "Restoran seblak"),
            Some(Archetype::Seblak)
        );
        assert!(Archetype::Restoran.uses_place_name());
        assert!(!Archetype::Seblak.uses_place_name());
        assert_eq!(parse_price_range_idr("Rp1–25.000"), Some(15_000));
        assert_eq!(parse_price_range_idr("Rp 25–50 rb"), Some(37_500));
        let raw = r#"["https://lh3.googleusercontent.com/a-/avatar123","https://lh3.googleusercontent.com/grass-cs/AABkmLemAph2l8DMP2L4f"]"#;
        assert_eq!(
            extract_google_photo_url(raw).as_deref(),
            Some("https://lh3.googleusercontent.com/grass-cs/AABkmLemAph2l8DMP2L4f=w600-h400-k-no")
        );
    }

    #[test]
    fn osm_cuisine_tag_alone_never_creates_a_vendor() {
        let json = serde_json::json!({"elements": [
            {"type":"node","id":1,"lat":-6.81,"lon":110.85,
             "tags":{"name":"Sidodadi","amenity":"restaurant","cuisine":"indonesian"}},
            {"type":"node","id":2,"lat":-6.81,"lon":110.85,
             "tags":{"name":"Rumah Makan Sedap","amenity":"restaurant","cuisine":"indonesian"}},
            {"type":"node","id":3,"lat":-6.81,"lon":110.85,
             "tags":{"name":"Ronde Plenyik'an","amenity":"restaurant","cuisine":"indonesian"}}
        ]});
        let names: Vec<_> = parse_overpass(&json).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Rumah Makan Sedap"]);
    }

    #[test]
    fn parses_overpass_nodes_and_ways() {
        let v = json!({"elements": [
            {"type":"node","id":1,"lat":-6.98,"lon":110.41,"tags":{"name":"Warung Bu Kus","amenity":"restaurant","addr:street":"Jl. Pemuda","opening_hours":"Mo-Sa 08:00-20:00"}},
            {"type":"way","id":2,"center":{"lat":-6.97,"lon":110.40},"tags":{"name":"Soto Pak No","amenity":"fast_food"}},
            {"type":"node","id":3,"lat":-6.9,"lon":110.4,"tags":{"amenity":"restaurant"}},
            {"type":"node","id":4,"lat":-6.9,"lon":110.4,"tags":{"name":"KFC","amenity":"fast_food"}},
            {"type":"node","id":5,"lat":40.0,"lon":110.4,"tags":{"name":"Warung Jauh","amenity":"restaurant"}},
            {"type":"node","id":1,"lat":-6.98,"lon":110.41,"tags":{"name":"Warung Bu Kus","amenity":"restaurant"}}
        ]});
        let places = parse_overpass(&v);
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].source_ref, "node/1");
        assert_eq!(places[0].address.as_deref(), Some("Jl. Pemuda"));
        assert_eq!(places[0].open_hours["mon"][0], json!(["08:00", "20:00"]));
        assert!(places[0].open_hours.get("sun").is_none());
        assert_eq!(places[1].archetype, Archetype::Soto);
        assert_eq!(places[1].open_hours, default_hours());
        assert!(parse_overpass(&json!({})).is_empty());
    }

    #[test]
    fn opening_hours_shapes() {
        let h = parse_opening_hours("Mo-Fr 08:00-12:00,13:00-17:00; Sa 08:00-12:00").unwrap();
        assert_eq!(h["wed"], json!([["08:00", "12:00"], ["13:00", "17:00"]]));
        assert_eq!(h["sat"], json!([["08:00", "12:00"]]));
        assert!(h.get("sun").is_none());
        assert_eq!(
            parse_opening_hours("07:00-21:00").unwrap()["sun"],
            json!([["07:00", "21:00"]])
        );
        assert_eq!(
            parse_opening_hours("Fr-Mo 10:00-22:00")
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            4
        );
        assert_eq!(
            parse_opening_hours("24/7").unwrap()["mon"],
            json!([["00:00", "24:00"]])
        );
        assert!(parse_opening_hours("sunrise-sunset").is_none());
        assert!(parse_opening_hours("by appointment").is_none());
    }

    #[test]
    fn coordinate_formats_and_cells() {
        assert_eq!(parse_coordinates("-6.98, 110.41"), Some((-6.98, 110.41)));
        assert_eq!(parse_coordinates("-6.98 110.41"), Some((-6.98, 110.41)));
        assert_eq!(
            parse_coordinates(r#"{"latitude": -6.98, "longitude": 110.41}"#),
            Some((-6.98, 110.41))
        );
        assert_eq!(parse_coordinates("abc"), None);
        assert_eq!(cell_key(-6.9825, 110.4093), cell_key(-6.9801, 110.4101));
        assert_ne!(cell_key(-6.9825, 110.4093), cell_key(-6.8167, 110.8584));
        assert!(overpass_query(-6.98, 110.41, 2000).contains("around:2000,-6.980000,110.410000"));
    }
}
