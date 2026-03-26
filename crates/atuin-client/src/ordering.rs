use minspan::minspan;

use super::{history::History, settings::SearchMode};

pub fn reorder_fuzzy(mode: SearchMode, query: &str, res: Vec<History>) -> Vec<History> {
    match mode {
        SearchMode::Fuzzy => reorder(query, |x| &x.command, res),
        SearchMode::WordBoundary => filter_and_reorder_word_boundary(query, res),
        _ => res,
    }
}

fn reorder<F, A>(query: &str, f: F, res: Vec<A>) -> Vec<A>
where
    F: Fn(&A) -> &String,
    A: Clone,
{
    let mut r = res.clone();
    let qvec = &query.chars().collect();
    r.sort_by_cached_key(|h| {
        // TODO for fzf search we should sum up scores for each matched term
        let (from, to) = match minspan::span(qvec, &(f(h).chars().collect())) {
            Some(x) => x,
            // this is a little unfortunate: when we are asked to match a query that is found nowhere,
            // we don't want to return a None, as the comparison behaviour would put the worst matches
            // at the front. therefore, we'll return a set of indices that are one larger than the longest
            // possible legitimate match. This is meaningless except as a comparison.
            None => (0, res.len()),
        };
        1 + to - from
    });
    r
}

/// Check if a position in a string is at a word boundary.
/// A word boundary is the start of the string or a position preceded by a
/// non-alphanumeric character (space, `/`, `-`, `_`, etc.).
fn is_word_boundary(s: &str, byte_pos: usize) -> bool {
    if byte_pos == 0 {
        return true;
    }
    let prev = s.as_bytes()[byte_pos - 1];
    !prev.is_ascii_alphanumeric()
}

/// Check if a command matches all query tokens at word boundaries.
///
/// Each whitespace-separated token in the query must appear as a prefix of a
/// "word" in the command (case-insensitive). Tokens must match in order.
///
/// Examples (query "rm fl"):
///   "rm floor"       -> true  (rm at start, fl at word start)
///   "sudo rm floor"  -> true  (rm after space, fl after space)
///   "arm flax"       -> false (rm not at word boundary)
///   "rm free_lunch"  -> false (fl not a prefix of "free_lunch" — f matches but l doesn't follow)
pub fn matches_word_boundary(command: &str, query: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }

    let cmd_lower = command.to_lowercase();
    let query_lower = query.to_lowercase();
    let tokens: Vec<&str> = query_lower.split_whitespace().collect();

    if tokens.is_empty() {
        return true;
    }

    matches_tokens_recursive(&cmd_lower, &tokens, 0)
}

fn matches_tokens_recursive(cmd: &str, tokens: &[&str], search_from: usize) -> bool {
    if tokens.is_empty() {
        return true;
    }

    let token = tokens[0];
    let remaining = &cmd[search_from..];

    // Find all occurrences of the token in the remaining string
    let mut pos = 0;
    while pos < remaining.len() {
        if let Some(found) = remaining[pos..].find(token) {
            let abs_pos = search_from + pos + found;

            if is_word_boundary(cmd, abs_pos) {
                // This token matches at a word boundary, try matching the rest
                let next_from = abs_pos + token.len();
                if matches_tokens_recursive(cmd, &tokens[1..], next_from) {
                    return true;
                }
            }

            // Try next occurrence
            pos += found + 1;
        } else {
            break;
        }
    }

    false
}

/// Score a command for word-boundary ordering.
/// Lower score = better match. Prefix matches (command starts with query) get the best score.
fn word_boundary_score(command: &str, query: &str) -> usize {
    let cmd_lower = command.to_lowercase();
    let query_lower = query.to_lowercase().trim().to_string();

    // Best: command starts with the query
    if cmd_lower.starts_with(&query_lower) {
        return 0;
    }

    // Next: find earliest word-boundary match position
    let tokens: Vec<&str> = query_lower.split_whitespace().collect();
    if let Some(first_token) = tokens.first() {
        let mut pos = 0;
        while pos < cmd_lower.len() {
            if let Some(found) = cmd_lower[pos..].find(first_token) {
                let abs_pos = pos + found;
                if is_word_boundary(&cmd_lower, abs_pos) {
                    return 1 + abs_pos;
                }
                pos += found + 1;
            } else {
                break;
            }
        }
    }

    usize::MAX
}

fn filter_and_reorder_word_boundary(query: &str, res: Vec<History>) -> Vec<History> {
    let query = query.trim();
    if query.is_empty() {
        return res;
    }

    let mut filtered: Vec<History> = res
        .into_iter()
        .filter(|h| matches_word_boundary(&h.command, query))
        .collect();

    filtered.sort_by_cached_key(|h| word_boundary_score(&h.command, query));

    filtered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_word_boundary_basic() {
        assert!(matches_word_boundary("rm floor", "rm fl"));
        assert!(matches_word_boundary("sudo rm floor", "rm fl"));
        assert!(!matches_word_boundary("arm flax", "rm fl"));
        assert!(!matches_word_boundary("rm free_lunch", "rm fl"));
    }

    #[test]
    fn test_word_boundary_case_insensitive() {
        assert!(matches_word_boundary("Git Status", "git st"));
        assert!(matches_word_boundary("GIT STATUS", "git status"));
    }

    #[test]
    fn test_word_boundary_path_separators() {
        assert!(matches_word_boundary("cd /usr/local/bin", "cd /usr"));
        assert!(matches_word_boundary("ls -la /tmp", "ls -la"));
    }

    #[test]
    fn test_word_boundary_single_token() {
        assert!(matches_word_boundary("rm file.txt", "rm"));
        assert!(matches_word_boundary("sudo rm file.txt", "rm"));
        assert!(!matches_word_boundary("arm file.txt", "rm"));
    }

    #[test]
    fn test_word_boundary_empty_query() {
        assert!(matches_word_boundary("anything", ""));
        assert!(matches_word_boundary("anything", "  "));
    }

    #[test]
    fn test_word_boundary_exact_match() {
        assert!(matches_word_boundary("ls", "ls"));
        assert!(matches_word_boundary("ls -la", "ls -la"));
    }

    #[test]
    fn test_word_boundary_special_chars() {
        assert!(matches_word_boundary("git log --oneline", "git log"));
        assert!(matches_word_boundary("docker-compose up", "docker-compose up"));
        assert!(matches_word_boundary("pip install flask", "pip in"));
    }

    #[test]
    fn test_word_boundary_no_match() {
        assert!(!matches_word_boundary("cargo build", "cargo te"));
        assert!(!matches_word_boundary("ls", "lsof"));
    }

    #[test]
    fn test_word_boundary_score_prefix_best() {
        // Prefix match should score 0 (best)
        assert_eq!(word_boundary_score("rm floor", "rm fl"), 0);
        // Non-prefix word boundary match scores higher
        assert!(word_boundary_score("sudo rm floor", "rm fl") > 0);
    }

    #[test]
    fn test_word_boundary_underscore() {
        // _ is not alphanumeric, so it's a word boundary
        assert!(matches_word_boundary("my_rm flavor", "rm fl"));
        // But "rm" inside "arm" is not at a boundary
        assert!(!matches_word_boundary("farm flock", "rm fl"));
    }
}
