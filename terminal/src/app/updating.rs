use super::*;

impl App {
    fn update_in_progress(&self) -> bool {
        matches!(self.update, UpdateStatus::Downloading(..) | UpdateStatus::Ready(..))
    }

    pub(super) fn check_for_updates_when_due(&mut self) {
        if self.config.check_for_updates && self.memory.due() {
            self.start_update_check(false);
        }
        self.next_update_look = Some(Instant::now() + self.memory.look_again_in());
    }

    pub(super) fn start_update_check(&mut self, manual: bool) {
        if self.update_in_progress() {
            if manual {
                self.banner_hidden = false;
                self.redraw_all();
            }
            return;
        }
        if manual {
            self.update = UpdateStatus::Checking;
            self.banner_hidden = false;
        }
        let proxy = self.proxy.clone();
        let beta = self.config.wants_beta();
        std::thread::spawn(move || {
            let result = update::fetch_latest(beta);
            let _ = proxy.send_event(UserEvent::Update(UpdateEvent::Checked { result, manual }));
        });
        self.redraw_all();
    }

    pub(super) fn start_install(&mut self, release: Release) {
        let Some(asset) = release.asset.clone() else { return };
        self.update = UpdateStatus::Downloading(release.clone(), 0.0);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let work = std::env::temp_dir().join(format!("brisa-update-{}", hex_id()));
            let result = std::fs::create_dir_all(&work).map_err(|error| error.to_string()).and_then(|_| {
                let archive = work.join(update::asset_name(&release.version));
                let progress = proxy.clone();
                update::download(&asset, &archive, move |fraction| {
                    let _ = progress.send_event(UserEvent::Update(UpdateEvent::Progress(fraction)));
                })?;
                update::stage(&release, &archive, &work)
            });
            let _ = std::fs::remove_dir_all(&work);
            let _ = proxy.send_event(UserEvent::Update(UpdateEvent::Staged(result)));
        });
        self.redraw_all();
    }

    pub(super) fn update_event(&mut self, event: UpdateEvent) {
        let language = self.language();
        let current = update::current_version();
        match event {
            UpdateEvent::Checked { result, manual } => {
                if !manual {
                    if result.is_ok() {
                        self.memory.checked();
                    } else {
                        self.memory.failed();
                    }
                    self.memory.store();
                }
                if self.update_in_progress() {
                    self.redraw_all();
                    return;
                }
                match result {
                    Ok(release) if update::is_newer(&release.version, current) => {
                        if manual || self.memory.skipped.as_deref() != Some(release.version.as_str()) {
                            self.update = UpdateStatus::Available(release);
                            self.banner_hidden = false;
                        }
                    }
                    Ok(_) if manual => {
                        self.update =
                            UpdateStatus::Notice(language.tr_with("Brisa {current} is the latest version.", &[("current", &current)]));
                    }
                    Err(_) if manual => {
                        self.update = UpdateStatus::Notice(language.tr("Could not check the latest version.").to_string());
                    }
                    _ => {
                        if matches!(self.update, UpdateStatus::Checking) {
                            self.update = UpdateStatus::Idle;
                        }
                    }
                }
            }
            UpdateEvent::Progress(fraction) => {
                if let UpdateStatus::Downloading(_, progress) = &mut self.update {
                    *progress = fraction;
                }
            }
            UpdateEvent::Staged(result) => {
                let release = match &self.update {
                    UpdateStatus::Downloading(release, _) => release.clone(),
                    _ => return,
                };
                self.update = match result {
                    Ok(staged) => UpdateStatus::Ready(release, staged),
                    Err(error) => UpdateStatus::Notice(
                        language.tr_with("Could not install Brisa {version}: {error}", &[("version", &release.version), ("error", &error)]),
                    ),
                };
                self.banner_hidden = false;
            }
        }
        self.redraw_all();
    }

    pub(super) fn banner(&self) -> Option<Banner> {
        if self.banner_hidden {
            return None;
        }
        let language = self.language();
        let tr = |english: &'static str| language.tr(english).to_string();
        let close = (BannerButton::Close, "×".to_string());
        Some(match &self.update {
            UpdateStatus::Idle => return None,
            UpdateStatus::Checking => Banner { text: tr("Checking for updates…"), buttons: vec![close] },
            UpdateStatus::Available(release) => {
                let action =
                    if release.installable { (BannerButton::Install, tr("Install")) } else { (BannerButton::Download, tr("Download")) };
                let channel = if release.prerelease { " (beta)" } else { "" };
                Banner {
                    text: language
                        .tr_with("Brisa {version}{channel} is available", &[("version", &release.version), ("channel", &channel)]),
                    buttons: vec![action, (BannerButton::Skip, tr("Skip")), close],
                }
            }
            UpdateStatus::Downloading(release, fraction) => Banner {
                text: language.tr_with(
                    "Downloading Brisa {version}… {percent}%",
                    &[("version", &release.version), ("percent", &format!("{:.0}", fraction * 100.0))],
                ),
                buttons: vec![close],
            },
            UpdateStatus::Ready(release, _) => Banner {
                text: language.tr_with("Brisa {version} is ready. It installs when Brisa restarts.", &[("version", &release.version)]),
                buttons: vec![(BannerButton::Restart, tr("Restart Now")), close],
            },
            UpdateStatus::Notice(text) => Banner { text: text.clone(), buttons: vec![close] },
        })
    }

    pub(super) fn banner_click(&mut self, event_loop: &ActiveEventLoop, id: WindowId, button: BannerButton) {
        match button {
            BannerButton::Close => {
                self.banner_hidden = true;
                if matches!(self.update, UpdateStatus::Notice(_) | UpdateStatus::Checking) {
                    self.update = UpdateStatus::Idle;
                }
            }
            BannerButton::Skip => {
                if let UpdateStatus::Available(release) = &self.update {
                    self.memory.skipped = Some(release.version.clone());
                    self.memory.store();
                }
                self.update = UpdateStatus::Idle;
            }
            BannerButton::Download => {
                if let UpdateStatus::Available(release) = &self.update {
                    update::open_url(&release.page);
                }
                self.banner_hidden = true;
            }
            BannerButton::Install => {
                if let UpdateStatus::Available(release) = &self.update {
                    let release = release.clone();
                    self.start_install(release);
                }
            }
            BannerButton::Restart => self.request_close(event_loop, id, Closing::Restart),
        }
        self.redraw_all();
    }
}
