//! Explicit and scheduled public gallery downloads using a pinned, Prism-managed gallery-dl binary.
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{fs, io::AsyncWriteExt, process::Command, sync::Mutex};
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

pub fn ensure_allowed(settings: &crate::settings::Settings) -> Result<()> {
    ensure!(
        settings.proxy.mode == crate::settings::ProxyMode::None
            && settings.proxy.fallback_proxies.is_empty(),
        "Gallery downloads are blocked while a Prism proxy is configured"
    );
    ensure!(
        !settings.antivirus.enabled,
        "Gallery downloads are blocked while Prism antivirus scanning is enabled"
    );
    Ok(())
}

pub(crate) fn try_acquire() -> Option<tokio::sync::MutexGuard<'static, ()>> {
    RUN.try_lock().ok()
}

pub async fn download(input: &str, destination: &Path) -> Result<PathBuf> {
    let _guard = try_acquire().context("Another gallery download is running")?;
    download_locked(input, destination, None).await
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
    let mut command = Command::new(binary);
    if let Some(archive) = &archive {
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
        .arg(&output)
        .arg("--")
        .arg(url.as_str())
        .current_dir(&output)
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
            if subscription.is_none() && fs::read_dir(&output).await?.next_entry().await?.is_none()
            {
                let _ = fs::remove_dir(&output).await;
                bail!("gallery-dl did not find downloadable files");
            }
            Ok(output)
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
    #[test]
    fn rejects_changed_runtime_bytes() {
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(digest_matches(b"abc", expected));
        assert!(!digest_matches(b"abd", expected));
    }
}
