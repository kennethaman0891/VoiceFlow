//! Deterministic cleanup for a Whisper take.
//!
//! Fillers, spoken punctuation, and the user's phrase list run here.
//! A language model is not involved. The same string is what the sheet shows
//! after commit and what gets pasted.

use serde::{Deserialize, Serialize};

const FILLERS: &[&str] = &[
    "um", "umm", "uh", "uhh", "uhm", "erm", "er", "ah", "ahh", "hmm", "hm", "mm",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

impl Replacement {
    pub fn new(from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
        }
    }
}

pub fn default_replacements() -> Vec<Replacement> {
    vec![Replacement::new("ghost pepper", "Ghost Pepper")]
}

#[derive(Debug, Clone, Copy)]
pub struct PolishOptions<'a> {
    pub remove_fillers: bool,
    pub punctuation: bool,
    pub replacements: &'a [Replacement],
}

/// Historical default: strip fillers, restore light punctuation, apply the
/// built-in phrase list. The settings screen can turn fillers and punctuation off.
pub fn polish_transcript(raw: &str) -> String {
    let replacements = default_replacements();
    polish_with(
        raw,
        PolishOptions {
            remove_fillers: true,
            punctuation: true,
            replacements: &replacements,
        },
    )
}

pub fn polish_with(raw: &str, options: PolishOptions<'_>) -> String {
    let mut tokens = Vec::new();
    for word in raw.split_whitespace() {
        tokens.extend(explode(word));
    }
    if options.remove_fillers {
        tokens = drop_fillers(tokens);
    }
    if options.punctuation {
        tokens = speak_punctuation(tokens);
    }
    apply_replacements(&mut tokens, options.replacements);
    render(&tokens, options.punctuation)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Punct(char),
    /// 1 = new line, 2 = new paragraph.
    Break(u8),
}

fn explode(word: &str) -> Vec<Token> {
    let chars: Vec<char> = word.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut start = 0;
    while start < chars.len() && is_edge_punct(chars[start]) {
        start += 1;
    }
    let mut end = chars.len();
    while end > start && is_edge_punct(chars[end - 1]) {
        end -= 1;
    }
    let mut tokens = Vec::new();
    for ch in &chars[..start] {
        tokens.push(Token::Punct(*ch));
    }
    if start < end {
        tokens.push(Token::Word(chars[start..end].iter().collect()));
    }
    for ch in &chars[end..] {
        tokens.push(Token::Punct(*ch));
    }
    tokens
}

fn is_edge_punct(ch: char) -> bool {
    matches!(ch, '.' | ',' | '!' | '?' | ';' | ':' | '(' | ')' | '"' | '…')
}

fn normalize(word: &str) -> String {
    word.chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '\'')
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn is_filler(token: &Token) -> bool {
    match token {
        Token::Word(word) => FILLERS.contains(&normalize(word).as_str()),
        _ => false,
    }
}

fn drop_fillers(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        if is_filler(&tokens[index]) {
            index += 1;
            if matches!(tokens.get(index), Some(Token::Punct(',' | '.'))) {
                index += 1;
            }
            continue;
        }
        out.push(tokens[index].clone());
        index += 1;
    }
    out
}

fn speak_punctuation(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        let word = match &tokens[index] {
            Token::Word(word) => normalize(word),
            _ => {
                out.push(tokens[index].clone());
                index += 1;
                continue;
            }
        };
        let next = tokens.get(index + 1).and_then(|token| match token {
            Token::Word(word) => Some(normalize(word)),
            _ => None,
        });
        match (word.as_str(), next.as_deref()) {
            ("full", Some("stop")) => {
                out.push(Token::Punct('.'));
                index += 2;
            }
            ("question", Some("mark")) => {
                out.push(Token::Punct('?'));
                index += 2;
            }
            ("exclamation", Some("mark" | "point")) => {
                out.push(Token::Punct('!'));
                index += 2;
            }
            ("new", Some("line")) => {
                out.push(Token::Break(1));
                index += 2;
            }
            ("new", Some("paragraph")) => {
                out.push(Token::Break(2));
                index += 2;
            }
            ("period" | "newline", _) => {
                out.push(if word == "newline" {
                    Token::Break(1)
                } else {
                    Token::Punct('.')
                });
                index += 1;
            }
            ("comma", _) => {
                out.push(Token::Punct(','));
                index += 1;
            }
            _ => {
                out.push(tokens[index].clone());
                index += 1;
            }
        }
    }
    out
}

#[derive(Clone, Copy)]
enum Score {
    None,
    Exact,
    Fuzzy,
}

fn phrase_score(spoken: &[Token], phrase: &[String]) -> Score {
    if spoken.len() != phrase.len() {
        return Score::None;
    }
    let mut fuzzy = 0;
    for (token, wanted) in spoken.iter().zip(phrase.iter()) {
        let Token::Word(word) = token else {
            return Score::None;
        };
        let heard = normalize(word);
        if heard.is_empty() {
            return Score::None;
        }
        if &heard == wanted {
            continue;
        }
        if heard.len() >= 4 && wanted.len() >= 4 && edit_distance(&heard, wanted) == 1 {
            fuzzy += 1;
            if fuzzy > 1 {
                return Score::None;
            }
            continue;
        }
        return Score::None;
    }
    if fuzzy == 0 {
        Score::Exact
    } else {
        Score::Fuzzy
    }
}

fn apply_replacements(tokens: &mut Vec<Token>, replacements: &[Replacement]) {
    let mut phrases: Vec<(Vec<String>, String)> = Vec::new();
    for replacement in replacements {
        let phrase: Vec<String> = replacement
            .from
            .split_whitespace()
            .map(normalize)
            .filter(|word| !word.is_empty())
            .collect();
        let to = replacement.to.trim();
        if phrase.is_empty() || to.is_empty() {
            continue;
        }
        phrases.push((phrase, to.to_string()));
    }
    phrases.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));

    let mut index = 0;
    while index < tokens.len() {
        let mut exact: Option<(usize, String)> = None;
        let mut fuzzy: Option<(usize, String)> = None;
        let mut fuzzy_hits = 0;
        for (phrase, to) in &phrases {
            if index + phrase.len() > tokens.len() {
                continue;
            }
            match phrase_score(&tokens[index..index + phrase.len()], phrase) {
                Score::Exact => {
                    exact = Some((phrase.len(), to.clone()));
                    break;
                }
                Score::Fuzzy => {
                    fuzzy_hits += 1;
                    fuzzy = Some((phrase.len(), to.clone()));
                }
                Score::None => {}
            }
        }
        if let Some((len, to)) = exact {
            splice_phrase(tokens, index, len, to);
            index += 1;
            continue;
        }
        if fuzzy_hits == 1 {
            if let Some((len, to)) = fuzzy {
                splice_phrase(tokens, index, len, to);
                index += 1;
                continue;
            }
        }
        index += 1;
    }
}

fn splice_phrase(tokens: &mut Vec<Token>, index: usize, len: usize, to: String) {
    let tail = tokens.split_off(index + len);
    tokens.truncate(index);
    tokens.push(Token::Word(to));
    tokens.extend(tail);
}

fn edit_distance(left: &str, right: &str) -> usize {
    let a: Vec<char> = left.chars().collect();
    let b: Vec<char> = right.chars().collect();
    if a.len().abs_diff(b.len()) > 1 {
        return 2;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        curr[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

fn render(tokens: &[Token], punctuation: bool) -> String {
    let mut out = String::new();
    let mut capitalize = true;
    for token in tokens {
        match token {
            Token::Word(word) => {
                let mut word = if punctuation { fix_i(word) } else { word.clone() };
                if punctuation && capitalize {
                    word = capitalize_first(&word);
                }
                if punctuation {
                    capitalize = false;
                }
                if needs_space(&out) {
                    out.push(' ');
                }
                out.push_str(&word);
            }
            Token::Punct(ch) => {
                out.push(*ch);
                if punctuation && matches!(ch, '.' | '!' | '?') {
                    capitalize = true;
                }
            }
            Token::Break(kind) => {
                out.push('\n');
                if *kind >= 2 {
                    out.push('\n');
                }
                capitalize = true;
            }
        }
    }
    if punctuation {
        if let Some(last) = out.chars().rev().find(|ch| !ch.is_whitespace()) {
            if last.is_alphanumeric() {
                out.push('.');
            }
        }
    }
    out.trim().to_string()
}

fn needs_space(out: &str) -> bool {
    match out.chars().rev().find(|ch| *ch != ' ') {
        None | Some('\n') => false,
        Some(_) => true,
    }
}

fn fix_i(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if !first.eq_ignore_ascii_case(&'i') {
        return word.to_string();
    }
    match chars.next() {
        None => "I".to_string(),
        Some('\'') => {
            let mut fixed = String::from("I'");
            fixed.extend(chars);
            fixed
        }
        Some(_) => word.to_string(),
    }
}

fn capitalize_first(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if first.is_lowercase() {
        let mut out = first.to_uppercase().collect::<String>();
        out.extend(chars);
        out
    } else {
        word.to_string()
    }
}

/// Where a live preview should split so the decoded tail stays short and the
/// earlier words are kept as a prefix. `prefix_end` is the sample count already
/// folded into `prefix`. Returns `(new_prefix_end, tail_start)`.
pub fn preview_split(total: usize, prefix_end: usize, tail_cap: usize, prefix_step: usize) -> (usize, usize) {
    if tail_cap == 0 || total <= tail_cap {
        return (prefix_end.min(total), 0);
    }
    let want = total - tail_cap;
    if want >= prefix_end.saturating_add(prefix_step) {
        (want, want)
    } else {
        (prefix_end, prefix_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polish(raw: &str) -> String {
        polish_transcript(raw)
    }

    #[test]
    fn polish_removes_fillers_and_fixes_i() {
        assert_eq!(polish("um i think uh she said hi"), "I think she said hi.");
    }

    #[test]
    fn polish_keeps_words_that_only_look_like_fillers() {
        let text = polish("she is here and her book");
        assert!(text.contains("her"));
        assert!(text.starts_with("She"));
        assert!(!text.contains(" um"));
    }

    #[test]
    fn phrase_list_rewrites_ghost_pepper_and_not_pepperoni() {
        assert_eq!(
            polish("i use ghost pepper every day"),
            "I use Ghost Pepper every day."
        );
        assert_eq!(polish("ghost pepperoni"), "Ghost pepperoni.");
    }

    #[test]
    fn spoken_punctuation_and_sentence_capitals() {
        assert_eq!(
            polish("ship this period new line next question mark"),
            "Ship this.\nNext?"
        );
        assert_eq!(polish("hello. are you ready"), "Hello. Are you ready.");
    }

    #[test]
    fn fillers_stay_when_the_setting_is_off() {
        let replacements = default_replacements();
        let text = polish_with(
            "um hi",
            PolishOptions {
                remove_fillers: false,
                punctuation: true,
                replacements: &replacements,
            },
        );
        assert!(text.to_lowercase().contains("um"), "{text}");
    }

    #[test]
    fn one_edit_matches_a_phrase_and_an_unrelated_word_stays() {
        assert_eq!(polish("gost pepper"), "Ghost Pepper.");
        assert_eq!(polish("ship the build"), "Ship the build.");
        // "gpst" is several edits from "ghost", so it must not be rewritten.
        assert!(polish("gpst pepper").to_lowercase().contains("gpst"));
    }

    #[test]
    fn preview_split_keeps_a_prefix_once_the_take_is_long() {
        let cap = 100;
        let step = 20;
        assert_eq!(preview_split(80, 0, cap, step), (0, 0));
        assert_eq!(preview_split(130, 0, cap, step), (30, 30));
        assert_eq!(preview_split(140, 30, cap, step), (30, 30));
        assert_eq!(preview_split(160, 30, cap, step), (60, 60));
    }
}
