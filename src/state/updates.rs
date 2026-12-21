//! Dual-channel GitHub Releases updater and first-launch onboarding state.

use nsh_core::prelude::*;

use crate::preferences::{Language, UpdateChannel};

use super::AppState;

impl AppState {
    /// Active update channel (Stable formal releases vs Beta prereleases).
    pub fn update_channel(&self) -> UpdateChannel {
        self.update_channel.get()
    }

    /// Switches between Stable and Beta update channels and persists the choice.
    pub fn set_update_channel(&self, channel: UpdateChannel) {
        self.update_channel.set(channel);
        self.beta_update.set(None);
        self.update_progress.set(None);
        self.update_status.set(None);
        self.remember("update_channel", channel.key());
    }

    /// Latest discovered beta release, if any.
    pub fn beta_update(&self) -> Option<crate::updater::BetaRelease> {
        self.beta_update.get()
    }

    /// Whether a manual/beta update check or download is currently running.
    pub fn update_checking(&self) -> bool {
        self.update_checking.get()
    }

    /// Download/check progress (`None` idle, `Some(-1.0)` indeterminate, `Some(0.0..=1.0)`).
    pub fn update_progress(&self) -> Option<f32> {
        self.update_progress.get()
    }

    /// Status message from the last update check.
    pub fn update_status(&self) -> Option<SharedString> {
        self.update_status.get()
    }

    /// Downloads the matched platform installer for the discovered beta release
    /// into the local downloads directory with live progress, or falls back to
    /// opening the GitHub release page.
    pub fn download_beta_update(&self) {
        let Some(rel) = self.beta_update.get_untracked() else {
            return;
        };
        let (Some(url), Some(name), Some(dir)) = (
            rel.asset_url.clone(),
            rel.asset_name.clone(),
            self.downloads_dir.clone(),
        ) else {
            self.open_beta_update();
            return;
        };
        if self.update_checking.get_untracked() {
            return;
        }
        self.update_checking.set(true);
        self.update_progress.set(Some(0.18));
        self.update_status.set(Some(
            t!("updates.downloading", name = name.clone())
                .to_string()
                .into(),
        ));
        let state = self.clone();
        Owner::detached().run(move || {
            spawn(async move {
                let req = HttpRequest::get(&url).header("User-Agent", "Kanso");
                match fetch(req).await {
                    Ok(resp) if resp.ok() => {
                        state.update_progress.set(Some(0.85));
                        let dest = dir.join(&name);
                        let bytes = resp.body;
                        let write_res = blocking(move || {
                            std::fs::create_dir_all(&dir)?;
                            std::fs::write(&dest, &bytes)?;
                            Ok::<_, std::io::Error>(dest)
                        })
                        .await;
                        state.update_checking.set(false);
                        match write_res {
                            Ok(Ok(path)) => {
                                state.update_progress.set(Some(1.0));
                                state.update_status.set(Some(
                                    t!("updates.downloaded", path = path.display().to_string())
                                        .to_string()
                                        .into(),
                                ));
                                let file_url = format!("file://{}", path.display());
                                let _ = open_url(file_url).await;
                            }
                            _ => {
                                state.update_progress.set(None);
                                state.open_beta_update();
                            }
                        }
                    }
                    Ok(resp) => {
                        state.update_checking.set(false);
                        state.update_progress.set(None);
                        state
                            .update_status
                            .set(Some(format!("Download HTTP {}", resp.status()).into()));
                    }
                    Err(err) => {
                        state.update_checking.set(false);
                        state.update_progress.set(None);
                        state.update_status.set(Some(err.into()));
                    }
                }
            });
        });
    }

    /// Opens the discovered beta release page in the system browser.
    pub fn open_beta_update(&self) {
        if let Some(rel) = self.beta_update.get_untracked() {
            Owner::detached().run(move || {
                spawn(async move {
                    let _ = open_url(rel.html_url).await;
                });
            });
        }
    }

    /// Whether the first-launch full-screen setup wizard is currently visible.
    pub fn onboarding_open(&self) -> bool {
        self.onboarding_open.get()
    }

    /// Current step index (`0..=2`) in the full-screen onboarding wizard.
    pub fn onboarding_step(&self) -> usize {
        self.onboarding_step.get()
    }

    /// Moves to a specific step (`0..=2`) in the onboarding wizard.
    pub fn set_onboarding_step(&self, step: usize) {
        self.onboarding_step.set(step.min(2));
    }

    /// Dismisses/skips the first-launch setup guide permanently.
    pub fn dismiss_onboarding(&self) {
        self.onboarding_open.set(false);
        self.onboarding_step.set(0);
        self.remember("onboarding_completed", "1");
    }

    /// Re-opens the quick setup guide from Settings.
    pub fn reopen_onboarding(&self) {
        self.settings_open.set(false);
        self.onboarding_step.set(0);
        self.onboarding_open.set(true);
    }

    /// Checks GitHub Releases (`tsukiyo20/kanso`) for a newer Kanso release.
    ///
    /// - **Stable**: uses NSH's built-in updater (`releases/latest/download/latest.json`,
    ///   which GitHub automatically restricts to formal non-prerelease builds and
    ///   shows NSH's native download progress bar).
    /// - **Beta**: queries GitHub Releases for the newest prerelease (or newer
    ///   formal release) and surfaces it with in-app download + progress bar.
    pub fn check_for_updates(&self, quiet: bool) {
        match self.update_channel.get_untracked() {
            UpdateChannel::Stable => {
                let mut options = nsh_core::runtime::UpdatePromptOptions::default().quiet(quiet);
                let locale = match self.language.get_untracked() {
                    Language::English => Some("en"),
                    Language::Chinese => Some("zh-CN"),
                    Language::TraditionalChinese => Some("zh-Hant"),
                    Language::System => None,
                };
                if let Some(tag) = locale {
                    options = options.locale(tag);
                }
                if !quiet {
                    self.update_checking.set(true);
                    self.update_progress.set(Some(-1.0));
                    self.update_status
                        .set(Some(t!("updates.checking").to_string().into()));
                }
                let state = self.clone();
                Owner::detached().run(move || {
                    spawn(async move {
                        nsh_core::runtime::prompt_for_update(options).await;
                        if !quiet {
                            state.update_checking.set(false);
                            state.update_progress.set(None);
                            state.update_status.set(None);
                        }
                    });
                });
            }
            UpdateChannel::Beta => {
                if self.update_checking.get_untracked() {
                    return;
                }
                self.update_checking.set(true);
                if !quiet {
                    self.update_progress.set(Some(-1.0));
                    self.update_status
                        .set(Some(t!("updates.checking").to_string().into()));
                }
                let state = self.clone();
                Owner::detached().run(move || {
                    spawn(async move {
                        let res =
                            crate::updater::fetch_beta_release(env!("CARGO_PKG_VERSION")).await;
                        state.update_checking.set(false);
                        state.update_progress.set(None);
                        match res {
                            Ok(Some(release)) => {
                                let tag = release.tag.clone();
                                state.beta_update.set(Some(release));
                                state.update_status.set(Some(
                                    t!("updates.beta_found", version = tag).to_string().into(),
                                ));
                            }
                            Ok(None) => {
                                state.beta_update.set(None);
                                if !quiet {
                                    state
                                        .update_status
                                        .set(Some(t!("updates.up_to_date").to_string().into()));
                                }
                            }
                            Err(err) => {
                                if !quiet {
                                    state.update_status.set(Some(err.into()));
                                }
                            }
                        }
                    });
                });
            }
        }
    }
}
