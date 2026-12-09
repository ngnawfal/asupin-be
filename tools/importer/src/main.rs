//! Bulk import of eating places as unverified vendors with estimated menus.
//!
//!   importer osm --lat -6.8167 --lng 110.8584 --radius 3000
//!   importer csv --file places.csv
//!
//! `csv` reads a structured places CSV export.
//! Columns are matched case-insensitively; see `Row::from_record` for the accepted names.
//! Idempotent: a place already imported from the same source/reference is skipped.

use std::collections::HashMap;

use anyhow::{bail, Context};
use clap::{Parser, Subcommand};
use domain::coverage::{
    classify, default_hours, overpass_query, parse_coordinates, parse_overpass, valid_coordinates,
    Place,
};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[arg(long, env = "DATABASE_URL", global = true)]
    database_url: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Discover places around a point from OpenStreetMap (Overpass API).
    Osm {
        #[arg(long, allow_hyphen_values = true)]
        lat: f64,
        #[arg(long, allow_hyphen_values = true)]
        lng: f64,
        #[arg(long, default_value_t = 2500)]
        radius: u32,
        #[arg(
            long,
            env = "OVERPASS_URL",
            default_value = "https://overpass-api.de/api/interpreter"
        )]
        overpass_url: String,
    },
    /// Import a places CSV export.
    Csv {
        #[arg(long)]
        file: std::path::PathBuf,
    },
}

/// First non-empty value among the candidate column names.
fn pick<'a>(row: &'a HashMap<String, String>, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|n| row.get(*n))
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Maps one CSV row (lowercased headers) to a place. `Err` carries the reason it was skipped.
fn place_from_row(row: &HashMap<String, String>) -> Result<Place, String> {
    if matches!(pick(row, &["is_permanently_closed"]), Some(v) if v.eq_ignore_ascii_case("true")) {
        return Err("permanently closed".into());
    }
    let name = pick(row, &["name", "title"]).ok_or("no name")?.to_string();
    let (lat, lng) = match (
        pick(row, &["latitude", "lat"]),
        pick(row, &["longitude", "lng", "lon", "long"]),
    ) {
        (Some(a), Some(b)) => (
            a.parse::<f64>().map_err(|_| "bad latitude")?,
            b.parse::<f64>().map_err(|_| "bad longitude")?,
        ),
        _ => pick(row, &["coordinates", "coordinate"])
            .and_then(parse_coordinates)
            .ok_or("no coordinates")?,
    };
    if !valid_coordinates(lat, lng) {
        return Err("outside Indonesia".into());
    }
    let hints = [
        pick(row, &["main_category", "category"]),
        pick(row, &["categories"]),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let archetype = classify(&name, &hints).ok_or("not an eatery we can estimate")?;
    let link = pick(row, &["link", "google_maps_url", "maps_url"]);
    let source_ref = pick(row, &["kgmid", "place_id", "cid", "data_id"])
        .map(str::to_string)
        .or_else(|| link.map(str::to_string))
        .unwrap_or_else(|| format!("{name}@{lat:.5},{lng:.5}"));
    let https = |key: &[&str]| {
        pick(row, key)
            .filter(|v| v.starts_with("https://"))
            .map(str::to_string)
    };
    let mut place = Place::new(name, lat, lng, archetype, source_ref);
    place.address = pick(row, &["address", "full_address"]).map(str::to_string);
    place.maps_url = https(&["link", "google_maps_url", "maps_url"]);
    place.photo_url = https(&["photo_url", "photo", "image"]);
    place.category = pick(row, &["main_category", "category"]).map(str::to_string);
    place.description = pick(row, &["description"]).map(str::to_string);
    place.price_range = pick(row, &["price_range"]).map(str::to_string);
    place.rating = pick(row, &["rating"])
        .and_then(|v| v.replace(',', ".").parse::<f32>().ok())
        .filter(|v| (0.0..=5.0).contains(v));
    place.reviews_count = pick(row, &["reviews", "reviews_count"])
        .and_then(|v| v.replace(['.', ','], "").parse().ok());
    place.open_hours = pick(row, &["open_hours"])
        .and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(default_hours);
    Ok(place)
}

async fn store(pool: &db::PgPool, places: &[Place], source: &str) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    let foods = db::coverage::FoodIndex::load(&mut *tx).await?;
    let (mut added, mut existing, mut menus) = (0, 0, 0);
    for p in places {
        match db::coverage::import_place(&mut tx, p, source, &foods).await? {
            db::coverage::Imported::New { menus: m } => {
                added += 1;
                menus += m;
            }
            db::coverage::Imported::Exists => existing += 1,
        }
    }
    tx.commit().await?;
    println!("stored: {added} new vendors ({menus} estimated menus), {existing} already present");
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();
    let url = cli
        .database_url
        .context("DATABASE_URL is required (--database-url or env)")?;
    let pool = db::pool::connect(&url, 3).await?;
    db::pool::migrate(&pool).await?;

    match cli.cmd {
        Cmd::Osm {
            lat,
            lng,
            radius,
            overpass_url,
        } => {
            if !valid_coordinates(lat, lng) {
                bail!("coordinates are outside Indonesia");
            }
            let client = reqwest::Client::new();
            let mut found = None;
            for url in overpass_url
                .split(',')
                .map(str::trim)
                .filter(|u| !u.is_empty())
            {
                let attempt = async {
                    let resp = client
                        .post(url)
                        .header(
                            reqwest::header::USER_AGENT,
                            "asupin-importer/0.1 (+https://github.com/ngnawfal/asupin-be)",
                        )
                        .form(&[("data", overpass_query(lat, lng, radius))])
                        .send()
                        .await?
                        .error_for_status()?;
                    let json: serde_json::Value = resp.json().await?;
                    anyhow::ensure!(json.get("elements").is_some(), "unexpected response");
                    Ok::<_, anyhow::Error>(json)
                };
                match attempt.await {
                    Ok(json) => {
                        found = Some(json);
                        break;
                    }
                    Err(e) => eprintln!("mirror {url} failed: {e}"),
                }
            }
            let json = found.context("all Overpass mirrors failed; try again later")?;
            let places = parse_overpass(&json);
            println!(
                "OpenStreetMap: {} usable places within {radius} m",
                places.len()
            );
            store(&pool, &places, "osm").await?;
            println!("Attribution required: © OpenStreetMap contributors (ODbL).");
        }
        Cmd::Csv { file } => {
            let mut rdr = csv::ReaderBuilder::new()
                .flexible(true)
                .from_path(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            let headers: Vec<String> = rdr
                .headers()?
                .iter()
                .map(|h| h.trim().to_lowercase())
                .collect();
            let (mut places, mut skipped): (Vec<Place>, HashMap<String, usize>) =
                (Vec::new(), HashMap::new());
            for rec in rdr.records() {
                let rec = rec?;
                let row: HashMap<String, String> = headers
                    .iter()
                    .cloned()
                    .zip(rec.iter().map(str::to_string))
                    .collect();
                match place_from_row(&row) {
                    Ok(p) => places.push(p),
                    Err(why) => *skipped.entry(why).or_default() += 1,
                }
            }
            println!("{}: {} usable rows", file.display(), places.len());
            for (why, n) in &skipped {
                println!("  skipped {n:>5}  {why}");
            }
            if places.is_empty() {
                bail!("nothing to import; check the column names (need name + latitude/longitude or coordinates)");
            }
            store(&pool, &places, "csv").await?;
            println!("Note: data comes from a Google Maps export; check Google's terms before publishing it.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn maps_csv_columns() {
        let p = place_from_row(&row(&[
            ("name", "Warung Makan Bu Siti"),
            ("latitude", "-6.8167"),
            ("longitude", "110.8584"),
            ("kgmid", "/g/11abc"),
            ("link", "https://www.google.com/maps/place/x"),
            ("main_category", "Restoran Indonesia"),
            ("address", "Jl. Sunan Kudus 1"),
        ]))
        .unwrap();
        assert_eq!(p.source_ref, "/g/11abc");
        assert_eq!(
            p.maps_url.as_deref(),
            Some("https://www.google.com/maps/place/x")
        );
        assert_eq!(p.address.as_deref(), Some("Jl. Sunan Kudus 1"));
    }

    #[test]
    fn coordinates_column_and_skips() {
        let p = place_from_row(&row(&[
            ("name", "Soto Kudus"),
            ("coordinates", r#"{"latitude": -6.8, "longitude": 110.84}"#),
        ]))
        .unwrap();
        assert_eq!((p.lat, p.lng), (-6.8, 110.84));
        assert!(p.source_ref.starts_with("Soto Kudus@"));
        assert_eq!(
            place_from_row(&row(&[
                ("name", "KFC"),
                ("latitude", "-6.8"),
                ("longitude", "110.8")
            ]))
            .unwrap_err(),
            "not an eatery we can estimate"
        );
        assert_eq!(
            place_from_row(&row(&[
                ("name", "Warung A"),
                ("latitude", "40"),
                ("longitude", "110")
            ]))
            .unwrap_err(),
            "outside Indonesia"
        );
        assert_eq!(
            place_from_row(&row(&[("name", "Warung B")])).unwrap_err(),
            "no coordinates"
        );
        assert_eq!(
            place_from_row(&row(&[
                ("name", "Warung C"),
                ("latitude", "-6.8"),
                ("longitude", "110.8"),
                ("is_permanently_closed", "true")
            ]))
            .unwrap_err(),
            "permanently closed"
        );
    }
}
