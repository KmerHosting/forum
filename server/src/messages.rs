//! Interface texts: dist/_messages/<locale>.json, one flat object per language, written by the
//! web build from web/messages/<locale>/*.json. A missing text falls back to English, then to its
//! key; the tests of web/ refuse a build with a missing one.

use std::collections::HashMap;
use std::path::Path;

pub struct Messages {
    locales: HashMap<&'static str, HashMap<String, String>>,
}

impl Messages {
    pub fn load(web_dist: &Path) -> Self {
        let mut locales = HashMap::new();
        for locale in crate::locale::SUPPORTED {
            let file = web_dist.join("_messages").join(format!("{locale}.json"));
            match std::fs::read(&file)
                .map_err(|e| e.to_string())
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
            {
                Ok(table) => {
                    locales.insert(locale, table);
                }
                Err(error) => tracing::warn!(locale, %error, "no interface texts"),
            }
        }
        Self { locales }
    }

    pub fn get<'a>(&'a self, locale: &str, key: &'a str) -> &'a str {
        self.find(locale, key).unwrap_or(key)
    }

    pub fn find(&self, locale: &str, key: &str) -> Option<&str> {
        self.locales
            .get(locale)
            .and_then(|table| table.get(key))
            .or_else(|| self.locales.get(crate::locale::DEFAULT)?.get(key))
            .map(String::as_str)
    }

    /// `{name}` placeholders replaced by the values.
    pub fn format(&self, locale: &str, key: &str, values: &[(&str, &str)]) -> String {
        let mut text = self.get(locale, key).to_string();
        for (name, value) in values {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }
}
