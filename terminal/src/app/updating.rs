use super::*;

impl App {
    pub(super) fn start_update_check(&mut self, manual: bool) {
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
        let spanish = self.spanish();
        let pick = |es: String, en: String| if spanish { es } else { en };
        let current = update::current_version();
        match event {
            UpdateEvent::Checked { result, manual } => {
                if !manual {
                    self.memory.checked();
                    self.memory.store();
                }
                match result {
                    Ok(release) if update::is_newer(&release.version, current) => {
                        if manual || self.memory.skipped.as_deref() != Some(release.version.as_str()) {
                            self.update = UpdateStatus::Available(release);
                            self.banner_hidden = false;
                        }
                    }
                    Ok(_) if manual => {
                        self.update = UpdateStatus::Notice(pick(
                            format!("Brisa {current} es la última versión."),
                            format!("Brisa {current} is the latest version."),
                        ));
                    }
                    Err(_) if manual => {
                        self.update = UpdateStatus::Notice(pick(
                            "No se pudo consultar la última versión.".to_string(),
                            "Could not check the latest version.".to_string(),
                        ));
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
                    Err(error) => UpdateStatus::Notice(pick(
                        format!("No se pudo instalar Brisa {}: {error}", release.version),
                        format!("Could not install Brisa {}: {error}", release.version),
                    )),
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
        let spanish = self.spanish();
        let pick = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let close = (BannerButton::Close, "×".to_string());
        Some(match &self.update {
            UpdateStatus::Idle => return None,
            UpdateStatus::Checking => Banner { text: pick("Buscando actualizaciones…", "Checking for updates…"), buttons: vec![close] },
            UpdateStatus::Available(release) => {
                let install = release.asset.is_some() && update::can_install_in_place();
                let action = if install {
                    (BannerButton::Install, pick("Instalar", "Install"))
                } else {
                    (BannerButton::Download, pick("Descargar", "Download"))
                };
                let channel = if release.prerelease { " (beta)" } else { "" };
                Banner {
                    text: if spanish {
                        format!("Brisa {}{channel} está disponible", release.version)
                    } else {
                        format!("Brisa {}{channel} is available", release.version)
                    },
                    buttons: vec![action, (BannerButton::Skip, pick("Omitir", "Skip")), close],
                }
            }
            UpdateStatus::Downloading(release, fraction) => Banner {
                text: if spanish {
                    format!("Descargando Brisa {}… {:.0}%", release.version, fraction * 100.0)
                } else {
                    format!("Downloading Brisa {}… {:.0}%", release.version, fraction * 100.0)
                },
                buttons: vec![close],
            },
            UpdateStatus::Ready(release, _) => Banner {
                text: if spanish {
                    format!("Brisa {} está lista. Se instala al reiniciar.", release.version)
                } else {
                    format!("Brisa {} is ready. It installs when Brisa restarts.", release.version)
                },
                buttons: vec![(BannerButton::Restart, pick("Reiniciar ahora", "Restart Now")), close],
            },
            UpdateStatus::Notice(text) => Banner { text: text.clone(), buttons: vec![close] },
        })
    }

    pub(super) fn banner_click(&mut self, event_loop: &ActiveEventLoop, button: BannerButton) {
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
            BannerButton::Restart => {
                self.relaunch = true;
                event_loop.exit();
            }
        }
        self.redraw_all();
    }
}
