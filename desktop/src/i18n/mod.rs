//! Localize human-readable labels at the UI boundary. Project data, filenames,
//! command keys, probe names in CSV and the numerical engine keep their values.
use std::{cell::Cell, collections::HashMap, fs, path::Path, sync::OnceLock};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Language {
    #[default]
    English,
    Chinese,
}

thread_local! {
    // Each eframe UI thread owns its language. Worker threads do not format UI.
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
}

pub fn current() -> Language {
    CURRENT.get()
}
pub fn set(lang: Language) {
    CURRENT.set(lang);
}
pub fn english() -> bool {
    current() == Language::English
}

impl Language {
    pub fn load(path: Option<&Path>) -> Self {
        match path
            .and_then(|p| fs::read_to_string(p).ok())
            .as_deref()
            .map(str::trim)
        {
            Some("zh") => Self::Chinese,
            _ => Self::English,
        }
    }
    pub fn save(self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        crate::design::save(
            path,
            match self {
                Self::English => b"en",
                Self::Chinese => b"zh",
            },
        )
    }
}

const CATALOGS: [&str; 28] = [
    include_str!("sst_switches.tsv"),
    include_str!("sst_editor.tsv"),
    include_str!("sst_field.tsv"),
    include_str!("sst.tsv"),
    include_str!("sst_view.tsv"),
    include_str!("dataset.tsv"),
    include_str!("targets.tsv"),
    include_str!("dab_wizard.tsv"),
    include_str!("fringing.tsv"),
    include_str!("fringing_plot.tsv"),
    include_str!("local_loss.tsv"),
    include_str!("core_loss_plot.tsv"),
    include_str!("assembly.tsv"),
    include_str!("material_plot.tsv"),
    include_str!("transient.tsv"),
    include_str!("time_plot.tsv"),
    include_str!("feedback.tsv"),
    include_str!("feedback_plot.tsv"),
    include_str!("temperature.tsv"),
    include_str!("heat_plot.tsv"),
    include_str!("thermal.tsv"),
    include_str!("thermal_plot.tsv"),
    include_str!("foil_sweep.tsv"),
    include_str!("coupled_plot.tsv"),
    include_str!("shell.tsv"),
    include_str!("circuit.tsv"),
    include_str!("analysis.tsv"),
    include_str!("magnetic.tsv"),
];

struct Catalog {
    exact: HashMap<String, String>,
    messages: Vec<Message>,
}

// The solver already supplies formatted diagnostics. Retain its units,
// numerical precision and substitution order, including nested UI messages.
struct Message {
    zh: Vec<String>,
    en: Vec<String>,
    literal_path: Option<usize>,
}

fn segments(template: &str) -> Vec<String> {
    let mut rest = template;
    let mut parts = vec![];
    while let Some((prefix, format)) = rest.split_once('{') {
        let Some((_, tail)) = format.split_once('}') else {
            break;
        };
        parts.push(prefix.to_owned());
        rest = tail;
    }
    parts.push(rest.to_owned());
    parts
}

fn has_han(text: &str) -> bool {
    !text.is_ascii() && text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
}

impl Catalog {
    fn load() -> Self {
        let mut exact = HashMap::new();
        let mut messages = vec![];
        for line in CATALOGS.iter().flat_map(|s| s.lines()) {
            let Some((zh, en)) = line.split_once('\t') else {
                continue;
            };
            let zh = zh.replace("\\n", "\n").replace("\\s", " ");
            let en = en.replace("\\n", "\n").replace("\\s", " ");
            if zh.contains('{') {
                let literal_path = zh
                    .split('{')
                    .skip(1)
                    .position(|name| name.starts_with("path}"));
                let zh = segments(&zh);
                let en = segments(&en);
                if zh.len() == en.len() {
                    messages.push(Message {
                        zh,
                        en,
                        literal_path,
                    });
                }
            } else {
                exact.insert(zh, en);
            }
        }
        messages.sort_by_key(|m| std::cmp::Reverse(m.zh.iter().map(String::len).sum::<usize>()));
        Self { exact, messages }
    }

    fn render(&self, text: &str, depth: u8) -> String {
        if !has_han(text) {
            return text.into();
        }
        if let Some(en) = self.exact.get(text) {
            return en.clone();
        }
        if depth < 4 {
            'try_next: for message in &self.messages {
                let Some(body) = text.strip_prefix(&message.zh[0]) else {
                    continue;
                };
                let Some(mut rest) = body.strip_suffix(message.zh.last().unwrap()) else {
                    continue;
                };
                let mut args = vec![];
                for divider in &message.zh[1..message.zh.len() - 1] {
                    let Some((value, tail)) = rest.split_once(divider) else {
                        continue 'try_next;
                    };
                    args.push(value);
                    rest = tail;
                }
                args.push(rest);
                let mut out = message.en[0].clone();
                for (i, (v, seg)) in args.iter().zip(&message.en[1..]).enumerate() {
                    // Never localize a filename inside a save or overwrite prompt.
                    if message.literal_path == Some(i) {
                        out.push_str(v);
                    } else {
                        out.push_str(&self.render(v, depth + 1));
                    }
                    out.push_str(seg);
                }
                return out;
            }
        }
        // Composite captions such as "L1 电流 (A)" and status bars combine
        // independent terms with units or separators.
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(i) = rest.find(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            let n = rest
                .find(|c| !('\u{3400}'..='\u{9fff}').contains(&c))
                .unwrap_or(rest.len());
            let term = &rest[..n];
            out.push_str(self.exact.get(term).map_or(term, String::as_str));
            rest = &rest[n..];
        }
        out.push_str(rest);
        out
    }
}

pub fn en(text: &str) -> String {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(Catalog::load).render(text, 0)
}

pub fn tr(value: impl ToString) -> String {
    let text = value.to_string();
    if english() && has_han(&text) {
        en(&text)
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilingual_labels_keep_values_and_user_paths() {
        assert_eq!(Language::load(None), Language::English);
        assert_eq!(en("工程总览"), "Overview");
        assert_eq!(en("L1 电流 (A)"), "L1 Current (A)");
        assert_eq!(
            en("电路 #007    11 个元件    13 条导线"),
            "Circuit #007    11 parts    13 wires"
        );
        assert_eq!(
            en("已写入    /磁件设计/电压.csv"),
            "Saved    /磁件设计/电压.csv"
        );
        assert_eq!(
            en("「材料.wlproj」已存在。再次确认将替换该文件。"),
            "“材料.wlproj” already exists. Confirm to replace it."
        );
        assert_eq!(
            en("仿真 #003    ·    已写入 磁件设计.wlproj"),
            "Run #003    ·    Saved 磁件设计.wlproj"
        );
        set(Language::Chinese);
        assert_eq!(tr("工程总览"), "工程总览");
        set(Language::English);
    }

    #[test]
    fn localized_preferences_roundtrip() {
        let dir = std::env::temp_dir().join(format!("wattlattice-lang-{}", std::process::id()));
        let path = dir.join("language.txt");
        for lang in [Language::Chinese, Language::English] {
            lang.save(&path).unwrap();
            assert_eq!(Language::load(Some(&path)), lang);
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn catalog_placeholders_are_preserved() {
        let mut seen = std::collections::HashSet::new();
        for line in CATALOGS.iter().flat_map(|s| s.lines()) {
            let (zh, en) = line.split_once('\t').unwrap();
            assert!(!en.trim().is_empty() && !en.contains('\t'), "{line}");
            assert!(seen.insert(zh), "{line}");
            let names = |s: &str| {
                s.split('{')
                    .skip(1)
                    .filter_map(|p| p.split_once('}').map(|a| a.0.to_string()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(names(zh), names(en), "{line}");
        }
    }
}
