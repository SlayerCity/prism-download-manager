//! yt-dlp invocation helpers: argument building, browser-context passing
//! (Netscape cookies.txt, Referer, User-Agent), probing and running jobs.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::AsyncBufReadExt;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::error::{Result, VideoError};
use crate::model::{RequestContext, VideoOptions};
use crate::process::{self, Spawned};
use crate::progress::{LineEvent, PartProgress, Stage, YtProgress, parse_line};
use crate::tools::Tool;

/// Tool locations passed to yt-dlp.
#[derive(Clone, Debug, Default)]
pub struct ToolPaths {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub deno: Option<PathBuf>,
}

/// Arguments shared by every yt-dlp call: ignore user config, tool locations, proxy, browser cookies.
pub fn global_args(tools: &ToolPaths, opts: &VideoOptions) -> Vec<String> {
    let mut a = vec!["--ignore-config".to_string()];
    if let Some(ff) = &tools.ffmpeg {
        // Pass the directory when ffprobe sits next to ffmpeg so yt-dlp finds both.
        let dir = ff.parent();
        let loc = match (&tools.ffprobe, dir) {
            (Some(fp), Some(d)) if fp.parent() == Some(d) => d.to_path_buf(),
            _ => ff.clone(),
        };
        a.push("--ffmpeg-location".into());
        a.push(loc.to_string_lossy().into_owned());
    }
    if let Some(deno) = &tools.deno {
        a.push("--js-runtimes".into());
        a.push(format!("deno:{}", deno.to_string_lossy()));
    }
    if let Some(p) = &opts.proxy {
        a.push("--proxy".into());
        a.push(p.clone());
    }
    if let Some(b) = &opts.cookies_from_browser {
        a.push("--cookies-from-browser".into());
        a.push(b.clone());
    }
    a
}

pub(crate) fn is_youtube(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| {
            h == "youtu.be" || h.ends_with("youtube.com") || h.ends_with("youtube-nocookie.com")
        })
}

/// Request-context arguments. Cookies go through a Netscape file (see [`netscape_cookies`]).
/// The browser User-Agent is not forced on YouTube, where yt-dlp picks per-client UAs
/// that the returned stream URLs are bound to.
pub fn context_args(
    url: &str,
    ctx: &RequestContext,
    opts: &VideoOptions,
    cookie_file: Option<&Path>,
) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(f) = cookie_file {
        a.push("--cookies".into());
        a.push(f.to_string_lossy().into_owned());
    }
    if let Some(r) = &ctx.referer {
        a.push("--add-headers".into());
        a.push(format!("Referer:{r}"));
    }
    if !is_youtube(url)
        && let Some(ua) = ctx.user_agent.as_ref().or(opts.user_agent.as_ref())
    {
        a.push("--add-headers".into());
        a.push(format!("User-Agent:{ua}"));
    }
    for (k, v) in &ctx.headers {
        if k.eq_ignore_ascii_case("cookie") {
            continue;
        }
        a.push("--add-headers".into());
        a.push(format!("{k}:{v}"));
    }
    a
}

/// Use the standard Bilibili watch path for localized English links, which yt-dlp's
/// BiliBili extractor otherwise treats as generic pages. Keep the origin and query
/// (including `p=` for multipart videos) unchanged.
pub(crate) fn extractor_url(input: &str) -> String {
    let Ok(mut url) = url::Url::parse(input) else {
        return input.into();
    };
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str(), Some("bilibili.com" | "www.bilibili.com"))
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return input.into();
    }
    let Some(path) = url.path().strip_prefix("/en/video/") else {
        return input.into();
    };
    let id = path.trim_end_matches('/');
    let valid = id
        .strip_prefix("BV")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        || id
            .strip_prefix("av")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()));
    if !valid {
        return input.into();
    }
    url.set_path(&format!("/video/{path}"));
    url.into()
}

/// Probe-specific arguments (`-J`, flat playlists).
pub fn probe_args(url: &str, ctx: &RequestContext) -> Vec<String> {
    vec![
        "-J".into(),
        "--no-warnings".into(),
        "--flat-playlist".into(),
        if ctx.want_playlist {
            "--yes-playlist".into()
        } else {
            "--no-playlist".into()
        },
        "--".into(),
        extractor_url(url),
    ]
}

/// Build a Netscape cookies.txt for the page's site from a `Cookie` header value.
pub fn netscape_cookies(url: &str, cookie_header: &str, expires_unix: i64) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let domain = if host.parse::<std::net::IpAddr>().is_ok() {
        host.to_string()
    } else {
        format!(".{host}")
    };
    let include_sub = if domain.starts_with('.') {
        "TRUE"
    } else {
        "FALSE"
    };
    let mut out = String::from("# Netscape HTTP Cookie File\n# Generated by Prism\n\n");
    let mut n = 0;
    for pair in cookie_header.split(';') {
        let pair = pair.trim();
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.contains(['\t', '\n']) || value.contains(['\t', '\n']) {
            continue;
        }
        out.push_str(&format!(
            "{domain}\t{include_sub}\t/\tFALSE\t{expires_unix}\t{name}\t{}\n",
            value.trim()
        ));
        n += 1;
    }
    (n > 0).then_some(out)
}

/// Temp file deleted on drop.
pub(crate) struct TempFile(pub PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

const COOKIE_PREFIX: &str = "prism-cookies-";

/// LinkedIn posts: yt-dlp reads the `<video data-sources>` of the public post page, which
/// LinkedIn renders for visitors without a session; a signed-in session gets the web app's page
/// without it. (LinkedIn Learning needs the session, so only posts.)
pub(crate) fn public_page_only(url: &str) -> bool {
    url::Url::parse(url).ok().is_some_and(|u| {
        u.host_str()
            .is_some_and(|h| h == "linkedin.com" || h.ends_with(".linkedin.com"))
            && (u.path().starts_with("/posts/") || u.path().starts_with("/feed/update/"))
    })
}

pub(crate) fn write_cookie_file(url: &str, ctx: &RequestContext) -> Result<Option<TempFile>> {
    let Some(cookies) = ctx.cookies.as_deref() else {
        return Ok(None);
    };
    if public_page_only(url) {
        return Ok(None);
    }
    let expires = chrono::Utc::now().timestamp() + 86_400;
    let Some(text) = netscape_cookies(url, cookies, expires) else {
        return Ok(None);
    };
    // The file holds the user's session cookies for the site. On Linux the temp dir is shared by
    // every account: create it new (nothing planted at that path is followed), owner-only (0600)
    // and under a random name, so no other account can read it or guess it.
    let mut file = tempfile::Builder::new()
        .prefix(COOKIE_PREFIX)
        .suffix(".txt")
        .tempfile()?;
    file.write_all(text.as_bytes())?;
    let (_, path) = file.keep().map_err(|e| e.error)?;
    Ok(Some(TempFile(path)))
}

/// Removes cookie files a crash left behind (they are deleted on drop otherwise). Only files of
/// this user can be removed, and only ones older than an hour, so a running job keeps its own.
pub(crate) fn sweep_stale_cookie_files() {
    let Ok(dir) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    for e in dir.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with(COOKIE_PREFIX) && name.ends_with(".txt")) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < hour_ago);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn last_error(stderr: &str) -> String {
    if let Some(e) = stderr
        .lines()
        .rev()
        .find_map(|l| l.trim_start().strip_prefix("ERROR:"))
    {
        return e.trim().to_string();
    }
    // A fatal Python startup error often ends with `<no Python frame>`; returning that
    // footer hides the failure and suggests incorrectly that this is a website error.
    if stderr.lines().any(|l| {
        l.trim_start().starts_with("Fatal Python error:") || l.trim() == "<no Python frame>"
    }) {
        return "yt-dlp's Python runtime crashed before it could inspect the video. Check Settings → Video & streams for the selected yt-dlp runtime.".into();
    }
    stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("unknown error")
        .to_string()
}

pub(crate) async fn run_probe_json(ytdlp: &Path, args: Vec<String>) -> Result<String> {
    let out = process::run_capture(Tool::YtDlp, ytdlp, &args, Duration::from_secs(300)).await?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || stdout.trim().is_empty() {
        return Err(VideoError::ToolFailed {
            tool: Tool::YtDlp,
            code: out.status.code(),
            message: last_error(&String::from_utf8_lossy(&out.stderr)),
        });
    }
    // With `-J` the JSON is a single line; ignore any stray lines before it.
    let json = stdout
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('{'))
        .unwrap_or(&stdout);
    Ok(json.to_string())
}

/// Extract `(_type, url)` for url-redirect results.
pub(crate) fn redirect_url(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let t = v.get("_type")?.as_str()?;
    if t == "url" || t == "url_transparent" {
        return v.get("url")?.as_str().map(str::to_string);
    }
    None
}

/// Run a yt-dlp download job, streaming progress; returns the final file path. `part_length`:
/// the job cuts a part this many seconds long, whose progress comes from ffmpeg
/// (see [`PartProgress`]).
pub(crate) async fn run_job(
    ytdlp: &Path,
    args: Vec<String>,
    part_length: Option<f64>,
    progress: UnboundedSender<YtProgress>,
    cancel: CancellationToken,
) -> Result<PathBuf> {
    let mut cmd = process::command(ytdlp);
    cmd.args(&args);
    let mut sp = Spawned::spawn(&mut cmd)?;
    let stdout = sp.child.stdout.take().expect("piped");
    let stderr = sp.child.stderr.take().expect("piped");
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    for reader in [
        Box::new(stdout) as Box<dyn tokio::io::AsyncRead + Unpin + Send>,
        Box::new(stderr),
    ] {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut r = tokio::io::BufReader::new(reader);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match r.read_until(b'\n', &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf)
                            .trim_end_matches(['\r', '\n'])
                            .to_string();
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }
    drop(tx);

    let _ = progress.send(YtProgress {
        stage: Stage::Starting,
        ..Default::default()
    });
    let mut part = part_length.map(PartProgress::new);
    let mut final_path: Option<String> = None;
    let mut errors: Vec<String> = Vec::new();
    let mut tail: Vec<String> = Vec::new();
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                sp.kill_tree().await;
                return Err(VideoError::Cancelled);
            }
            line = rx.recv() => {
                let Some(line) = line else { break };
                if let Some(part) = part.as_mut()
                    && PartProgress::is_progress_line(&line)
                {
                    if let Some(p) = part.feed(&line) {
                        let _ = progress.send(p);
                    }
                    continue;
                }
                match parse_line(&line) {
                    Some(LineEvent::Progress(p)) => { let _ = progress.send(p); }
                    Some(LineEvent::FinalPath(p)) => final_path = Some(p),
                    Some(LineEvent::Error(e)) => errors.push(e),
                    Some(LineEvent::Warning(w)) => tracing::debug!("yt-dlp warning: {w}"),
                    None => {
                        if !line.trim().is_empty() {
                            tail.push(line);
                            if tail.len() > 20 { tail.remove(0); }
                        }
                    }
                }
            }
        }
    }
    let status = tokio::select! {
            biased;
        _ = cancel.cancelled() => {
            sp.kill_tree().await;
            return Err(VideoError::Cancelled);
        }
        st = sp.child.wait() => st?,
    };
    if !status.success() {
        let message = errors
            .last()
            .cloned()
            .or_else(|| tail.last().cloned())
            .unwrap_or_else(|| "unknown error".into());
        return Err(VideoError::ToolFailed {
            tool: Tool::YtDlp,
            code: status.code(),
            message,
        });
    }
    let path = final_path.map(PathBuf::from).ok_or_else(|| {
        VideoError::Other("yt-dlp finished but did not report the output file".into())
    })?;
    let _ = progress.send(YtProgress {
        stage: Stage::Finished,
        percent: Some(100.0),
        filename: Some(path.to_string_lossy().into_owned()),
        ..Default::default()
    });
    Ok(path)
}

#[cfg(test)]
#[test]
fn summarizes_python_runtime_crash_instead_of_traceback_footer() {
    let traceback =
        "Fatal Python error: startup failed\nCurrent thread 0x00000000:\n    <no Python frame>\n";
    assert!(last_error(traceback).contains("Python runtime crashed"));
    assert!(!last_error(traceback).contains("<no Python frame>"));
    assert_eq!(
        last_error("[download] ...\nERROR: HTTP Error 403: Forbidden\n"),
        "HTTP Error 403: Forbidden"
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn localized_bilibili_switches_to_the_watch_path_only() {
        let localized = "https://www.bilibili.com/en/video/BV1tQ4u6CEM7/?p=2#comment";
        let watch = "https://www.bilibili.com/video/BV1tQ4u6CEM7/?p=2#comment";
        assert_eq!(super::extractor_url(localized), watch);
        assert_eq!(
            super::extractor_url("https://bilibili.com/en/video/av1234"),
            "https://bilibili.com/video/av1234"
        );
        for unchanged in [
            watch,
            "https://www.bilibili.com.example.org/en/video/BVabc",
            "https://www.bilibili.com:8443/en/video/BVabc",
            "https://user@www.bilibili.com/en/video/BVabc",
            "https://www.bilibili.com/en/video/BVabc/extra",
            "https://www.bilibili.com/en/video/BV%2Fabc",
            "https://www.bilibili.com/en/video/avxyz",
            "https://www.bilibili.com/en/bangumi/play/ep123",
        ] {
            assert_eq!(super::extractor_url(unchanged), unchanged);
        }
    }

    use super::*;

    #[test]
    fn linkedin_posts_are_read_without_the_session() {
        let ctx = RequestContext {
            cookies: Some("li_at=AQEDAR; JSESSIONID=ajax:1".into()),
            ..Default::default()
        };
        for url in [
            "https://www.linkedin.com/feed/update/urn:li:activity:7151241570371948544/",
            "https://www.linkedin.com/posts/the-mathworks_2_what-is-mathworks-cloud-center-activity-7151241570371948544-4Gu7",
        ] {
            assert!(public_page_only(url), "{url}");
            assert!(write_cookie_file(url, &ctx).unwrap().is_none(), "{url}");
        }
        // Everything else keeps the page's cookies (LinkedIn Learning needs them).
        for url in [
            "https://www.linkedin.com/learning/some-course/intro",
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            "https://notlinkedin.com/posts/x",
        ] {
            assert!(!public_page_only(url), "{url}");
        }
        let f =
            write_cookie_file("https://www.linkedin.com/learning/some-course/intro", &ctx).unwrap();
        assert!(f.is_some_and(|f| std::fs::read_to_string(&f.0).unwrap().contains("li_at")));
    }

    #[test]
    fn the_cookie_file_is_private_and_its_name_unguessable() {
        let ctx = RequestContext {
            cookies: Some("SID=secret".into()),
            ..Default::default()
        };
        let url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
        let a = write_cookie_file(url, &ctx).unwrap().unwrap();
        let b = write_cookie_file(url, &ctx).unwrap().unwrap();
        assert_ne!(a.0, b.0);
        // It holds the user's session cookies: no other local account may read it...
        #[cfg(unix)]
        for f in [&a, &b] {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&f.0).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "mode {mode:o}");
        }
        // ...nor predict the next name and plant a file or a link there first.
        let pid = std::process::id().to_string();
        for f in [&a, &b] {
            let name = f.0.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                name.starts_with(COOKIE_PREFIX) && name.ends_with(".txt") && !name.contains(&pid),
                "{name}"
            );
            assert!(
                std::fs::read_to_string(&f.0)
                    .unwrap()
                    .contains("SID	secret")
            );
        }
        // ...and it is gone when the job is done.
        let path = a.0.clone();
        drop(a);
        assert!(!path.exists());
    }
}
