//! Requests in which the device proves itself with its own key: it asks the management service for its
//! strategy, for a change of its ID and for sessions to end, carries them out and reports the result.

use super::{create_http_client_async_with_url_strict, sync};
use crate::Connection;
use base::config::keys;
use hbb_common::{
    bail,
    config::{self, Config},
    log,
    protobuf::Message as _,
    rendezvous_proto::{register_pk_response, rendezvous_message, RegisterPk, RendezvousMessage},
    socket_client,
    sodiumoxide::crypto::sign,
    ResultType,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Duration};

const CONTEXT: &str = "proteodesk-device-proof-v1";
const TIMEOUT: Duration = Duration::from_secs(12);
/// hbbs refuses more than three registrations of one ID within a few seconds.
const REGISTER_ATTEMPTS: usize = 3;
const REGISTER_ANSWER_MS: u64 = 3_000;
/// Together ten seconds, in which the service still offers the order.
const END_CHECKS: usize = 100;
const END_CHECK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Deserialize)]
struct Challenge {
    challenge: String,
}

#[derive(Deserialize)]
struct Pending {
    strategy: Option<Strategy>,
    id_change: Option<IdChange>,
    #[serde(default)]
    disconnects: Vec<Disconnect>,
}

#[derive(Deserialize)]
struct Disconnect {
    number: i64,
    conn_id: i32,
    conn_audit_ref: String,
}

#[derive(Deserialize)]
struct IdChange {
    number: i64,
    id: String,
}

#[derive(Deserialize)]
struct Strategy {
    revision: i64,
    options: HashMap<String, String>,
}

/// Fetches what waits for this device, carries it out and reports the result.
/// `address` is the configured API server without a slash at the end.
pub(super) async fn handle_pending(address: &str) -> ResultType<()> {
    let answer = send(address, "pending", &json!({})).await?;
    let Pending {
        strategy,
        id_change,
        disconnects,
    } = serde_json::from_str(&answer)?;
    for order in disconnects {
        // A session that does not end must not keep back the rest. The service offers the order again.
        if let Err(err) = disconnect(address, &order).await {
            log::warn!("Disconnect {} was not completed: {err:?}", order.number);
        }
    }
    if let Some(strategy) = strategy {
        take_strategy(address, strategy).await?;
    }
    if let Some(change) = id_change {
        change_id(address, change).await?;
    }
    Ok(())
}

/// Ends a session and reports it. A session that is already gone is reported too.
async fn disconnect(address: &str, order: &Disconnect) -> ResultType<()> {
    end(order.conn_id, || {
        Connection::is_alive(order.conn_id, &order.conn_audit_ref)
    })
    .await?;
    send(
        address,
        "result",
        &json!({ "disconnect": { "number": order.number } }),
    )
    .await?;
    log::info!("Disconnect {} reported", order.number);
    Ok(())
}

/// Closes a connection and waits until it is gone.
async fn end(id: i32, is_alive: impl Fn() -> bool) -> ResultType<()> {
    if !is_alive() {
        return Ok(());
    }
    sync::close_connections(vec![id]);
    for _ in 0..END_CHECKS {
        if !is_alive() {
            return Ok(());
        }
        hbb_common::tokio::time::sleep(END_CHECK_INTERVAL).await;
    }
    bail!("connection {id} is still open")
}

async fn take_strategy(address: &str, Strategy { revision, options }: Strategy) -> ResultType<()> {
    let rejected = apply(options).await;
    if !rejected.is_empty() {
        log::warn!("Options of strategy revision {revision} that were not applied: {rejected:?}");
    }
    let report = json!({ "strategy": { "revision": revision, "rejected": rejected } });
    send(address, "result", &report).await?;
    log::info!("Strategy revision {revision} reported");
    Ok(())
}

/// Registers the new ID next to the old one and uses it only after the management service moved the device.
/// Until then every failure leaves the old ID in use, and the service offers the change again.
async fn change_id(address: &str, IdChange { number, id }: IdChange) -> ResultType<()> {
    let applied = hbb_common::is_valid_custom_id(&id) && register_everywhere(&id).await?;
    let report = json!({ "id_change": { "number": number, "applied": applied } });
    send(address, "result", &report).await?;
    if applied {
        Config::set_key_confirmed(false);
        Config::set_id(&id);
        log::info!("Change {number} gave this device the ID {id}");
    } else {
        log::warn!("The ID {id} of change {number} is not available");
    }
    Ok(())
}

async fn register_everywhere(id: &str) -> ResultType<bool> {
    let servers = Config::get_rendezvous_servers();
    if servers.is_empty() {
        bail!("There is no ID server to register at");
    }
    for server in servers {
        if !register(&crate::check_port(server, config::RENDEZVOUS_PORT), id).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Asks one hbbs for an ID with the key of this device, from a socket of its own. Returns false when another
/// device has the ID. No answer and every other refusal is an error, because a later attempt can succeed.
async fn register(server: &str, id: &str) -> ResultType<bool> {
    use register_pk_response::Result::*;
    let (mut socket, server) = socket_client::new_udp_for(server, config::CONNECT_TIMEOUT).await?;
    let mut message = RendezvousMessage::new();
    message.set_register_pk(RegisterPk {
        id: id.to_owned(),
        uuid: hbb_common::get_uuid().into(),
        pk: Config::get_key_pair().1.into(),
        no_register_device: Config::no_register_device(),
        ..Default::default()
    });
    for _ in 0..REGISTER_ATTEMPTS {
        socket.send(&message, server.clone()).await?;
        let Some(received) = socket.next_timeout(REGISTER_ANSWER_MS).await else {
            continue;
        };
        let answer = RendezvousMessage::parse_from_bytes(&received?.0)?;
        let Some(rendezvous_message::Union::RegisterPkResponse(answer)) = answer.union else {
            continue;
        };
        return match answer.result.enum_value() {
            Ok(OK) => Ok(true),
            Ok(UUID_MISMATCH | ID_EXISTS | INVALID_ID_FORMAT) => Ok(false),
            other => bail!("The ID server did not register the new ID: {other:?}"),
        };
    }
    bail!("The ID server did not answer")
}

/// The proof covers the address, and the certificate is always checked: otherwise a server in between could
/// pass the proof on and change the answer.
async fn send(address: &str, purpose: &str, body: &Value) -> ResultType<String> {
    let answer = request(address, purpose, body, TIMEOUT).await?;
    Ok(answer.error_for_status()?.text().await?)
}

/// Sends the proven request and returns its answer with any status. `timeout` includes the time to read the answer.
pub(super) async fn request(
    address: &str,
    purpose: &str,
    body: &Value,
    timeout: Duration,
) -> ResultType<reqwest::Response> {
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
        .timeout(timeout)
        .header("Content-Type", "application/json")
        .header("X-ProteoDesk-Device", id)
        .header("X-ProteoDesk-Challenge", challenge)
        .header(
            "X-ProteoDesk-Signature",
            crate::encode64(sign::sign_detached(&message, &key).to_bytes()),
        )
        .body(body)
        .send()
        .await?;
    Ok(answer)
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
    // The privileged capture service keeps its own copy of allow-drm-capture, see sync.rs.
    #[cfg(all(target_os = "linux", feature = "drm"))]
    let drm_capture_was_on = crate::platform::linux::drm_capture_enabled();
    let stored = sync::handle_config_options(accepted.clone()).await;
    #[cfg(all(target_os = "linux", feature = "drm"))]
    crate::platform::linux::sync_drm_capture_to_service(drm_capture_was_on).await;
    if let Err(error) = stored {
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

    /// An hbbs that leaves the first `silent` requests without an answer.
    async fn register_at(silent: usize, result: register_pk_response::Result) -> ResultType<bool> {
        let hbbs = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = hbbs.local_addr().unwrap().to_string();
        let answers = tokio::spawn(async move {
            let mut buffer = [0; 1024];
            for number in 0.. {
                let (length, client) = hbbs.recv_from(&mut buffer).await.unwrap();
                let request = RendezvousMessage::parse_from_bytes(&buffer[..length]).unwrap();
                assert_eq!(request.register_pk().id, "front-desk");
                assert_eq!(request.register_pk().pk, Config::get_key_pair().1);
                if number >= silent {
                    let mut answer = RendezvousMessage::new();
                    answer.set_register_pk_response(hbb_common::rendezvous_proto::RegisterPkResponse {
                        result: result.into(),
                        ..Default::default()
                    });
                    hbbs.send_to(&answer.write_to_bytes().unwrap(), client).await.unwrap();
                }
            }
        });
        let registered = register(&address, "front-desk").await;
        answers.abort();
        registered
    }

    #[tokio::test]
    async fn an_id_is_taken_only_when_hbbs_accepts_it() {
        use register_pk_response::Result::*;
        assert!(register_at(0, OK).await.unwrap());
        for refused in [UUID_MISMATCH, ID_EXISTS, INVALID_ID_FORMAT] {
            assert!(!register_at(0, refused).await.unwrap(), "{refused:?}");
        }
        for unclear in [TOO_FREQUENT, SERVER_ERROR, NOT_SUPPORT, NOT_DEPLOYED] {
            assert!(register_at(0, unclear).await.is_err(), "{unclear:?}");
        }
    }

    #[tokio::test]
    async fn a_lost_registration_is_sent_again() {
        use register_pk_response::Result::OK;
        assert!(register_at(1, OK).await.unwrap());
        assert!(register_at(REGISTER_ATTEMPTS, OK).await.is_err());
    }

    #[tokio::test]
    async fn a_failed_report_keeps_the_old_id() {
        let before = Config::get_id();
        // The service cannot be reached over HTTP, so the change must not take effect. "no" is not a valid ID.
        let change = IdChange { number: 1, id: "no".to_owned() };
        assert!(change_id("http://127.0.0.1:9", change).await.is_err());
        assert_eq!(Config::get_id(), before);
    }

    #[tokio::test]
    async fn a_proof_is_only_sent_over_https() {
        let refused = send("http://127.0.0.1:9", "pending", &json!({})).await.unwrap_err();
        assert!(refused.to_string().contains("requires HTTPS"), "{refused}");
    }

    #[tokio::test]
    async fn a_session_is_reported_only_after_it_has_ended() {
        let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let mut orders = sync::signal_receiver();
        let session = alive.clone();
        let closing = tokio::spawn(async move {
            // Another test may ask for another connection.
            while orders.recv().await.unwrap() != [41] {}
            tokio::time::sleep(END_CHECK_INTERVAL * 3).await;
            session.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        let is_alive = || alive.load(std::sync::atomic::Ordering::SeqCst);
        end(41, is_alive).await.unwrap();
        assert!(!is_alive());
        closing.await.unwrap();
        // Nobody is asked for a session that is already gone.
        let mut orders = sync::signal_receiver();
        end(42, || false).await.unwrap();
        while let Ok(ids) = orders.try_recv() {
            assert_ne!(ids, [42]);
        }
    }

    #[tokio::test]
    async fn a_session_that_does_not_end_is_an_error() {
        assert!(end(43, || true).await.is_err());
    }
}
