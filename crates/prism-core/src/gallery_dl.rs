//! Explicit and scheduled public gallery downloads using a pinned, Prism-managed gallery-dl binary.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::Mutex,
};
use url::{Host, Url};

const VERSION: &str = "1.32.21";
const RELEASE: &str = "https://codeberg.org/mikf/gallery-dl/releases/download";
const MAX_BINARY: u64 = 48 * 1024 * 1024;
static RUN: Mutex<()> = Mutex::const_new(());

struct Asset {
    name: &'static str,
    sha256: &'static str,
}

fn asset() -> Option<Asset> {
    // Pin each official release checksum in the app, not in a second live response.
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some(Asset {
            name: "gallery-dl.bin",
            sha256: "a0adde5c659a621218ab3d5e41e7b8c5d1578827cc2765436aa2767488a8b180",
        }),
        ("windows", "x86_64") => Some(Asset {
            name: "gallery-dl.exe",
            sha256: "310018a5d4581a217419e30e1a55fec4b15552687efe4d3411a0bb42a4add8ae",
        }),
        _ => None,
    }
}

pub fn available() -> bool {
    asset().is_some()
}

pub(crate) fn public_gallery(input: &str) -> Result<Url> {
    ensure!(
        input.len() <= 2048 && !input.trim().contains(['\r', '\n', '\t']),
        "Enter a public HTTPS gallery link"
    );
    let url = Url::parse(input.trim()).context("Enter a public HTTPS gallery link")?;
    ensure!(
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.port_or_known_default() == Some(443)
            && matches!(url.host(), Some(Host::Domain(host)) if {
                let host = host.trim_end_matches('.');
                host.contains('.') && !["localhost", "local", "lan", "internal", "home.arpa"].iter().any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
            }),
        "Enter a public HTTPS gallery link without a login or URL parameters"
    );
    Ok(url)
}

fn digest_matches(digest: impl AsRef<[u8]>, expected: &str) -> bool {
    hex::encode(Sha256::digest(digest)) == expected
}

async fn managed_binary(root: &Path, asset: &Asset) -> Result<PathBuf> {
    fs::create_dir_all(root).await?;
    let root = fs::canonicalize(root).await?;
    let final_path = root.join(asset.name);
    if let Ok(meta) = fs::symlink_metadata(&final_path).await
        && meta.is_file()
        && meta.len() <= MAX_BINARY
        && let Ok(bytes) = fs::read(&final_path).await
        && digest_matches(&bytes, asset.sha256)
    {
        return Ok(final_path);
    }
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()?;
    let mut response = client
        .get(format!("{RELEASE}/v{VERSION}/{}", asset.name))
        .send()
        .await
        .context("Could not download the managed gallery-dl runtime")?
        .error_for_status()?;
    ensure!(
        response
            .content_length()
            .is_none_or(|size| size <= MAX_BINARY),
        "gallery-dl runtime is larger than expected"
    );
    let temp = root.join(format!(".download-{}", uuid::Uuid::new_v4()));
    let install = async {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .await?;
        let mut sha = Sha256::new();
        let mut total = 0;
        while let Some(chunk) = response.chunk().await? {
            total += chunk.len() as u64;
            ensure!(
                total <= MAX_BINARY,
                "gallery-dl runtime is larger than expected"
            );
            sha.update(&chunk);
            file.write_all(&chunk).await?;
        }
        ensure!(
            hex::encode(sha.finalize()) == asset.sha256,
            "gallery-dl runtime checksum did not match"
        );
        file.flush().await?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o700)).await?;
        }
        fs::rename(&temp, &final_path).await?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if install.is_err() {
        let _ = fs::remove_file(&temp).await;
    }
    install?;
    Ok(final_path)
}

pub(crate) fn ensure_direct(settings: &crate::settings::Settings) -> Result<()> {
    ensure!(
        settings.proxy.mode == crate::settings::ProxyMode::None
            && settings.proxy.fallback_proxies.is_empty(),
        "Gallery downloads are blocked while a Prism proxy is configured"
    );
    Ok(())
}

pub fn ensure_allowed(settings: &crate::settings::Settings) -> Result<()> {
    ensure_direct(settings)?;
    ensure!(
        !settings.antivirus.enabled,
        "Gallery downloads are blocked while Prism antivirus scanning is enabled"
    );
    Ok(())
}

pub(crate) fn try_acquire() -> Option<tokio::sync::MutexGuard<'static, ()>> {
    RUN.try_lock().ok()
}

pub fn supports_one_shot_scanning() -> bool {
    cfg!(target_os = "linux") && available()
}

pub async fn download(
    input: &str,
    destination: &Path,
    settings: &crate::settings::Settings,
) -> Result<PathBuf> {
    ensure_direct(settings)?;
    let _guard = try_acquire().context("Another gallery download is running")?;
    if !settings.antivirus.enabled {
        return download_locked(input, destination, None).await;
    }
    #[cfg(target_os = "linux")]
    {
        use crate::settings::AntivirusKind;
        ensure!(
            supports_one_shot_scanning(),
            "Gallery scanning is unavailable on this platform"
        );
        ensure!(
            settings.antivirus.kind != AntivirusKind::Custom
                || crate::antivirus::split_args(&settings.antivirus.args)
                    .iter()
                    .any(|arg| arg.contains("{file}")),
            "The custom antivirus arguments must include {file}",
            file = "{file}"
        );
        ensure!(destination.is_absolute(), "Choose a destination folder");
        let destination = fs::canonicalize(destination)
            .await
            .context("The selected folder is not available")?;
        let stage = private_stage(&destination)?;
        let staged = download_locked(input, stage.path(), None)
            .await
            .map_err(|_| {
                anyhow::anyhow!("Gallery download did not finish; no files were published")
            })?;
        scan_and_publish(
            &staged,
            &destination,
            &settings.antivirus,
            Duration::from_secs(300),
        )
        .await
    }
    #[cfg(not(target_os = "linux"))]
    bail!("Gallery downloads are blocked while Prism antivirus scanning is enabled")
}

#[cfg(target_os = "linux")]
fn private_stage(destination: &Path) -> Result<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    let stage = tempfile::Builder::new()
        .prefix(".prism-gallery-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(destination)
        .context("Could not create private gallery staging")?;
    ensure!(
        std::fs::symlink_metadata(stage.path())?
            .permissions()
            .mode()
            & 0o077
            == 0,
        "The selected folder does not support private gallery staging"
    );
    Ok(stage)
}

#[cfg(target_os = "linux")]
async fn scan_and_publish(
    staged: &Path,
    destination: &Path,
    cfg: &crate::settings::Antivirus,
    scan_budget: Duration,
) -> Result<PathBuf> {
    let files = scan_gallery(staged, cfg, scan_budget).await?;
    ensure!(
        !files.is_empty(),
        "gallery-dl did not find downloadable files"
    );
    let output = destination.join(
        staged
            .file_name()
            .context("Gallery output is missing a name")?,
    );
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, staged, CWD, &output, RenameFlags::NOREPLACE)
        .context("Could not publish the scanned gallery without overwriting existing files")?;
    Ok(output)
}

pub(crate) async fn download_locked(
    input: &str,
    destination: &Path,
    subscription: Option<(&Path, uuid::Uuid)>,
) -> Result<PathBuf> {
    let url = public_gallery(input)?;
    let asset = asset().context("Prism has no managed gallery-dl binary for this platform")?;
    ensure!(destination.is_absolute(), "Choose a destination folder");
    let resolved = fs::canonicalize(destination)
        .await
        .context("The selected folder is not available")?;
    ensure!(
        fs::metadata(&resolved).await?.is_dir(),
        "Choose a destination folder"
    );
    if subscription.is_some() {
        ensure!(
            resolved == destination,
            "The selected folder has changed; choose it again"
        );
    }
    let binary = managed_binary(
        &crate::paths::tools_dir().join("gallery-dl").join(VERSION),
        &asset,
    )
    .await?;
    let id = subscription.map_or_else(uuid::Uuid::new_v4, |(_, id)| id);
    let output = resolved.join(format!("Prism gallery {}", id.simple()));
    let mut archive = None;
    if let Some((root, _)) = subscription {
        match fs::create_dir(&output).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        ensure!(
            fs::symlink_metadata(&output).await?.is_dir()
                && fs::canonicalize(&output).await? == output,
            "The gallery output folder has changed"
        );
        fs::create_dir_all(root).await?;
        archive = Some(
            fs::canonicalize(root)
                .await?
                .join(format!("{}.sqlite3", id.simple())),
        );
    } else {
        fs::create_dir(&output).await?;
    }
    let binary = binary;
    run_binary(
        &url,
        &binary,
        &output,
        archive.as_deref(),
        subscription.is_none(),
    )
    .await?;
    Ok(output)
}

async fn run_binary(
    url: &Url,
    binary: &Path,
    output: &Path,
    archive: Option<&Path>,
    require_files: bool,
) -> Result<()> {
    let mut command = Command::new(binary);
    if let Some(archive) = archive {
        command.arg("--download-archive").arg(archive);
    }
    command
        .args([
            "--config-ignore",
            "--no-input",
            "--no-colors",
            "--range",
            "1-100",
            "--destination",
        ])
        .arg(output)
        .arg("--")
        .arg(url.as_str())
        .current_dir(output)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // Keep only OS-required process/temp settings; don't forward Prism or browser credentials.
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR", "LANG"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let result = tokio::time::timeout(Duration::from_secs(600), command.status()).await;
    match result {
        Ok(Ok(status)) if status.success() => {
            if require_files && fs::read_dir(output).await?.next_entry().await?.is_none() {
                let _ = fs::remove_dir(output).await;
                bail!("gallery-dl did not find downloadable files");
            }
            Ok(())
        }
        _ => {
            // Never discard partial files. Surface their location without logging a URL.
            bail!(
                "gallery-dl did not finish. Any partial files are in {}",
                output.display()
            )
        }
    }
}

/// Run a scheduled gallery with antivirus enabled using a private candidate archive. The
/// candidate archive is committed only after clean files have been published. If publication
/// succeeds but the archive rename is interrupted, the next run may fetch duplicates; merge
/// accepts only byte-identical already-published files, so it cannot overwrite them or suppress
/// an unscanned download permanently.
#[cfg(target_os = "linux")]
pub(crate) async fn download_scheduled_scanned(
    input: &str,
    destination: &Path,
    archive_root: &Path,
    id: uuid::Uuid,
    cfg: &crate::settings::Antivirus,
) -> Result<()> {
    use crate::settings::AntivirusKind;
    ensure!(cfg.enabled, "Gallery scanning is not enabled");
    ensure!(
        cfg.kind != AntivirusKind::Custom
            || crate::antivirus::split_args(&cfg.args)
                .iter()
                .any(|arg| arg.contains("{file}")),
        "The custom antivirus arguments must include {file}",
        file = "{file}"
    );
    let url = public_gallery(input)?;
    let asset = asset().context("Prism has no managed gallery-dl binary for this platform")?;
    ensure!(destination.is_absolute(), "Choose a destination folder");
    let resolved_destination = fs::canonicalize(destination)
        .await
        .context("The selected folder is not available")?;
    ensure!(
        resolved_destination == destination,
        "The selected folder has changed; choose it again"
    );
    let destination = resolved_destination;
    let output = destination.join(format!("Prism gallery {}", id.simple()));
    match fs::create_dir(&output).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    ensure!(
        fs::symlink_metadata(&output).await?.is_dir() && fs::canonicalize(&output).await? == output,
        "The gallery output folder has changed"
    );
    fs::create_dir_all(archive_root).await?;
    ensure!(
        fs::symlink_metadata(archive_root).await?.is_dir()
            && fs::canonicalize(archive_root).await? == archive_root,
        "The gallery archive folder has changed"
    );
    let archive_root = archive_root.to_owned();
    let archive = archive_root.join(format!("{}.sqlite3", id.simple()));
    let candidate_guard = private_stage(&archive_root)?;
    let candidate = candidate_guard.path().join("candidate.sqlite3");
    match fs::symlink_metadata(&archive).await {
        Ok(meta) => {
            ensure!(
                meta.is_file(),
                "The saved gallery archive is not a regular file"
            );
            fs::copy(&archive, &candidate).await?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let stage_guard = private_stage(&output)?;
    let staged = stage_guard.path().join("download");
    fs::create_dir(&staged).await?;
    let binary = managed_binary(
        &crate::paths::tools_dir().join("gallery-dl").join(VERSION),
        &asset,
    )
    .await?;
    run_binary(&url, &binary, &staged, Some(&candidate), false).await?;
    let files = scan_gallery(&staged, cfg, Duration::from_secs(300)).await?;
    if files.is_empty() {
        return Ok(());
    }
    merge_scanned_files(&staged, &output, &files).await?;
    let meta = fs::symlink_metadata(&candidate).await?;
    ensure!(
        meta.is_file(),
        "The updated gallery archive is not a regular file"
    );
    // Linux rename replaces atomically. Publication precedes this commit so a crash can only
    // cause a harmless re-download, never an archive that claims unscanned files are complete.
    fs::rename(&candidate, &archive)
        .await
        .context("Scanned files are published, but the gallery archive could not be updated")?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub(crate) async fn download_scheduled_scanned(
    _input: &str,
    _destination: &Path,
    _archive_root: &Path,
    _id: uuid::Uuid,
    _cfg: &crate::settings::Antivirus,
) -> Result<()> {
    bail!("Scheduled gallery antivirus scanning is unavailable on this platform")
}

#[cfg(target_os = "linux")]
async fn scan_gallery(
    staged: &Path,
    cfg: &crate::settings::Antivirus,
    scan_budget: Duration,
) -> Result<Vec<PathBuf>> {
    use crate::antivirus::{ScanResult, scan};
    use std::os::unix::fs::MetadataExt;
    ensure!(
        fs::symlink_metadata(staged).await?.is_dir(),
        "Gallery output is not a regular directory"
    );
    let mut pending = vec![staged.to_owned()];
    let mut files = Vec::new();
    let mut total = 0;
    while let Some(dir) = pending.pop() {
        let mut entries = fs::read_dir(dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            total += 1;
            ensure!(total <= 2048, "Gallery output has too many paths to scan");
            let ty = entry.file_type().await?;
            if ty.is_dir() {
                pending.push(entry.path());
            } else {
                let meta = fs::symlink_metadata(entry.path()).await?;
                ensure!(
                    ty.is_file() && meta.is_file() && meta.nlink() == 1,
                    "Gallery output has an unsupported file type"
                );
                files.push(entry.path());
            }
        }
    }
    ensure!(
        !files.is_empty() || fs::read_dir(staged).await?.next_entry().await?.is_none(),
        "gallery-dl output is not safe to scan"
    );
    let deadline = tokio::time::Instant::now() + scan_budget;
    for file in &files {
        let result = tokio::time::timeout_at(deadline, scan(cfg, file))
            .await
            .context("Gallery files were not published: antivirus scanning timed out")?;
        match result {
            ScanResult::Clean | ScanResult::Skipped => {}
            ScanResult::Infected { .. } => {
                bail!("Gallery files were not published: the scanner detected a threat")
            }
            ScanResult::Error { .. } => {
                bail!("Gallery files were not published: antivirus scanning failed")
            }
        }
    }
    Ok(files)
}

#[cfg(target_os = "linux")]
async fn files_match(left: &Path, right: &Path) -> Result<bool> {
    let left_meta = fs::symlink_metadata(left).await?;
    let right_meta = fs::symlink_metadata(right).await?;
    if !left_meta.is_file() || !right_meta.is_file() || left_meta.len() != right_meta.len() {
        return Ok(false);
    }
    let mut left_file = fs::File::open(left).await?;
    let mut right_file = fs::File::open(right).await?;
    let mut left_hash = Sha256::new();
    let mut right_hash = Sha256::new();
    let mut left_buf = [0; 64 * 1024];
    let mut right_buf = [0; 64 * 1024];
    loop {
        let (left_len, right_len) = tokio::try_join!(
            left_file.read(&mut left_buf),
            right_file.read(&mut right_buf)
        )?;
        if left_len != right_len {
            return Ok(false);
        }
        if left_len == 0 {
            break;
        }
        left_hash.update(&left_buf[..left_len]);
        right_hash.update(&right_buf[..right_len]);
    }
    Ok(left_hash.finalize() == right_hash.finalize())
}

#[cfg(target_os = "linux")]
async fn ensure_real_dirs(root: &Path, relative: &Path) -> Result<PathBuf> {
    let mut current = root.to_owned();
    for component in relative.components() {
        let std::path::Component::Normal(name) = component else {
            bail!("Gallery output contains an unsafe path")
        };
        current.push(name);
        match fs::symlink_metadata(&current).await {
            Ok(meta) => ensure!(meta.is_dir(), "Gallery output path is not a real directory"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&current).await?,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(current)
}

#[cfg(target_os = "linux")]
async fn merge_scanned_files(staged: &Path, published: &Path, files: &[PathBuf]) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    ensure!(
        fs::symlink_metadata(published).await?.is_dir()
            && fs::canonicalize(published).await? == published,
        "The gallery output folder has changed"
    );
    for source in files {
        let relative = source
            .strip_prefix(staged)
            .context("Scanned file escaped its private staging folder")?;
        let parent = relative.parent().unwrap_or_else(|| Path::new(""));
        let target_dir = ensure_real_dirs(published, parent).await?;
        let target = target_dir.join(relative.file_name().context("Gallery file has no name")?);
        match fs::symlink_metadata(&target).await {
            Ok(meta) => {
                ensure!(
                    meta.is_file(),
                    "A published gallery path is not a regular file"
                );
                ensure!(
                    files_match(source, &target).await?,
                    "A published gallery file differs from the newly scanned file"
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                renameat_with(CWD, source, CWD, &target, RenameFlags::NOREPLACE)
                    .context("Could not safely publish a scanned gallery file")?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_plain_https_gallery_links() {
        assert!(public_gallery(" https://photos.example.com/album/name ").is_ok());
        for invalid in [
            "--verbose",
            "file:///home/private",
            "http://example.com",
            "https://user:secret@example.com/album",
            "https://example.com/?token=x",
            "https://photo.home.arpa/a",
            "https://127.0.0.1/a",
            "https://[::1]/a",
        ] {
            assert!(public_gallery(invalid).is_err(), "{invalid}");
        }
    }
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn scanned_gallery_only_publishes_clean_regular_files_without_overwriting() {
        use crate::settings::{Antivirus, AntivirusKind};
        let root = tempfile::tempdir().unwrap();
        let private = private_stage(root.path()).unwrap();
        let staged = private.path().join("gallery");
        let output = root.path().join("gallery");
        fs::create_dir(&staged).await.unwrap();
        fs::write(staged.join("test.jpg"), b"fixture")
            .await
            .unwrap();
        let mut cfg = Antivirus {
            enabled: true,
            kind: AntivirusKind::Custom,
            command: "/bin/false".into(),
            args: "{file}".into(),
            ..Antivirus::default()
        };
        assert!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
                .await
                .is_err()
        );
        assert!(!output.exists());
        cfg.command = "/nonexistent/prism-test-scanner".into();
        assert!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
                .await
                .is_err()
        );
        assert!(!output.exists());
        cfg.command = "/bin/true".into();
        let linked_root = private.path().join("linked-gallery");
        std::os::unix::fs::symlink(&staged, &linked_root).unwrap();
        let err = scan_and_publish(&linked_root, root.path(), &cfg, Duration::from_secs(10))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not a regular directory"));
        assert!(!root.path().join("linked-gallery").exists());
        std::os::unix::fs::symlink(staged.join("test.jpg"), staged.join("link")).unwrap();
        assert!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
                .await
                .is_err()
        );
        fs::remove_file(staged.join("link")).await.unwrap();
        fs::hard_link(staged.join("test.jpg"), staged.join("link"))
            .await
            .unwrap();
        assert!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
                .await
                .is_err()
        );
        fs::remove_file(staged.join("link")).await.unwrap();
        fs::create_dir(&output).await.unwrap();
        assert!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
                .await
                .is_err()
        );
        fs::remove_dir(&output).await.unwrap();
        assert_eq!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
                .await
                .unwrap(),
            output
        );
        assert_eq!(fs::read(output.join("test.jpg")).await.unwrap(), b"fixture");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn scan_timeout_and_unrepresentable_paths_keep_gallery_private() {
        use crate::settings::{Antivirus, AntivirusKind};
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let root = tempfile::tempdir().unwrap();
        let stage = private_stage(root.path()).unwrap();
        let staged = stage.path().join("gallery");
        let output = root.path().join("gallery");
        fs::create_dir(&staged).await.unwrap();
        let file = staged.join("file.jpg");
        fs::write(&file, b"fixture").await.unwrap();
        let mut cfg = Antivirus {
            enabled: true,
            kind: AntivirusKind::Custom,
            command: "/bin/sh".into(),
            args: r#"-c "exec sleep 60" scanner {file}"#.into(),
            ..Antivirus::default()
        };
        let err = scan_and_publish(&staged, root.path(), &cfg, Duration::from_millis(50))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("timed out"));
        assert!(!output.exists());
        fs::rename(&file, staged.join(OsStr::from_bytes(b"bad\xff.jpg")))
            .await
            .unwrap();
        cfg.command = "/bin/true".into();
        cfg.args = "{file}".into();
        let err = scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(10))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("scanning failed"));
        assert!(!output.exists());
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn scheduled_merge_is_idempotent_and_never_overwrites_different_files() {
        let root = tempfile::tempdir().unwrap();
        let staged = root.path().join("staged");
        let published = root.path().join("published");
        fs::create_dir_all(staged.join("album")).await.unwrap();
        fs::create_dir_all(published.join("album")).await.unwrap();
        let same = staged.join("album/same.jpg");
        let same_existing = published.join("album/same.jpg");
        fs::write(&same, b"same scanned bytes").await.unwrap();
        fs::write(&same_existing, b"same scanned bytes")
            .await
            .unwrap();
        let new = staged.join("album/new.jpg");
        fs::write(&new, b"new scanned bytes").await.unwrap();
        merge_scanned_files(&staged, &published, &[same.clone(), new.clone()])
            .await
            .unwrap();
        assert_eq!(
            fs::read(&same_existing).await.unwrap(),
            b"same scanned bytes"
        );
        assert_eq!(
            fs::read(published.join("album/new.jpg")).await.unwrap(),
            b"new scanned bytes"
        );
        assert!(!new.exists());

        fs::write(&same, b"different bytes").await.unwrap();
        let err = merge_scanned_files(&staged, &published, &[same.clone()])
            .await
            .unwrap_err();
        assert!(err.to_string().contains("differs"));
        assert_eq!(
            fs::read(&same_existing).await.unwrap(),
            b"same scanned bytes"
        );
        assert_eq!(fs::read(&same).await.unwrap(), b"different bytes");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    #[ignore = "requires clamscan in PATH"]
    async fn clamscan_gates_gallery_publication_with_inert_local_signature() {
        use crate::settings::{Antivirus, AntivirusKind};
        let root = tempfile::tempdir().unwrap();
        let stage = private_stage(root.path()).unwrap();
        let staged = stage.path().join("gallery");
        let output = root.path().join("gallery");
        let database = root.path().join("fixture.ndb");
        let marker = b"PRISM_GALLERY_TEST_MARKER_NOT_MALWARE";
        fs::write(
            &database,
            format!("Prism.Gallery.Test:0:*:{}\n", hex::encode(marker)),
        )
        .await
        .unwrap();
        fs::create_dir(&staged).await.unwrap();
        let file = staged.join("fixture.txt");
        fs::write(&file, marker).await.unwrap();
        let cfg = Antivirus {
            enabled: true,
            kind: AntivirusKind::Custom,
            command: "clamscan".into(),
            args: format!(
                r#"--no-summary --database="{}" {{file}}"#,
                database.display()
            ),
            extensions: Vec::new(),
            ..Antivirus::default()
        };
        let err = scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(20))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("detected a threat"), "{err:#}");
        assert!(!output.exists());
        fs::write(&file, b"ordinary clean gallery fixture")
            .await
            .unwrap();
        assert_eq!(
            scan_and_publish(&staged, root.path(), &cfg, Duration::from_secs(20))
                .await
                .unwrap(),
            output
        );
        assert_eq!(
            fs::read(output.join("fixture.txt")).await.unwrap(),
            b"ordinary clean gallery fixture"
        );
    }

    #[test]
    fn gallery_policy_rejects_fallback_pool_even_in_direct_mode() {
        use crate::settings::{ProxyMode, Settings};
        let mut settings = Settings::default();
        settings.proxy.mode = ProxyMode::None;
        settings.antivirus.enabled = false;
        assert!(ensure_direct(&settings).is_ok());
        assert!(ensure_allowed(&settings).is_ok());
        settings.proxy.fallback_proxies = vec!["http://proxy.example:8080".into()];
        assert!(ensure_direct(&settings).is_err());
        assert!(ensure_allowed(&settings).is_err());
    }

    #[test]
    fn rejects_changed_runtime_bytes() {
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(digest_matches(b"abc", expected));
        assert!(!digest_matches(b"abd", expected));
    }
}
