pub(crate) mod music;
mod radio;

pub use radio::{RadioCursor, RadioPage, RadioSeed, album_cover};

use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use yt_dlp::executor::Executor;

#[derive(Debug, Error)]
pub enum Error {
    #[error("YouTube helper: {0}")]
    Helper(#[from] yt_dlp::error::Error),
    #[error("YouTube network request: {0}")]
    Http(#[from] reqwest::Error),
    #[error("YouTube metadata: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Unavailable(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VideoId(String);
impl TryFrom<String> for VideoId {
    type Error = String;
    fn try_from(value: String) -> Result<Self, String> {
        if value.len() == 11
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            Ok(Self(value))
        } else {
            Err("Invalid YouTube video ID".into())
        }
    }
}
impl From<VideoId> for String {
    fn from(id: VideoId) -> Self {
        id.0
    }
}
impl VideoId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.0)
    }
    pub fn thumbnail_url(&self) -> String {
        format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.0)
    }
}

pub fn is_album_cover_url(source: &str) -> bool {
    reqwest::Url::parse(source).is_ok_and(|url| {
        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some("lh3.googleusercontent.com" | "lh3.google.com")
            )
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.path() != "/"
    })
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: VideoId,
    pub title: String,
    pub artist: String,
    pub thumbnail: Option<String>,
    pub duration: Option<Duration>,
}
#[derive(Default)]
pub struct Youtube {
    install: tokio::sync::Mutex<()>,
}
#[derive(Deserialize)]
struct Entry {
    id: String,
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    artist: Option<String>,
    thumbnail: Option<String>,
    #[serde(default)]
    thumbnails: Vec<Thumbnail>,
    duration: Option<f64>,
    live_status: Option<String>,
    availability: Option<String>,
}
#[derive(Deserialize)]
struct Thumbnail {
    url: String,
}
#[derive(Deserialize)]
struct Results {
    #[serde(default)]
    entries: Vec<Option<Entry>>,
}
impl Entry {
    fn track(self) -> Option<Track> {
        if self
            .live_status
            .as_deref()
            .is_some_and(|s| s == "is_live" || s == "is_upcoming")
            || self
                .availability
                .as_deref()
                .is_some_and(|s| !matches!(s, "public" | "unlisted"))
        {
            return None;
        }
        Some(Track {
            id: self.id.try_into().ok()?,
            title: self.title?,
            artist: self
                .artist
                .filter(|artist| !artist.trim().is_empty())
                .or_else(|| self.uploader.filter(|artist| !artist.trim().is_empty()))
                .or_else(|| self.channel.filter(|artist| !artist.trim().is_empty()))
                .unwrap_or_default(),
            thumbnail: self
                .thumbnail
                .or_else(|| self.thumbnails.last().map(|t| t.url.clone())),
            duration: self
                .duration
                .filter(|s| s.is_finite() && *s > 0. && *s < 86400.)
                .map(Duration::from_secs_f64),
        })
    }
}

fn tools_dir() -> Result<PathBuf, Error> {
    crate::library::data_dir()
        .map(|d| d.join("tools"))
        .map_err(|e| Error::Unavailable(e.to_string()))
}
fn binary() -> Result<PathBuf, Error> {
    if let Some(path) = std::env::var_os("GODZEE_YTDLP") {
        return Ok(path.into());
    }
    let name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    let local = std::env::current_exe()?
        .parent()
        .map(|p| p.join("tools").join(name));
    if let Some(path) = local.filter(|p| p.is_file()) {
        return Ok(path);
    }
    Ok(tools_dir()?.join(name))
}
impl Youtube {
    pub async fn search_music(&self, query: &str, limit: usize) -> Result<Vec<Track>, Error> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let songs = music::search(self, query, limit).await?;
        music::metadata(songs).await
    }
    async fn prepare(&self) -> Result<(), Error> {
        let _guard = self.install.lock().await;
        let path = binary()?;
        if !path.is_file() {
            if std::env::var_os("GODZEE_YTDLP").is_some() {
                return Err(Error::Unavailable(
                    "GODZEE_YTDLP points to a missing executable".into(),
                ));
            }
            let dir = tools_dir()?;
            let parent = dir
                .parent()
                .ok_or_else(|| Error::Unavailable("Missing tools directory".into()))?;
            std::fs::create_dir_all(parent)?;
            let staging = tempfile::tempdir_in(parent)?;
            let installer =
                yt_dlp::client::deps::LibraryInstaller::new(staging.path().join("install"));
            let downloaded =
                tokio::time::timeout(Duration::from_secs(90), installer.install_youtube(None))
                    .await
                    .map_err(|_| {
                        Error::Unavailable("YouTube helper download timed out".into())
                    })??;
            std::fs::create_dir_all(&dir)?;
            std::fs::rename(downloaded, path)?;
        }
        prepare_runtime().await?;
        Ok(())
    }
    pub async fn search(&self, query: &str, limit: usize) -> Result<Vec<Track>, Error> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        self.prepare().await?;
        let output = execute(vec![
            "--flat-playlist".into(),
            format!("ytsearch{}:{}", limit.clamp(1, 20), query.trim()),
        ])
        .await?;
        let result: Results = serde_json::from_str(&output)?;
        let mut seen = std::collections::HashSet::new();
        Ok(result
            .entries
            .into_iter()
            .flatten()
            .filter_map(Entry::track)
            .filter(|t| seen.insert(t.id.as_str().to_owned()))
            .collect())
    }
    /// Saves the audio of `track` into `directory` and returns the written file.
    pub async fn download(
        &self,
        track: &Track,
        directory: &std::path::Path,
    ) -> Result<PathBuf, Error> {
        self.prepare().await?;
        std::fs::create_dir_all(directory)?;
        let template = directory
            .join("%(title).120B [%(id)s].%(ext)s")
            .to_string_lossy()
            .into_owned();
        let arguments = || {
            vec![
                "--no-playlist".into(),
                "--no-simulate".into(),
                "-f".into(),
                "bestaudio[ext=m4a][acodec=mp4a.40.2][protocol=https]/bestaudio[ext=m4a]/bestaudio"
                    .into(),
                "-o".into(),
                template.clone(),
                "--print".into(),
                "after_move:filepath".into(),
                track.id.url(),
            ]
        };
        let mut primary = arguments();
        primary.extend([
            "--extractor-args".into(),
            "youtube:player_client=visionos;skip=hls,dash".into(),
        ]);
        let timeout = Duration::from_secs(300);
        let output = match run(primary, timeout).await {
            Ok(output) => output,
            Err(Error::Helper(yt_dlp::error::Error::CommandFailed { stderr, .. }))
                if stderr.contains("Requested format is not available") =>
            {
                run(arguments(), timeout).await?
            }
            Err(error) => return Err(error),
        };
        let path = output
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| Error::Unavailable("YouTube download produced no file".into()))?;
        if !path.is_file() {
            return Err(Error::Unavailable(format!(
                "Downloaded file is missing: {}",
                path.display()
            )));
        }
        Ok(path)
    }
}
fn runtime() -> Option<(&'static str, PathBuf)> {
    for name in ["deno", "node"] {
        let executable = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        if let Some(paths) = std::env::var_os("PATH")
            && let Some(path) = std::env::split_paths(&paths)
                .map(|p| p.join(&executable))
                .find(|p| p.is_file())
        {
            return Some((if name == "deno" { "deno" } else { "node" }, path));
        }
        if let Ok(path) = tools_dir().map(|p| p.join(&executable))
            && path.is_file()
        {
            return Some((if name == "deno" { "deno" } else { "node" }, path));
        }
    }
    None
}
async fn prepare_runtime() -> Result<(), Error> {
    if runtime().is_some() {
        return Ok(());
    }
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        _ => {
            return Err(Error::Unavailable(
                "Install Node.js or Deno to enable YouTube playback on this platform".into(),
            ));
        }
    };
    let url =
        format!("https://github.com/denoland/deno/releases/latest/download/deno-{target}.zip");
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?;
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > 64 * 1024 * 1024 {
            return Err(Error::Unavailable("Runtime archive is too large".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    let dir = tools_dir()?;
    tokio::task::spawn_blocking(move || -> Result<(), Error> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        let name = if cfg!(windows) { "deno.exe" } else { "deno" };
        let mut entry = archive
            .by_name(name)
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        std::fs::create_dir_all(&dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        if entry.size() > 160 * 1024 * 1024 {
            return Err(Error::Unavailable("Runtime executable is too large".into()));
        }
        std::io::copy(&mut entry, &mut file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        file.persist(dir.join(name))
            .map_err(|e| Error::Io(e.error))?;
        Ok(())
    })
    .await
    .map_err(|e| Error::Unavailable(e.to_string()))?
}

async fn run(extra: Vec<String>, timeout: Duration) -> Result<String, Error> {
    let mut args: Vec<String> = [
        "--ignore-config",
        "--no-cache-dir",
        "--no-progress",
        "--no-warnings",
        "--socket-timeout",
        "12",
        "--retries",
        "1",
        "--extractor-retries",
        "1",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if let Some((name, path)) = runtime() {
        args.extend(["--js-runtimes".into(), format!("{name}:{}", path.display())]);
    }
    args.extend(extra);
    let result = Executor {
        executable_path: binary()?,
        timeout,
        args,
    }
    .execute()
    .await?;
    Ok(result.stdout)
}

async fn execute(extra: Vec<String>) -> Result<String, Error> {
    let mut flags: Vec<String> = [
        "--skip-download",
        "--no-check-formats",
        "--dump-single-json",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    flags.extend(extra);
    run(flags, Duration::from_secs(45)).await
}
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Stream {
    #[serde(default)]
    pub format_id: Option<String>,
    pub url: String,
    #[serde(default)]
    pub http_headers: HashMap<String, String>,
}
#[derive(Debug, Clone)]
pub(crate) struct Streams {
    pub current: Stream,
    pub alternatives: VecDeque<Stream>,
}
#[derive(Deserialize)]
struct Format {
    format_id: Option<String>,
    url: Option<String>,
    #[serde(default)]
    http_headers: HashMap<String, String>,
    ext: Option<String>,
    protocol: Option<String>,
    vcodec: Option<String>,
    language: Option<String>,
    audio_channels: Option<u32>,
    abr: Option<f64>,
    acodec: Option<String>,
}
#[derive(Deserialize)]
struct Selection {
    #[serde(flatten)]
    current: Stream,
    language: Option<String>,
    #[serde(default)]
    formats: Vec<Format>,
}
fn streams(output: &str) -> Result<Streams, Error> {
    let Selection {
        current,
        language,
        formats,
    } = serde_json::from_str(output)?;
    let mut alternatives: VecDeque<Stream> = VecDeque::new();
    for format in formats.into_iter().rev().filter(|f| {
        matches!(
            (f.ext.as_deref(), f.acodec.as_deref()),
            (Some("m4a"), Some("mp4a.40.2")) | (Some("webm"), Some("opus"))
        ) && f.abr.is_some_and(|rate| rate >= 96.)
            && matches!(f.protocol.as_deref(), Some("https" | "http"))
            && f.vcodec.as_deref() == Some("none")
            && f.language == language
            && f.audio_channels
                .is_none_or(|channels| matches!(channels, 1 | 2))
    }) {
        let Some(url) = format.url else { continue };
        if url != current.url && !alternatives.iter().any(|s| s.url == url) {
            alternatives.push_back(Stream {
                format_id: format.format_id,
                url,
                http_headers: format.http_headers,
            });
        }
    }
    Ok(Streams {
        current,
        alternatives,
    })
}
pub(crate) fn resolve(id: &VideoId, format: Option<&str>) -> Result<Streams, Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(resolve_streams(id, format))
}

pub(crate) async fn resolve_streams(id: &VideoId, format: Option<&str>) -> Result<Streams, Error> {
    if !binary()?.is_file() {
        return Err(Error::Unavailable(
            "Open YouTube search first to install the playback helper.".into(),
        ));
    }
    let arguments = || {
        vec![
            "--no-playlist".into(),
            "-f".into(),
            format
                .unwrap_or("bestaudio[ext=webm][acodec=opus][abr>=96][protocol=https]/bestaudio[ext=m4a][acodec=mp4a.40.2][abr>=96][protocol=https]")
                .into(),
            id.url(),
        ]
    };
    let mut primary = arguments();
    primary.extend([
        "--extractor-args".into(),
        "youtube:player_client=visionos;skip=hls,dash".into(),
    ]);
    let output = match execute(primary).await {
        Ok(output) => output,
        Err(Error::Helper(yt_dlp::error::Error::CommandFailed { stderr, .. }))
            if stderr.contains("Requested format is not available") =>
        {
            execute(arguments()).await?
        }
        Err(error) => return Err(error),
    };
    streams(&output)
}

pub const DISCOVER_LIMIT: usize = 60;
/// Songs requested from each YouTube Music search when building Discover.
const DISCOVER_SEARCH_LIMIT: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Kannada,
    Hindi,
    English,
    Malayalam,
    Telugu,
}

impl Language {
    pub const ALL: [Language; 5] = [
        Language::Kannada,
        Language::Hindi,
        Language::English,
        Language::Malayalam,
        Language::Telugu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Language::Kannada => "Kannada",
            Language::Hindi => "Hindi",
            Language::English => "English",
            Language::Malayalam => "Malayalam",
            Language::Telugu => "Telugu",
        }
    }

    fn queries(self) -> &'static [&'static str] {
        match self {
            Language::Kannada => &[
                "Kannada hit songs",
                "Kannada romantic songs",
                "Kannada evergreen songs",
                "Kannada mass songs",
                "Kannada melody songs",
                "Kannada folk songs",
            ],
            Language::Hindi => &[
                "Hindi hit songs",
                "Hindi romantic songs",
                "Bollywood hits",
                "Hindi evergreen songs",
                "Hindi sad songs",
                "Hindi dance songs",
            ],
            Language::English => &[
                "English hit songs",
                "English pop hits",
                "English rock classics",
                "English love songs",
                "English acoustic songs",
                "English party anthems",
            ],
            Language::Malayalam => &[
                "Malayalam hit songs",
                "Malayalam romantic songs",
                "Malayalam evergreen songs",
                "Malayalam melody hits",
                "Malayalam sad songs",
                "Malayalam folk songs",
            ],
            Language::Telugu => &[
                "Telugu hit songs",
                "Telugu romantic songs",
                "Telugu mass songs",
                "Telugu evergreen songs",
                "Telugu melody songs",
                "Telugu folk songs",
            ],
        }
    }

    fn pick_query(self) -> &'static str {
        let queries = self.queries();
        queries[fastrand::usize(..queries.len())]
    }
}

/// One entry per YouTube Music search the Discover screen runs.
/// `None` covers every language once so a refresh mixes all five industries;
/// a specific language searches five of its own queries.
fn discover_requests(language: Option<Language>) -> Vec<(Language, &'static str)> {
    match language {
        Some(language) => {
            let mut queries = language.queries().to_vec();
            fastrand::shuffle(&mut queries);
            queries.truncate(5);
            queries.into_iter().map(|query| (language, query)).collect()
        }
        None => Language::ALL
            .into_iter()
            .map(|language| (language, language.pick_query()))
            .collect(),
    }
}

/// Interleaves each language's songs so no single industry fills the page,
/// dropping duplicate video IDs until `limit` songs are collected.
fn merge_round_robin<T>(buckets: Vec<Vec<T>>, key: impl Fn(&T) -> String, limit: usize) -> Vec<T> {
    let mut buckets: Vec<VecDeque<T>> = buckets.into_iter().map(VecDeque::from).collect();
    let mut seen = std::collections::HashSet::new();
    let mut merged = Vec::new();
    loop {
        let mut progressed = false;
        for bucket in &mut buckets {
            while let Some(item) = bucket.pop_front() {
                if seen.insert(key(&item)) {
                    merged.push(item);
                    progressed = true;
                    break;
                }
            }
            if merged.len() >= limit {
                return merged;
            }
        }
        if !progressed {
            return merged;
        }
    }
}

pub async fn discover(
    provider: Arc<Youtube>,
    language: Option<Language>,
) -> Result<Vec<Track>, Error> {
    let requests = discover_requests(language);
    let results = futures_util::future::join_all(requests.into_iter().map(|(language, query)| {
        let provider = Arc::clone(&provider);
        async move {
            (
                language,
                music::search(&provider, query, DISCOVER_SEARCH_LIMIT).await,
            )
        }
    }))
    .await;
    let mut buckets: Vec<(Language, Vec<music::CatalogSong>)> = Language::ALL
        .iter()
        .map(|language| (*language, Vec::new()))
        .collect();
    let mut last_error = None;
    for (language, result) in results {
        match result {
            Ok(songs) => {
                if let Some((_, bucket)) =
                    buckets.iter_mut().find(|(region, _)| *region == language)
                {
                    bucket.extend(songs);
                }
            }
            Err(error) => last_error = Some(error),
        }
    }
    let songs = merge_round_robin(
        buckets.into_iter().map(|(_, songs)| songs).collect(),
        |song| song.id().as_str().to_owned(),
        DISCOVER_LIMIT,
    );
    if songs.is_empty() {
        return Err(last_error.unwrap_or_else(|| {
            Error::Unavailable(
                "No songs found on YouTube Music. Refresh to try another selection.".into(),
            )
        }));
    }
    music::metadata(songs).await
}

#[cfg(test)]
#[path = "youtube_tests.rs"]
mod tests;
