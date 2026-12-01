//! Hot-reloadable JSON localization shared across Agent, Tray, Toasts, and GPUI Studio.

use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

#[derive(Clone, Debug, Deserialize)]
struct LanguagePack {
    code: String,
    name: String,
    #[serde(default)]
    translations: HashMap<String, String>,
}

static STATE: OnceLock<RwLock<(Vec<LanguagePack>, usize)>> = OnceLock::new();

fn state() -> &'static RwLock<(Vec<LanguagePack>, usize)> {
    STATE.get_or_init(|| {
        let dir = crate::config::data_dir().join("locales");
        RwLock::new((load_from(&dir), 0))
    })
}

fn valid_pack(pack: &LanguagePack) -> bool {
    pack.code.len() >= 2
        && pack.code.len() <= 32
        && pack.code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && !pack.code.eq_ignore_ascii_case("en-US")
        && !pack.name.trim().is_empty()
        && !pack.translations.is_empty()
}

const BUILTIN_ZH_CN: &str = include_str!("../../../locales/zh-CN.json");

fn load_from(dir: &Path) -> Vec<LanguagePack> {
    let mut packs = vec![LanguagePack {
        code: "en-US".into(),
        name: "English".into(),
        translations: HashMap::new(),
    }];
    if let Ok(builtin) = serde_json::from_str::<LanguagePack>(BUILTIN_ZH_CN.trim_start_matches('\u{feff}')) {
        if valid_pack(&builtin) {
            packs.push(builtin);
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
            .collect();
        files.sort();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let Ok(pack) = serde_json::from_str::<LanguagePack>(text.trim_start_matches('\u{feff}')) else {
                continue;
            };
            if !valid_pack(&pack) {
                continue;
            }
            if file.file_stem().and_then(|s| s.to_str()) != Some(pack.code.as_str()) {
                continue;
            }
            if let Some(existing) = packs.iter_mut().find(|p| p.code.eq_ignore_ascii_case(&pack.code)) {
                *existing = pack;
            } else {
                packs.push(pack);
            }
        }
    }
    packs
}

pub fn reload() {
    let dir = crate::config::data_dir().join("locales");
    if let Ok(mut g) = state().write() {
        let current_code = g.0.get(g.1).map(|p| p.code.clone()).unwrap_or_else(|| "en-US".into());
        g.0 = load_from(&dir);
        g.1 = g.0.iter().position(|p| p.code == current_code).unwrap_or(0);
    }
}

pub fn choices() -> Vec<(String, String)> {
    state()
        .read()
        .map(|g| g.0.iter().map(|p| (p.code.clone(), p.name.clone())).collect())
        .unwrap_or_else(|_| vec![("en-US".into(), "English".into())])
}

pub fn configure(language: &mut String) {
    if language.is_empty() {
        *language = default_language();
    }
    if let Ok(mut g) = state().write() {
        let base = language.split('-').next().unwrap_or("");
        if let Some(ix) = g
            .0
            .iter()
            .position(|p| p.code.eq_ignore_ascii_case(language))
            .or_else(|| {
                (!base.is_empty()).then(|| {
                    g.0.iter().position(|p| {
                        p.code.split('-').next().is_some_and(|b| b.eq_ignore_ascii_case(base))
                    })
                }).flatten()
            })
        {
            *language = g.0[ix].code.clone();
            g.1 = ix;
        } else {
            *language = "en-US".into();
            g.1 = 0;
        }
    }
}

pub fn default_language() -> String {
    let mut buf = [0u16; 85];
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    let len = unsafe { LCIDToLocaleName(lang_id as u32, Some(&mut buf), 0) };
    if len <= 1 || len as usize > buf.len() {
        return "en-US".into();
    }
    let locale = String::from_utf16_lossy(&buf[..len as usize - 1]);
    let base = locale.split('-').next().unwrap_or("");
    if let Ok(g) = state().read() {
        if let Some(p) = g
            .0
            .iter()
            .find(|p| p.code.eq_ignore_ascii_case(&locale))
            .or_else(|| {
                (!base.is_empty()).then(|| {
                    g.0.iter().find(|p| {
                        p.code.split('-').next().is_some_and(|b| b.eq_ignore_ascii_case(base))
                    })
                }).flatten()
            })
        {
            return p.code.clone();
        }
    }
    "en-US".into()
}

pub fn tr(source: &str) -> String {
    if let Ok(g) = state().read() {
        if let Some(val) = g.0.get(g.1).and_then(|p| p.translations.get(source)) {
            if !val.is_empty() {
                return val.clone();
            }
        }
    }
    source.to_string()
}

pub fn tr_with(source: &str, vars: &[(&str, &str)]) -> String {
    let mut out = tr(source);
    for (name, value) in vars {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}
