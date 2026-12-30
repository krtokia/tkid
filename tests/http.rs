use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;
use serde_json::Value;
use std::process::{Command, Stdio};

#[derive(Deserialize)]
struct Sample {
    n: String,
    e: String,
    jwt: String,
    auth_time: i64,
}

macro_rules! rp_tests {
    ($($group:ident),+) => {$(
        #[test]
        fn $group() { local_rp(stringify!($group)); }
    )+};
}
rp_tests!(
    oidc_flow,
    pkce,
    redirect,
    code_reuse,
    client_auth,
    claims,
    prompt,
    passkeys,
    logout,
    backup_restore,
    themes,
    account_keys,
    account_view,
    password,
    user_enroll,
    session_csrf,
    backoff_proxy
);

fn local_rp(group: &str) {
    // Only the private child pipe carries ID-token fixtures. No credential
    // arguments, files or diagnostic dumps are needed.
    let output = Command::new("node")
        .args(["tests/rp.mjs", env!("CARGO_BIN_EXE_tkid"), group])
        .env("RP_TEST_PIPE", "1")
        .stderr(Stdio::inherit())
        .output()
        .expect("Node.js 24 is required for the independent RP");
    assert!(output.status.success());

    let mut checks = Validation::new(Algorithm::RS256);
    checks.set_issuer(&["https://op.example.test"]);
    checks.set_audience(&["rp"]);
    checks.leeway = 0;
    let samples = serde_json::Deserializer::from_slice(&output.stdout).into_iter::<Sample>();
    let mut count = 0;
    for sample in samples {
        let Sample {
            n,
            e,
            jwt,
            auth_time,
        } = sample.unwrap();
        let key = DecodingKey::from_rsa_components(&n, &e).unwrap();
        let claims = decode::<Value>(&jwt, &key, &checks).unwrap().claims;
        assert_eq!(claims["nonce"], "nonce-시험");
        assert_eq!(claims["auth_time"], auth_time);
        assert_eq!(claims["exp"], claims["iat"].as_i64().unwrap() + 300);
        let mut altered = jwt.into_bytes();
        let signature = altered.iter().rposition(|b| *b == b'.').unwrap() + 1;
        altered[signature] = if altered[signature] == b'A' {
            b'B'
        } else {
            b'A'
        };
        assert!(decode::<Value>(std::str::from_utf8(&altered).unwrap(), &key, &checks).is_err());
        count += 1;
    }
    assert_eq!(
        count,
        match group {
            "oidc_flow" => 2,
            "backup_restore" => 1,
            _ => 0,
        },
        "expected both signing keys"
    );
}
