#[must_use]
pub fn matches(pattern: &str, path: &str) -> bool {
    let pattern_parts: Vec<&str> = pattern.split('/').collect();
    let path_parts: Vec<&str> = path.split('/').collect();
    matched_prefixes(&pattern_parts, &path_parts)[pattern_parts.len()]
}

#[must_use]
pub fn directory_may_hold_match(pattern: &str, directory: &str) -> bool {
    let pattern_parts: Vec<&str> = pattern.split('/').collect();
    let directory_parts: Vec<&str> = directory.split('/').collect();
    let matched = matched_prefixes(&pattern_parts, &directory_parts);
    matched[..pattern_parts.len()].contains(&true)
        || (matched[pattern_parts.len()] && pattern_parts.last() == Some(&"**"))
}

fn matched_prefixes(pat: &[&str], path: &[&str]) -> Vec<bool> {
    let mut dp = vec![vec![false; path.len() + 1]; pat.len() + 1];
    dp[0][0] = true;
    for i in 1..=pat.len() {
        if pat[i - 1] == "**" {
            dp[i][0] = dp[i - 1][0];
        }
        for j in 1..=path.len() {
            if pat[i - 1] == "**" {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if dp[i - 1][j - 1] && segment_glob_matches(pat[i - 1], path[j - 1]) {
                dp[i][j] = true;
            }
        }
    }
    dp.iter().map(|row| row[path.len()]).collect()
}

fn segment_glob_matches(pattern: &str, text: &str) -> bool {
    let pat_bytes = pattern.as_bytes();
    let txt_bytes = text.as_bytes();
    let mut pat_idx = 0;
    let mut txt_idx = 0;
    let mut wildcard_pat = None;
    let mut backtrack_txt = 0;

    while txt_idx < txt_bytes.len() {
        if pat_idx < pat_bytes.len() && pat_bytes[pat_idx] == b'*' {
            wildcard_pat = Some(pat_idx);
            pat_idx += 1;
            backtrack_txt = txt_idx;
        } else if pat_idx < pat_bytes.len()
            && (pat_bytes[pat_idx] == b'?' || pat_bytes[pat_idx] == txt_bytes[txt_idx])
        {
            pat_idx += 1;
            txt_idx += 1;
        } else if let Some(saved_pat) = wildcard_pat {
            pat_idx = saved_pat + 1;
            backtrack_txt += 1;
            txt_idx = backtrack_txt;
        } else {
            return false;
        }
    }
    while pat_idx < pat_bytes.len() && pat_bytes[pat_idx] == b'*' {
        pat_idx += 1;
    }
    pat_idx == pat_bytes.len()
}

#[cfg(test)]
mod tests {
    #[test]
    fn glob_matches_single_and_recursive_patterns() {
        assert!(crate::path_glob::matches("junit.xml", "junit.xml"));
        assert!(!crate::path_glob::matches("junit.xml", "sub/junit.xml"));
        assert!(crate::path_glob::matches("reports/*.xml", "reports/pytest.xml"));
        assert!(!crate::path_glob::matches("reports/*.xml", "reports/nested/pytest.xml"));
        assert!(crate::path_glob::matches("**/junit.xml", "junit.xml"));
        assert!(crate::path_glob::matches("**/junit.xml", "target/nextest/default/junit.xml"));
        assert!(crate::path_glob::matches("reports/**/test-?.xml", "reports/a/b/test-1.xml"));
        assert!(crate::path_glob::matches("*.xml", "*a.xml"));
    }

    #[test]
    fn walks_only_directories_that_can_hold_a_match() {
        for (pattern, directory, expected) in [
            ("target/nextest/default/junit.xml", "target", true),
            ("target/nextest/default/junit.xml", "target/nextest/default", true),
            ("target/nextest/default/junit.xml", "target/debug", false),
            ("target/nextest/default/junit.xml", "node_modules", false),
            ("junit.xml", "src", false),
            ("packages/*/junit.xml", "packages/api", true),
            ("packages/*/junit.xml", "packages/api/src", false),
            ("**/junit.xml", "any/depth/at/all", true),
            ("reports/**", "reports/a/b", true),
        ] {
            assert_eq!(
                crate::path_glob::directory_may_hold_match(pattern, directory),
                expected,
                "{pattern} in {directory}"
            );
        }
    }

    #[test]
    fn many_recursive_wildcards_stay_polynomial() {
        let pattern = format!("{}missing", "**/".repeat(80));
        let path = vec!["a"; 120].join("/");
        assert!(!crate::path_glob::matches(&pattern, &path));
    }
}
