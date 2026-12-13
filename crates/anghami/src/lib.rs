//! Anghami: sign-in with the browser's session cookies, and the catalog, the library and the
//! streams over the web gateway the official player uses. `API_NOTES.md` records what the
//! gateway sends and where each detail was found.

mod api;
mod auth;
mod cipher;
mod client;
mod links;
mod lyrics;
mod playback;
mod wire;

use std::sync::Arc;

use anyhow::{Context as _, Result};
use async_trait::async_trait;
use music::{
    Features, InputSource, MusicProvider, PlaybackFactory, PromptSink, ProviderSession, Shape,
    SignIn, SignInPrompt, WebSignIn,
};

pub use auth::{Credentials, parse as cookies};
pub use client::AnghamiClient;
pub use lyrics::AnghamiLyrics;

/// The page the sign-in window opens.
const SIGN_IN_URL: &str = "https://play.anghami.com/login";
/// Once the cookies land, the window navigates here on its own.
const LANDING: &str = "play.anghami.com";
/// The cookie filter runs on bare domains (see `webview`'s `matches`), so no leading dot.
const COOKIE_DOMAIN: &str = "anghami.com";

pub struct AnghamiProvider;

impl AnghamiProvider {
    pub fn new() -> Self {
        Self
    }

    /// A smaller copy of an Anghami cover that still covers `edge` physical pixels, for the
    /// artwork cache. `None` for a url Anghami's image server did not hand out.
    pub fn thumbnail_at(cover: &str, edge: u32) -> Option<String> {
        wire::thumbnail_at(cover, edge)
    }

    /// Signs in with a pasted or captured `Cookie` header, and keeps the session it opened.
    async fn connect(cookies: &str) -> Result<ProviderSession> {
        let credentials = auth::parse(cookies)?;
        let client = AnghamiClient::connect(&credentials)
            .await
            .context("cannot reach anghami with that session")?;
        auth::store(&client.credentials().await)?;
        Ok(session(client).await)
    }

    async fn restore_stored() -> Result<Option<ProviderSession>> {
        let Some(remembered) = auth::load() else {
            return Ok(None);
        };
        match AnghamiClient::connect(&remembered).await {
            Ok(client) => {
                auth::store(&client.credentials().await)?;
                Ok(Some(session(client).await))
            }
            Err(error) if music::trouble::offline(&format!("{error:#}")) => Err(error),
            Err(error) => {
                log::warn!("anghami: the stored session is no longer usable: {error:#}");
                Ok(None)
            }
        }
    }
}

async fn session(client: AnghamiClient) -> ProviderSession {
    ProviderSession {
        profile: client.profile().await,
        playback: playback::factory(client.clone()),
        shape: Shape::Saved,
        authenticated: true,
        features: Features::default(),
        api: Arc::new(client),
    }
}

impl Default for AnghamiProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MusicProvider for AnghamiProvider {
    fn name(&self) -> &'static str {
        "Anghami"
    }

    fn slug(&self) -> &'static str {
        "anghami"
    }

    /// Downloads play from the vault with the stored cookies alone, so they play offline.
    fn offline_playback(&self) -> Option<Arc<dyn PlaybackFactory>> {
        let client = AnghamiClient::offline(&auth::load()?)
            .inspect_err(|error| log::warn!("anghami: cannot build an offline client: {error:#}"))
            .ok()?;
        Some(playback::factory(client))
    }

    fn link(&self, link: &str) -> Option<music::link::Linked> {
        links::read(link)
    }

    fn reach(&self) -> Option<String> {
        Some("coussa.anghami.com".to_owned())
    }

    fn sign_in_options(&self) -> Vec<SignIn> {
        vec![SignIn::Secret]
    }

    fn stored(&self) -> bool {
        auth::load().is_some()
    }

    fn public_art(&self) -> bool {
        // covers live on artwork.anghcdn.co, open to anyone with the url
        true
    }

    async fn restore(&self) -> Result<Option<ProviderSession>> {
        Self::restore_stored().await
    }

    async fn sign_in(
        &self,
        method: SignIn,
        prompt: PromptSink,
        mut input: InputSource,
    ) -> Result<ProviderSession> {
        match method {
            SignIn::Secret | SignIn::Default => {
                prompt(SignInPrompt::Secret);
                let cookies = input.recv().await.context("sign-in was cancelled")?;
                Self::connect(&cookies).await
            }
            SignIn::Anonymous => Err(anyhow::anyhow!("anghami has no anonymous sign-in")),
            SignIn::Path(_) => Err(anyhow::anyhow!(
                "anghami does not sign in with a folder path"
            )),
            SignIn::Credentials { .. } => Err(anyhow::anyhow!(
                "anghami does not sign in with a server address"
            )),
        }
    }

    fn sign_out(&self) {
        auth::forget();
    }

    fn web_sign_in(&self) -> Option<WebSignIn> {
        Some(WebSignIn {
            url: SIGN_IN_URL,
            landing: LANDING,
            domain: COOKIE_DOMAIN,
            proof: auth::PROOF,
            agent: None,
        })
    }
}
