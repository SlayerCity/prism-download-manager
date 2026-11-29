//! Opt-in gallery schedules, independent of the ordinary download queue.
use super::Core;
use crate::gallery_dl;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

const KEY: &str = "gallery_subscriptions_v1";
const HOUR_MS: i64 = 3_600_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GallerySubscription {
    id: Uuid,
    url: String,
    destination: PathBuf,
    interval_hours: u16,
    paused: bool,
    next_run_at: i64,
    last_run_at: Option<i64>,
    last_error: Option<String>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn claim_due(rows: &mut [GallerySubscription], now: i64) -> Option<GallerySubscription> {
    let row = rows
        .iter_mut()
        .filter(|row| !row.paused && row.next_run_at <= now)
        .min_by_key(|row| row.next_run_at)?;
    // Persist the next run before launching. On restart, execute at most one missed interval.
    row.next_run_at = now.saturating_add(i64::from(row.interval_hours.clamp(1, 168)) * HOUR_MS);
    Some(row.clone())
}

impl Core {
    fn edit_gallery_subscriptions<T>(
        &self,
        f: impl FnOnce(&mut Vec<GallerySubscription>) -> Result<(T, bool)>,
    ) -> Result<T> {
        let _guard = self.0.gallery_subscriptions_lock.lock();
        let mut rows = self.gallery_subscriptions()?;
        let (result, changed) = f(&mut rows)?;
        if changed {
            self.0.db.set_setting(KEY, &serde_json::to_string(&rows)?)?;
        }
        Ok(result)
    }

    pub fn gallery_subscriptions(&self) -> Result<Vec<GallerySubscription>> {
        match self.0.db.get_setting(KEY)? {
            Some(raw) => {
                Ok(serde_json::from_str(&raw)
                    .context("Could not read saved gallery subscriptions")?)
            }
            None => Ok(Vec::new()),
        }
    }

    pub fn add_gallery_subscription(
        &self,
        url: &str,
        destination: &Path,
        hours: u16,
    ) -> Result<Vec<GallerySubscription>> {
        ensure!(
            gallery_dl::available(),
            "Managed gallery-dl is unavailable on this platform"
        );
        gallery_dl::ensure_allowed(&self.settings())?;
        let url = gallery_dl::public_gallery(url)?.to_string();
        ensure!(
            (1..=168).contains(&hours),
            "Choose an interval from 1 to 168 hours"
        );
        ensure!(destination.is_absolute(), "Choose a destination folder");
        let destination = destination
            .canonicalize()
            .context("The selected folder is not available")?;
        ensure!(destination.is_dir(), "Choose a destination folder");
        self.edit_gallery_subscriptions(|rows| {
            ensure!(
                rows.len() < 64,
                "Prism supports up to 64 gallery subscriptions"
            );
            ensure!(
                !rows
                    .iter()
                    .any(|row| row.url == url && row.destination == destination),
                "This gallery is already subscribed in that folder"
            );
            rows.push(GallerySubscription {
                id: Uuid::new_v4(),
                url,
                destination,
                interval_hours: hours,
                paused: false,
                next_run_at: now(),
                last_run_at: None,
                last_error: None,
            });
            Ok((rows.clone(), true))
        })
    }

    pub fn set_gallery_subscription_paused(
        &self,
        id: Uuid,
        paused: bool,
    ) -> Result<Vec<GallerySubscription>> {
        self.edit_gallery_subscriptions(|rows| {
            let row = rows
                .iter_mut()
                .find(|row| row.id == id)
                .context("Gallery subscription not found")?;
            let changed = row.paused != paused;
            if changed {
                row.paused = paused;
                if !paused {
                    row.next_run_at = now();
                }
            }
            Ok((rows.clone(), changed))
        })
    }

    pub fn remove_gallery_subscription(&self, id: Uuid) -> Result<Vec<GallerySubscription>> {
        self.edit_gallery_subscriptions(|rows| {
            let before = rows.len();
            rows.retain(|row| row.id != id);
            // Downloads and the archive are not deleted while a helper might be using them.
            Ok((rows.clone(), rows.len() != before))
        })
    }

    pub async fn run_due_gallery_subscription(&self) -> Result<()> {
        if !gallery_dl::available() {
            return Ok(());
        }
        let Some(_guard) = gallery_dl::try_acquire() else {
            return Ok(());
        };
        let Some(row) = self.edit_gallery_subscriptions(|rows| {
            let due = claim_due(rows, now());
            let changed = due.is_some();
            Ok((due, changed))
        })?
        else {
            return Ok(());
        };
        let started = now();
        // Never bypass the normal engine's guards, even if settings changed after subscribing.
        let settings = self.settings();
        let result = match gallery_dl::ensure_direct(&settings) {
            Ok(()) if settings.antivirus.enabled => {
                gallery_dl::download_scheduled_scanned(
                    &row.url,
                    &row.destination,
                    &self.data_dir().join("gallery-archives"),
                    row.id,
                    &settings.antivirus,
                )
                .await
            }
            Ok(()) => gallery_dl::download_locked(
                &row.url,
                &row.destination,
                Some((&self.data_dir().join("gallery-archives"), row.id)),
            )
            .await
            .map(|_| ()),
            Err(error) => Err(error),
        };
        self.edit_gallery_subscriptions(|rows| {
            let Some(saved) = rows.iter_mut().find(|saved| saved.id == row.id) else {
                return Ok(((), false));
            };
            saved.last_run_at = Some(started);
            saved.last_error = result.err().map(|e| e.to_string());
            Ok(((), true))
        })
    }

    /// Only the desktop shell starts this, including when it is in the tray.
    pub async fn gallery_scheduler(&self) {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if let Err(error) = self.run_due_gallery_subscription().await {
                tracing::warn!("Could not update gallery subscriptions: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn claims_one_due_unpaused_schedule_and_persists_the_next_run() {
        let row = GallerySubscription {
            id: Uuid::new_v4(),
            url: "https://example.org/gallery".into(),
            destination: PathBuf::from("example"),
            interval_hours: 12,
            paused: true,
            next_run_at: 0,
            last_run_at: None,
            last_error: None,
        };
        let mut overdue = row.clone();
        overdue.id = Uuid::new_v4();
        overdue.paused = false;
        let mut rows = vec![row, overdue.clone()];
        assert_eq!(claim_due(&mut rows, 100).unwrap().id, overdue.id);
        let mut saved: Vec<GallerySubscription> =
            serde_json::from_str(&serde_json::to_string(&rows).unwrap()).unwrap();
        assert!(claim_due(&mut saved, 99 + 12 * HOUR_MS).is_none());
        assert_eq!(
            claim_due(&mut saved, 100 + 12 * HOUR_MS).unwrap().id,
            overdue.id
        );
    }
    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64")
    ))]
    #[tokio::test]
    async fn subscriptions_survive_restart_and_fail_closed_when_settings_change() {
        let dir = tempfile::tempdir().unwrap();
        let options = || super::super::CoreOptions {
            data_dir: dir.path().join("data"),
            ipc: false,
            clipboard: false,
        };
        let core = Core::start(options()).await.unwrap();
        let gallery = "https://example.org/gallery";
        let dest = dir.path();
        core.update_settings(
            &serde_json::json!({"proxy": {"mode": "none"}, "antivirus": {"enabled": false}}),
        )
        .unwrap();
        let id = core.add_gallery_subscription(gallery, dest, 4).unwrap()[0].id;
        assert!(core.add_gallery_subscription(gallery, dest, 4).is_err());
        core.set_gallery_subscription_paused(id, true).unwrap();
        core.shutdown().await;
        drop(core);
        let core = Core::start(options()).await.unwrap();
        let rows = core.gallery_subscriptions().unwrap();
        assert_eq!(rows[0].id, id);
        assert_eq!(rows[0].interval_hours, 4);
        assert!(rows[0].paused);
        core.update_settings(&serde_json::json!({"proxy": {"mode": "system"}}))
            .unwrap();
        core.run_due_gallery_subscription().await.unwrap();
        assert!(
            core.gallery_subscriptions().unwrap()[0]
                .last_run_at
                .is_none()
        );
        core.set_gallery_subscription_paused(id, false).unwrap();
        core.run_due_gallery_subscription().await.unwrap();
        let rows = core.gallery_subscriptions().unwrap();
        assert!(rows[0].last_error.as_deref().unwrap().contains("proxy"));
        assert!(rows[0].next_run_at > rows[0].last_run_at.unwrap());
        core.set_gallery_subscription_paused(id, true).unwrap();
        core.set_gallery_subscription_paused(id, false).unwrap();
        core.update_settings(
            &serde_json::json!({"proxy": {"mode": "system"}, "antivirus": {"enabled": true}}),
        )
        .unwrap();
        core.run_due_gallery_subscription().await.unwrap();
        assert!(
            core.gallery_subscriptions().unwrap()[0]
                .last_error
                .as_deref()
                .unwrap()
                .contains("proxy")
        );
        assert!(!core.data_dir().join("gallery-archives").exists());
        assert!(core.remove_gallery_subscription(id).unwrap().is_empty());
        core.shutdown().await;
    }
}
