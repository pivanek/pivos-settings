//! Keyboard layouts and variants from the xkeyboard-config list (evdev.lst).

use std::collections::HashMap;

const LST: &str = "/usr/share/X11/xkb/rules/evdev.lst";

#[derive(Default)]
pub struct Xkb {
    /// (layout code, description) in file order
    pub layouts: Vec<(String, String)>,
    /// layout -> (variant code, description)
    pub variants: HashMap<String, Vec<(String, String)>>,
}

impl Xkb {
    pub fn load() -> Self {
        parse(&std::fs::read_to_string(LST).unwrap_or_default())
    }

    /// "Czech (QWERTY)" for ("cz", "qwerty"), the code when unknown.
    pub fn name(&self, layout: &str, variant: &str) -> String {
        if !variant.is_empty() {
            if let Some((_, d)) = self
                .variants
                .get(layout)
                .and_then(|v| v.iter().find(|(c, _)| c == variant))
            {
                return d.clone();
            }
            return format!("{layout} ({variant})");
        }
        self.layouts
            .iter()
            .find(|(c, _)| c == layout)
            .map(|(_, d)| d.clone())
            .unwrap_or_else(|| layout.to_string())
    }

    /// Every layout followed by its variants: (layout, variant, description).
    pub fn all(&self) -> Vec<(String, String, String)> {
        let mut v = Vec::new();
        for (l, d) in &self.layouts {
            v.push((l.clone(), String::new(), d.clone()));
            for (var, vd) in self.variants.get(l).into_iter().flatten() {
                v.push((l.clone(), var.clone(), vd.clone()));
            }
        }
        v
    }
}

fn parse(text: &str) -> Xkb {
    let mut x = Xkb::default();
    let mut section = "";
    for line in text.lines() {
        if let Some(s) = line.strip_prefix("! ") {
            section = match s.trim() {
                "layout" => "layout",
                "variant" => "variant",
                _ => "",
            };
            continue;
        }
        let line = line.trim();
        let Some((code, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        match section {
            "layout" => x.layouts.push((code.into(), rest.into())),
            "variant" => {
                // "qwerty          cz: Czech (QWERTY)"
                if let Some((layout, desc)) = rest.split_once(": ") {
                    x.variants
                        .entry(layout.into())
                        .or_default()
                        .push((code.into(), desc.trim().into()));
                }
            }
            _ => {}
        }
    }
    x
}

/// "us,cz" + ",qwerty" -> [("us",""), ("cz","qwerty")]
pub fn split_layouts(layouts: &str, variants: &str) -> Vec<(String, String)> {
    let vars: Vec<&str> = variants.split(',').collect();
    layouts
        .split(',')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, l)| (l.to_string(), vars.get(i).unwrap_or(&"").trim().to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lst() {
        let x = parse("! model\n  pc105 Generic\n\n! layout\n  us              English (US)\n  cz              Czech\n\n! variant\n  qwerty          cz: Czech (QWERTY)\n\n! option\n  grp Switching\n");
        assert_eq!(x.layouts.len(), 2);
        assert_eq!(x.name("cz", "qwerty"), "Czech (QWERTY)");
        assert_eq!(x.name("us", ""), "English (US)");
        assert_eq!(x.all().len(), 3);
    }

    #[test]
    fn split() {
        assert_eq!(
            split_layouts("us,cz", ",qwerty"),
            vec![("us".into(), "".into()), ("cz".into(), "qwerty".into())]
        );
        assert_eq!(split_layouts("us", ""), vec![("us".into(), "".into())]);
    }
}
