use std::collections::HashMap;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CodeBlock {
    pub language: String,
    pub code: String,
    /// Frame index where this block first appeared.
    pub first_frame: usize,
    /// How many frames showed the same block.
    pub occurrences: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MergedCode {
    pub blocks: Vec<CodeBlock>,
    pub markdown: String,
    pub notes: Vec<String>,
}

/// Merge per-frame LLM responses into one ordered, de-duplicated result.
///
/// Code blocks are keyed on their normalized text, so the same editor content
/// appearing across many frames is only emitted once.
pub fn merge(samples: &[(usize, String)]) -> MergedCode {
    let mut blocks: Vec<CodeBlock> = Vec::new();
    let mut block_index: HashMap<String, usize> = HashMap::new();
    let mut notes: Vec<String> = Vec::new();
    let mut note_index: HashMap<String, usize> = HashMap::new();

    for (frame, response) in samples {
        let parsed = parse_response(response);

        for (language, code) in parsed.blocks {
            let key = normalize(&code);
            if let Some(&existing) = block_index.get(&key) {
                let block = &mut blocks[existing];
                block.occurrences += 1;
                // Prefer the most complete transcription of the same block.
                if code.len() > block.code.len() {
                    block.code = code;
                }
            } else {
                block_index.insert(key, blocks.len());
                blocks.push(CodeBlock {
                    language,
                    code,
                    first_frame: *frame,
                    occurrences: 1,
                });
            }
        }

        for note in parsed.notes {
            let key = note.to_lowercase();
            if note_index.contains_key(&key) {
                continue;
            }
            note_index.insert(key, notes.len());
            notes.push(note);
        }
    }

    let markdown = blocks
        .iter()
        .map(|block| format!("```{}\n{}\n```", block.language, block.code))
        .collect::<Vec<_>>()
        .join("\n\n");

    MergedCode {
        blocks,
        markdown,
        notes,
    }
}

struct Parsed {
    blocks: Vec<(String, String)>,
    notes: Vec<String>,
}

fn parse_response(text: &str) -> Parsed {
    let mut blocks = Vec::new();
    let mut notes = Vec::new();
    let mut language: Option<String> = None;
    let mut buffer: Vec<&str> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if let Some(lang) = language.take() {
                let code = buffer.join("\n").trim().to_string();
                if !code.is_empty() {
                    blocks.push((normalize_language(&lang), code));
                }
                buffer.clear();
            } else {
                language = Some(rest.trim().to_string());
            }
            continue;
        }

        if language.is_some() {
            buffer.push(line);
        } else {
            let note = line.trim();
            if note.len() >= 4 {
                notes.push(note.to_string());
            }
        }
    }

    // Tolerate a response that forgets to close its final fence.
    if let Some(lang) = language {
        let code = buffer.join("\n").trim().to_string();
        if !code.is_empty() {
            blocks.push((normalize_language(&lang), code));
        }
    }

    Parsed { blocks, notes }
}

fn normalize_language(raw: &str) -> String {
    let language = raw
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim()
        .to_ascii_lowercase();
    // Some models emit attributes like `ts title="App.tsx"`.
    let language = language.split_whitespace().next().unwrap_or_default();
    if language.is_empty() {
        "text".to_string()
    } else {
        language.to_string()
    }
}

fn normalize(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_merges_duplicate_blocks() {
        let samples = vec![
            (
                0,
                "The editor shows a React component.\n```tsx\nexport function App() {\n  return <h1>Hi</h1>;\n}\n```".to_string(),
            ),
            (
                3,
                "Still the same component.\n```tsx\nexport function App() {\n  return <h1>Hi</h1>;\n}\n```".to_string(),
            ),
            (
                5,
                "Now a new file.\n```ts\nexport const x: number = 1;\n```".to_string(),
            ),
        ];

        let merged = merge(&samples);
        assert_eq!(merged.blocks.len(), 2);
        assert_eq!(merged.blocks[0].occurrences, 2);
        assert_eq!(merged.blocks[0].first_frame, 0);
        assert_eq!(merged.blocks[1].first_frame, 5);
        assert!(merged.markdown.contains("```tsx"));
        assert!(merged.markdown.contains("export const x"));
        assert_eq!(merged.notes.len(), 3);
    }

    #[test]
    fn handles_unclosed_fence_and_missing_language() {
        let merged = merge(&[(
            1,
            "Example:\n```\nprint('hi')\n".to_string(),
        )]);
        assert_eq!(merged.blocks.len(), 1);
        assert_eq!(merged.blocks[0].language, "text");
        assert_eq!(merged.blocks[0].code, "print('hi')");
    }

    #[test]
    fn whitespace_variants_of_the_same_block_merge() {
        let samples = vec![
            (0, "```js\nconst a = 1;\n```".to_string()),
            (1, "```js\nconst  a  =  1;\n```".to_string()),
        ];
        let merged = merge(&samples);
        assert_eq!(merged.blocks.len(), 1);
        assert_eq!(merged.blocks[0].occurrences, 2);
        assert_eq!(merged.blocks[0].first_frame, 0);
        assert!(merged.blocks[0].code.contains("const"));
    }
}
