//! Native transport for OpenAI-compatible and Anthropic services.

use kanso_ai::{
    AiConfig, ComicBubble, ExtractedCast, GlossaryEntry, build_comic_translation_request,
    build_extract_cast_request, build_novel_translation_request, build_recap_request,
    parse_cast_extraction, parse_chat_content, parse_comic_bubbles, parse_models_response,
};
use nsh_core::prelude::*;

fn authenticate(mut req: HttpRequest, config: &AiConfig) -> HttpRequest {
    let key = config.api_key.trim();
    if config.anthropic() {
        req = req.header("anthropic-version", "2023-06-01");
        if !key.is_empty() {
            req = req.header("x-api-key", key.to_owned());
        }
    } else if !key.is_empty() {
        req = req.header("Authorization", format!("Bearer {key}"));
    }
    req.header("Accept", "application/json")
}

/// Lists models at the selected endpoint.
pub async fn probe_models(config: &AiConfig) -> Result<Vec<String>, String> {
    let url = config.endpoint(true)?;
    let req = authenticate(HttpRequest::get(&url), config);
    let resp = fetch(req).await?;
    if !resp.ok() {
        return Err(format!("HTTP {} from {url}", resp.status()));
    }
    let body = String::from_utf8_lossy(&resp.body);
    Ok(parse_models_response(&body))
}

/// Translates a novel chapter or passage using `config.text_model` and the
/// book's mandatory glossary.
pub async fn translate_novel(
    config: &AiConfig,
    source_text: &str,
    glossary: &[GlossaryEntry],
) -> Result<String, String> {
    let payload = build_novel_translation_request(config, source_text, glossary);
    post_chat(config, payload).await
}

/// Sends a comic page image to `config.vision_model` and parses translated
/// speech bubbles in normalized `[0.0, 1.0]` coordinates.
pub async fn translate_comic_page(
    config: &AiConfig,
    image_bytes: &[u8],
    media_type: &str,
    glossary: &[GlossaryEntry],
) -> Result<Vec<ComicBubble>, String> {
    let payload = build_comic_translation_request(config, image_bytes, media_type, glossary);
    let content = post_chat(config, payload).await?;
    parse_comic_bubbles(&content)
}

/// Generates a spoiler-free story recap bounded strictly to `read_so_far`.
pub async fn generate_recap(
    config: &AiConfig,
    book_title: &str,
    read_so_far: &str,
) -> Result<String, String> {
    let payload = build_recap_request(config, book_title, read_so_far);
    post_chat(config, payload).await
}

/// Extracts spoiler-free glossary terms and character relationships bounded
/// strictly to `read_so_far`.
pub async fn extract_cast(
    config: &AiConfig,
    book_title: &str,
    read_so_far: &str,
) -> Result<ExtractedCast, String> {
    let payload = build_extract_cast_request(config, book_title, read_so_far);
    let content = post_chat(config, payload).await?;
    parse_cast_extraction(&content)
}

pub(crate) async fn post_chat(config: &AiConfig, json_body: String) -> Result<String, String> {
    let url = config.endpoint(false)?;
    let req = authenticate(
        HttpRequest::post(&url, json_body.into_bytes()).header("Content-Type", "application/json"),
        config,
    );
    let resp = fetch(req).await?;
    let body = String::from_utf8_lossy(&resp.body);
    if !resp.ok() {
        let detail = parse_chat_content(&body)
            .err()
            .unwrap_or_else(|| body.chars().take(160).collect());
        return Err(format!("HTTP {}: {detail}", resp.status()));
    }
    parse_chat_content(&body)
}
