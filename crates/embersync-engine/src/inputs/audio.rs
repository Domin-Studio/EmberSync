//! System audio via WASAPI loopback (what you hear), event-driven, shared mode.
//! No microphone access; nothing is recorded or stored — samples are reduced to 16 band levels.

use super::AudioData;
use super::fft::{FFT_SIZE, SpectrumAnalyzer};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

pub fn run(shared: Arc<Mutex<AudioData>>, stop: Arc<AtomicBool>) -> Result<(), String> {
    unsafe { capture(shared, stop) }.map_err(|e| e.to_string())
}

unsafe fn capture(shared: Arc<Mutex<AudioData>>, stop: Arc<AtomicBool>) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let fmt_ptr = client.GetMixFormat()?;
        let fmt = *fmt_ptr;
        let channels = fmt.nChannels.max(1) as usize;
        let bits = fmt.wBitsPerSample;
        let rate = fmt.nSamplesPerSec;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            200_000, // 20 ms buffer
            0,
            fmt_ptr,
            None,
        )?;
        CoTaskMemFree(Some(fmt_ptr as _));
        let event = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(event)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;

        let mut analyzer = SpectrumAnalyzer::new(rate);
        let mut ring: Vec<f32> = Vec::with_capacity(FFT_SIZE * 2);
        while !stop.load(Ordering::Relaxed) {
            // Loopback only signals while something is playing; time out to decay to silence.
            if WaitForSingleObject(event, 100) != WAIT_OBJECT_0 {
                let mut s = shared.lock().unwrap();
                s.level *= 0.7;
                s.bands.iter_mut().for_each(|b| *b *= 0.7);
                continue;
            }
            loop {
                let packet = capture.GetNextPacketSize()?;
                if packet == 0 {
                    break;
                }
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                for f in 0..frames as usize {
                    let mut acc = 0f32;
                    if !silent {
                        for c in 0..channels {
                            let i = f * channels + c;
                            acc += match bits {
                                32 => *(data as *const f32).add(i),
                                16 => *(data as *const i16).add(i) as f32 / 32768.0,
                                _ => 0.0,
                            };
                        }
                    }
                    ring.push(acc / channels as f32);
                }
                capture.ReleaseBuffer(frames)?;
                while ring.len() >= FFT_SIZE {
                    let (level, bands) = analyzer.analyze(&ring[..FFT_SIZE]);
                    ring.drain(..FFT_SIZE);
                    let mut s = shared.lock().unwrap();
                    s.level = level;
                    s.bands = bands;
                }
            }
        }
        let _ = client.Stop();
        let _ = CloseHandle(event);
        CoUninitialize();
    }
    Ok(())
}
