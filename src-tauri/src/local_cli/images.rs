//! Pictures of a request for a CLI that takes them (Claude Code): checked before the CLI
//! starts, so a picture it cannot read is a clear error and never a silently empty answer.
//!
//! The pictures travel inside the prompt on stdin. The CLI gets no file, path or tool.

use graphrt_llm::LlmError;

use super::LocalCli;

/// The picture types Claude takes (<https://platform.claude.com/docs/en/build-with-claude/vision>).
const SUPPORTED_MEDIA_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/gif", "image/webp"];

/// Most base64 text of all pictures of one call. Claude Code caps piped stdin at 10 MB
/// (<https://code.claude.com/docs/en/headless>); the rest is room for the prompt text.
pub const MAX_ENCODED_BYTES: usize = 9 * 1024 * 1024;

/// One picture as the prompt carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptImage {
    /// E.g. `image/jpeg`.
    pub media_type: String,
    /// The picture's bytes in base64.
    pub base64_data: String,
}

impl PromptImage {
    /// Reads a `data:<media type>;base64,<data>` address, the form graphrt hands pictures to models in.
    ///
    /// # Errors
    /// `Config` for a web address, an empty picture or a type the CLI does not take.
    pub fn from_data_url(cli: LocalCli, url: &str) -> Result<Self, LlmError> {
        let name = cli.display_name();
        let Some((media_type, base64_data)) =
            url.strip_prefix("data:").and_then(|rest| rest.split_once(',')).and_then(|(header, encoded)| {
                header.strip_suffix(";base64").map(|media_type| (media_type.trim().to_ascii_lowercase(), encoded))
            })
        else {
            return Err(LlmError::Config(format!(
                "{name} can't read this picture: it is a web address, not a file. Download it with an earlier step first"
            )));
        };
        // Some servers still say `image/jpg`.
        let media_type = if media_type == "image/jpg" { "image/jpeg".to_owned() } else { media_type };
        if !SUPPORTED_MEDIA_TYPES.contains(&media_type.as_str()) {
            return Err(LlmError::Config(format!(
                "{name} can't read this picture: its type is `{media_type}`. Use JPEG, PNG, GIF or WebP"
            )));
        }
        if base64_data.trim().is_empty() {
            return Err(LlmError::Config(format!("{name} can't read this picture: the file is empty")));
        }
        Ok(Self { media_type, base64_data: base64_data.trim().to_owned() })
    }
}

/// Refuses pictures that are too large together for one call.
///
/// # Errors
/// `Config` above [`MAX_ENCODED_BYTES`].
pub fn check_total_size(cli: LocalCli, images: &[PromptImage]) -> Result<(), LlmError> {
    let encoded_bytes: usize = images.iter().map(|image| image.base64_data.len()).sum();
    if encoded_bytes <= MAX_ENCODED_BYTES {
        return Ok(());
    }
    // Base64 is 4/3 of the file: say the size of the files, the one people know.
    let megabytes = |encoded: usize| encoded as f64 * 0.75 / (1024.0 * 1024.0);
    Err(LlmError::Config(format!(
        "{} can't read this picture: {:.1} MB in one call is too large, the most is {:.1} MB. \
         Use a smaller picture or fewer at a time",
        cli.display_name(),
        megabytes(encoded_bytes),
        megabytes(MAX_ENCODED_BYTES)
    )))
}
