//! Typed application settings.
//!
//! Settings are stored as one JSON document in the `settings` table. Every field
//! has a default (`#[serde(default)]`), so older or partial documents always load
//! and newly added options pick up sensible values.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub general: General,
    pub appearance: Appearance,
    pub downloads: Downloads,
    pub torrent: TorrentSettings,
    pub connection: Connection,
    pub proxy: Proxy,
    pub capture: Capture,
    pub sounds: Sounds,
    pub clipboard: Clipboard,
    pub grabber: Grabber,
    pub antivirus: Antivirus,
    pub video: Video,
    pub hugging_face: HuggingFace,
    pub shortcuts: BTreeMap<String, String>,
    pub onboarding_done: bool,
    /// The app version whose "What's new" the user has seen ("" before 1.1.0).
    pub last_seen_version: String,
}

impl Settings {
    /// Omit the built-in portable destination on disk so defaults are recalculated
    /// after the portable folder moves. Explicit custom paths remain unchanged.
    pub(crate) fn for_database(&self) -> serde_json::Result<String> {
        let portable_default = crate::paths::portable_download_dir();
        self.serialize_for_database(portable_default.as_deref())
    }

    fn serialize_for_database(
        &self,
        portable_default: Option<&std::path::Path>,
    ) -> serde_json::Result<String> {
        let mut value = serde_json::to_value(self)?;
        if portable_default == Some(self.downloads.default_dir.as_path()) {
            if let Some(downloads) = value
                .get_mut("downloads")
                .and_then(serde_json::Value::as_object_mut)
            {
                downloads.remove("defaultDir");
            }
        }
        serde_json::to_string(&value)
    }
}

/// Downloading models from Hugging Face (see `crate::huggingface`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct HuggingFace {
    /// The server: "" = `HF_ENDPOINT` if it is set, else huggingface.co. Otherwise a URL like
    /// `https://hf-mirror.com`.
    pub endpoint: String,
    /// Access token for gated and private models ("" = the one `hf auth login` saved, if any).
    /// Sent only to the server above, never to the download servers it redirects to.
    pub token: String,
    /// Where models go, each in `<owner>/<name>` below it ("" = `Models` in the download folder).
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    pub launch_at_startup: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    /// Show the "Download File" dialog for downloads captured from the browser.
    pub show_capture_dialog: bool,
    /// Show the per-download progress window when a download starts.
    pub show_progress_window: bool,
    /// Suppress automatic progress popups while the main window is visible.
    pub progress_window_only_when_main_hidden: bool,
    pub show_completion_dialog: bool,
    pub notifications: bool,
    pub confirm_delete: bool,
    /// Move deleted items to Trash (restorable) instead of forgetting them.
    pub use_trash: bool,
    /// Look for new Prism versions on start and every few hours.
    pub check_updates: bool,
    /// Finished downloads whose file was deleted from the computer leave the list (off by default).
    pub remove_deleted_files: bool,
    /// UI language code ("en", "cs", "de", "es", "fr", "it", "id", "tr", "zh", "ar"); empty = the
    /// system's language.
    pub language: String,
    /// macOS (#34): no Dock icon while Prism waits in the menu bar (it's back while the main
    /// window is open).
    pub hide_dock_icon: bool,
}

impl General {
    pub fn should_open_progress_window(&self, main_visible: bool) -> bool {
        self.show_progress_window && (!self.progress_window_only_when_main_hidden || !main_visible)
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            launch_at_startup: true,
            start_minimized: false,
            close_to_tray: true,
            show_capture_dialog: true,
            show_progress_window: false,
            progress_window_only_when_main_hidden: false,
            show_completion_dialog: true,
            notifications: true,
            confirm_delete: true,
            use_trash: true,
            check_updates: true,
            remove_deleted_files: false,
            language: String::new(),
            hide_dock_icon: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum MotionPref {
    #[default]
    System,
    Full,
    Reduced,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    pub theme: Theme,
    pub accent: String,
    pub density: Density,
    pub motion: MotionPref,
    /// Replace backdrop blur by solid tinted surfaces (slow GPUs / preference).
    pub reduce_transparency: bool,
    /// Use the OS window material (Mica / vibrancy) behind the window.
    pub window_material: bool,
    pub visible_columns: Vec<String>,
    /// Just the download list: no sidebar, details pane or tips (like a classic download manager).
    pub compact_view: bool,
    /// Desktop webview zoom, in percent of the platform default.
    pub interface_scale: u16,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            accent: "prism".into(),
            density: Density::Comfortable,
            motion: MotionPref::System,
            reduce_transparency: false,
            window_material: true,
            visible_columns: [
                "name", "size", "status", "progress", "speed", "eta", "added",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            compact_view: false,
            interface_scale: 100,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ConflictAction {
    #[default]
    Ask,
    Rename,
    Overwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Downloads {
    /// Root folder; category sub-folders live below it unless overridden.
    pub default_dir: PathBuf,
    /// Put files into per-category sub-folders (Video, Music, ...).
    pub use_category_folders: bool,
    pub default_connections: u8,
    pub max_connections: u8,
    /// Global job count cap (zero leaves only the existing per-queue limits).
    pub max_simultaneous_downloads: u8,
    pub conflict: ConflictAction,
    pub max_retries: u32,
    /// Global speed limit in bytes/s used when the limiter is switched on.
    pub speed_limit: u64,
    pub speed_limiter_enabled: bool,
    pub verify_checksums: bool,
    /// Set the file modification time from a valid HTTP Last-Modified header.
    pub preserve_server_modified_time: bool,
    /// Start downloads added from the browser immediately when no dialog is shown.
    pub auto_start: bool,
}

impl Default for Downloads {
    fn default() -> Self {
        Self {
            default_dir: crate::paths::default_download_dir(),
            use_category_folders: true,
            default_connections: 8,
            max_connections: 32,
            max_simultaneous_downloads: 0,
            conflict: ConflictAction::Ask,
            max_retries: 20,
            speed_limit: 5 * 1024 * 1024,
            speed_limiter_enabled: false,
            verify_checksums: true,
            preserve_server_modified_time: false,
            auto_start: true,
        }
    }
}

/// BitTorrent-only settings, separate from direct-download engine preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentSettings {
    /// Extra trackers to append to public torrents. Private torrents never receive these.
    pub public_trackers: Vec<String>,
    /// Keep completed torrents active for seeding, including after Prism restarts.
    pub seed_completed: bool,
    /// Maximum completed torrents actively seeding at once (0 = unlimited).
    pub max_active_seeds: u8,
    /// Maximum time a completed torrent may seed, in hours (0 = unlimited).
    pub max_seed_time_hours: u16,
    /// Stop retained seeds at this upload/download ratio (0 = unlimited).
    pub max_seed_ratio: u8,
    /// TCP port for incoming BitTorrent peer connections (0 = automatic).
    pub listen_port: u16,
    /// Ask compatible routers to forward the incoming BitTorrent port (opt-in).
    pub enable_upnp_port_forwarding: bool,
    /// Use BitTorrent-specific limits instead of following the global download limiter.
    pub separate_speed_limits: bool,
    /// BitTorrent download cap in bytes/s (0 = unlimited), when separate limits are enabled.
    pub download_limit: u64,
    /// BitTorrent upload cap in bytes/s (0 = unlimited), when separate limits are enabled.
    pub upload_limit: u64,
}

impl TorrentSettings {
    /// Effective session limits, preserving the legacy global-limiter behavior by default.
    pub fn effective_speed_limits(&self, global_limit: u64) -> (u64, u64) {
        if self.separate_speed_limits {
            (self.download_limit, self.upload_limit)
        } else {
            (global_limit, global_limit)
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum HttpVersion {
    /// One TCP connection per segment (fastest for bulk transfers).
    #[default]
    Http1,
    /// Allow HTTP/2 when the server offers it.
    Auto,
    /// Experimental QUIC transport (requires a build with the `http3` feature).
    Http3,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Connection {
    /// Empty → engine default (a current desktop browser UA).
    pub user_agent: String,
    pub connect_timeout_secs: u64,
    pub read_timeout_secs: u64,
    pub http_version: HttpVersion,
    /// Upper bound of simultaneous connections to one host across all downloads (0 = unlimited).
    pub max_connections_per_host: u32,
}

impl Default for Connection {
    fn default() -> Self {
        Self {
            user_agent: String::new(),
            connect_timeout_secs: 15,
            read_timeout_secs: 30,
            http_version: HttpVersion::Http1,
            max_connections_per_host: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    None,
    #[default]
    System,
    Http,
    Socks5,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Proxy {
    pub mode: ProxyMode,
    /// `host:port` or full URL.
    pub address: String,
    pub username: String,
    pub password: String,
    /// Hosts that bypass the proxy (wildcards allowed).
    pub bypass: Vec<String>,
    /// An empty list disables anonymous direct-to-proxy retries.
    pub fallback_proxies: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum BypassKey {
    #[default]
    Alt,
    Ctrl,
    Shift,
    None,
}

/// Browser capture rules (sent to the extension on `hello`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Capture {
    pub enabled: bool,
    pub extensions: Vec<String>,
    pub mime_types: Vec<String>,
    /// Sites (wildcards) whose downloads are never captured.
    pub excluded_sites: Vec<String>,
    /// Do not capture files smaller than this (KiB, 0 = no minimum).
    pub min_size_kb: u64,
    pub bypass_key: BypassKey,
    pub hold_to_capture: bool,
    pub video_button: bool,
    /// Show the floating button only for videos at least this many seconds long (0 = always).
    pub video_min_duration_secs: u32,
}

pub const DEFAULT_CAPTURE_EXTENSIONS: &[&str] = &[
    "3gp", "7z", "aac", "ace", "aif", "aiff", "apk", "appimage", "arj", "asf", "avi", "avif",
    "bin", "bmp", "bz2", "cab", "deb", "dmg", "exe", "flac", "flv", "gif", "gz", "gzip", "img",
    "iso", "jpeg", "jpg", "lzh", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "mpa", "mpe", "mpeg",
    "mpg", "mrpack", "msi", "msix", "msu", "ogg", "ogv", "opus", "pdf", "pext", "pkg", "png",
    "ppt", "pptx", "pthm", "qt", "r00", "r01", "ra", "rar", "rm", "rmvb", "rpm", "sea", "sit",
    "sitx", "svg", "tar", "tgz", "tif", "tiff", "torrent", "wav", "webp", "webm", "wma", "wmv",
    "xz", "z", "zip", "zst",
];

impl Capture {
    /// Add newly supported download types to an untouched built-in default list without
    /// overriding an explicitly customized capture list.
    pub(crate) fn upgrade_default_extensions(&mut self) -> bool {
        const ADDED: &[&str] = &["mrpack", "pext", "pthm"];
        let previous: BTreeSet<_> = DEFAULT_CAPTURE_EXTENSIONS
            .iter()
            .filter(|ext| !ADDED.contains(ext))
            .map(|ext| (*ext).to_string())
            .collect();
        let configured: BTreeSet<_> = self
            .extensions
            .iter()
            .map(|ext| ext.trim_start_matches('.').to_ascii_lowercase())
            .collect();
        if configured != previous {
            return false;
        }
        self.extensions
            .extend(ADDED.iter().map(|ext| (*ext).to_string()));
        true
    }
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            enabled: true,
            extensions: DEFAULT_CAPTURE_EXTENSIONS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            mime_types: [
                "application/octet-stream",
                "application/zip",
                "application/x-msdownload",
                "application/x-rar-compressed",
                "application/x-7z-compressed",
                "application/vnd.rar",
                "application/x-iso9660-image",
                "application/x-bittorrent",
                "image/",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            excluded_sites: vec![
                "*.update.microsoft.com".into(),
                "*.windowsupdate.com".into(),
                "accounts.google.com".into(),
            ],
            min_size_kb: 0,
            bypass_key: BypassKey::Alt,
            hold_to_capture: false,
            video_button: true,
            video_min_duration_secs: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Sounds {
    pub enabled: bool,
    pub on_added: bool,
    pub on_complete: bool,
    pub on_failed: bool,
    pub on_queue_done: bool,
    pub volume: f32,
    /// The "download complete" sound: "classic" or one of the app's `complete-<id>.wav`.
    pub complete_sound: String,
    pub preset_added: String,
    pub preset_failed: String,
    pub preset_queue_done: String,
    pub custom_added: String,
    pub custom_complete: String,
    pub custom_failed: String,
    pub custom_queue_done: String,
}

impl Sounds {
    /// A single mapping for app playback and native previews.
    pub fn selection(&self, kind: &str) -> Option<(&str, &str)> {
        match kind {
            "added" => Some((&self.preset_added, &self.custom_added)),
            "complete" => Some((&self.complete_sound, &self.custom_complete)),
            "failed" => Some((&self.preset_failed, &self.custom_failed)),
            "queue" => Some((&self.preset_queue_done, &self.custom_queue_done)),
            _ => None,
        }
    }
}

impl Default for Sounds {
    fn default() -> Self {
        Self {
            enabled: true,
            on_added: false,
            on_complete: true,
            on_failed: true,
            on_queue_done: true,
            volume: 0.6,
            complete_sound: "classic".into(),
            preset_added: "classic".into(),
            preset_failed: "classic".into(),
            preset_queue_done: "classic".into(),
            custom_added: String::new(),
            custom_complete: String::new(),
            custom_failed: String::new(),
            custom_queue_done: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Clipboard {
    pub monitor: bool,
    /// Ask before adding (`true`) or add silently into the capture dialog flow.
    pub ask: bool,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            monitor: true,
            ask: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Grabber {
    pub default_depth: u32,
    pub max_pages: u32,
    pub concurrent_requests: u32,
    pub respect_robots: bool,
}

impl Default for Grabber {
    fn default() -> Self {
        Self {
            default_depth: 2,
            max_pages: 2000,
            concurrent_requests: 6,
            respect_robots: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AntivirusKind {
    #[default]
    Auto,
    Defender,
    ClamAv,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Antivirus {
    pub enabled: bool,
    pub kind: AntivirusKind,
    /// Executable for `Custom`.
    pub command: String,
    /// Arguments for `Custom`; `{file}` is replaced by the downloaded file path.
    pub args: String,
    /// Only scan these extensions (empty = all files).
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SponsorBlock {
    #[default]
    Off,
    Mark,
    Remove,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Video {
    pub ytdlp_path: String,
    pub ffmpeg_path: String,
    pub auto_update: bool,
    /// Preferred max height ("best" = 0).
    pub preferred_height: u32,
    pub container: String,
    pub audio_format: String,
    pub embed_subtitles: bool,
    pub subtitle_langs: String,
    pub embed_thumbnail: bool,
    pub embed_metadata: bool,
    pub embed_chapters: bool,
    pub sponsorblock: SponsorBlock,
    /// Use our multi-connection engine for plain HTTP formats.
    pub accelerate: bool,
    /// Browser to read cookies from for sites that need login ("" = none).
    pub cookies_from_browser: String,
    pub file_template: String,
    /// Start the file names of playlist videos with their position ("01 - Title").
    pub number_playlist_videos: bool,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            ytdlp_path: String::new(),
            ffmpeg_path: String::new(),
            auto_update: true,
            preferred_height: 1080,
            container: "mp4".into(),
            audio_format: "m4a".into(),
            embed_subtitles: false,
            subtitle_langs: "en.*".into(),
            embed_thumbnail: true,
            embed_metadata: true,
            embed_chapters: true,
            sponsorblock: SponsorBlock::Off,
            accelerate: true,
            cookies_from_browser: String::new(),
            file_template: "%(title)s [%(id)s].%(ext)s".into(),
            number_playlist_videos: false,
        }
    }
}

impl Settings {
    /// Normalize user-entered public tracker URLs before saving or starting the session.
    pub fn validate(&mut self) -> anyhow::Result<()> {
        if self.proxy.fallback_proxies.len() > 5 {
            anyhow::bail!("Use no more than 5 fallback proxies");
        }
        let mut proxies = Vec::new();
        for raw in &self.proxy.fallback_proxies {
            let proxy = prism_engine::normalize_fallback_proxy(raw).context(
                "Enter HTTP, HTTPS or socks5h proxy URLs without credentials, paths, or parameters",
            )?;
            if !proxies.contains(&proxy) {
                proxies.push(proxy);
            }
        }
        self.proxy.fallback_proxies = proxies;
        if self.torrent.public_trackers.len() > 100 {
            anyhow::bail!("Use no more than 100 public tracker URLs");
        }
        if self.torrent.download_limit > u32::MAX as u64
            || self.torrent.upload_limit > u32::MAX as u64
        {
            anyhow::bail!("BitTorrent speed limits must be at most 4 GiB/s");
        }
        if self.torrent.max_seed_ratio > 100 {
            anyhow::bail!("Maximum seeding ratio must be between 0 and 100");
        }
        let mut seen = std::collections::HashSet::new();
        let mut normalized = Vec::new();
        for raw in &self.torrent.public_trackers {
            let raw = raw.trim();
            if raw.len() > 2048 {
                anyhow::bail!("Tracker URLs must be 2048 characters or shorter");
            }
            let url = url::Url::parse(raw).context("Enter valid public tracker URLs")?;
            if !matches!(url.scheme(), "http" | "https" | "udp") || url.host_str().is_none() {
                anyhow::bail!("Public trackers must use HTTP, HTTPS, or UDP URLs");
            }
            let value = url.to_string();
            if seen.insert(value.clone()) {
                normalized.push(value);
            }
        }
        self.torrent.public_trackers = normalized;
        Ok(())
    }

    /// Merge a partial JSON patch (as sent by the settings UI) into these settings.
    pub fn apply_patch(&mut self, patch: &serde_json::Value) -> Result<(), serde_json::Error> {
        let mut current = serde_json::to_value(&*self)?;
        merge_json(&mut current, patch);
        *self = serde_json::from_value(current)?;
        Ok(())
    }
}

fn merge_json(target: &mut serde_json::Value, patch: &serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(t), serde_json::Value::Object(p)) => {
            for (k, v) in p {
                merge_json(t.entry(k.clone()).or_insert(serde_json::Value::Null), v);
            }
        }
        (t, p) => *t = p.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_documents_fill_defaults() {
        let s: Settings =
            serde_json::from_str(r#"{"downloads":{"defaultConnections":16}}"#).unwrap();
        assert_eq!(s.downloads.default_connections, 16);
        assert_eq!(s.downloads.max_connections, 32);
        assert!(s.capture.extensions.iter().any(|e| e == "zip"));
        assert!(s.capture.extensions.iter().any(|e| e == "png"));
        for ext in ["mrpack", "pext", "pthm"] {
            assert!(s.capture.extensions.iter().any(|e| e == ext));
        }
        assert!(s.capture.mime_types.iter().any(|m| m == "image/"));
        assert!(s.torrent.public_trackers.is_empty());
        assert_eq!(s.torrent.listen_port, 0);
        assert!(!s.torrent.enable_upnp_port_forwarding);
        assert!(
            !s.torrent.seed_completed,
            "seeding stays opt-in for older settings"
        );
    }

    #[test]
    fn capture_default_upgrade_adds_game_package_types_without_overriding_custom_lists() {
        let mut legacy = Capture::default();
        legacy
            .extensions
            .retain(|ext| !["mrpack", "pext", "pthm"].contains(&ext.as_str()));
        assert!(legacy.upgrade_default_extensions());
        for ext in ["mrpack", "pext", "pthm"] {
            assert!(legacy.extensions.iter().any(|item| item == ext));
        }
        assert!(!legacy.upgrade_default_extensions());

        let mut custom = Capture {
            extensions: vec!["zip".into()],
            ..Capture::default()
        };
        assert!(!custom.upgrade_default_extensions());
        assert_eq!(custom.extensions, ["zip"]);
    }

    #[test]
    fn torrent_speed_limits_preserve_global_defaults_and_allow_separate_caps() {
        let mut s: Settings = serde_json::from_str(r#"{"torrent": {}}"#).unwrap();
        assert_eq!(s.torrent.effective_speed_limits(5_000), (5_000, 5_000));
        s.apply_patch(&serde_json::json!({
            "torrent": {"separateSpeedLimits": true, "downloadLimit": 2_000, "uploadLimit": 700}
        }))
        .unwrap();
        assert_eq!(s.torrent.effective_speed_limits(5_000), (2_000, 700));
        s.torrent.upload_limit = 0;
        assert_eq!(s.torrent.effective_speed_limits(5_000), (2_000, 0));
        s.validate().unwrap();
        let encoded = serde_json::to_value(&s).unwrap();
        assert_eq!(encoded["torrent"]["downloadLimit"], 2_000);
        assert_eq!(encoded["torrent"]["uploadLimit"], 0);
        s.torrent.download_limit = u32::MAX as u64 + 1;
        assert!(s.validate().is_err());
    }

    #[test]
    fn torrent_listen_port_roundtrips_and_defaults_to_automatic() {
        let mut s = Settings::default();
        assert_eq!(s.torrent.listen_port, 0);
        s.apply_patch(&serde_json::json!({"torrent": {"listenPort": 51413}}))
            .unwrap();
        assert_eq!(s.torrent.listen_port, 51413);
        let encoded = serde_json::to_value(&s).unwrap();
        assert_eq!(encoded["torrent"]["listenPort"], 51413);
    }

    #[test]
    fn upnp_port_forwarding_setting_roundtrips_as_opt_in() {
        let mut s = Settings::default();
        assert!(!s.torrent.enable_upnp_port_forwarding);
        s.apply_patch(&serde_json::json!({"torrent": {"enableUpnpPortForwarding": true}}))
            .unwrap();
        assert!(s.torrent.enable_upnp_port_forwarding);
        let encoded = serde_json::to_value(&s).unwrap();
        assert_eq!(encoded["torrent"]["enableUpnpPortForwarding"], true);
    }

    #[test]
    fn completed_torrent_seeding_setting_roundtrips_as_opt_in() {
        let mut s = Settings::default();
        s.apply_patch(&serde_json::json!({"torrent": {"seedCompleted": true}}))
            .unwrap();
        assert!(s.torrent.seed_completed);
        let encoded = serde_json::to_value(&s).unwrap();
        assert_eq!(encoded["torrent"]["seedCompleted"], true);
    }

    #[test]
    fn maximum_active_seeds_roundtrips_and_zero_is_unlimited() {
        let mut s = Settings::default();
        assert_eq!(s.torrent.max_active_seeds, 0);
        s.apply_patch(&serde_json::json!({"torrent": {"maxActiveSeeds": 3}}))
            .unwrap();
        assert_eq!(s.torrent.max_active_seeds, 3);
        let encoded = serde_json::to_value(&s).unwrap();
        assert_eq!(encoded["torrent"]["maxActiveSeeds"], 3);
    }

    #[test]
    fn maximum_seed_ratio_roundtrips_and_zero_is_unlimited() {
        let mut s = Settings::default();
        assert_eq!(s.torrent.max_seed_ratio, 0);
        s.apply_patch(&serde_json::json!({"torrent": {"maxSeedRatio": 2}}))
            .unwrap();
        assert_eq!(s.torrent.max_seed_ratio, 2);
        assert_eq!(
            serde_json::to_value(&s).unwrap()["torrent"]["maxSeedRatio"],
            2
        );
    }

    #[test]
    fn maximum_seed_ratio_rejects_values_over_one_hundred() {
        let mut s = Settings::default();
        s.torrent.max_seed_ratio = 101;
        assert!(s.validate().is_err());
    }

    #[test]
    fn maximum_seed_time_roundtrips_and_zero_is_unlimited() {
        let mut s = Settings::default();
        assert_eq!(s.torrent.max_seed_time_hours, 0);
        s.apply_patch(&serde_json::json!({"torrent": {"maxSeedTimeHours": 48}}))
            .unwrap();
        assert_eq!(s.torrent.max_seed_time_hours, 48);
        let encoded = serde_json::to_value(&s).unwrap();
        assert_eq!(encoded["torrent"]["maxSeedTimeHours"], 48);
    }

    #[test]
    fn public_tracker_settings_validate_and_deduplicate_urls() {
        let mut s = Settings::default();
        s.apply_patch(&serde_json::json!({
            "torrent": {"publicTrackers": [
                " udp://tracker.example:6969/announce ",
                "https://tracker.example/announce",
                "udp://tracker.example:6969/announce"
            ]}
        }))
        .unwrap();
        s.validate().unwrap();
        assert_eq!(
            s.torrent.public_trackers,
            [
                "udp://tracker.example:6969/announce",
                "https://tracker.example/announce"
            ]
        );

        s.torrent.public_trackers = vec!["file:///tmp/tracker".into()];
        assert!(s.validate().is_err());
    }

    #[test]
    fn legacy_completion_preset_survives_adding_custom_sound_settings() {
        let mut s: Settings =
            serde_json::from_str(r#"{"sounds":{"completeSound":"kalimba","onFailed":false}}"#)
                .unwrap();
        assert!(!s.sounds.on_added);
        assert!(!s.sounds.on_failed);
        assert_eq!(s.sounds.selection("complete"), Some(("kalimba", "")));
        assert_eq!(s.sounds.selection("failed"), Some(("classic", "")));
        assert_eq!(s.sounds.selection("unknown"), None);
        s.apply_patch(&serde_json::json!({"sounds":{"customAdded":"/tmp/added.wav"}}))
            .unwrap();
        assert_eq!(
            s.sounds.selection("added"),
            Some(("classic", "/tmp/added.wav"))
        );
        assert_eq!(s.sounds.selection("complete"), Some(("kalimba", "")));
    }

    #[test]
    fn progress_popup_modes_preserve_the_legacy_default() {
        let mut s: Settings =
            serde_json::from_str(r#"{"general":{"showProgressWindow":true}}"#).unwrap();
        assert!(s.general.should_open_progress_window(true));
        assert!(s.general.should_open_progress_window(false));
        s.apply_patch(&serde_json::json!({"general":{"progressWindowOnlyWhenMainHidden":true}}))
            .unwrap();
        assert!(!s.general.should_open_progress_window(true));
        assert!(s.general.should_open_progress_window(false));
        s.general.show_progress_window = false;
        assert!(!s.general.should_open_progress_window(true));
        assert!(!s.general.should_open_progress_window(false));
    }

    #[test]
    fn patch_merges_nested_values() {
        let mut s = Settings::default();
        s.apply_patch(&serde_json::json!({"appearance": {"theme": "light"}, "downloads": {"speedLimiterEnabled": true}}))
            .unwrap();
        assert_eq!(s.appearance.theme, Theme::Light);
        assert!(s.downloads.speed_limiter_enabled);
        assert_eq!(s.appearance.accent, "prism");
    }
}

#[cfg(test)]
mod portable_download_tests {
    use super::*;

    #[test]
    fn database_omits_only_the_built_in_portable_destination() {
        let mut settings = Settings::default();
        let default = PathBuf::from("portable").join("Downloads");
        settings.downloads.default_dir = default.clone();
        let encode = |settings: &Settings, path: Option<&std::path::Path>| {
            serde_json::from_str::<serde_json::Value>(
                &settings.serialize_for_database(path).unwrap(),
            )
            .unwrap()
        };
        assert!(
            encode(&settings, Some(&default))["downloads"]
                .get("defaultDir")
                .is_none()
        );
        assert!(
            encode(&settings, None)["downloads"]
                .get("defaultDir")
                .is_some()
        );
        assert!(
            serde_json::to_value(&settings).unwrap()["downloads"]
                .get("defaultDir")
                .is_some()
        );
        settings.downloads.default_dir = PathBuf::from("custom");
        assert_eq!(
            encode(&settings, Some(&default))["downloads"]["defaultDir"],
            "custom"
        );
    }
}
