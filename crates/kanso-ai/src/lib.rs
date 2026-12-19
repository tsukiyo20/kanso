//! OpenAI-compatible and Anthropic AI translation and reading-assistant protocol
//! crate for Kanso (`#![forbid(unsafe_code)]`, UI-agnostic).

mod client;
mod config;

pub use client::{
    build_bilingual_text, build_comic_translation_request, build_extract_cast_request,
    build_novel_translation_request, build_recap_request, build_study_request, encode_base64,
    parse_cast_extraction, parse_chat_content, parse_comic_bubbles, parse_models_response,
};
pub use config::{
    AiConfig, AiProviderPreset, ComicBubble, ExtractedCast, ExtractedRelation, GlossaryEntry,
    TranslationDisplayMode, deserialize_comic_bubbles, serialize_comic_bubbles,
};
