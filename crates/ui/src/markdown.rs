//! PR descriptions as simple blocks (v1-02): paragraphs, headings, bullet
//! lists, code blocks, rules and quotes, with bold/italic/code/link runs.
//! Pure parsing (pulldown-cmark); `view/` draws the blocks.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Inline style of one run of text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

/// The cells of one table row.
type Cells = Vec<Vec<Run>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    Paragraph(Vec<Run>),
    /// One list item; `depth` 0 is top level. `ordinal` for numbered lists.
    Item {
        depth: usize,
        ordinal: Option<u64>,
        runs: Vec<Run>,
    },
    Code(String),
    /// A GitHub suggested change (```suggestion): the lines it replaces,
    /// when known (see [`show_replaced`]), and the lines it puts there.
    Suggestion {
        old: Vec<String>,
        new: Vec<String>,
    },
    Quote(Vec<Run>),
    Rule,
    /// A GFM table: the header cells and the body rows (T-124).
    Table {
        header: Vec<Vec<Run>>,
        rows: Vec<Vec<Vec<Run>>>,
    },
}

/// Plain text of runs.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// The body's prose as one line of plain text, for the sidebar's
/// description excerpt (v1-03). Code blocks and rules are skipped.
pub fn excerpt(src: &str) -> String {
    let text: Vec<String> = parse(src)
        .iter()
        .filter_map(|b| match b {
            Block::Heading { runs, .. }
            | Block::Paragraph(runs)
            | Block::Item { runs, .. }
            | Block::Quote(runs) => Some(plain(runs)),
            Block::Code(_) | Block::Suggestion { .. } | Block::Rule | Block::Table { .. } => None,
        })
        .collect();
    text.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The fence info of a suggestion: `suggestion` (as GitHub writes it) or
/// `suggestion replaces N` (from [`show_replaced`]) → how many lines are old.
fn suggestion_info(info: &str) -> Option<usize> {
    let mut words = info.split_whitespace();
    if words.next()? != "suggestion" {
        return None;
    }
    match (words.next(), words.next()) {
        (Some("replaces"), Some(n)) => n.parse().ok(),
        _ => Some(0),
    }
}

/// `text` with the lines each ```suggestion block replaces (`old`) put into
/// the block, so it draws as a small diff: old lines, then the new ones.
pub fn show_replaced(text: &str, old: &[String]) -> String {
    if old.is_empty() {
        return text.to_string();
    }
    let mut out = Vec::new();
    for line in text.split('\n') {
        let fence = line.trim_start();
        let opens = ["```", "~~~"].iter().any(|f| {
            fence
                .strip_prefix(f)
                .is_some_and(|rest| rest.trim() == "suggestion")
        });
        if opens {
            let indent = &line[..line.len() - fence.len()];
            out.push(format!(
                "{indent}{} replaces {}",
                fence.trim_end(),
                old.len()
            ));
            out.extend(old.iter().map(|l| format!("{indent}{l}")));
        } else {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

/// Parse GitHub-flavored markdown into blocks. HTML is dropped (GitHub PR
/// bodies often carry `<!-- -->` comments and bot `<details>` tags).
pub fn parse(src: &str) -> Vec<Block> {
    // Bodies written through a shell (`gh pr create --body "…"`) often carry
    // escaped backticks; GitHub shows them literally, but they were meant as
    // code, so read them as code.
    let src = &src.replace("\\`", "`");
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_TABLES);
    let mut blocks = Vec::new();
    let mut runs: Vec<Run> = Vec::new();
    let mut style = Style::default();
    // Stack of open lists: next ordinal (None = bullets).
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut item_ordinal: Option<u64> = None;
    let mut in_item = false;
    let mut heading: Option<u8> = None;
    let mut quote = 0usize;
    let mut code: Option<String> = None;
    // A ```suggestion block: how many of its first lines are the replaced ones.
    let mut suggestion: Option<usize> = None;
    // The open table: header cells, body rows, and the row being read.
    let mut table: Option<(Cells, Vec<Cells>)> = None;
    let mut row: Cells = Vec::new();

    let flush = |runs: &mut Vec<Run>,
                 blocks: &mut Vec<Block>,
                 heading: Option<u8>,
                 in_item: bool,
                 depth: usize,
                 ordinal: Option<u64>,
                 quote: bool| {
        // Trim the edges of the paragraph, keep inner spacing.
        while runs.first().is_some_and(|r| r.text.trim().is_empty()) {
            runs.remove(0);
        }
        while runs.last().is_some_and(|r| r.text.trim().is_empty()) {
            runs.pop();
        }
        if runs.is_empty() {
            return;
        }
        let taken = std::mem::take(runs);
        blocks.push(if let Some(level) = heading {
            Block::Heading { level, runs: taken }
        } else if in_item {
            Block::Item {
                depth,
                ordinal,
                runs: taken,
            }
        } else if quote {
            Block::Quote(taken)
        } else {
            Block::Paragraph(taken)
        });
    };

    for event in Parser::new_ext(src, opts) {
        let depth = lists.len().saturating_sub(1);
        match event {
            Event::Start(Tag::Heading { level, .. }) => heading = Some(level as u8),
            Event::End(TagEnd::Heading(_)) => {
                flush(&mut runs, &mut blocks, heading, false, 0, None, false);
                heading = None;
            }
            Event::Start(Tag::List(first)) => {
                // A sub-list starts: emit the parent item's text first.
                if in_item {
                    flush(
                        &mut runs,
                        &mut blocks,
                        None,
                        true,
                        depth,
                        item_ordinal,
                        false,
                    );
                }
                lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                in_item = !lists.is_empty();
            }
            Event::Start(Tag::Item) => {
                in_item = true;
                item_ordinal = lists.last().copied().flatten();
                if let Some(Some(n)) = lists.last_mut() {
                    *n += 1;
                }
            }
            Event::End(TagEnd::Item) => {
                flush(
                    &mut runs,
                    &mut blocks,
                    None,
                    true,
                    depth,
                    item_ordinal,
                    false,
                );
            }
            Event::End(TagEnd::Paragraph) => {
                if !in_item {
                    flush(&mut runs, &mut blocks, None, false, 0, None, quote > 0);
                } else {
                    // Separate paragraphs inside one item.
                    runs.push(Run {
                        text: " ".into(),
                        style: Style::default(),
                    });
                }
            }
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote = quote.saturating_sub(1),
            Event::Start(Tag::CodeBlock(kind)) => {
                code = Some(String::new());
                suggestion = match kind {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => suggestion_info(&info),
                    pulldown_cmark::CodeBlockKind::Indented => None,
                };
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(c) = code.take() {
                    blocks.push(match suggestion.take() {
                        Some(replaced) => {
                            let mut lines: Vec<String> = c
                                .strip_suffix('\n')
                                .unwrap_or(&c)
                                .split('\n')
                                .map(String::from)
                                .collect();
                            if c.is_empty() {
                                lines.clear();
                            }
                            let new = lines.split_off(replaced.min(lines.len()));
                            Block::Suggestion { old: lines, new }
                        }
                        None => Block::Code(c.trim_end().to_string()),
                    });
                }
            }
            Event::Start(Tag::Strong) => style.bold = true,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::Start(Tag::Link { .. }) => style.link = true,
            Event::End(TagEnd::Link) => style.link = false,
            Event::Text(t) => match &mut code {
                Some(c) => c.push_str(&t),
                None => runs.push(Run {
                    text: t.to_string(),
                    style,
                }),
            },
            Event::Code(t) => runs.push(Run {
                text: t.to_string(),
                style: Style {
                    code: true,
                    ..style
                },
            }),
            Event::SoftBreak | Event::HardBreak => runs.push(Run {
                text: " ".into(),
                style,
            }),
            Event::TaskListMarker(done) => runs.push(Run {
                text: if done { "☑ " } else { "☐ " }.into(),
                style,
            }),
            Event::Rule => blocks.push(Block::Rule),
            Event::Start(Tag::Table(_)) => table = Some((Vec::new(), Vec::new())),
            Event::Start(Tag::TableCell) => runs.clear(),
            Event::End(TagEnd::TableCell) => row.push(std::mem::take(&mut runs)),
            Event::End(TagEnd::TableHead) => {
                if let Some((header, _)) = table.as_mut() {
                    *header = std::mem::take(&mut row);
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some((_, rows)) = table.as_mut() {
                    rows.push(std::mem::take(&mut row));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some((header, rows)) = table.take() {
                    blocks.push(Block::Table { header, rows });
                }
            }
            _ => {}
        }
    }
    flush(&mut runs, &mut blocks, heading, in_item, 0, None, false);
    blocks
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_table_becomes_header_and_rows() {
        let b = parse("| a | b |\n|---|---|\n| 1 | `x` |\n| 2 | y |\n");
        let Block::Table { header, rows } = &b[0] else {
            panic!("expected a table, got {b:?}");
        };
        assert_eq!(plain(&header[0]), "a");
        assert_eq!(plain(&header[1]), "b");
        assert_eq!(rows.len(), 2);
        assert_eq!(plain(&rows[0][1]), "x");
        assert!(rows[0][1][0].style.code);
        assert_eq!(plain(&rows[1][0]), "2");
        // A table is not prose: the sidebar excerpt skips it.
        assert_eq!(excerpt("intro\n\n| a |\n|---|\n| 1 |\n"), "intro");
    }

    use super::*;

    #[test]
    fn a_suggestion_from_github_has_new_lines_only() {
        let b = parse("Use this:\n\n```suggestion\nlet x = 2;\nlet y = 3;\n```\n");
        assert_eq!(
            b[1],
            Block::Suggestion {
                old: vec![],
                new: vec!["let x = 2;".into(), "let y = 3;".into()],
            }
        );
    }

    #[test]
    fn a_suggestion_shown_with_the_lines_it_replaces() {
        let text = show_replaced("```suggestion\nlet x = 2;\n```", &["let x = 1;".into()]);
        assert_eq!(
            parse(&text)[0],
            Block::Suggestion {
                old: vec!["let x = 1;".into()],
                new: vec!["let x = 2;".into()],
            }
        );
    }

    #[test]
    fn an_empty_suggestion_deletes_the_lines() {
        let text = show_replaced("```suggestion\n```", &["dead();".into()]);
        assert_eq!(
            parse(&text)[0],
            Block::Suggestion {
                old: vec!["dead();".into()],
                new: vec![],
            }
        );
    }

    #[test]
    fn other_code_blocks_are_untouched() {
        let text = "```rust\nfn a() {}\n```";
        assert_eq!(show_replaced(text, &["x".into()]), text);
        assert_eq!(parse(text)[0], Block::Code("fn a() {}".into()));
    }

    #[test]
    fn paragraphs_headings_and_inline_styles() {
        let b = parse(
            "# Summary\n\nUse `LazyLock` for **speed**, see [docs](x).\n\nSecond line\ncontinues.\n",
        );
        assert_eq!(b.len(), 3);
        assert!(matches!(&b[0], Block::Heading { level: 1, runs } if plain(runs) == "Summary"));
        let Block::Paragraph(runs) = &b[1] else {
            panic!("{b:?}")
        };
        assert_eq!(plain(runs), "Use LazyLock for speed, see docs.");
        assert!(runs.iter().any(|r| r.style.code && r.text == "LazyLock"));
        assert!(runs.iter().any(|r| r.style.bold && r.text == "speed"));
        assert!(runs.iter().any(|r| r.style.link && r.text == "docs"));
        assert!(matches!(&b[2], Block::Paragraph(r) if plain(r) == "Second line continues."));
    }

    #[test]
    fn nested_and_numbered_lists() {
        let b = parse("Validation:\n\n- one\n- two\n  - nested\n\n1. first\n2. second\n");
        let items: Vec<(usize, Option<u64>, String)> = b
            .iter()
            .filter_map(|x| match x {
                Block::Item {
                    depth,
                    ordinal,
                    runs,
                } => Some((*depth, *ordinal, plain(runs))),
                _ => None,
            })
            .collect();
        assert_eq!(
            items,
            vec![
                (0, None, "one".into()),
                (0, None, "two".into()),
                (1, None, "nested".into()),
                (0, Some(1), "first".into()),
                (0, Some(2), "second".into()),
            ]
        );
    }

    #[test]
    fn excerpt_is_the_prose_on_one_line() {
        let src = "<!-- bot -->\n## Summary\n\nUpdate the **pinned**\ncompiler.\n\n```sh\nmake\n```\n\n- keep `x`\n";
        assert_eq!(excerpt(src), "Summary Update the pinned compiler. keep x");
        assert_eq!(excerpt("   "), "");
    }

    #[test]
    fn escaped_backticks_are_code() {
        let blocks = parse("In the new look (\\`--new-ui\\`) it plays.");
        let Block::Paragraph(runs) = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert!(runs.iter().any(|r| r.style.code && r.text == "--new-ui"));
        assert!(!plain(runs).contains('`'));
    }

    #[test]
    fn code_blocks_rules_quotes_and_html_comments() {
        let b = parse("<!-- bot -->\n```rust\nfn a() {}\n```\n\n---\n\n> quoted\n");
        assert_eq!(b[0], Block::Code("fn a() {}".into()));
        assert_eq!(b[1], Block::Rule);
        assert!(matches!(&b[2], Block::Quote(r) if plain(r) == "quoted"));
        assert!(parse("").is_empty());
    }
}
