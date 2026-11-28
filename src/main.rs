use anyhow::{Result, bail};
use mdbook_preprocessor::book::{Book, Chapter};
use regex::{Captures, Regex};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::{env, io, process};

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(# )?//\s*TAG").unwrap());
static LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{#label\s*([\w-]+)\s*\}\}").unwrap());
static REF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{#ref\s*([\w-]+)\s*\}\}").unwrap());
static CHAP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{#chap\s*([\w-]+)\s*\}\}").unwrap());

fn main() {
    if env::args().nth(1).as_deref() == Some("supports") {
        return;
    }
    if let Err(e) = run() {
        eprintln!("mdbook-cairo: {e:#}");
        process::exit(1);
    }
}

fn run() -> Result<()> {
    let (_ctx, mut book) = mdbook_preprocessor::parse_input(io::stdin())?;
    process_book(&mut book)?;
    serde_json::to_writer(io::stdout(), &book)?;
    Ok(())
}

/// Listing numbers and chapter numbers, keyed by the names authors write in
/// `{{#ref name}}` and `{{#chap name}}`.
#[derive(Debug, Default, PartialEq)]
struct Index {
    listings: HashMap<String, String>,
    chapters: HashMap<String, u32>,
}

fn chapter_slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// Listings are numbered `<chapter>-<n>`, counting up within each top-level
/// chapter, so the index has to be built in reading order.
fn build_index(book: &Book) -> Result<Index> {
    let mut index = Index::default();
    let mut current_chapter = 0;
    let mut next_listing = 1;
    for chapter in book.chapters() {
        let number = chapter.number.as_ref().map_or(0, |n| n[0]);
        if number != current_chapter {
            current_chapter = number;
            next_listing = 1;
        }
        index.chapters.insert(chapter_slug(&chapter.name), number);
        for caps in LABEL.captures_iter(&chapter.content) {
            let listing = format!("{current_chapter}-{next_listing}");
            if index
                .listings
                .insert(caps[1].to_string(), listing)
                .is_some()
            {
                bail!(
                    "duplicate listing label '{}' in '{}'",
                    &caps[1],
                    chapter.name
                );
            }
            next_listing += 1;
        }
    }
    Ok(index)
}

/// Drops `{{#label}}` markers and the `// TAG` markers that cairo-listings reads,
/// and resolves `{{#ref}}` and `{{#chap}}`. Returns one message per unresolved
/// reference.
fn rewrite_chapter(chapter: &mut Chapter, index: &Index) -> Vec<String> {
    let mut errors = Vec::new();
    let mut out = String::with_capacity(chapter.content.len());
    let mut in_code_block = false;
    let mut after_tag = false;

    for line in chapter.content.lines() {
        if line.trim_start().starts_with("```") {
            in_code_block = !in_code_block;
        }
        if in_code_block && TAG.is_match(line) {
            after_tag = true;
            continue;
        }
        let blank = line.trim_start_matches('#').trim().is_empty();
        if std::mem::take(&mut after_tag) && blank {
            continue;
        }
        let line = match LABEL.replace_all(line, "") {
            Cow::Borrowed(line) => line.to_string(),
            Cow::Owned(rest) if rest.trim().is_empty() => continue,
            Cow::Owned(rest) => rest.trim_start().to_string(),
        };

        let line = REF.replace_all(&line, |caps: &Captures| {
            match index.listings.get(&caps[1]) {
                Some(listing) => listing.clone(),
                None => {
                    errors.push(format!(
                        "'{}': unknown listing label '{}'",
                        chapter.name, &caps[1]
                    ));
                    caps[0].to_string()
                }
            }
        });
        let line = CHAP.replace_all(&line, |caps: &Captures| {
            match index.chapters.get(&caps[1]) {
                Some(number) => number.to_string(),
                None => {
                    errors.push(format!(
                        "'{}': unknown chapter '{}'",
                        chapter.name, &caps[1]
                    ));
                    caps[0].to_string()
                }
            }
        });
        out.push_str(&line);
        out.push('\n');
    }

    chapter.content = out;
    errors
}

fn process_book(book: &mut Book) -> Result<()> {
    let index = build_index(book)?;
    let mut errors = Vec::new();
    book.for_each_chapter_mut(|chapter| errors.extend(rewrite_chapter(chapter, &index)));
    if !errors.is_empty() {
        bail!(
            "{} unresolved reference(s):\n  {}",
            errors.len(),
            errors.join("\n  ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdbook_preprocessor::book::{BookItem, SectionNumber};

    fn chapter(name: &str, number: Option<u32>, content: &str) -> Chapter {
        let mut ch = Chapter::new(name, content.to_string(), format!("{name}.md"), Vec::new());
        ch.number = number.map(|n| SectionNumber::new(vec![n]));
        ch
    }

    fn book(chapters: Vec<Chapter>) -> Book {
        let mut book = Book::new();
        for ch in chapters {
            book.push_item(ch);
        }
        book
    }

    fn contents(book: &Book) -> Vec<&str> {
        book.chapters().map(|ch| ch.content.as_str()).collect()
    }

    #[test]
    fn numbers_listings_per_chapter_and_resolves_references() {
        let mut b = book(vec![
            chapter(
                "Intro",
                Some(1),
                "{{#label a}}\nx\n{{#label b}}\nsee {{#ref b}} in {{#chap getting-started}}",
            ),
            chapter(
                "Getting Started",
                Some(2),
                "{{#label c}}\n{{#ref a}} and {{#ref c}}",
            ),
        ]);
        process_book(&mut b).unwrap();
        assert_eq!(contents(&b), ["x\nsee 1-2 in 2\n", "1-1 and 2-1\n"]);
    }

    #[test]
    fn keeps_captions_written_on_the_label_line() {
        let src = "{{#label hello}} <span class=\"caption\">Listing {{#ref hello}}:\nA program</span>\n    indented";
        let mut b = book(vec![chapter("C", Some(4), src)]);
        process_book(&mut b).unwrap();
        assert_eq!(
            contents(&b),
            ["<span class=\"caption\">Listing 4-1:\nA program</span>\n    indented\n"]
        );
    }

    #[test]
    fn sub_chapters_share_their_parent_numbering() {
        let mut parent = chapter("Parent", Some(3), "{{#label p}}");
        parent.sub_items.push(BookItem::Chapter(chapter(
            "Child",
            Some(3),
            "{{#label c}}\n{{#ref c}}",
        )));
        let mut b = book(vec![parent]);
        process_book(&mut b).unwrap();
        assert_eq!(contents(&b), ["", "3-2\n"]);
    }

    #[test]
    fn strips_tag_markers_including_hidden_ones() {
        let src = "```cairo\n// TAG: does_not_run\n\nfn a() {}\n```\n```cairo\n# // TAG: tests_fail\n# \nfn b() {}\n```\n// TAG: prose";
        let mut b = book(vec![chapter("C", Some(1), src)]);
        process_book(&mut b).unwrap();
        assert_eq!(
            contents(&b),
            ["```cairo\nfn a() {}\n```\n```cairo\nfn b() {}\n```\n// TAG: prose\n"]
        );
    }

    #[test]
    fn unresolved_references_fail_the_build() {
        let mut b = book(vec![chapter(
            "C",
            Some(1),
            "{{#ref nope}} {{#chap nowhere}}",
        )]);
        let err = process_book(&mut b).unwrap_err().to_string();
        assert!(err.contains("unknown listing label 'nope'"), "{err}");
        assert!(err.contains("unknown chapter 'nowhere'"), "{err}");
    }

    #[test]
    fn duplicate_labels_fail_the_build() {
        let mut b = book(vec![chapter("C", Some(1), "{{#label a}}\n{{#label a}}")]);
        assert!(process_book(&mut b).is_err());
    }
}
