//! One process loopback client: the audio of a process tree (or of everything but one),
//! as 48 kHz stereo `f32`, signalling an event when a packet is ready.

use super::sys::{self, Owned};
use super::{FORMAT, failed};
use ::windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use ::windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, PROCESS_LOOPBACK_MODE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use ::windows::Win32::System::Com::BLOB;
use ::windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use ::windows::Win32::System::Threading::{SetEvent, WaitForSingleObject};
use ::windows::Win32::System::Variant::VT_BLOB;
use ::windows::core::{HRESULT, IUnknown, Interface, Ref, implement};

/// WAVE_FORMAT_IEEE_FLOAT (mmreg.h).
const IEEE_FLOAT: u16 = 3;
/// The client's buffer: 100 ms, in 100 ns units (the thread drains it every 10 ms).
const BUFFER: i64 = 1_000_000;
/// How long activation may take before it counts as failed.
const ACTIVATION_WAIT_MS: u32 = 5000;

pub struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

// SAFETY: made on the activator thread and used (and dropped) on the capture thread,
// both in the multithreaded apartment: interface pointers from the MTA may be used by
// any MTA thread without marshalling. Needed to hand the client over the channel.
unsafe impl Send for Loopback {}

impl Loopback {
    /// Activate, set up and start a client for `pid` in `mode`; it sets `event` when a
    /// packet is ready.
    pub fn open(pid: u32, mode: PROCESS_LOOPBACK_MODE, event: HANDLE) -> Result<Loopback, String> {
        let client = activate(pid, mode)?;
        let ch = FORMAT.channels as u16;
        let format = WAVEFORMATEX {
            wFormatTag: IEEE_FLOAT,
            nChannels: ch,
            nSamplesPerSec: FORMAT.rate,
            nAvgBytesPerSec: FORMAT.rate * u32::from(ch) * 4,
            nBlockAlign: ch * 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: COM calls on the client just activated, with a format that outlives them.
        unsafe {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &format, None).map_err(failed)?;
            client.SetEventHandle(event).map_err(failed)?;
            let capture: IAudioCaptureClient = client.GetService().map_err(failed)?;
            client.Start().map_err(failed)?;
            Ok(Loopback { client, capture })
        }
    }

    /// Hand every packet waiting to `each`, in order; a packet marked silent comes as
    /// zeros (from `zeros`, a chunk at a time). Allocates nothing.
    pub fn drain(&self, zeros: &[f32], each: &mut dyn FnMut(&[f32])) -> ::windows::core::Result<()> {
        let ch = FORMAT.channels;
        // SAFETY: GetBuffer's data holds `frames` frames of the format set in `open`, until
        // ReleaseBuffer.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut::<u8>(), 0u32, 0u32);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let samples = frames as usize * ch;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    let mut left = samples;
                    while left > 0 {
                        let n = left.min(zeros.len() / ch * ch);
                        if n == 0 {
                            break;
                        }
                        each(&zeros[..n]);
                        left -= n;
                    }
                } else if samples > 0 {
                    each(std::slice::from_raw_parts(data.cast::<f32>(), samples));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: the client started in `open`.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Signals its event when activation completes. The object owns the event, so a late
/// completion (after `activate` gave up waiting) still finds it open.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done {
    event: Owned,
}

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _operation: Ref<IActivateAudioInterfaceAsyncOperation>) -> ::windows::core::Result<()> {
        // SAFETY: the event this object owns.
        unsafe { SetEvent(self.event.0) }
    }
}

/// Activate an `IAudioClient` on the process loopback device for `pid` in `mode`.
fn activate(pid: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<IAudioClient, String> {
    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: mode },
        },
    };
    let mut variant = PROPVARIANT::default();
    // SAFETY: a VT_BLOB that points at `params`, which outlives the call that reads it
    // (ActivateAudioInterfaceAsync copies the blob before it returns). No PropVariantClear:
    // the blob isn't the variant's to free.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob =
            BLOB { cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&raw const params).cast::<u8>().cast_mut() };
    }
    let event = sys::event().map_err(failed)?;
    let wait_on = event.0;
    let handler: IActivateAudioInterfaceCompletionHandler = Done { event }.into();
    // SAFETY: the device path, interface ID and variant are valid for the call; `handler`
    // (and so `wait_on`) lives until the wait below is over.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&variant), &handler)
            .map_err(failed)?;
        if WaitForSingleObject(wait_on, ACTIVATION_WAIT_MS) != WAIT_OBJECT_0 {
            return Err("App capture failed (Windows didn't start the capture)".into());
        }
        let mut result = HRESULT(0);
        let mut activated: Option<IUnknown> = None;
        operation.GetActivateResult(&mut result, &mut activated).map_err(failed)?;
        result.ok().map_err(failed)?;
        activated.ok_or_else(|| "App capture failed (Windows gave no audio client)".to_string())?.cast().map_err(failed)
    }
}
