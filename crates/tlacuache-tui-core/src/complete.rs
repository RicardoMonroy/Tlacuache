//! Path bar completion: which folder names complete a typed prefix

/// Split path bar text into the folder part (up to and including the last `/`)
/// and the last component being typed.
pub fn split_last_component(input: &str) -> (&str, &str) {
    match input.rfind('/') {
        Some(i) => input.split_at(i + 1),
        None => ("", input),
    }
}

/// Folder names that start with `prefix`, in natural order.
///
/// Case-sensitive matches win; if there are none, matching ignores case.
/// Hidden folders are offered only when `prefix` starts with `.` or `show_hidden` is set.
pub fn matching_dirs(names: &[String], prefix: &str, show_hidden: bool) -> Vec<String> {
    let allow_hidden = show_hidden || prefix.starts_with('.');
    let visible = || names.iter().filter(|n| allow_hidden || !n.starts_with('.'));

    let mut matches: Vec<String> = visible()
        .filter(|n| n.starts_with(prefix))
        .cloned()
        .collect();
    if matches.is_empty() {
        let lower = prefix.to_lowercase();
        matches = visible()
            .filter(|n| n.to_lowercase().starts_with(&lower))
            .cloned()
            .collect();
    }
    matches.sort_by(|a, b| tlacuache_core::sort::natural_cmp(a, b));
    matches
}

/// Longest common prefix of `names` (by characters)
pub fn common_prefix(names: &[String]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut len = first.len();
    for name in &names[1..] {
        len = first
            .char_indices()
            .zip(name.chars())
            .take_while(|((i, a), b)| *i < len && a == b)
            .map(|((i, a), _)| i + a.len_utf8())
            .last()
            .unwrap_or(0);
    }
    first[..len].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_split_last_component() {
        assert_eq!(split_last_component("/home/us"), ("/home/", "us"));
        assert_eq!(split_last_component("~/Doc"), ("~/", "Doc"));
        assert_eq!(split_last_component("src"), ("", "src"));
        assert_eq!(split_last_component("a/b/"), ("a/b/", ""));
    }

    #[test]
    fn test_matching_natural_order() {
        let all = names(&["dir10", "dir2", "otra", "dir1"]);
        assert_eq!(matching_dirs(&all, "dir", false), ["dir1", "dir2", "dir10"]);
        assert_eq!(matching_dirs(&all, "otr", false), ["otra"]);
        assert!(matching_dirs(&all, "x", false).is_empty());
    }

    #[test]
    fn test_case_sensitive_first_then_insensitive() {
        let all = names(&["Docs", "documentos"]);
        assert_eq!(matching_dirs(&all, "do", false), ["documentos"]);
        assert_eq!(matching_dirs(&all, "DO", false), ["Docs", "documentos"]);
    }

    #[test]
    fn test_hidden_only_with_dot_or_show_hidden() {
        let all = names(&[".config", "cosas", ".cache"]);
        assert_eq!(matching_dirs(&all, "", false), ["cosas"]);
        assert_eq!(matching_dirs(&all, ".c", false), [".cache", ".config"]);
        assert_eq!(
            matching_dirs(&all, "", true),
            [".cache", ".config", "cosas"]
        );
    }

    #[test]
    fn test_common_prefix_with_spaces_and_accents() {
        assert_eq!(common_prefix(&names(&["Año 2023", "Año 2024"])), "Año 202");
        assert_eq!(common_prefix(&names(&["canción", "cancha"])), "canc");
        assert_eq!(common_prefix(&names(&["ñu", "ña"])), "ñ");
        assert_eq!(common_prefix(&names(&["solo"])), "solo");
        assert_eq!(common_prefix(&names(&["Docs", "documentos"])), "");
        assert_eq!(common_prefix(&[]), "");
    }
}
