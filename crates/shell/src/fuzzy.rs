//! Fuzzy matching for the command palette: the query's characters in order,
//! anywhere in the text, scored so that word starts, runs of letters and the
//! file name beat letters scattered through a long path.

/// Where `query` matches `text`: a score (higher is better) and the char
/// indices of `text` that matched, or `None` when it does not. Case is
/// ignored; spaces in the query are skipped, so "add rev" finds "Add to
/// review".
pub fn fuzzy(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let t: Vec<char> = text.chars().collect();
    let lower: Vec<char> = t
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    // The file name: after the last `/`.
    let name_from = t.iter().rposition(|&c| c == '/').map_or(0, |i| i + 1);
    let starts_word = |i: usize| {
        i == 0
            || matches!(t[i - 1], ' ' | '/' | '_' | '-' | '.' | ':' | '(')
            || (t[i - 1].is_lowercase() && t[i].is_uppercase())
    };
    // Best score of matching q[qi..] with q[qi] at text index ti or later,
    // by dynamic programming over (query index, text index).
    let (n, m) = (q.len(), t.len());
    if n > m {
        return None;
    }
    const NONE: i32 = i32::MIN / 2;
    // score[qi][ti]: best total for q[..=qi] with q[qi] matched at ti.
    let mut score = vec![vec![NONE; m]; n];
    let mut from = vec![vec![usize::MAX; m]; n];
    for qi in 0..n {
        // Best of the row above at an index before ti (for a gap).
        let mut best_prev = NONE;
        let mut best_prev_at = usize::MAX;
        for ti in 0..m {
            if qi > 0 && ti > 0 && score[qi - 1][ti - 1] > best_prev {
                best_prev = score[qi - 1][ti - 1];
                best_prev_at = ti - 1;
            }
            if lower[ti] != q[qi] {
                continue;
            }
            let mut here = 1;
            if starts_word(ti) {
                here += 8;
            }
            if ti >= name_from {
                here += 2;
            }
            if qi == 0 {
                // Earlier is better, a little.
                score[qi][ti] = here - (ti as i32).min(10) / 2;
                continue;
            }
            // Straight after the previous letter: a run.
            let run = if ti > 0 && score[qi - 1][ti - 1] > NONE {
                score[qi - 1][ti - 1] + here + 8
            } else {
                NONE
            };
            let gap = if best_prev > NONE {
                best_prev + here - 3
            } else {
                NONE
            };
            if run >= gap && run > NONE {
                score[qi][ti] = run;
                from[qi][ti] = ti - 1;
            } else if gap > NONE {
                score[qi][ti] = gap;
                from[qi][ti] = best_prev_at;
            }
        }
    }
    let (mut at, best) = score[n - 1]
        .iter()
        .enumerate()
        .filter(|(_, s)| **s > NONE)
        .max_by_key(|(i, s)| (**s, std::cmp::Reverse(*i)))
        .map(|(i, s)| (i, *s))?;
    let mut positions = vec![0; n];
    for qi in (0..n).rev() {
        positions[qi] = at;
        if qi > 0 {
            at = from[qi][at];
        }
    }
    // Shorter texts first among equals.
    Some((best * 4 - (m as i32).min(200) / 8, positions))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(q: &str, t: &str) -> Vec<usize> {
        fuzzy(q, t).unwrap().1
    }

    #[test]
    fn letters_in_order_match_and_others_do_not() {
        assert!(fuzzy("rvw", "review").is_some());
        assert!(fuzzy("wvr", "review").is_none());
        assert!(fuzzy("reviews", "review").is_none());
        assert_eq!(fuzzy("", "anything"), Some((0, vec![])));
    }

    #[test]
    fn case_and_spaces_in_the_query_do_not_matter() {
        assert_eq!(pos("ADD rev", "Add to review"), vec![0, 1, 2, 7, 8, 9]);
    }

    #[test]
    fn word_starts_are_picked_over_letters_inside_words() {
        // "ns" = Next Step, not the n and s inside "Unified".
        assert_eq!(pos("ns", "Next step"), vec![0, 5]);
        assert_eq!(pos("os", "src/OrderStore.cs"), vec![4, 9]);
    }

    #[test]
    fn a_run_beats_scattered_letters() {
        let run = fuzzy("store", "src/OrderStore.cs").unwrap().0;
        let scattered = fuzzy("store", "src/s_t_o_r_e.cs").unwrap().0;
        assert!(run > scattered, "{run} vs {scattered}");
    }

    #[test]
    fn the_file_name_beats_the_folder() {
        let name = fuzzy("orders", "src/Api/Orders.cs").unwrap().0;
        let folder = fuzzy("orders", "src/Orders/Api.cs").unwrap().0;
        assert!(name > folder, "{name} vs {folder}");
    }

    #[test]
    fn unicode_text_gives_char_positions() {
        assert_eq!(pos("zó", "zażółć"), vec![0, 3]);
    }
}
