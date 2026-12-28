use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use openssl::{
    hash::MessageDigest,
    pkey::{PKey, Private},
    rand::rand_bytes,
    rsa::Rsa,
    sign::{Signer, Verifier},
    symm::{Cipher, decrypt_aead, encrypt_aead},
};
use std::{fs, io::Write, os::unix::fs::OpenOptionsExt};

pub fn random() -> Result<String> {
    let mut b = [0; 32];
    rand_bytes(&mut b)?;
    Ok(B64.encode(b))
}

pub fn digest(kind: &str, value: &str) -> String {
    B64.encode(openssl::sha::sha256(format!("{kind}\0{value}").as_bytes()))
}

pub fn equal(a: &str, b: &str) -> bool {
    a.len() == b.len() && openssl::memcmp::eq(a.as_bytes(), b.as_bytes())
}

pub fn mac(root: &[u8], s: &str) -> Result<[u8; 32]> {
    let key = PKey::hmac(root)?;
    let mut m = Signer::new(MessageDigest::sha256(), &key)?;
    let mut out = [0; 32];
    m.sign_oneshot(&mut out, s.as_bytes())?;
    Ok(out)
}

pub async fn publish(
    db: &mut SqliteConnection,
    c: &Config,
    root: &[u8],
    activate: bool,
) -> Result<String> {
    let kid = uuid::Uuid::new_v4().to_string();
    let rsa = Rsa::generate(2048)?;
    let jwk = json!({"kty":"RSA","use":"sig","alg":"RS256","kid":kid,"n":B64.encode(rsa.n().to_vec()),"e":B64.encode(rsa.e().to_vec())});
    let mut iv = [0; 12];
    rand_bytes(&mut iv)?;
    let mut tag = [0; 16];
    let ciphertext = encrypt_aead(
        Cipher::aes_256_gcm(),
        &mac(root, "tkid/signing/v1")?,
        Some(&iv),
        kid.as_bytes(),
        &rsa.private_key_to_der()?,
        &mut tag,
    )?;
    let file = format!("{kid}.enc");
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(c.data_dir.join(&file))?;
    for part in [&iv[..], &tag, &ciphertext] {
        f.write_all(part)?;
    }
    f.sync_all()?;
    sqlx::query(
        "INSERT INTO signing_keys(kid,jwk,file,published,activated)
         VALUES(?,?,?,?,?)",
    )
    .bind(&kid)
    .bind(jwk.to_string())
    .bind(file)
    .bind(now())
    .bind(activate.then(now))
    .execute(db)
    .await?;
    Ok(kid)
}

pub fn read(c: &Config, root: &[u8], kid: &str) -> Result<PKey<Private>> {
    uuid::Uuid::parse_str(kid)?;
    let b = fs::read(c.data_dir.join(format!("{kid}.enc")))?;
    ensure!(b.len() > 28);
    let der = decrypt_aead(
        Cipher::aes_256_gcm(),
        &mac(root, "tkid/signing/v1")?,
        Some(&b[..12]),
        kid.as_bytes(),
        &b[28..],
        &b[12..28],
    )?;
    Ok(PKey::from_rsa(Rsa::private_key_from_der(&der)?)?)
}

pub async fn active(db: &mut SqliteConnection) -> Result<String> {
    Ok(sqlx::query_scalar(
        "SELECT kid FROM signing_keys WHERE activated IS NOT NULL AND retired IS NULL",
    )
    .fetch_one(db)
    .await?)
}

pub fn sign(c: &Config, root: &[u8], kid: &str, claims: &Value) -> Result<String> {
    let header = json!({"typ":"JWT","alg":"RS256","kid":kid});
    let input = format!(
        "{}.{}",
        B64.encode(header.to_string()),
        B64.encode(claims.to_string())
    );
    let key = read(c, root, kid)?;
    let mut signer = Signer::new(MessageDigest::sha256(), &key)?;
    let sig = signer.sign_oneshot_to_vec(input.as_bytes())?;
    Ok(format!("{input}.{}", B64.encode(sig)))
}

pub async fn hint(db: &mut SqliteConnection, c: &Config, token: &str, aud: &str) -> Result<String> {
    let (data, sig) = token.rsplit_once('.').context("hint")?;
    let (head, body) = data.split_once('.').context("hint")?;
    let h: Value = serde_json::from_slice(&B64.decode(head)?)?;
    ensure!(h["alg"] == "RS256");
    let jwk: String = sqlx::query_scalar(
        "SELECT jwk FROM signing_keys WHERE kid=? AND activated IS NOT NULL AND removed IS NULL",
    )
    .bind(h["kid"].as_str().context("kid")?)
    .fetch_one(db)
    .await?;
    let j: Value = serde_json::from_str(&jwk)?;
    let number = |k: &str| -> Result<_> {
        Ok(openssl::bn::BigNum::from_slice(
            &B64.decode(j[k].as_str().context("key")?)?,
        )?)
    };
    let key = PKey::from_rsa(Rsa::from_public_components(number("n")?, number("e")?)?)?;
    ensure!(
        Verifier::new(MessageDigest::sha256(), &key)?
            .verify_oneshot(&B64.decode(sig)?, data.as_bytes())?
    );
    let p: Value = serde_json::from_slice(&B64.decode(body)?)?;
    ensure!(
        p["iss"] == c.issuer && p["aud"] == aud && p["exp"].as_i64().is_some_and(|t| t > now())
    );
    Ok(p["sub"].as_str().context("sub")?.into())
}
