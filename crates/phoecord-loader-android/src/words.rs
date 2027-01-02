//! The words of PhoeCord's page inside Discord's settings (5.4.1), in the language the desktop's
//! own pages take: `language` of `config.toml`, else the phone's, else English. They stand in
//! `phoecord-i18n` under `android-`; a plugin's labels stand in the plugin's own strings.
//! The engine's words (menu entries, notifications, `/phoecord`) take the same language.

use std::sync::OnceLock;

use phoecord_android_ui::Words;
use phoecord_i18n::{Localizer, SUPPORTED};
use phoecord_plugins::commands::PluginInfo;
use phoecord_transport::config::Config;

/// The language of the page for `config`. The engine picks the plugins' words the same way
/// ([`phone`] is what it is given).
pub fn language(config: &Config) -> &'static str {
    language_on(config, phone().as_deref())
}

/// [`language`] on a phone set to `phone`.
fn language_on(config: &Config, phone: Option<&str>) -> &'static str {
    let resolved = phoecord_i18n::resolve_language(None, config.language.as_deref(), phone);
    of(&resolved.lang).0
}

/// The phone's language, asked once. Tests do not take it from the computer that runs them.
pub fn phone() -> Option<String> {
    static PHONE: OnceLock<Option<String>> = OnceLock::new();
    let ask = || (!cfg!(test)).then(phoecord_i18n::detect_os_language)?;
    PHONE.get_or_init(ask).clone()
}

/// The strings of `lang`, read once, and the code they are in; English for an unknown one.
fn of(lang: &str) -> (&'static str, &'static Localizer) {
    static ALL: [OnceLock<Localizer>; SUPPORTED.len()] =
        [const { OnceLock::new() }; SUPPORTED.len()];
    let at = SUPPORTED.iter().position(|l| *l == lang).unwrap_or(0);
    let lang = SUPPORTED[at];
    (lang, ALL[at].get_or_init(|| Localizer::new(lang)))
}

/// The strings of `lang`.
pub fn strings(lang: &str) -> &'static Localizer {
    of(lang).1
}

/// What the page says around the plugins.
pub fn page(lang: &str) -> Words {
    let strings = strings(lang);
    Words {
        plugins: strings.t("phoenix-plugins-title"),
        back: strings.t("android-page-back"),
        less: strings.t("android-page-less"),
        more: strings.t("android-page-more"),
    }
}

/// What a plugin does on a phone, where it differs from the desktop's `plugin-desc-<id>`.
pub fn here(id: &str, lang: &str) -> Option<String> {
    strings(lang).try_t(&format!("android-desc-{id}"))
}

/// What the page says of `plugin` in `lang`. `plugin.description` is the English one.
pub fn description(plugin: &PluginInfo, lang: &str) -> String {
    let strings = strings(lang);
    let translated = || {
        let desktop = || strings.try_t(&format!("plugin-desc-{}", plugin.id));
        here(&plugin.id, lang).or_else(desktop)
    };
    let own = (strings.language() != "en").then(translated).flatten();
    let text = own.unwrap_or_else(|| plugin.description.clone());
    if !plugin.gateway {
        return text;
    }
    let restart = strings.t("android-page-restart");
    format!("{}. {restart}", text.trim_end_matches('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_names_the_language_and_english_is_the_rest() {
        let mut config = Config::default();
        assert_eq!(language(&config), "en");
        assert_eq!(language_on(&config, Some("ru")), "ru");
        config.language = Some("tr-TR".into());
        assert_eq!(language_on(&config, Some("ru")), "tr");
        assert_eq!(language(&config), "tr");
        config.language = Some("de".into());
        assert_eq!(language(&config), "en");
    }

    /// Nothing the page says falls back to English in another language, but what a plugin's own
    /// strings lack.
    #[test]
    fn every_plugin_and_word_is_told_in_all_six() {
        let english = strings("en");
        for lang in SUPPORTED.iter().filter(|l| **l != "en") {
            for plugin in crate::engine::listed_all() {
                let own = description(plugin, lang);
                assert_ne!(own, description(plugin, "en"), "{lang} {}", plugin.id);
            }
            for key in [
                "android-page-back",
                "android-page-less",
                "android-page-more",
            ] {
                assert_ne!(strings(lang).t(key), english.t(key), "{lang} {key}");
            }
        }
    }
}
