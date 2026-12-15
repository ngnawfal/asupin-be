//! Physical activity calculations: MET-based calorie burn, GPS route metrics & noise filtering,
//! kilometer splits, and nutrition-surplus exercise recommendations with Exercise Medical Guard.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::nutrition::{Activity as ActivityLevel, Goal, ParseEnumError};

/// Maximum number of GPS points retained when storing a session route.
pub const MAX_STORED_ROUTE_POINTS: usize = 800;

/// Supported activity types for recording and recommendations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ActivityType {
    Run,
    Jog,
    BriskWalk,
    Walk,
    Cycle,
    Workout,
}

impl ActivityType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Jog => "jog",
            Self::BriskWalk => "brisk_walk",
            Self::Walk => "walk",
            Self::Cycle => "cycle",
            Self::Workout => "workout",
        }
    }

    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Run => "Lari",
            Self::Jog => "Jogging Santai",
            Self::BriskWalk => "Jalan Cepat",
            Self::Walk => "Jalan Santai",
            Self::Cycle => "Bersepeda",
            Self::Workout => "Latihan Kardio",
        }
    }

    /// Reference MET from the Compendium of Physical Activities.
    pub const fn base_met(self) -> f64 {
        match self {
            Self::Walk => 3.3,
            Self::BriskWalk => 4.3,
            Self::Jog => 7.0,
            Self::Run => 9.8,
            Self::Cycle => 6.8,
            Self::Workout => 5.0,
        }
    }

    /// Typical reference speed (km/h) for estimating distance in recommendations.
    pub const fn typical_speed_kmh(self) -> f64 {
        match self {
            Self::Walk => 4.5,
            Self::BriskWalk => 5.8,
            Self::Jog => 8.0,
            Self::Run => 10.0,
            Self::Cycle => 17.0,
            Self::Workout => 0.0,
        }
    }

    /// Maximum physically plausible speed (m/s) used to filter GPS teleportation spikes.
    pub const fn max_gps_speed_mps(self) -> f64 {
        match self {
            Self::Cycle => 22.0, // ~79 km/h downhill cap
            Self::Run | Self::Jog => 11.5, // ~41 km/h sprint cap
            Self::BriskWalk | Self::Walk | Self::Workout => 6.5, // ~23 km/h cap
        }
    }

    pub const fn default_intensity(self) -> &'static str {
        match self {
            Self::Walk => "Ringan",
            Self::BriskWalk | Self::Cycle | Self::Workout => "Sedang",
            Self::Jog => "Sedang–Tinggi",
            Self::Run => "Tinggi",
        }
    }

    pub const fn target_pace_label(self) -> &'static str {
        match self {
            Self::Walk => "12–14 mnt/km",
            Self::BriskWalk => "9:30–11 mnt/km",
            Self::Jog => "7:00–8:30 mnt/km",
            Self::Run => "5:30–6:45 mnt/km",
            Self::Cycle => "15–20 km/jam",
            Self::Workout => "Intensitas sedang",
        }
    }
}

impl FromStr for ActivityType {
    type Err = ParseEnumError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "run" => Ok(Self::Run),
            "jog" => Ok(Self::Jog),
            "brisk_walk" => Ok(Self::BriskWalk),
            "walk" => Ok(Self::Walk),
            "cycle" => Ok(Self::Cycle),
            "workout" => Ok(Self::Workout),
            _ => Err(ParseEnumError(format!("unknown activity_type: {s}"))),
        }
    }
}

/// A single GPS waypoint recorded during an outdoor session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TrackPoint {
    pub lat: f64,
    pub lng: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acc: Option<f64>,
    /// Unix timestamp in milliseconds (or relative seconds/ms, monotonically increasing).
    pub ts: i64,
}

/// Pace split for one kilometer (or final partial segment).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct KmSplit {
    pub km: u32,
    pub distance_m: f64,
    pub duration_sec: u32,
    pub pace_sec_per_km: f64,
}

/// Processed GPS route summary after noise filtering and downsampling.
#[derive(Debug, Clone)]
pub struct RouteMetrics {
    pub filtered_points: Vec<TrackPoint>,
    pub distance_m: f64,
    pub elevation_gain_m: f64,
    pub splits: Vec<KmSplit>,
}

/// Great-circle distance between two coordinates in meters (Haversine formula).
pub fn haversine_m(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    const EARTH_R_M: f64 = 6_371_000.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lng = (lng2 - lng1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lng / 2.0).sin().powi(2);
    2.0 * EARTH_R_M * a.clamp(0.0, 1.0).sqrt().asin()
}

/// Speed-adjusted MET using the Compendium of Physical Activities guidelines.
pub fn met_for_session(activity_type: ActivityType, avg_speed_kmh: Option<f64>) -> f64 {
    let Some(speed) = avg_speed_kmh.filter(|v| v.is_finite() && *v > 0.5) else {
        return activity_type.base_met();
    };
    match activity_type {
        ActivityType::Run | ActivityType::Jog => {
            if speed < 6.0 {
                4.5
            } else if speed < 7.5 {
                6.5
            } else if speed < 8.8 {
                8.3
            } else if speed < 10.5 {
                9.8
            } else if speed < 12.0 {
                11.0
            } else {
                12.5
            }
        }
        ActivityType::Walk | ActivityType::BriskWalk => {
            if speed < 4.0 {
                2.8
            } else if speed < 5.0 {
                3.5
            } else if speed < 6.0 {
                4.3
            } else {
                5.0
            }
        }
        ActivityType::Cycle => {
            if speed < 13.0 {
                4.0
            } else if speed < 16.0 {
                5.8
            } else if speed < 19.5 {
                6.8
            } else if speed < 23.0 {
                8.0
            } else {
                10.0
            }
        }
        ActivityType::Workout => activity_type.base_met(),
    }
}

/// Estimates calories burned (`kcal = MET * weight_kg * hours`).
pub fn estimate_calories_burned(
    activity_type: ActivityType,
    weight_kg: f64,
    moving_sec: u32,
    distance_m: f64,
) -> i32 {
    if moving_sec == 0 || !weight_kg.is_finite() || weight_kg <= 0.0 {
        return 0;
    }
    let hours = f64::from(moving_sec) / 3600.0;
    let avg_speed_kmh = if distance_m >= 50.0 {
        Some((distance_m / 1000.0) / hours)
    } else {
        None
    };
    let met = met_for_session(activity_type, avg_speed_kmh);
    let kcal = (met * weight_kg.clamp(30.0, 220.0) * hours).round();
    (kcal as i32).clamp(0, 8000)
}

/// Computes average pace (seconds per km) and speed (km/h) when meaningful distance is recorded.
pub fn pace_and_speed(distance_m: f64, moving_sec: u32) -> (Option<f64>, Option<f64>) {
    if distance_m < 30.0 || moving_sec == 0 {
        return (None, None);
    }
    let km = distance_m / 1000.0;
    let pace = f64::from(moving_sec) / km;
    let speed = km / (f64::from(moving_sec) / 3600.0);
    // Guard against absurd values from GPS glitch
    let pace_opt = if (120.0..=3600.0).contains(&pace) {
        Some((pace * 10.0).round() / 10.0)
    } else {
        None
    };
    let speed_opt = if (0.5..=90.0).contains(&speed) {
        Some((speed * 10.0).round() / 10.0)
    } else {
        None
    };
    (pace_opt, speed_opt)
}

/// Cleans raw GPS waypoints, filters accuracy/teleport spikes, computes distance, smoothed
/// elevation gain, 1 km splits, and downsamples stored waypoints if very long.
pub fn process_gps_points(points: &[TrackPoint], activity_type: ActivityType) -> RouteMetrics {
    let max_speed = activity_type.max_gps_speed_mps();
    let mut kept: Vec<TrackPoint> = Vec::with_capacity(points.len().min(MAX_STORED_ROUTE_POINTS));
    let mut total_distance_m = 0.0_f64;
    let mut elevation_gain_m = 0.0_f64;
    let mut last_ref_alt: Option<f64> = None;

    let mut splits: Vec<KmSplit> = Vec::new();
    let mut split_km: u32 = 1;
    let mut split_dist_m = 0.0_f64;
    let mut split_sec = 0.0_f64;

    for raw in points {
        if !raw.lat.is_finite()
            || !raw.lng.is_finite()
            || !(-90.0..=90.0).contains(&raw.lat)
            || !(-180.0..=180.0).contains(&raw.lng)
        {
            continue;
        }
        // Discard very coarse GPS fixes (> 55m accuracy) if accuracy was reported.
        if let Some(acc) = raw.acc {
            if !acc.is_finite() || acc > 55.0 {
                continue;
            }
        }

        if let Some(prev) = kept.last() {
            let dt_ms = (raw.ts - prev.ts).max(0);
            let seg_m = haversine_m(prev.lat, prev.lng, raw.lat, raw.lng);

            // Ignore tiny stationary GPS jitter (< 2.0m).
            if seg_m < 2.0 {
                continue;
            }
            // Reject teleportation jumps when timestamps exist.
            let dt_sec = if dt_ms > 0 {
                (dt_ms as f64) / 1000.0
            } else {
                1.0
            };
            if seg_m / dt_sec > max_speed && seg_m > 25.0 {
                continue;
            }

            total_distance_m += seg_m;

            // Elevation gain smoothing: accumulate climbs >= 2.0m to reject barometer/GPS noise.
            if let Some(alt) = raw.alt.filter(|a| a.is_finite() && (-500.0..=9000.0).contains(a)) {
                match last_ref_alt {
                    None => last_ref_alt = Some(alt),
                    Some(prev_alt) => {
                        let diff = alt - prev_alt;
                        if diff >= 2.0 {
                            elevation_gain_m += diff;
                            last_ref_alt = Some(alt);
                        } else if diff <= -2.0 {
                            last_ref_alt = Some(alt);
                        }
                    }
                }
            }

            // Track 1 km splits (cap dt_sec to avoid paused gaps inflating split pace).
            let moving_dt = dt_sec.min(15.0);
            let mut rem_dist = seg_m;
            let mut rem_sec = moving_dt;
            while split_dist_m + rem_dist >= 1000.0 {
                let needed = 1000.0 - split_dist_m;
                let frac = (needed / rem_dist).clamp(0.0, 1.0);
                let used_sec = rem_sec * frac;
                let full_sec = (split_sec + used_sec).round().max(1.0);
                splits.push(KmSplit {
                    km: split_km,
                    distance_m: 1000.0,
                    duration_sec: full_sec as u32,
                    pace_sec_per_km: full_sec,
                });
                split_km += 1;
                rem_dist -= needed;
                rem_sec -= used_sec;
                split_dist_m = 0.0;
                split_sec = 0.0;
            }
            split_dist_m += rem_dist;
            split_sec += rem_sec;
        } else if let Some(alt) = raw.alt.filter(|a| a.is_finite() && (-500.0..=9000.0).contains(a))
        {
            last_ref_alt = Some(alt);
        }

        kept.push(raw.clone());
    }

    // Add trailing partial split if >= 250m and at least 1 full km wasn't just closed.
    if split_dist_m >= 250.0 && split_sec >= 5.0 {
        let pace = (split_sec / (split_dist_m / 1000.0)).round();
        splits.push(KmSplit {
            km: split_km,
            distance_m: split_dist_m.round(),
            duration_sec: split_sec.round() as u32,
            pace_sec_per_km: pace,
        });
    }

    let filtered_points = downsample_points(&kept, MAX_STORED_ROUTE_POINTS);

    RouteMetrics {
        filtered_points,
        distance_m: (total_distance_m * 10.0).round() / 10.0,
        elevation_gain_m: elevation_gain_m.round(),
        splits,
    }
}

fn downsample_points(points: &[TrackPoint], max_points: usize) -> Vec<TrackPoint> {
    if points.len() <= max_points || max_points < 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(max_points);
    let last_idx = points.len() - 1;
    for i in 0..max_points {
        let idx = (i * last_idx) / (max_points - 1);
        out.push(points[idx].clone());
    }
    out
}

// ---- Nutrition-Surplus Exercise Recommendation & Medical Guard -------------------------------

#[derive(Debug, Clone)]
pub struct ExerciseRecommendInput<'a> {
    pub weight_kg: f64,
    pub height_cm: f64,
    pub goal: Goal,
    pub activity_level: ActivityLevel,
    pub conditions: &'a [String],
    pub target_kcal: i64,
    pub target_carbs_g: f64,
    pub target_fat_g: f64,
    pub consumed_kcal: i64,
    pub consumed_carbs_g: f64,
    pub consumed_fat_g: f64,
    pub burned_today_kcal: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExerciseOption {
    pub activity_type: ActivityType,
    pub label: String,
    pub duration_min: u32,
    pub estimated_distance_km: f32,
    pub estimated_kcal: i32,
    pub target_pace_label: String,
    pub intensity: String,
    pub recommended: bool,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct ExerciseRecommendation {
    /// `surplus_calories` | `surplus_macro` | `daily_active` | `balanced`
    pub status: &'static str,
    pub headline: String,
    pub summary: String,
    pub net_kcal: i64,
    pub calorie_surplus_kcal: i64,
    pub carbs_surplus_g: f32,
    pub fat_surplus_g: f32,
    pub burn_target_kcal: i32,
    pub medical_notes: Vec<String>,
    pub options: Vec<ExerciseOption>,
}

/// Computes realistic, medically-safe exercise options based on today's nutrition intake.
pub fn recommend_exercise(input: &ExerciseRecommendInput<'_>) -> ExerciseRecommendation {
    let weight = input.weight_kg.clamp(35.0, 200.0);
    let height_m = (input.height_cm / 100.0).clamp(1.2, 2.3);
    let bmi = weight / (height_m * height_m);

    let net_kcal = input.consumed_kcal - input.burned_today_kcal;
    let calorie_surplus = (net_kcal - input.target_kcal).max(0);
    let carbs_surplus = (input.consumed_carbs_g - input.target_carbs_g).max(0.0);
    let fat_surplus = (input.consumed_fat_g - input.target_fat_g).max(0.0);

    let has_cond = |code: &str| input.conditions.iter().any(|c| c.eq_ignore_ascii_case(code));
    let has_gerd = has_cond("gerd");
    let has_hypertension = has_cond("hypertension");
    let has_heart_disease = has_cond("heart_disease");
    let has_diabetes = has_cond("diabetes");
    let has_gout = has_cond("gout");

    let low_impact_preferred = bmi >= 30.0
        || has_gout
        || has_hypertension
        || has_heart_disease
        || input.activity_level == ActivityLevel::Sedentary;

    let mut medical_notes: Vec<String> = Vec::new();
    if has_heart_disease {
        medical_notes.push(
            "Riwayat penyakit jantung: pilih jalan santai atau aktivitas intensitas ringan–sedang, hindari sprint mendadak, hentikan segera jika dada nyeri/sesak/pusing, dan konsultasikan target olahraga dengan dokter."
                .into(),
        );
    }
    if has_gerd {
        medical_notes.push(
            "Riwayat GERD/maag: beri jeda 60–90 menit setelah makan berat sebelum mulai berlari agar asam lambung tetap nyaman."
                .into(),
        );
    }
    if has_hypertension {
        medical_notes.push(
            "Hipertensi: utamakan intensitas ringan–sedang (masih bisa berbicara saat bergerak) dan hindari sprint mendadak."
                .into(),
        );
    }
    if has_diabetes {
        medical_notes.push(
            "Diabetes: jalan santai atau jalan cepat 15–30 menit setelah makan sangat efektif membantu menstabilkan gula darah. Bawa air minum dan berhenti bila pusing."
                .into(),
        );
    }
    if has_gout {
        medical_notes.push(
            "Asam urat: pilih aktivitas ramah sendi seperti jalan cepat atau sepeda santai, dan perbanyak minum air putih sebelum dan sesudah gerak."
                .into(),
        );
    }
    if bmi >= 30.0 {
        medical_notes.push(
            "Untuk kenyamanan lutut dan pergelangan kaki, mulai dari jalan cepat atau bersepeda santai secara bertahap."
                .into(),
        );
    }

    // Determine status and healthy burn target (never extreme punishment).
    let (status, burn_target_kcal, headline, summary) = if calorie_surplus >= 80 {
        let target = calorie_surplus.min(450) as i32;
        let surplus_note = if carbs_surplus >= 25.0 {
            format!(
                "Kalori bersihmu hari ini kelebihan sekitar {} kkal (karbo +{} g). Yuk seimbangkan dengan gerak santai yang bikin badan makin segar!",
                calorie_surplus,
                carbs_surplus.round() as i32
            )
        } else {
            format!(
                "Kalori bersihmu hari ini kelebihan sekitar {} kkal dari target. Pilih aktivitas ringan–sedang di bawah untuk bantu seimbangkan energi.",
                calorie_surplus
            )
        };
        (
            "surplus_calories",
            target,
            format!("Surplus +{} kkal — Yuk Gerak Santai!", calorie_surplus),
            surplus_note,
        )
    } else if carbs_surplus >= 35.0 || fat_surplus >= 20.0 {
        let macro_kcal = if carbs_surplus >= 35.0 {
            ((carbs_surplus * 4.0).round() as i32).clamp(120, 260)
        } else {
            ((fat_surplus * 9.0).round() as i32).clamp(120, 260)
        };
        let detail = if carbs_surplus >= 35.0 {
            format!(
                "Asupan karbo hari ini surplus +{} g. Jalan cepat atau jogging ringan bantu tubuh mengolah energi karbo lebih optimal.",
                carbs_surplus.round() as i32
            )
        } else {
            format!(
                "Asupan lemak hari ini surplus +{} g. Aktivitas kardio ringan–sedang membantu menjaga keseimbangan metabolisme harian.",
                fat_surplus.round() as i32
            )
        };
        (
            "surplus_macro",
            macro_kcal,
            "Karbo/Lemak Sedikit Tinggi — Waktu Gerak Ringan".into(),
            detail,
        )
    } else if input.burned_today_kcal == 0 {
        let gentle_target = if input.goal == Goal::Cutting { 180 } else { 130 };
        (
            "daily_active",
            gentle_target,
            "Asupan Terkendali — Tetap Aktif Hari Ini!".into(),
            "Kalori makanmu hari ini masih aman di target. Tambah 15–25 menit jalan atau jogging santai untuk jaga kebugaran dan kualitas tidur."
                .into(),
        )
    } else {
        (
            "balanced",
            120,
            format!(
                "Keren! Sudah Bakar {} kkal Hari Ini",
                input.burned_today_kcal
            ),
            "Asupan dan aktivitasmu hari ini sudah seimbang. Kamu tetap bisa tambah jalan santai ringan kalau mau rekam rute baru."
                .into(),
        )
    };

    // Build 3 varied exercise options tailored to Medical Guard.
    let types: [ActivityType; 3] = if low_impact_preferred {
        [ActivityType::BriskWalk, ActivityType::Walk, ActivityType::Cycle]
    } else {
        [ActivityType::Jog, ActivityType::BriskWalk, ActivityType::Run]
    };

    let options: Vec<ExerciseOption> = types
        .iter()
        .enumerate()
        .map(|(idx, &act)| {
            let met = act.base_met();
            let raw_min = (f64::from(burn_target_kcal) / (met * weight) * 60.0).round() as u32;
            let duration_min = raw_min.clamp(12, 50);
            let actual_kcal =
                ((met * weight * (f64::from(duration_min) / 60.0)).round() as i32).max(30);
            let dist_km = ((act.typical_speed_kmh() * (f64::from(duration_min) / 60.0)) * 10.0)
                .round()
                / 10.0;
            let reason = match act {
                ActivityType::BriskWalk => {
                    if has_diabetes {
                        "Sangat cocok pascamakan untuk bantu stabilkan gula darah tanpa beban sendi."
                    } else if low_impact_preferred {
                        "Ramah sendi & jantung, tetap efektif membakar kalori dengan stabil."
                    } else {
                        "Pilihan paling santai & mudah langsung mulai dari sekitar kos/kampus."
                    }
                }
                ActivityType::Walk => {
                    "Paling ringan untuk pemulihan atau selesai makan sambil santai."
                }
                ActivityType::Jog => {
                    "Paling seimbang antara durasi singkat dan pembakaran kalori optimal."
                }
                ActivityType::Run => {
                    "Bakar kalori lebih cepat dengan durasi singkat untuk yang sudah terbiasa lari."
                }
                ActivityType::Cycle => {
                    "Bakar kalori tinggi dengan tekanan lutut yang jauh lebih rendah."
                }
                ActivityType::Workout => "Alternatif latihan dalam ruangan tanpa perlu keluar rumah.",
            };

            ExerciseOption {
                activity_type: act,
                label: act.label_id().to_owned(),
                duration_min,
                estimated_distance_km: dist_km as f32,
                estimated_kcal: actual_kcal,
                target_pace_label: act.target_pace_label().to_owned(),
                intensity: act.default_intensity().to_owned(),
                recommended: idx == 0,
                reason: reason.to_owned(),
            }
        })
        .collect();

    ExerciseRecommendation {
        status,
        headline,
        summary,
        net_kcal,
        calorie_surplus_kcal: calorie_surplus,
        carbs_surplus_g: ((carbs_surplus * 10.0).round() / 10.0) as f32,
        fat_surplus_g: ((fat_surplus * 10.0).round() / 10.0) as f32,
        burn_target_kcal,
        medical_notes,
        options,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_distance_sanity() {
        // ~111m per 0.001 deg latitude
        let d = haversine_m(-6.8000, 110.8400, -6.8010, 110.8400);
        assert!((d - 111.2).abs() < 2.0, "got {d}");
    }

    #[test]
    fn calories_burned_matches_met_formula() {
        // 70 kg jogging at ~8 km/h (8.3 MET) for 30 min -> ~290 kcal
        let kcal = estimate_calories_burned(ActivityType::Jog, 70.0, 1800, 4000.0);
        assert!((270..=310).contains(&kcal), "got {kcal}");
    }

    #[test]
    fn gps_processing_filters_spikes_and_computes_splits() {
        let mut pts = Vec::new();
        // ~1.3 km north at ~3 m/s (pace ~5:33/km)
        for i in 0..=45 {
            pts.push(TrackPoint {
                lat: -6.8000 + (i as f64) * 0.00027, // ~30m per step
                lng: 110.8400,
                alt: Some(20.0 + (i as f64) * 0.5),
                acc: Some(8.0),
                ts: i * 10_000, // 10s per step
            });
        }
        // Inject a teleport spike + poor accuracy fix
        pts.insert(
            10,
            TrackPoint {
                lat: -6.9500,
                lng: 110.9900,
                alt: Some(500.0),
                acc: Some(10.0),
                ts: 105_000,
            },
        );
        pts.insert(
            15,
            TrackPoint {
                lat: -6.8100,
                lng: 110.8500,
                alt: Some(20.0),
                acc: Some(120.0),
                ts: 155_000,
            },
        );

        let m = process_gps_points(&pts, ActivityType::Run);
        assert!(m.distance_m > 1250.0 && m.distance_m < 1450.0, "dist {}", m.distance_m);
        assert!(m.elevation_gain_m >= 18.0 && m.elevation_gain_m <= 26.0, "elev {}", m.elevation_gain_m);
        assert_eq!(m.splits.len(), 2); // 1 full km + ~350m partial
        assert_eq!(m.splits[0].km, 1);
    }

    #[test]
    fn medical_guard_switches_to_low_impact_for_hypertension_and_gerd() {
        let conds = vec!["hypertension".to_string(), "gerd".to_string()];
        let rec = recommend_exercise(&ExerciseRecommendInput {
            weight_kg: 72.0,
            height_cm: 170.0,
            goal: Goal::Cutting,
            activity_level: ActivityLevel::Moderate,
            conditions: &conds,
            target_kcal: 1900,
            target_carbs_g: 220.0,
            target_fat_g: 60.0,
            consumed_kcal: 2250,
            consumed_carbs_g: 270.0,
            consumed_fat_g: 65.0,
            burned_today_kcal: 0,
        });
        assert_eq!(rec.status, "surplus_calories");
        assert_eq!(rec.calorie_surplus_kcal, 350);
        assert_eq!(rec.options[0].activity_type, ActivityType::BriskWalk);
        assert!(rec.medical_notes.len() >= 2);
    }
}
