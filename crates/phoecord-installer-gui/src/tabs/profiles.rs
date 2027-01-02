//! Settings, the "Profiles" group: a second Discord Phoenix with its own account
//! (`phoecord_core::profile`): add, open, make a shortcut, remove.

use super::super::app::App;
use crate::backend::Msg;
use crate::theme::{self, color};
use crate::widgets::{self, Button, Kind, Tone};
use eframe::egui::{self, Id};
use phoecord_installer::profiles::ProfileError;

/// What the group remembers between frames.
#[derive(Default)]
pub struct State {
    /// The name being typed.
    name: String,
    /// The profiles, read when first shown and after a job.
    list: Option<Vec<String>>,
    /// The profile asked about before it is deleted.
    asking: Option<String>,
    busy: bool,
}

/// What a job on a profile was, and how it went.
#[derive(Debug)]
pub enum Done {
    Added(String, Result<(), Failure>),
    Removed(String, Result<(), Failure>),
    Shortcut(String, Result<(), Failure>),
}

/// Why a job failed: the message key, or the words of an error without one.
#[derive(Debug)]
pub enum Failure {
    Known(&'static str),
    Other(String),
}

impl From<ProfileError> for Failure {
    fn from(e: ProfileError) -> Self {
        match e {
            ProfileError::BadName => Failure::Known("gui-profiles-bad-name"),
            ProfileError::Exists => Failure::Known("gui-profiles-exists"),
            ProfileError::Running => Failure::Known("gui-profiles-running"),
            other => Failure::Other(other.to_string()),
        }
    }
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Self {
        Failure::Other(format!("{e:#}"))
    }
}

impl App {
    pub(super) fn profiles_setting(&mut self, ui: &mut egui::Ui) {
        // PhoeCord Portable keeps one Discord in its folder.
        if self.backend.mode.portable() {
            return;
        }
        let t = self.tr.t("gui-profiles");
        let h = self.tr.t("gui-profiles-hint");
        self.setting(ui, &t, &h, |app, ui| {
            let list = app
                .profiles
                .list
                .get_or_insert_with(|| app.backend.profiles())
                .clone();
            for name in list {
                app.profile_row(ui, &name);
            }
            let label = app.tr.t("gui-profiles-name");
            ui.scope(|ui| {
                ui.set_max_width(260.0);
                widgets::field(ui, &label, &mut app.profiles.name, "");
            });
            ui.add_space(theme::S2);
            let add = app.tr.t("gui-profiles-add");
            let mut button = Button::new(&add, Kind::Secondary);
            button.enabled = !app.profiles.busy && !app.profiles.name.trim().is_empty();
            if button.show(ui).clicked() {
                app.profiles.busy = true;
                app.backend
                    .add_profile(app.profiles.name.trim().to_string());
            }
        });
    }

    fn profile_row(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.push_id(Id::new(("profile", name)), |ui| {
            widgets::body(ui, name.to_string());
            ui.horizontal_wrapped(|ui| {
                if self.profiles.asking.as_deref() == Some(name) {
                    let ask = self.tr.f("gui-profiles-remove-confirm", &[("name", name)]);
                    widgets::text(ui, ask, theme::regular(theme::T_CAPTION), color::DANGER);
                    let yes = self.tr.t("gui-profiles-remove-yes");
                    if Button::new(&yes, Kind::Danger).show(ui).clicked() {
                        self.profiles.asking = None;
                        self.profiles.busy = true;
                        self.backend.remove_profile(name.to_string());
                    }
                    let keep = self.tr.t("gui-profiles-cancel");
                    if Button::new(&keep, Kind::Ghost).show(ui).clicked() {
                        self.profiles.asking = None;
                    }
                    return;
                }
                let open = self.tr.t("gui-profiles-open");
                let mut button = Button::new(&open, Kind::Secondary);
                button.enabled = !self.launching;
                if button.show(ui).clicked() {
                    self.launching = true;
                    self.backend.launch_profile(name.to_string());
                }
                let shortcut = self.tr.t("gui-profiles-shortcut");
                if Button::new(&shortcut, Kind::Ghost).show(ui).clicked() {
                    self.backend.profile_shortcut(name.to_string());
                }
                let remove = self.tr.t("gui-profiles-remove");
                if Button::new(&remove, Kind::Danger).show(ui).clicked() {
                    self.profiles.asking = Some(name.to_string());
                }
            });
            ui.add_space(theme::S2);
        });
    }

    pub(crate) fn profile_done(&mut self, ctx: &egui::Context, done: Done) {
        self.profiles.busy = false;
        self.profiles.list = None;
        let (name, result, ok) = match done {
            Done::Added(name, r) => {
                if r.is_ok() {
                    self.profiles.name.clear();
                }
                (name, r, "gui-profiles-added")
            }
            Done::Removed(name, r) => (name, r, "gui-profiles-removed"),
            Done::Shortcut(name, r) => (name, r, "gui-profiles-shortcut-done"),
        };
        match result {
            Ok(()) => {
                let text = self.tr.f(ok, &[("name", &name)]);
                self.toast(ctx, text, Tone::Ok);
            }
            Err(Failure::Known(key)) => {
                let text = self.tr.t(key);
                self.toast(ctx, text, Tone::Danger);
            }
            Err(Failure::Other(why)) => {
                let text = self.tr.f("gui-pkg-err-io", &[("why", &why)]);
                self.toast(ctx, text, Tone::Danger);
            }
        }
    }
}

impl crate::backend::Backend {
    fn profile_done(&self, done: Done) {
        self.send(Msg::Profile(done));
    }

    pub fn profiles(&self) -> Vec<String> {
        phoecord_installer::profiles::list(&self.mode.main_paths().data)
    }

    pub fn add_profile(&self, name: String) {
        self.spawn("profile-add", move |b| {
            let r = (|| -> Result<(), Failure> {
                let paths = b.mode.main_paths();
                phoecord_installer::profiles::create(&paths.config, &paths.data, &name)?;
                b.make_profile_shortcut(&name)?;
                Ok(())
            })();
            b.profile_done(Done::Added(name, r));
        });
    }

    pub fn profile_shortcut(&self, name: String) {
        self.spawn("profile-shortcut", move |b| {
            let r = b.make_profile_shortcut(&name).map_err(Failure::from);
            b.profile_done(Done::Shortcut(name, r));
        });
    }

    pub fn remove_profile(&self, name: String) {
        self.spawn("profile-remove", move |b| {
            let r = (|| -> Result<(), Failure> {
                let paths = b.mode.main_paths();
                phoecord_installer::profiles::remove(&paths.data, &name)?;
                phoecord_installer::profiles::remove_shortcut(&b.mode.env()?, &name)?;
                Ok(())
            })();
            b.profile_done(Done::Removed(name, r));
        });
    }

    fn make_profile_shortcut(&self, name: &str) -> anyhow::Result<()> {
        let mut env = self.mode.env()?;
        env.data_dir = self.mode.main_paths().data;
        if !self.mode.is_dry() && !env.proxy_exe.is_file() {
            anyhow::bail!("{}: not there", env.proxy_exe.display());
        }
        std::fs::create_dir_all(&env.data_dir)?;
        let log = phoecord_installer::log::InstallLog::in_dir(&env.data_dir);
        let sys = self.mode.system();
        phoecord_installer::profiles::install_shortcut(&env, sys.as_ref(), &log, name)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_known_failure_has_its_own_words() {
        for (e, key) in [
            (ProfileError::BadName, "gui-profiles-bad-name"),
            (ProfileError::Exists, "gui-profiles-exists"),
            (ProfileError::Running, "gui-profiles-running"),
        ] {
            assert!(matches!(Failure::from(e), Failure::Known(k) if k == key));
        }
    }
}
