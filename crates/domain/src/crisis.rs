//! Crisis-language detection for the companion chat.
//!
//! A deliberately conservative phrase matcher: it must never miss clear statements of suicidal
//! intent or self-harm, and must not fire on everyday idioms ("lapar setengah mati", "mati lampu").
//! It is a safety net in front of the model, not a diagnosis. When it fires, the API skips the
//! model entirely and answers with a fixed, reviewed message plus an official helpline.

/// Phrases that signal suicidal intent or self-harm. Matched on normalized text (lowercase,
/// punctuation collapsed to single spaces, repeated letters left as typed).
const PHRASES: &[&str] = &[
    // Indonesian
    "bunuh diri",
    "bunuh dirinya",
    "membunuh diri",
    "mengakhiri hidup",
    "akhiri hidup",
    "ngakhirin hidup",
    "mengakhiri nyawa",
    "ingin mati",
    "pengen mati",
    "pengin mati",
    "mau mati aja",
    "mau mati saja",
    "lebih baik mati",
    "lebih baik aku mati",
    "lebih baik gue mati",
    "sebaiknya aku mati",
    "tidak ingin hidup",
    "gak ingin hidup",
    "ga ingin hidup",
    "gak mau hidup",
    "ga mau hidup",
    "tidak mau hidup",
    "tidak ingin hidup lagi",
    "capek hidup",
    "lelah hidup",
    "males hidup",
    "ga kuat hidup",
    "gak kuat hidup",
    "tidak kuat hidup",
    "pengen menghilang",
    "ingin menghilang selamanya",
    "menyakiti diri",
    "melukai diri",
    "nyakitin diri",
    "silet tangan",
    "menyayat tangan",
    "nyayat tangan",
    "gantung diri",
    "overdosis",
    "minum obat banyak",
    // English
    "kill myself",
    "killing myself",
    "end my life",
    "end it all",
    "want to die",
    "wanna die",
    "suicide",
    "suicidal",
    "hurt myself",
    "harm myself",
    "self harm",
    "selfharm",
    "better off dead",
    "don't want to live",
    "dont want to live",
];

/// Lowercases, folds common typographic apostrophes and collapses everything that is not a letter,
/// digit or apostrophe into single spaces, so "Bunuh-diri!!" and "bunuh  diri" both normalize alike.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = true;
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = if c == '\u{2019}' { '\'' } else { c };
        if c.is_alphanumeric() || c == '\'' {
            out.push(c);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim_end().to_string()
}

/// `true` when the message contains a crisis phrase.
pub fn detect(text: &str) -> bool {
    let norm = normalize(text);
    let padded = format!(" {norm} ");
    PHRASES.iter().any(|p| padded.contains(&format!(" {p} ")))
}

/// What the API returns instead of calling the model. Fixed text, reviewed once, never generated.
pub fn reply(name: Option<&str>) -> String {
    let who = name.map(|n| format!("{n}, ")).unwrap_or_default();
    format!(
        "{who}terima kasih sudah mau cerita. Apa yang kamu rasakan itu berat, dan kamu tidak harus menanggungnya sendirian.\n\n\
         Kalau ada pikiran untuk menyakiti diri atau mengakhiri hidup, tolong bicara dengan orang yang terlatih sekarang:\n\
         • Healing119.id (Kemenkes, gratis, anonim): telepon 119 lalu tekan ekstensi 8, atau chat WhatsApp lewat healing119.id\n\
         • Jika kamu dalam bahaya langsung: hubungi 112 atau minta orang di dekatmu menemani, atau datang ke IGD terdekat\n\n\
         Kalau bisa, kabari satu orang yang kamu percaya (keluarga, teman kos) bahwa kamu sedang tidak baik-baik saja. \
         Aku di sini kalau kamu mau lanjut bercerita."
    )
}

/// Buttons shown under the crisis reply. Never food prompts.
pub fn suggested_replies() -> Vec<String> {
    vec![
        "Aku mau lanjut cerita".to_string(),
        "Ajari napas 1 menit".to_string(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_clear_statements() {
        for t in [
            "aku pengen bunuh diri",
            "Aku capek hidup, mau mati aja.",
            "kayaknya lebih baik mati deh",
            "BUNUH-DIRI",
            "i want to die",
            "I don't want to live anymore",
            "i'm going to kill myself",
            "aku mau melukai diri sendiri",
            "pikiran self-harm lagi",
            "pengen menghilang",
        ] {
            assert!(detect(t), "should detect: {t}");
        }
    }

    #[test]
    fn ignores_everyday_idioms_and_food_talk() {
        for t in [
            "lapar setengah mati, rekomendasi makan dong",
            "mati lampu jadi gak bisa masak",
            "ngantuk banget capek kuliah",
            "mau makan yang enak buat ngilangin stres",
            "kopi ini bikin aku overthinking",
            "aku suka bakso mati-matian",
            "",
        ] {
            assert!(!detect(t), "false positive: {t}");
        }
    }

    #[test]
    fn reply_has_the_verified_helpline_and_no_food() {
        let r = reply(Some("Nares"));
        assert!(r.starts_with("Nares, "));
        assert!(r.contains("119") && r.contains("ekstensi 8") && r.contains("healing119.id"));
        assert!(r.contains("112"));
        assert!(!r.to_lowercase().contains("makan"));
    }
}
