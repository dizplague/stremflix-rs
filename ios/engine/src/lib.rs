//! The Stremflix-rs library behind one JSON call interface, for the iOS app. `ffi` exposes it to Swift.

mod ffi;

use anyhow::{Context, Result, bail, ensure};
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use stremflix_rs::addon::{AddonClient, DeepLink, Manifest, addon_base, is_youtube, parse_deep_link, parse_magnet_hash, safe_http_url, sanitize_text, valid_id};
use stremflix_rs::db::{Db, Progress};
use stremflix_rs::key;
use stremflix_rs::torrent::{Listen, Options, Profile, SeedLimit, TorrentEngine};
use tokio::sync::OnceCell;

/// Stopped torrents kept on disk for a quick replay. Smaller than on a desktop: phones have less room.
const TORRENT_CACHE: u64 = 512 * 1024 * 1024;

/// One call: `method` names the variant, `params` holds its fields.
#[derive(Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Request {
    /// Installed addons in priority order.
    #[serde(rename = "addons.list")]
    AddonsList {},
    /// Installs from a manifest URL or a `stremio://` link, or refreshes one already installed.
    #[serde(rename = "addons.add")]
    AddonsAdd { url: String },
    #[serde(rename = "addons.remove")]
    AddonsRemove { url: String },
    /// The rows of the home page; `catalog` loads each one.
    #[serde(rename = "home")]
    Home {},
    #[serde(rename = "catalog")]
    Catalog {
        addon: String,
        kind: String,
        id: String,
        #[serde(default)]
        skip: usize,
    },
    /// Searches every searchable catalog; duplicates keep the first addon's entry.
    #[serde(rename = "search")]
    Search { query: String },
    #[serde(rename = "meta")]
    Meta { kind: String, id: String },
    /// Streams of a movie or an episode (its video id), from every addon that serves it.
    #[serde(rename = "streams")]
    Streams { kind: String, id: String },
    /// Turns a stream's `source` into a URL a player can open; a torrent gets a local one.
    #[serde(rename = "play")]
    Play { source: String },
    /// Playback ended: stops every torrent.
    #[serde(rename = "stop")]
    Stop {},
    /// Continue Watching, most recent first.
    #[serde(rename = "progress.list")]
    ProgressList {},
    /// `source` is the stream's own, not the local URL from `play`, which changes with every launch.
    #[serde(rename = "progress.save")]
    ProgressSave {
        kind: String,
        id: String,
        title: String,
        source: String,
        position: f64,
        duration: f64,
        #[serde(default)]
        poster: Option<String>,
    },
    #[serde(rename = "progress.remove")]
    ProgressRemove { kind: String, id: String },
}

pub struct Engine {
    dir: PathBuf,
    dht: bool,
    /// Never held across an await.
    db: Mutex<Db>,
    client: AddonClient,
    /// Started by the first torrent, so browsing opens no peer connections.
    torrents: OnceCell<Arc<TorrentEngine>>,
}

impl Engine {
    pub fn open(dir: &Path, dht: bool) -> Result<Self> {
        std::fs::create_dir_all(dir).context("create the data folder")?;
        let db = Db::open(&dir.join("stremflix-rs.db")).context("open the database")?;
        Ok(Self { dir: dir.into(), dht, db: Mutex::new(db), client: AddonClient::new(), torrents: OnceCell::new() })
    }

    fn db(&self) -> MutexGuard<'_, Db> {
        // A panic while it was held leaves SQLite consistent.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn addons(&self) -> Result<Vec<(String, Manifest)>> {
        self.db().addons()
    }

    async fn torrents(&self) -> Result<&Arc<TorrentEngine>> {
        self.torrents
            .get_or_try_init(|| {
                // No listening port: carriers and iOS block incoming peers, and forwarding one would prompt for the local network.
                let o = Options { dht: self.dht, cache: TORRENT_CACHE, profile: Profile::Soft, limits: (0, 0), seed: SeedLimit::default(), listen: Listen::default() };
                TorrentEngine::start(self.dir.join("torrents"), o)
            })
            .await
    }

    pub async fn call(&self, r: Request) -> Result<Value> {
        match r {
            Request::AddonsList {} => Ok(self.addons()?.iter().map(|(url, m)| addon_json(url, m)).collect()),
            Request::AddonsAdd { url } => {
                let url = match parse_deep_link(&url) {
                    Some(DeepLink::Addon(u)) => u.to_string(),
                    Some(DeepLink::Detail { .. }) => bail!("this link opens a title, not an addon"),
                    None => url.trim().to_string(),
                };
                let m = self.client.fetch_manifest(&url).await?;
                self.db().add_addon(&url, &m)?;
                Ok(addon_json(&url, &m))
            }
            Request::AddonsRemove { url } => {
                self.db().remove_addon(&url)?;
                Ok(Value::Null)
            }
            Request::Home {} => {
                let mut rows = Vec::new();
                for (url, m) in self.addons()? {
                    for c in m.catalogs.iter().filter(|c| !c.requires_extra()) {
                        rows.push(json!({"addon": url, "addonName": m.name, "kind": c.kind, "id": c.id, "name": c.name.as_deref().unwrap_or(&c.id), "paged": c.supports("skip")}));
                    }
                }
                Ok(rows.into())
            }
            Request::Catalog { addon, kind, id, skip } => {
                addon_base(&addon)?;
                Ok(serde_json::to_value(self.client.catalog(&addon, &kind, &id, skip).await?)?)
            }
            Request::Search { query } => {
                let query = sanitize_text(&query, 100);
                ensure!(!query.is_empty(), "type something to search for");
                let addons = self.addons()?;
                let found = join_all(addons.iter().flat_map(|(url, m)| m.catalogs.iter().filter(|c| c.searchable()).map(move |c| (url, c))).map(|(url, c)| self.client.search(url, &c.kind, &c.id, &query))).await;
                let mut seen = std::collections::HashSet::new();
                let all: Vec<_> = found.into_iter().flatten().flatten().filter(|p| seen.insert(key::item(&p.kind, &p.id))).collect();
                Ok(serde_json::to_value(all)?)
            }
            Request::Meta { kind, id } => {
                let addons: Vec<String> = self.addons()?.into_iter().filter(|(_, m)| m.serves("meta", &kind, &id)).map(|(url, _)| url).collect();
                ensure!(!addons.is_empty(), "no installed addon describes this title");
                match self.client.first_meta(&addons, &kind, &id, |_| true).await {
                    Ok(m) => Ok(serde_json::to_value(m)?),
                    Err(e) => bail!("{}", e.first().map_or("no addon answered", String::as_str)),
                }
            }
            Request::Streams { kind, id } => {
                let addons = self.addons()?;
                let asked: Vec<_> = addons.iter().filter(|(_, m)| m.serves("stream", &kind, &id)).collect();
                ensure!(!asked.is_empty(), "no installed addon has streams for this title");
                let answers = join_all(asked.iter().map(|(url, _)| self.client.streams(url, &kind, &id))).await;
                let (mut streams, mut errors) = (Vec::new(), Vec::new());
                for ((_, m), answer) in asked.iter().zip(answers) {
                    match answer {
                        Ok(list) => {
                            for s in list {
                                // YouTube needs yt-dlp, a separate program iOS can't run.
                                let Some(source) = s.source().filter(|s| !is_youtube(s)) else { continue };
                                streams.push(json!({
                                    "addon": m.name,
                                    "name": s.name,
                                    "title": s.title.as_ref().or(s.description.as_ref()),
                                    "torrent": source.starts_with("magnet:"),
                                    "source": source,
                                    "headers": s.hints.request_headers.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
                                    "bingeGroup": s.hints.binge_group,
                                    "size": s.hints.video_size,
                                }));
                            }
                        }
                        Err(e) => errors.push(json!({"addon": m.name, "error": format!("{e:#}")})),
                    }
                }
                Ok(json!({"streams": streams, "errors": errors}))
            }
            Request::Play { source } => {
                // Only a magnet reaches the torrent engine, which would also open a local .torrent file.
                if parse_magnet_hash(&source).is_some() {
                    let (url, _) = self.torrents().await?.stream_url(&source, false).await?;
                    return Ok(json!({"url": url}));
                }
                let url = safe_http_url(&source).context("this stream can't be played")?;
                Ok(json!({"url": url.as_str()}))
            }
            Request::Stop {} => {
                if let Some(t) = self.torrents.get() {
                    t.release_except(None).await;
                }
                Ok(Value::Null)
            }
            Request::ProgressList {} => {
                let list = self.db().recent_progress(20)?;
                Ok(list
                    .iter()
                    .filter_map(|p| {
                        let (kind, id) = key::addon_item(&p.key)?;
                        Some(json!({"kind": kind, "id": id, "title": p.title, "source": p.source, "position": p.position, "duration": p.duration, "poster": p.poster}))
                    })
                    .collect())
            }
            Request::ProgressSave { kind, id, title, source, position, duration, poster } => {
                ensure!(valid_id(&kind) && valid_id(&id) && !key::is_local(&kind), "invalid title id");
                ensure!(position.is_finite() && duration.is_finite() && position >= 0.0 && duration >= 0.0, "invalid position");
                ensure!(parse_magnet_hash(&source).is_some() || safe_http_url(&source).is_some(), "invalid source");
                let p = Progress { key: key::item(&kind, &id), title: sanitize_text(&title, 300), source, position, duration, poster: poster.as_deref().and_then(safe_http_url).map(String::from) };
                self.db().save_progress(&p)?;
                Ok(Value::Null)
            }
            Request::ProgressRemove { kind, id } => {
                self.db().remove_progress(&key::item(&kind, &id))?;
                Ok(Value::Null)
            }
        }
    }
}

fn addon_json(url: &str, m: &Manifest) -> Value {
    json!({"url": url, "id": m.id, "name": m.name, "version": m.version, "description": m.description, "types": m.types, "streams": m.has_resource("stream"), "configurable": m.behavior_hints.configurable})
}

/// Parses a call; `params` is a JSON object, or empty for none.
pub fn request(method: &str, params: &str) -> Result<Request> {
    let params: Value = if params.is_empty() { json!({}) } else { serde_json::from_str(params).context("malformed parameters")? };
    Ok(serde_json::from_value(json!({"method": method, "params": params}))?)
}
