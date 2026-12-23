//! Requests in which the device proves itself with its own key: it asks the management service for its
//! strategy, applies it and reports the result.

use super::{create_http_client_async_with_url_strict, sync};
use base::config::keys;
use hbb_common::{
    bail,
    config::{self, Config},
    log,
    sodiumoxide::crypto::sign,
    ResultType,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Duration};

const CONTEXT: &str = "proteodesk-device-proof-v1";
const TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Deserialize)]
struct Challenge {
    challenge: String,
}

#[derive(Deserialize)]
struct Pending {
    strategy: Option<Strategy>,
}

#[derive(Deserialize)]
struct Strategy {
    revision: i64,
    options: HashMap<String, String>,
}

/// Fetches what waits for this device, applies it and reports what the device did not take over.
/// `address` is the configured API server without a slash at the end.
pub(super) async fn handle_pending(address: &str) -> ResultType<()> {
    let answer = send(address, "pending", &json!({})).await?;
    let Some(Strategy { revision, options }) = serde_json::from_str::<Pending>(&answer)?.strategy else {
        return Ok(());
    };
    let rejected = apply(options).await;
    if !rejected.is_empty() {
        log::warn!("Options of strategy revision {revision} that were not applied: {rejected:?}");
    }
    let report = json!({ "strategy": { "revision": revision, "rejected": rejected } });
    send(address, "result", &report).await?;
    log::info!("Strategy revision {revision} reported");
    Ok(())
}

/// The proof covers the address, and the certificate is always checked: otherwise a server in between could
/// pass the proof on and change the answer.
async fn send(address: &str, purpose: &str, body: &Value) -> ResultType<String> {
    let client = create_http_client_async_with_url_strict(address).await?;
    let id = Config::get_id();
    let asked = client
        .post(format!("{address}/api/devices/challenge"))
        .timeout(TIMEOUT)
        .json(&json!({ "id": id }))
        .send()
        .await?
        .error_for_status()?;
    let Challenge { challenge } = asked.json().await?;
    let Some(key) = sign::SecretKey::from_slice(&Config::get_key_pair().0) else {
        bail!("This device has no key");
    };
    let body = body.to_string();
    let message = signed_message(purpose, address, &id, &challenge, body.as_bytes());
    let answer = client
        .post(format!("{address}/api/devices/{purpose}"))
        .timeout(TIMEOUT)
        .header("Content-Type", "application/json")
        .header("X-ProteoDesk-Device", id)
        .header("X-ProteoDesk-Challenge", challenge)
        .header(
            "X-ProteoDesk-Signature",
            crate::encode64(sign::sign_detached(&message, &key).to_bytes()),
        )
        .body(body)
        .send()
        .await?
        .error_for_status()?;
    Ok(answer.text().await?)
}

/// Every field has its length in front, so that no two sets of fields give the same message.
fn signed_message(purpose: &str, address: &str, id: &str, challenge: &str, body: &[u8]) -> Vec<u8> {
    let digest = Sha256::digest(body);
    let fields: [&[u8]; 6] = [
        CONTEXT.as_bytes(),
        purpose.as_bytes(),
        address.as_bytes(),
        id.as_bytes(),
        challenge.as_bytes(),
        &digest,
    ];
    let mut message = Vec::new();
    for field in fields {
        message.extend((field.len() as u32).to_be_bytes());
        message.extend(field);
    }
    message
}

/// Sets the options and returns the names of those that the device did not take over.
async fn apply(options: HashMap<String, String>) -> Vec<String> {
    let (accepted, refused): (HashMap<_, _>, HashMap<_, _>) =
        options.into_iter().partition(|(name, _)| is_settable(name));
    if let Err(error) = sync::handle_config_options(accepted.clone()).await {
        log::error!("Strategy options were not stored: {error}");
    }
    let defaults = config::DEFAULT_SETTINGS.read().unwrap().clone();
    let not_taken = accepted
        .into_iter()
        .filter(|(name, value)| !is_in_effect(value, &Config::get_option(name), defaults.get(name)));
    let mut rejected: Vec<_> = refused.into_iter().chain(not_taken).map(|(name, _)| name).collect();
    rejected.sort_unstable();
    rejected
}

fn is_settable(name: &str) -> bool {
    keys::KEYS_SETTINGS.contains(&name) && !sync::BLOCKED_CONFIG_OPTIONS.contains(&name)
}

/// An empty value asks for the default. A fixed setting of the client wins over what was asked.
fn is_in_effect(wanted: &str, present: &str, default: Option<&String>) -> bool {
    present == wanted || wanted.is_empty() && default.map_or(false, |default| present == default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signed_message_has_the_length_of_every_field() {
        let message = signed_message("pending", "https://desk.example", "123", "ab", b"{}");
        let mut expected = Vec::new();
        for text in [CONTEXT, "pending", "https://desk.example", "123", "ab"] {
            expected.extend([0, 0, 0, text.len() as u8]);
            expected.extend(text.as_bytes());
        }
        expected.extend([0, 0, 0, 32]);
        // SHA-256 of `{}`.
        expected.extend(hex::decode("44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a").unwrap());
        assert_eq!(message, expected);
        assert_ne!(message, signed_message("result", "https://desk.example", "123", "ab", b"{}"));
    }

    #[test]
    fn blocked_and_unknown_options_are_not_settable() {
        assert!(is_settable(keys::OPTION_ENABLE_AUDIO));
        assert!(!is_settable(keys::OPTION_API_SERVER));
        assert!(!is_settable("stop-service"));
        assert!(!is_settable("not-an-option"));
    }

    #[test]
    fn an_option_is_in_effect_when_it_is_read_back() {
        let default = "Y".to_owned();
        assert!(is_in_effect("N", "N", None));
        assert!(!is_in_effect("N", "Y", None));
        assert!(is_in_effect("", "", None));
        assert!(!is_in_effect("", "N", None));
        assert!(is_in_effect("", "Y", Some(&default)));
        assert!(!is_in_effect("", "N", Some(&default)));
        assert!(!is_in_effect("N", "Y", Some(&default)));
    }

    #[tokio::test]
    async fn a_proof_is_only_sent_over_https() {
        let refused = send("http://127.0.0.1:9", "pending", &json!({})).await.unwrap_err();
        assert!(refused.to_string().contains("requires HTTPS"), "{refused}");
    }
}
