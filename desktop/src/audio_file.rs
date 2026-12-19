/// Reads any audio file ffmpeg can decode as mono 16 kHz samples.
#[cfg(not(windows))]
pub fn read_samples(path: &std::path::Path) -> std::io::Result<Vec<f32>> {
    let mut ffmpeg = std::process::Command::new("ffmpeg");
    ffmpeg.args(["-v", "error", "-nostdin", "-i"]).arg(path);
    let output = ffmpeg.args(["-f", "f32le", "-ac", "1", "-ar", "16000", "-"]).output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    Ok(output.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

#[cfg(windows)]
pub use media_foundation::read_samples;

#[cfg(windows)]
mod media_foundation {
    use std::path::Path;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{HSTRING, Result};

    /// Reads any audio file Windows can decode as mono 16 kHz samples.
    pub fn read_samples(path: &Path) -> Result<Vec<f32>> {
        const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
        const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
            reader.SetStreamSelection(ALL, false)?;
            reader.SetStreamSelection(AUDIO, true)?;
            let format = MFCreateMediaType()?;
            format.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            format.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            format.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
            format.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, tinyasr::SAMPLE_RATE)?;
            format.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)?;
            format.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            format.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, tinyasr::SAMPLE_RATE * 4)?;
            reader.SetCurrentMediaType(AUDIO, None, &format)?;

            let mut samples = vec![];
            loop {
                let (mut flags, mut sample) = (0, None);
                reader.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if let Some(sample) = sample {
                    let buffer = sample.ConvertToContiguousBuffer()?;
                    let (mut data, mut len) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut data, None, Some(&mut len))?;
                    samples.extend_from_slice(std::slice::from_raw_parts(data as *const f32, len as usize / 4));
                    buffer.Unlock()?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(samples);
                }
            }
        }
    }
}
