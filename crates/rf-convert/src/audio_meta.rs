//! Fast audio metadata reader for DirectLook using `lofty` (already bundled with `rf-convert`).
//! Reads container properties (duration, bitrate, sample rate, channels) and basic tags
//! (title, artist, album, year) without decoding audio samples.

use std::path::Path;
use std::time::Duration;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioMeta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub duration: Option<Duration>,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
}

impl AudioMeta {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.duration.is_none()
            && self.bitrate_kbps.is_none()
            && self.sample_rate_hz.is_none()
    }
}

pub fn is_audio_meta_ext(path: &Path) -> bool {
    const EXTS: &[&str] = &["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "aiff", "aif", "wma"];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn read_audio_meta(path: &Path) -> Option<AudioMeta> {
    if !is_audio_meta_ext(path) {
        return None;
    }
    let tagged = lofty::read_from_path(path).ok()?;
    let props = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let non_empty = |opt: Option<std::borrow::Cow<'_, str>>| {
        opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    };
    let meta = AudioMeta {
        title: tag.and_then(|t| non_empty(t.title())),
        artist: tag.and_then(|t| non_empty(t.artist())),
        album: tag.and_then(|t| non_empty(t.album())),
        year: tag.and_then(|t| t.date()).map(|d| u32::from(d.year)),
        duration: Some(props.duration()).filter(|d| !d.is_zero()),
        bitrate_kbps: props.audio_bitrate().or_else(|| props.overall_bitrate()),
        sample_rate_hz: props.sample_rate(),
        channels: props.channels(),
    };
    (!meta.is_empty()).then_some(meta)
}
