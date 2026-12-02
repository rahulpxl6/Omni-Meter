//! English string formatting helpers shared across Agent, Tray, Toasts, and Studio.

pub fn reload() {}

pub fn choices() -> Vec<(String, String)> {
    vec![("en-US".into(), "English".into())]
}

pub fn configure(language: &mut String) {
    *language = "en-US".into();
}

pub fn tr(source: &str) -> String {
    source.to_string()
}

pub fn tr_with(source: &str, vars: &[(&str, &str)]) -> String {
    let mut out = source.to_string();
    for (name, value) in vars {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}
