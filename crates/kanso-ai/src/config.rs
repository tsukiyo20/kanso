//! Configuration for local (Ollama, LM Studio, llama.cpp, MLX-LM) and custom
//! OpenAI-compatible and Anthropic Messages endpoints.

use serde::{Deserialize, Serialize};

/// Quick presets for common local inference servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderPreset {
    /// Local Ollama (`http://127.0.0.1:11434/v1`).
    #[default]
    Ollama,
    /// Local LM Studio (`http://127.0.0.1:1234/v1`).
    LmStudio,
    /// Local llama.cpp / MLX-LM server (`http://127.0.0.1:8080/v1`).
    LlamaCpp,
    /// Custom OpenAI-compatible endpoint (local or cloud).
    Custom,
    /// Anthropic Messages or a compatible gateway.
    Anthropic,
}

impl AiProviderPreset {
    /// Presets that speak Chat Completions.
    pub const OPENAI: [Self; 4] = [Self::Ollama, Self::LmStudio, Self::LlamaCpp, Self::Custom];

    /// Default API base URL for this preset.
    pub const fn default_url(self) -> &'static str {
        match self {
            Self::Ollama => "http://127.0.0.1:11434/v1",
            Self::LmStudio => "http://127.0.0.1:1234/v1",
            Self::LlamaCpp => "http://127.0.0.1:8080/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Custom => "https://api.openai.com/v1",
        }
    }

    /// Short display label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
            Self::LlamaCpp => "llama.cpp",
            Self::Custom => "OpenAI",
            Self::Anthropic => "Anthropic",
        }
    }
}

/// How novel translation is rendered inside the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationDisplayMode {
    /// Show original prose only.
    #[default]
    Off,
    /// Interleave original paragraphs with translated paragraphs.
    Bilingual,
    /// Replace prose with translated text for immersive reading.
    Replace,
}

impl TranslationDisplayMode {
    /// All display modes in segmented-control order.
    pub const OPENAI: [Self; 3] = [Self::Off, Self::Bilingual, Self::Replace];
}

/// Persisted AI engine settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiConfig {
    /// Selected server preset.
    #[serde(default)]
    pub preset: AiProviderPreset,
    /// API base URL (e.g. `http://127.0.0.1:11434/v1`).
    pub base_url: String,
    /// Optional API key (not needed for local Ollama / LM Studio).
    #[serde(default)]
    pub api_key: String,
    /// Model name used for novel translation & recaps (e.g. `qwen2.5:7b`).
    pub text_model: String,
    /// Vision-language model name used for comic page OCR + translation (e.g. `qwen2.5vl:7b`).
    pub vision_model: String,
    /// Target translation language name (e.g. `简体中文`, `English`).
    pub target_lang: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            preset: AiProviderPreset::Ollama,
            base_url: AiProviderPreset::Ollama.default_url().to_owned(),
            api_key: String::new(),
            text_model: "qwen2.5:7b".to_owned(),
            vision_model: "qwen2.5vl:7b".to_owned(),
            target_lang: "简体中文".to_owned(),
        }
    }
}

impl AiConfig {
    /// Whether this connection uses Messages instead of Chat Completions.
    pub fn anthropic(&self) -> bool {
        self.preset == AiProviderPreset::Anthropic
    }

    /// Accept a server root, a versioned API base, or a pasted completion URL.
    /// Preserve custom gateway prefixes as supplied.
    pub fn endpoint(&self, models: bool) -> Result<String, String> {
        let raw = self.base_url.trim().trim_end_matches('/');
        let host = raw
            .strip_prefix("https://")
            .or_else(|| raw.strip_prefix("http://"))
            .ok_or("Expected an HTTP or HTTPS API URL")?;
        if host.is_empty()
            || host.starts_with('/')
            || host.contains(['?', '#', '@'])
            || host.contains(char::is_whitespace)
        {
            return Err("Invalid API URL".into());
        }
        let mut path = host.find('/').map_or("", |i| &host[i..]);
        let root = &raw[..raw.len() - path.len()];
        for suffix in ["/chat/completions", "/messages", "/models"] {
            if let Some(prefix) = path.strip_suffix(suffix) {
                path = prefix;
                break;
            }
        }
        let base = if path.is_empty() { "/v1" } else { path };
        let path = if models {
            "models"
        } else if self.anthropic() {
            "messages"
        } else {
            "chat/completions"
        };
        Ok(format!("{root}{base}/{path}"))
    }

    /// Serializes config to JSON for SQLite settings storage.
    pub fn to_json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Deserializes config from JSON, falling back to [`Self::default`].
    pub fn from_json(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or_default()
    }
}

/// One book-scoped glossary entry (`source_term -> target_term`) injected into
/// translation prompts so character names and terms stay consistent across chapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryEntry {
    /// Original term in the book (e.g. `天野遠子`).
    pub source_term: String,
    /// Preferred translation (e.g. `天野远子`).
    pub target_term: String,
}

/// One extracted character relationship (`from -> to: label`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedRelation {
    /// Source character or faction name.
    pub from: String,
    /// Target character or faction name.
    pub to: String,
    /// Brief spoiler-free relationship note.
    #[serde(default)]
    pub label: String,
}

/// Spoiler-free cast, terminology, and character-relationship suggestions
/// extracted strictly from chapters already read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedCast {
    /// Suggested proper nouns / terms for the book's glossary.
    #[serde(default)]
    pub glossary: Vec<GlossaryEntry>,
    /// Suggested character ties for the story memory graph.
    #[serde(default)]
    pub relations: Vec<ExtractedRelation>,
}

/// One translated comic speech bubble positioned in normalized `[0.0, 1.0]`
/// page coordinates so it scales seamlessly across single, spread, strip, and zoom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComicBubble {
    /// Normalized left coordinate (`0.0..=1.0`).
    pub x: f32,
    /// Normalized top coordinate (`0.0..=1.0`).
    pub y: f32,
    /// Normalized width (`0.0..=1.0`).
    pub w: f32,
    /// Normalized height (`0.0..=1.0`).
    pub h: f32,
    /// Original text recognized in the bubble.
    #[serde(default)]
    pub original: String,
    /// Translated text to render inside the overlay bubble.
    pub translated: String,
}

impl ComicBubble {
    /// Nudge the rectangle in normalized page coordinates without clipping.
    pub fn adjust(&mut self, dx: f32, dy: f32, dw: f32, dh: f32) {
        self.w = (self.w + dw).clamp(0.03, 1.);
        self.h = (self.h + dh).clamp(0.03, 1.);
        self.x = (self.x + dx).clamp(0., 1. - self.w);
        self.y = (self.y + dy).clamp(0., 1. - self.h);
    }
}

/// Serializes comic speech bubbles to JSON for SQLite cache storage.
pub fn serialize_comic_bubbles(bubbles: &[ComicBubble]) -> Option<String> {
    serde_json::to_string(bubbles).ok()
}

/// Deserializes cached comic speech bubbles from JSON.
pub fn deserialize_comic_bubbles(raw: &str) -> Option<Vec<ComicBubble>> {
    serde_json::from_str(raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bubble_adjustments_stay_on_page_and_roundtrip() {
        let mut bubble = ComicBubble {
            x: 0.8,
            y: 0.9,
            w: 0.2,
            h: 0.1,
            original: "雪".into(),
            translated: "Snow".into(),
        };
        bubble.adjust(0.5, -2., 0.3, -1.);
        assert_eq!(
            (bubble.x, bubble.y, bubble.w, bubble.h),
            (0.5, 0., 0.5, 0.03)
        );
        let encoded = serialize_comic_bubbles(std::slice::from_ref(&bubble)).unwrap();
        assert_eq!(deserialize_comic_bubbles(&encoded).unwrap(), [bubble]);
    }
}
