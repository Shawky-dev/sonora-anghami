//! Anghami's web gateway on `coussa.anghami.com`, the one the official web player uses: plain
//! GET calls for the catalog and the library, and the encrypted calls that open a session and
//! hand out stream urls. Everything that knows this transport lives here, so another way in
//! (the official SDK) replaces this file and leaves the mapping in `api.rs` alone.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use music::UserProfile;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;
use tokio::sync::RwLock;

use crate::auth::{self, Credentials};
use crate::cipher::{self, Direction};

const GATEWAY: &str = "https://coussa.anghami.com";
const ORIGIN: &str = "https://play.anghami.com";
/// The agent every call goes out with. `download`'s signature is tied to it, so it is one
/// constant rather than whatever the HTTP client would say.
pub(crate) const AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:142.0) Gecko/20100101 Firefox/142.0";
/// How this client names itself in the account's device list.
const DEVICE: &str = "Sonora";
/// The plan `authenticate` reports for a paying account.
const PAID: &str = "3";
/// The level a free account streams at, whatever it picked.
const FREE_LEVEL: &str = "64";
/// The web player's audio engine and app versions, which `download` reports.
const ENGINE: &str = "1.4.282";
const WEB_VERSION: &str = "0.13.20";
/// How long a session is used before it is renewed, the web player's own interval. Anghami
/// ends idle sessions, so an app left open for a day would otherwise stop answering.
const RENEW_AFTER: Duration = Duration::from_secs(60 * 60);

/// A signed-in Anghami session. Cheap to clone; every clone shares the session.
#[derive(Clone)]
pub struct AnghamiClient {
    inner: Arc<Inner>,
}

struct Inner {
    transport: Transport,
    session: RwLock<Session>,
}

/// The HTTP client and the device id every call is made with.
struct Transport {
    http: reqwest::Client,
    fingerprint: String,
}

/// What `authenticate` handed out for this run.
#[derive(Clone)]
struct Session {
    /// The session id every call carries, and the one stored for the next launch.
    sid: String,
    /// The keys of the encrypted calls after `authenticate`.
    request_key: String,
    reply_key: String,
    /// What `download`'s timestamp signature is keyed with.
    signing_key: String,
    /// The `HQ` level `download` asks for: the account's pick on a paid plan, 64 otherwise.
    level: String,
    profile: UserProfile,
    /// When `authenticate` handed this out.
    signed: Instant,
}

/// Whether a plain call carries the session. `GETsongdata` refuses a signed call (error 90) and
/// answers an anonymous one, so it goes without.
#[derive(Clone, Copy)]
pub(crate) enum Signed {
    Yes,
    No,
}

/// A sealed call: where it goes, what it carries, and the keys either way.
struct Sealed<'a> {
    path: &'a str,
    sid: &'a str,
    /// The parameters the body carries and the query repeats.
    params: &'a [(&'a str, String)],
    /// Parameters only the query carries.
    query: &'a [(&'a str, String)],
    request_key: &'a str,
    reply_key: &'a str,
    ts: u64,
    content_type: &'static str,
}

impl AnghamiClient {
    /// Opens a session from stored or freshly captured cookies.
    pub async fn connect(credentials: &Credentials) -> Result<Self> {
        let transport = Transport::new(credentials)?;
        let session = transport.authenticate(&credentials.session).await?;
        Ok(Self::with(transport, session))
    }

    /// A client from the stored cookies alone, without signing in, for playing downloads with
    /// no network. It has no keys, so any call to Anghami fails until a renewal, an hour on,
    /// signs it in for real.
    pub(crate) fn offline(credentials: &Credentials) -> Result<Self> {
        let session = Session {
            sid: credentials.session.clone(),
            request_key: String::new(),
            reply_key: String::new(),
            signing_key: String::new(),
            level: String::new(),
            profile: UserProfile::default(),
            signed: Instant::now(),
        };
        Ok(Self::with(Transport::new(credentials)?, session))
    }

    fn with(transport: Transport, session: Session) -> Self {
        Self {
            inner: Arc::new(Inner {
                transport,
                session: RwLock::new(session),
            }),
        }
    }

    /// What to store so the next launch signs in again: the newest session id and the
    /// fingerprint it belongs to.
    pub(crate) async fn credentials(&self) -> Credentials {
        Credentials {
            session: self.session().await.sid,
            fingerprint: self.inner.transport.fingerprint.clone(),
        }
    }

    /// The HTTP client the stream urls are signed for. The CDN refuses a url fetched with any
    /// other user agent, so the audio is downloaded through this one.
    pub fn http(&self) -> &reqwest::Client {
        &self.inner.transport.http
    }

    /// The `HQ` level songs are fetched at, which tells two kept copies of one song apart.
    pub(crate) async fn level(&self) -> String {
        self.session().await.level
    }

    pub(crate) async fn profile(&self) -> UserProfile {
        self.session().await.profile
    }

    /// The current session, renewed first once it is [`RENEW_AFTER`] old. A renewal that fails
    /// keeps the old session for another round rather than failing the call.
    async fn session(&self) -> Session {
        {
            let session = self.inner.session.read().await;
            if session.signed.elapsed() < RENEW_AFTER {
                return session.clone();
            }
        }
        let mut session = self.inner.session.write().await;
        if session.signed.elapsed() >= RENEW_AFTER {
            match self.inner.transport.authenticate(&session.sid).await {
                Ok(renewed) => {
                    *session = renewed;
                    let credentials = Credentials {
                        session: session.sid.clone(),
                        fingerprint: self.inner.transport.fingerprint.clone(),
                    };
                    if let Err(error) = auth::store(&credentials) {
                        log::warn!("anghami: cannot store the renewed session: {error:#}");
                    }
                    log::debug!("anghami: renewed the session");
                }
                Err(error) => {
                    log::warn!("anghami: cannot renew the session: {error:#}");
                    session.signed = Instant::now();
                }
            }
        }
        session.clone()
    }

    /// A plain `gateway.php?type=kind` call.
    pub(crate) async fn gateway(
        &self,
        kind: &str,
        params: &[(&str, &str)],
        signed: Signed,
    ) -> Result<Value> {
        let mut all = vec![("type", kind), ("angh_type", kind)];
        all.extend_from_slice(params);
        self.call("gateway.php", &all, None, signed)
            .await
            .with_context(|| format!("anghami's {kind} failed"))
    }

    /// A plain call to one of the gateway's REST paths, such as search.
    pub(crate) async fn rest(&self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        self.call(path, params, None, Signed::Yes)
            .await
            .with_context(|| format!("anghami's {path} failed"))
    }

    /// A plain `gateway.php?type=kind` POST with a form body, as the library writes go.
    pub(crate) async fn gateway_post(&self, kind: &str, form: &[(&str, &str)]) -> Result<Value> {
        self.call(
            "gateway.php",
            &[("angh_type", kind)],
            Some(form),
            Signed::Yes,
        )
        .await
        .with_context(|| format!("anghami's {kind} failed"))
    }

    /// One plain call: a GET, or a POST when it carries a form.
    async fn call(
        &self,
        path: &str,
        params: &[(&str, &str)],
        form: Option<&[(&str, &str)]>,
        signed: Signed,
    ) -> Result<Value> {
        let sid = match signed {
            Signed::Yes => self.session().await.sid,
            Signed::No => String::new(),
        };
        let fingerprint = &self.inner.transport.fingerprint;
        let http = &self.inner.transport.http;
        let request = match form {
            Some(form) => http.post(format!("{GATEWAY}/{path}")).form(form),
            None => http.get(format!("{GATEWAY}/{path}")),
        };
        let reply: Value = request
            .query(&[
                ("lang", "en"),
                ("language", "en"),
                ("userlanguageprod", "en"),
                ("output", "jsonhp"),
                ("web2", "true"),
                ("sid", sid.as_str()),
                ("appsid", sid.as_str()),
                ("fingerprint", fingerprint.as_str()),
            ])
            .query(params)
            .header("Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .send()
            .await
            .map_err(reqwest::Error::without_url)?
            .error_for_status()
            .map_err(reqwest::Error::without_url)?
            .json()
            .await
            .map_err(reqwest::Error::without_url)?;
        refused(&reply)?;
        Ok(reply)
    }

    /// The url of one song's audio at the level the plan allows: a whole AAC file in MP4 on
    /// Anghami's CDN that takes ranged requests. The url carries a token that expires, so a
    /// download that outlives it asks again.
    pub async fn stream_url(&self, song_id: &str) -> Result<String> {
        let session = self.session().await;
        let now = now();
        let ts_ms = now.as_millis() as u64;
        let params = [
            ("HQ", session.level.clone()),
            ("fileid", song_id.to_owned()),
            ("output", "jsonhp".to_owned()),
            ("retry", "0".to_owned()),
            ("abortControllerKey", song_id.to_owned()),
            ("ae_v", ENGINE.to_owned()),
            ("ae_w", WEB_VERSION.to_owned()),
            ("ae_p", "sonora01".to_owned()),
            ("ae_r", "load".to_owned()),
            ("abortSignal", "[object AbortSignal]".to_owned()),
            ("ts", ts_ms.to_string()),
            (
                "ts_hashed",
                cipher::ts_hashed(ts_ms, AGENT, &session.signing_key),
            ),
        ];
        let query = [
            ("language", "en".to_owned()),
            ("appsid", session.sid.clone()),
            ("web2", "true".to_owned()),
            ("lang", "en".to_owned()),
            ("userlanguageprod", "en".to_owned()),
            ("fingerprint", self.inner.transport.fingerprint.clone()),
            ("sid", session.sid.clone()),
        ];
        let reply = self
            .inner
            .transport
            .sealed(Sealed {
                path: "download",
                sid: &session.sid,
                params: &params,
                query: &query,
                request_key: &session.request_key,
                reply_key: &session.reply_key,
                ts: now.as_secs(),
                content_type: "application/x-www-form-urlencoded",
            })
            .await
            .with_context(|| format!("cannot get the stream of anghami song {song_id}"))?;
        let location = text(&reply["location"]);
        if !location.starts_with("https://") {
            bail!("anghami gave no stream for song {song_id}");
        }
        Ok(location)
    }
}

impl Transport {
    fn new(credentials: &Credentials) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(AGENT)
            .build()
            .context("cannot build the anghami http client")?;
        Ok(Self {
            http,
            fingerprint: credentials.fingerprint.clone(),
        })
    }

    /// Trades a session id for a fresh one and the keys of this run. The web player adds a
    /// reCAPTCHA token here, which the gateway does not require.
    async fn authenticate(&self, sid: &str) -> Result<Session> {
        let ts = now().as_secs();
        let fingerprint = &self.fingerprint;
        let params = [
            ("language", "en".to_owned()),
            ("web2", "true".to_owned()),
            ("lang", "en".to_owned()),
            ("userlanguageprod", "en".to_owned()),
            ("output", "jsonhp".to_owned()),
            ("appsid", sid.to_owned()),
            ("sid", sid.to_owned()),
            ("devicename", DEVICE.to_owned()),
            ("reauthenticate", "true".to_owned()),
            ("disableCaptcha", "true".to_owned()),
            ("supports_atmos", "false".to_owned()),
            ("udid", fingerprint.clone()),
            ("fingerprint", fingerprint.clone()),
            ("type", "authenticate".to_owned()),
            ("angh_type", "authenticate".to_owned()),
        ];
        let reply = self
            .sealed(Sealed {
                path: "gateway.php",
                sid,
                params: &params,
                query: &[],
                request_key: &cipher::derived(fingerprint, ts, Direction::Request),
                reply_key: &cipher::derived(fingerprint, ts, Direction::Reply),
                ts,
                content_type: "application/octet-stream",
            })
            .await
            .context("cannot open an anghami session")?;
        session(&reply)
    }

    /// Sends one encrypted call and answers its decrypted JSON.
    async fn sealed(&self, call: Sealed<'_>) -> Result<Value> {
        let body = cipher::seal(call.params, call.request_key)?;
        let response = self
            .http
            .post(format!("{GATEWAY}/{}", call.path))
            .query(call.params)
            .query(call.query)
            .query(&[("ngsw-bypass", "true")])
            .header("Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .header(CONTENT_TYPE, call.content_type)
            .header("X-ANGH-SESSION", call.sid)
            .header("X-ANGH-ENCPAYLOAD", "5")
            .header("X-ANGH-TS", call.ts.to_string())
            .header("x-angh-udid", self.fingerprint.to_lowercase())
            .body(body)
            .send()
            .await
            .with_context(|| format!("cannot reach anghami's {}", call.path))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .with_context(|| format!("cannot read anghami's {} reply", call.path))?;
        let frame = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| value["reply"].as_str().map(str::to_owned))
            .unwrap_or(text);
        let plain = cipher::open(&frame, call.reply_key)
            .with_context(|| format!("anghami's {} answered {status} unreadably", call.path))?;
        let value: Value = serde_json::from_str(&plain).with_context(|| {
            format!(
                "anghami's {} answered {status}: {}",
                call.path,
                plain.trim()
            )
        })?;
        refused(&value)?;
        Ok(value)
    }
}

/// The session an `authenticate` reply describes.
fn session(reply: &Value) -> Result<Session> {
    let found = &reply["authenticate"];
    let found = if found.is_object() { found } else { reply };
    let text = |key: &str| self::text(&found[key]);
    let sid = text("socketsessionid");
    if sid.is_empty() || text("reqkey").is_empty() {
        bail!("anghami refused the session; sign in to play.anghami.com again");
    }
    let name = match text("fullname") {
        name if !name.trim().is_empty() => name,
        _ => format!("{} {}", text("fname"), text("lname")),
    };
    let level = match text("plantype") == PAID {
        true => self::text(&found["audioQuality"]["selectedStreamValue"]),
        false => String::new(),
    };
    Ok(Session {
        sid,
        request_key: text("reqkey"),
        reply_key: text("reskey"),
        signing_key: text("signingkey"),
        level: match level.is_empty() {
            true => FREE_LEVEL.to_owned(),
            false => level,
        },
        profile: UserProfile {
            id: text("anid"),
            display_name: name.trim().to_owned(),
            avatar: Some(text("picture")).filter(|url| url.starts_with("http")),
        },
        signed: Instant::now(),
    })
}

/// Fails on a reply that carries the gateway's error object, with its message.
fn refused(reply: &Value) -> Result<()> {
    let error = &reply["error"];
    if error.is_null() {
        return Ok(());
    }
    let message = match &error["message"] {
        Value::String(message) => message.clone(),
        _ => error.to_string(),
    };
    Err(Refused(message).into())
}

/// Anghami answering a call with an error of its own, such as music not offered in the
/// listener's country, rather than the call failing on the way.
#[derive(Debug)]
pub(crate) struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "anghami refused the call: {}", self.0)
    }
}

impl std::error::Error for Refused {}

/// Whether Anghami itself refused, under any context added since.
pub(crate) fn is_refused(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<Refused>())
}

/// A field as text, whether the gateway sent it as a string or a number.
pub(crate) fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

fn now() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A region refusal stays recognisable under the context a call adds, and a failure on the
    /// way does not pass for one.
    #[test]
    fn tells_a_refusal_from_a_failed_call() {
        let reply = json!({"error": {"message": "not available in your country", "code": 1}});
        let refusal = refused(&reply)
            .context("anghami's GETartistprofile failed")
            .unwrap_err();
        assert!(is_refused(&refusal));
        assert!(!is_refused(&anyhow::anyhow!("operation timed out")));
        assert!(refused(&json!({"status": "ok"})).is_ok());
    }

    #[test]
    fn reads_a_paid_session() {
        let reply = json!({"authenticate": {
            "socketsessionid": "s", "reqkey": "q", "reskey": "r", "signingkey": "k",
            "plantype": 3, "audioQuality": {"selectedStreamValue": "196"},
            "anid": 42, "fullname": "", "fname": "Ada", "lname": "L",
            "picture": "https://example.com/a.jpg"
        }});
        let session = session(&reply).unwrap();
        assert_eq!(session.level, "196");
        assert_eq!(session.profile.id, "42");
        assert_eq!(session.profile.display_name, "Ada L");
    }

    /// A free plan streams at 64 whatever quality the account picked.
    #[test]
    fn a_free_plan_streams_at_64() {
        let reply = json!({"authenticate": {
            "socketsessionid": "s", "reqkey": "q", "plantype": "0",
            "audioQuality": {"selectedStreamValue": "196"}
        }});
        assert_eq!(session(&reply).unwrap().level, "64");
    }

    #[test]
    fn a_reply_without_keys_is_a_refusal() {
        assert!(session(&json!({"authenticate": {"socketsessionid": "s"}})).is_err());
    }
}
