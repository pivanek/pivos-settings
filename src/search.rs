//! Settings search: matching ignores case and Czech/Slovak diacritics, so
//! "rozliseni", "Rozlišení" and "resol" all find the Displays page.

/// Lowercase without diacritics.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'ä' => 'a',
            'č' => 'c',
            'ď' => 'd',
            'é' | 'ě' => 'e',
            'í' => 'i',
            'ľ' | 'ĺ' => 'l',
            'ň' => 'n',
            'ó' | 'ô' => 'o',
            'ř' | 'ŕ' => 'r',
            'š' => 's',
            'ť' => 't',
            'ú' | 'ů' => 'u',
            'ý' => 'y',
            'ž' => 'z',
            c => c,
        })
        .collect()
}

/// None when the page does not match. Otherwise the keywords that matched (at most
/// three, to show under the page title); empty when only the title matched.
pub fn matches(query: &str, title: &str, keywords: &[&'static str]) -> Option<Vec<&'static str>> {
    let tokens: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    if tokens.is_empty() {
        return Some(Vec::new());
    }
    let title = fold(title);
    let folded: Vec<String> = keywords.iter().map(|k| fold(k)).collect();
    // every word of the query must be somewhere on the page
    let all_found = tokens
        .iter()
        .all(|t| title.contains(t.as_str()) || folded.iter().any(|k| k.contains(t.as_str())));
    if !all_found {
        return None;
    }
    let hits: Vec<&'static str> = keywords
        .iter()
        .zip(&folded)
        .filter(|(_, k)| tokens.iter().any(|t| k.contains(t.as_str())))
        .map(|(orig, _)| *orig)
        .take(3)
        .collect();
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KW: &[&str] = &["Resolution", "Refresh rate", "Rozlišení", "Obnovovací frekvence"];

    #[test]
    fn diacritics_and_case() {
        assert_eq!(fold("Rozlišení ŽLUŤOUČKÝ"), "rozliseni zlutoucky");
        assert_eq!(matches("rozliseni", "Displays", KW), Some(vec!["Rozlišení"]));
        assert_eq!(matches("ROZLIŠ", "Displays", KW), Some(vec!["Rozlišení"]));
    }

    #[test]
    fn words_and_title() {
        assert_eq!(matches("disp", "Displays", KW), Some(vec![]));
        assert_eq!(matches("refresh rate", "Displays", KW), Some(vec!["Refresh rate"]));
        assert_eq!(matches("refresh wifi", "Displays", KW), None);
        assert_eq!(matches("  ", "Displays", KW), Some(vec![]));
    }
}
