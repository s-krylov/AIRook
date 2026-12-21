//! UI language support: the set of languages offered in settings, system
//! locale detection, and applying the selected locale to rust-i18n.

/// Languages offered in settings. `System` resolves to the OS locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    System,
    Ru,
    En,
    De,
    Fr,
    Es,
}

impl Language {
    /// All options in display order (System first).
    pub const ALL: [Language; 6] = [
        Language::System,
        Language::Ru,
        Language::En,
        Language::De,
        Language::Fr,
        Language::Es,
    ];

    /// Code persisted in the config database; `"system"` for the default.
    pub fn code(self) -> &'static str {
        match self {
            Language::System => "system",
            Language::Ru => "ru",
            Language::En => "en",
            Language::De => "de",
            Language::Fr => "fr",
            Language::Es => "es",
        }
    }

    /// Parse a stored code; unknown or empty codes fall back to `System`.
    pub fn from_code(code: Option<&str>) -> Self {
        match code.map(str::trim).unwrap_or_default() {
            "ru" => Language::Ru,
            "en" => Language::En,
            "de" => Language::De,
            "fr" => Language::Fr,
            "es" => Language::Es,
            _ => Language::System,
        }
    }

    /// Display name in its own language; empty for `System` (the UI shows a
    /// localized "System" label instead).
    pub fn native_name(self) -> &'static str {
        match self {
            Language::System => "",
            Language::Ru => "Русский",
            Language::En => "English",
            Language::De => "Deutsch",
            Language::Fr => "Français",
            Language::Es => "Español",
        }
    }

    /// Label for the settings dropdown; `System` is translated, the rest are
    /// shown in their own language.
    pub fn label(self) -> String {
        if self == Language::System {
            rust_i18n::t!("settings.language_system").to_string()
        } else {
            self.native_name().to_string()
        }
    }

    /// English language name used in model prompts; `System` follows the
    /// same resolved locale as the interface.
    pub fn prompt_name(self) -> &'static str {
        match self.resolve() {
            "ru" => "Russian",
            "de" => "German",
            "fr" => "French",
            "es" => "Spanish",
            _ => "English",
        }
    }

    /// Locale code to hand to rust-i18n.
    pub fn resolve(self) -> &'static str {
        match self {
            Language::System => system_locale(),
            other => other.code(),
        }
    }
}

/// Map a BCP-47-ish locale tag ("ru", "ru-RU", "en_US", …) to a supported
/// language code. Anything unknown (or missing) falls back to English.
fn supported_for(tag: Option<&str>) -> &'static str {
    let prefix = tag
        .unwrap_or_default()
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match prefix.as_str() {
        "ru" => "ru",
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        _ => "en",
    }
}

/// Current OS locale mapped to a supported language code.
pub fn system_locale() -> &'static str {
    supported_for(sys_locale::get_locale().as_deref())
}

/// Point rust-i18n at the locale for `language`.
pub fn apply(language: Language) {
    rust_i18n::set_locale(language.resolve());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_roundtrip() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(Some(lang.code())), lang);
        }
    }

    #[test]
    fn unknown_codes_fall_back_to_system() {
        assert_eq!(Language::from_code(None), Language::System);
        assert_eq!(Language::from_code(Some("")), Language::System);
        assert_eq!(Language::from_code(Some("  ")), Language::System);
        assert_eq!(Language::from_code(Some("it")), Language::System);
    }

    #[test]
    fn locale_tags_map_to_supported_languages() {
        assert_eq!(supported_for(Some("ru")), "ru");
        assert_eq!(supported_for(Some("ru-RU")), "ru");
        assert_eq!(supported_for(Some("en-US")), "en");
        assert_eq!(supported_for(Some("en")), "en");
        assert_eq!(supported_for(Some("de-AT")), "de");
        assert_eq!(supported_for(Some("fr_CA")), "fr");
        assert_eq!(supported_for(Some("es-419")), "es");
        assert_eq!(supported_for(Some("it")), "en");
        assert_eq!(supported_for(None), "en");
        assert_eq!(supported_for(Some("")), "en");
    }

    #[test]
    fn prompt_language_follows_selected_locale() {
        assert_eq!(Language::Ru.prompt_name(), "Russian");
        assert_eq!(Language::En.prompt_name(), "English");
        assert_eq!(Language::De.prompt_name(), "German");
        assert_eq!(Language::Fr.prompt_name(), "French");
        assert_eq!(Language::Es.prompt_name(), "Spanish");
        let expected = match system_locale() {
            "ru" => "Russian",
            "de" => "German",
            "fr" => "French",
            "es" => "Spanish",
            _ => "English",
        };
        assert_eq!(Language::System.prompt_name(), expected);
    }

    #[test]
    fn system_locale_is_supported() {
        assert!(["en", "ru", "de", "fr", "es"].contains(&system_locale()));
    }
}
