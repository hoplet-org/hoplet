//! Client-side X25519 + XChaCha20-Poly1305 sealed box encryption for `vault:` secrets.
//!
//! Wire format (base64): `0x01 || ephemeral_x25519_pubkey(32) || xnonce(24) || ciphertext`.
//! Matches `hoplet-server`'s `Vault::unseal_box` byte-for-byte so secret plaintext never crosses
//! TLS-terminating intermediaries or logs.

use anyhow::{Context, Result, anyhow, bail};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};
use ring::{
    agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral},
    rand::{SecureRandom, SystemRandom},
};
use sha2::{Digest, Sha256};

/// Seal `plaintext` to the server's X25519 public key from `GET /api/v1/meta.sealed_box_public_key`.
pub fn seal_secret_box(server_pubkey_b64: &str, plaintext: &str) -> Result<String> {
    let server_pub = STANDARD_NO_PAD
        .decode(server_pubkey_b64.trim())
        .or_else(|_| STANDARD.decode(server_pubkey_b64.trim()))
        .context("decoding server sealed_box_public_key")?;
    if server_pub.len() != 32 {
        bail!("server sealed_box_public_key must be 32 bytes");
    }

    let rng = SystemRandom::new();
    let eph_priv = EphemeralPrivateKey::generate(&X25519, &rng)
        .map_err(|_| anyhow!("generating ephemeral X25519 key"))?;
    let eph_pub = eph_priv
        .compute_public_key()
        .map_err(|_| anyhow!("computing ephemeral X25519 public key"))?;
    let eph_pub_bytes = eph_pub.as_ref().to_vec();

    let peer = UnparsedPublicKey::new(&X25519, &server_pub);
    let sym_key: [u8; 32] = agree_ephemeral(eph_priv, &peer, |shared| {
        let mut h = Sha256::new();
        h.update(b"hoplet-sealed-box-v1:");
        h.update(shared);
        h.update(&eph_pub_bytes);
        h.update(&server_pub);
        let out: [u8; 32] = h.finalize().into();
        out
    })
    .map_err(|_| anyhow!("X25519 key agreement failed"))?;

    let mut nonce = [0u8; 24];
    rng.fill(&mut nonce)
        .map_err(|_| anyhow!("generating random nonce"))?;

    let cipher = XChaCha20Poly1305::new_from_slice(&sym_key)
        .map_err(|_| anyhow!("initializing XChaCha20Poly1305"))?;
    let ct = cipher
        .encrypt(&XNonce::from(nonce), plaintext.as_bytes())
        .map_err(|_| anyhow!("sealing secret"))?;

    let mut out = Vec::with_capacity(1 + 32 + 24 + ct.len());
    out.push(0x01);
    out.extend_from_slice(&eph_pub_bytes);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(STANDARD_NO_PAD.encode(out))
}

/// Generate a cryptographically random URL-safe secret (e.g. 24 bytes -> 32 chars).
pub fn random_url_safe_secret(num_bytes: usize) -> Result<String> {
    let rng = SystemRandom::new();
    let mut buf = vec![0u8; num_bytes];
    rng.fill(&mut buf)
        .map_err(|_| anyhow!("generating random secret bytes"))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

/// A 256-bit key formatted for catalog apps expecting hexadecimal credentials.
pub fn random_catalog_key() -> Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow!("generating catalog key"))?;
    Ok(hex::encode(bytes))
}
