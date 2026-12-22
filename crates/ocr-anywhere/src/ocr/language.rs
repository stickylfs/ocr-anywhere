use std::collections::HashMap;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::SoftwareBitmap;
use windows::Media::Ocr::OcrEngine;

use super::engine::{recognize_bitmap, score_recognized_text, RecognizedText};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrError {
    /// No Windows OCR language pack is installed.
    NoLanguages,
    /// The recognizer failed.
    Failed(String),
}

impl std::fmt::Display for OcrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OcrError::NoLanguages => write!(f, "No OCR language engines are installed"),
            OcrError::Failed(e) => write!(f, "OCR recognition failed: {}", e),
        }
    }
}

fn failed(e: windows::core::Error) -> OcrError {
    OcrError::Failed(e.to_string())
}

pub struct OcrManager {
    cached_engines: HashMap<String, OcrEngine>,
    user_profile_engine: Option<OcrEngine>,
}

impl Default for OcrManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OcrManager {
    pub fn new() -> Self {
        Self {
            cached_engines: HashMap::new(),
            user_profile_engine: None,
        }
    }

    /// Lists all installed Windows OCR language tags (e.g. ["en-US", "es-ES"]).
    pub fn get_available_languages() -> Vec<String> {
        let list = || -> windows::core::Result<Vec<String>> {
            let list = OcrEngine::AvailableRecognizerLanguages()?;
            (0..list.Size()?)
                .map(|i| Ok(list.GetAt(i)?.LanguageTag()?.to_string()))
                .collect()
        };
        list().unwrap_or_default()
    }

    /// Gets or creates an OcrEngine for a specific language tag.
    pub fn get_or_create_engine(&mut self, language_tag: &str) -> Option<&OcrEngine> {
        if !self.cached_engines.contains_key(language_tag) {
            let engine = Language::CreateLanguage(&HSTRING::from(language_tag))
                .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang))
                .ok()?;
            self.cached_engines.insert(language_tag.to_string(), engine);
        }
        self.cached_engines.get(language_tag)
    }

    /// Gets or creates the default user profile OCR engine.
    pub fn get_user_profile_engine(&mut self) -> Option<&OcrEngine> {
        if self.user_profile_engine.is_none() {
            self.user_profile_engine = OcrEngine::TryCreateFromUserProfileLanguages().ok();
        }
        self.user_profile_engine.as_ref()
    }

    /// Executes OCR with the requested language setting ("auto" or a language tag).
    /// An unavailable language falls back to automatic selection.
    pub fn recognize(
        &mut self,
        bitmap: &SoftwareBitmap,
        language_mode: &str,
    ) -> Result<RecognizedText, OcrError> {
        if !language_mode.eq_ignore_ascii_case("auto") && !language_mode.is_empty() {
            if let Some(engine) = self.get_or_create_engine(language_mode) {
                return recognize_bitmap(engine, bitmap).map_err(failed);
            }
        }

        let mut available = Self::get_available_languages();
        if available.is_empty() {
            return match self.get_user_profile_engine() {
                Some(engine) => recognize_bitmap(engine, bitmap).map_err(failed),
                None => Err(OcrError::NoLanguages),
            };
        }
        if let [tag] = available.as_slice() {
            if let Some(engine) = self.get_or_create_engine(tag) {
                return recognize_bitmap(engine, bitmap).map_err(failed);
            }
        }

        // Several languages: keep the most plausible result, with a slight
        // preference for the Windows interface language.
        let system_prefix = match ocr_anywhere_common::Language::detect_system_language() {
            ocr_anywhere_common::Language::Es => "es",
            ocr_anywhere_common::Language::En => "en",
        };
        let is_system = |tag: &str| tag.to_lowercase().starts_with(system_prefix);
        available.sort_by_key(|tag| !is_system(tag));

        let mut best_result = None;
        let mut highest_score = -1.0;
        for tag in &available {
            let Some(engine) = self.get_or_create_engine(tag) else {
                continue;
            };
            let Ok(result) = recognize_bitmap(engine, bitmap) else {
                continue;
            };
            let mut score = score_recognized_text(&result);
            if is_system(tag) {
                score *= 1.10;
            }
            if score > highest_score {
                highest_score = score;
                best_result = Some(result);
            }
        }

        best_result.ok_or_else(|| {
            OcrError::Failed("no installed OCR language could process the image".to_string())
        })
    }
}
