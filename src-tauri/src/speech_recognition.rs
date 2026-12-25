//! Provider-neutral validation for user-recorded ASR audio.
//! This module deliberately performs no network requests and stores no audio.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::Serialize;

const MAX_AUDIO_BYTES: usize = 1_000_000;
const MIN_DURATION_MS: u32 = 250;
const MAX_DURATION_MS: u32 = 30_000;
const REQUIRED_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpeechAudioInfo {
    pub mime_type: &'static str,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_ms: u32,
    pub audio_bytes: usize,
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

/// Validates a base64-encoded RIFF/WAVE PCM16 mono 16 kHz clip.
pub fn validate_base64_wav(encoded: &str) -> Result<SpeechAudioInfo, String> {
    if encoded.is_empty() || encoded.len() > ((MAX_AUDIO_BYTES + 2) / 3) * 4 {
        return Err("语音数据为空或超过 1 MB 限制。".into());
    }
    let bytes = BASE64.decode(encoded)
        .map_err(|_| "语音数据不是有效的 Base64 编码。".to_string())?;
    if bytes.len() < 44 || bytes.len() > MAX_AUDIO_BYTES {
        return Err("WAV 文件长度无效或超过 1 MB 限制。".into());
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("语音文件必须是标准 WAV 格式。".into());
    }

    let declared_riff_size = read_u32(&bytes, 4).ok_or("WAV 文件头不完整。")? as usize;
    if declared_riff_size + 8 > bytes.len() || declared_riff_size + 8 < 44 {
        return Err("WAV 文件长度字段无效。".into());
    }

    let mut offset = 12usize;
    let mut format: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_len = read_u32(&bytes, offset + 4).ok_or("WAV 数据块长度无效。")? as usize;
        let start = offset + 8;
        let end = start.checked_add(chunk_len).ok_or("WAV 数据块长度溢出。")?;
        if end > bytes.len() || end > declared_riff_size + 8 {
            return Err("WAV 数据块超出文件范围。".into());
        }
        if chunk_id == b"fmt " {
            if chunk_len < 16 {
                return Err("WAV 音频格式块不完整。".into());
            }
            format = Some((
                read_u16(&bytes, start).ok_or("WAV 编码字段无效。")?,
                read_u16(&bytes, start + 2).ok_or("WAV 声道字段无效。")?,
                read_u32(&bytes, start + 4).ok_or("WAV 采样率字段无效。")?,
                read_u16(&bytes, start + 14).ok_or("WAV 位深字段无效。")?,
            ));
        } else if chunk_id == b"data" {
            data = Some(&bytes[start..end]);
        }
        offset = end + (chunk_len % 2);
    }

    let (encoding, channels, sample_rate, bits_per_sample) =
        format.ok_or("WAV 文件缺少格式信息。")?;
    let audio = data.ok_or("WAV 文件缺少音频数据。")?;
    if encoding != 1 || channels != 1 || sample_rate != REQUIRED_SAMPLE_RATE || bits_per_sample != 16 {
        return Err("语音格式必须是 16 kHz、单声道、PCM 16-bit WAV。".into());
    }
    if audio.is_empty() || audio.len() % 2 != 0 {
        return Err("WAV 音频数据为空或长度无效。".into());
    }
    let duration_ms = ((audio.len() as u64 * 1000) / (sample_rate as u64 * 2)) as u32;
    if !(MIN_DURATION_MS..=MAX_DURATION_MS).contains(&duration_ms) {
        return Err("语音长度必须在 0.25 到 30 秒之间。".into());
    }

    Ok(SpeechAudioInfo {
        mime_type: "audio/wav",
        sample_rate,
        channels,
        duration_ms,
        audio_bytes: audio.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_wav(duration_ms: u32) -> String {
        let sample_count = (REQUIRED_SAMPLE_RATE * duration_ms / 1000) as usize;
        let data_len = sample_count * 2;
        let mut wav = vec![0u8; 44 + data_len];
        wav[0..4].copy_from_slice(b"RIFF");
        wav[4..8].copy_from_slice(&((36 + data_len) as u32).to_le_bytes());
        wav[8..12].copy_from_slice(b"WAVE");
        wav[12..16].copy_from_slice(b"fmt ");
        wav[16..20].copy_from_slice(&16u32.to_le_bytes());
        wav[20..22].copy_from_slice(&1u16.to_le_bytes());
        wav[22..24].copy_from_slice(&1u16.to_le_bytes());
        wav[24..28].copy_from_slice(&REQUIRED_SAMPLE_RATE.to_le_bytes());
        wav[28..32].copy_from_slice(&(REQUIRED_SAMPLE_RATE * 2).to_le_bytes());
        wav[32..34].copy_from_slice(&2u16.to_le_bytes());
        wav[34..36].copy_from_slice(&16u16.to_le_bytes());
        wav[36..40].copy_from_slice(b"data");
        wav[40..44].copy_from_slice(&(data_len as u32).to_le_bytes());
        BASE64.encode(wav)
    }

    #[test]
    fn accepts_expected_pcm16_wav() {
        let result = validate_base64_wav(&sample_wav(1500)).unwrap();
        assert_eq!(result.sample_rate, 16_000);
        assert_eq!(result.channels, 1);
        assert_eq!(result.duration_ms, 1500);
    }

    #[test]
    fn rejects_audio_longer_than_thirty_seconds() {
        assert!(validate_base64_wav(&sample_wav(30_001)).is_err());
    }

    #[test]
    fn rejects_non_wav_payload() {
        assert!(validate_base64_wav(&BASE64.encode(b"not a wav")).is_err());
    }

    #[test]
    fn rejects_stereo_and_wrong_sample_rate() {
        let mut stereo = BASE64.decode(sample_wav(1000)).unwrap();
        stereo[22..24].copy_from_slice(&2u16.to_le_bytes());
        assert!(validate_base64_wav(&BASE64.encode(stereo)).is_err());

        let mut wrong_rate = BASE64.decode(sample_wav(1000)).unwrap();
        wrong_rate[24..28].copy_from_slice(&44_100u32.to_le_bytes());
        assert!(validate_base64_wav(&BASE64.encode(wrong_rate)).is_err());
    }
}
