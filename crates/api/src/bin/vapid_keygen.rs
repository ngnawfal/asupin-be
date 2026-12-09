//! Prints a fresh VAPID key pair for Web Push (`VAPID_PRIVATE_KEY` goes to the server env only).

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use web_push_native::jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair};

fn main() {
    let kp = ES256KeyPair::generate();
    println!(
        "VAPID_PRIVATE_KEY={}",
        URL_SAFE_NO_PAD.encode(kp.to_bytes())
    );
    println!(
        "public key (the API serves it at GET /push/vapid-key): {}",
        URL_SAFE_NO_PAD.encode(kp.public_key().public_key().to_bytes_uncompressed())
    );
}
