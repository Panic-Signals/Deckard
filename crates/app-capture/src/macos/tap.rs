//! One process tap, the private aggregate device that reads it, and the IO proc that
//! passes its audio to the `Pump`.

use super::ffi::{self, AudioBuffer, AudioBufferList, AudioObjectId, IoProcId, OsStatus, TapFns};
use super::{PERMISSION_DENIED, failed};
use crate::Format;
use crate::pump::Pump;
use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSClassFromString, NSDictionary, NSNumber, NSString, NSUUID, ns_string};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Which processes a tap hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// A mixdown of these process objects.
    Only(Vec<AudioObjectId>),
    /// Everything but these.
    AllBut(Vec<AudioObjectId>),
}

/// Samples the IO proc may hold back while the timer has the pump (about 0.3 s of stereo).
const STASH_SAMPLES: usize = 1 << 15;
/// Frames interleaved at a time when the tap's buffers come one per channel.
const SCRATCH_FRAMES: usize = 1024;

pub struct Tap {
    fns: TapFns,
    tap: AudioObjectId,
    aggregate: AudioObjectId,
    io: IoProcId,
    ctx: *mut IoCtx,
    /// The tap's UUID, for the aggregate device's tap list.
    uuid: String,
    pub format: Format,
}

// SAFETY: the raw parts are Core Audio object IDs and a context only the IO proc touches
// until `drop` (after the IO proc is stopped) frees it.
unsafe impl Send for Tap {}

impl Tap {
    /// Create the tap and read its format; nothing plays through it until `start`.
    pub fn create(fns: TapFns, selection: &Selection) -> Result<Tap, String> {
        let description = description(selection)?;
        let mut tap = 0;
        // SAFETY: a live CATapDescription and somewhere to put the new tap's ID.
        let status = unsafe { (fns.create)(Retained::as_ptr(&description) as *mut c_void, &mut tap) };
        if status != 0 {
            return Err(if status == ffi::ILLEGAL_OPERATION || status == ffi::PERMISSIONS {
                PERMISSION_DENIED.into()
            } else {
                failed(status)
            });
        }
        let mut made = Tap {
            fns,
            tap,
            aggregate: 0,
            io: ptr::null_mut(),
            ctx: ptr::null_mut(),
            uuid: uuid_of(&description),
            format: Format { rate: 0, channels: 0 },
        };
        let asbd: ffi::StreamDescription = ffi::get(tap, ffi::TAP_FORMAT).map_err(failed)?;
        if asbd.format_id != ffi::FORMAT_LINEAR_PCM || asbd.format_flags & ffi::FORMAT_FLAG_IS_FLOAT == 0 || asbd.bits_per_channel != 32 {
            return Err(format!("App capture got an unexpected audio format ({asbd:?})"));
        }
        made.format = Format { rate: asbd.sample_rate.round() as u32, channels: asbd.channels_per_frame.max(1) as usize };
        Ok(made)
    }

    /// Read the tap through a private aggregate device into `pump`; `heard` is set once
    /// a sample other than zero arrives.
    pub fn start(&mut self, pump: Arc<Mutex<Pump>>, heard: Arc<AtomicBool>) -> Result<(), String> {
        self.attach(pump, heard)?;
        self.run()
    }

    /// Make the aggregate device and its IO proc, not yet running (see `start`).
    pub fn attach(&mut self, pump: Arc<Mutex<Pump>>, heard: Arc<AtomicBool>) -> Result<(), String> {
        let description = aggregate_description(&self.uuid);
        // SAFETY: an NSDictionary is a CFDictionaryRef (toll-free bridged).
        let status = unsafe { ffi::AudioHardwareCreateAggregateDevice(Retained::as_ptr(&description).cast(), &mut self.aggregate) };
        if status != 0 {
            self.aggregate = 0;
            return Err(failed(status));
        }
        let ch = self.format.channels;
        let ctx = Box::new(IoCtx {
            pump,
            heard,
            channels: ch,
            stash: Vec::with_capacity(STASH_SAMPLES),
            scratch: Vec::with_capacity(SCRATCH_FRAMES * ch),
        });
        self.ctx = Box::into_raw(ctx);
        // SAFETY: the context lives until `drop`, which stops and removes the IO proc first.
        let status = unsafe { ffi::AudioDeviceCreateIOProcID(self.aggregate, io_proc, self.ctx.cast(), &mut self.io) };
        if status != 0 {
            return Err(failed(status));
        }
        Ok(())
    }

    /// Start the IO proc made by `attach`.
    pub fn run(&mut self) -> Result<(), String> {
        // SAFETY: a device and IO proc made in `attach`.
        let status = unsafe { ffi::AudioDeviceStart(self.aggregate, self.io) };
        if status != 0 {
            return Err(failed(status));
        }
        Ok(())
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: each object is only torn down if it was made; the IO proc is stopped
        // (AudioDeviceStop waits for a running cycle) before its context is freed.
        unsafe {
            if !self.io.is_null() {
                ffi::AudioDeviceStop(self.aggregate, self.io);
                ffi::AudioDeviceDestroyIOProcID(self.aggregate, self.io);
            }
            if self.aggregate != 0 {
                ffi::AudioHardwareDestroyAggregateDevice(self.aggregate);
            }
            (self.fns.destroy)(self.tap);
            if !self.ctx.is_null() {
                drop(Box::from_raw(self.ctx));
            }
        }
    }
}

/// A `CATapDescription`: a stereo mixdown, unmuted, private to DECKARD.
fn description(selection: &Selection) -> Result<Retained<AnyObject>, String> {
    let class = NSClassFromString(ns_string!("CATapDescription")).ok_or(super::NEEDS_NEWER_MACOS)?;
    let (ids, include) = match selection {
        Selection::Only(ids) => (ids, true),
        Selection::AllBut(ids) => (ids, false),
    };
    let numbers: Vec<Retained<NSNumber>> = ids.iter().map(|&id| NSNumber::new_u32(id)).collect();
    let numbers = NSArray::from_retained_slice(&numbers);
    // SAFETY: CATapDescription's initialisers and setters, with the types its header gives.
    unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class, alloc];
        let made: Option<Retained<AnyObject>> = if include {
            msg_send![alloc, initStereoMixdownOfProcesses: &*numbers]
        } else {
            msg_send![alloc, initStereoGlobalTapButExcludeProcesses: &*numbers]
        };
        let made = made.ok_or_else(|| "Couldn't describe the app capture".to_string())?;
        let _: () = msg_send![&*made, setName: ns_string!("DECKARD App capture")];
        let _: () = msg_send![&*made, setPrivate: true];
        // CATapUnmuted: the app goes on playing as before.
        let _: () = msg_send![&*made, setMuteBehavior: 0isize];
        Ok(made)
    }
}

fn uuid_of(description: &AnyObject) -> String {
    // SAFETY: CATapDescription's `UUID` property is an NSUUID.
    let uuid: Retained<NSUUID> = unsafe { msg_send![description, UUID] };
    uuid.UUIDString().to_string()
}

/// A private aggregate device that has the tap as its only input.
fn aggregate_description(tap_uuid: &str) -> Retained<NSDictionary<NSString, AnyObject>> {
    let sub_tap = NSDictionary::<NSString, AnyObject>::from_slices(
        &[ns_string!("uid"), ns_string!("drift")],
        &[&*NSString::from_str(tap_uuid) as &AnyObject, &*NSNumber::new_bool(true)],
    );
    let taps = NSArray::from_retained_slice(&[sub_tap]);
    let uid = format!("deckard.app-capture.{}", NSUUID::new().UUIDString());
    let yes = NSNumber::new_bool(true);
    let no = NSNumber::new_bool(false);
    NSDictionary::from_slices(
        &[
            ns_string!("name"),
            ns_string!("uid"),
            ns_string!("private"),
            ns_string!("stacked"),
            ns_string!("tapautostart"),
            ns_string!("taps"),
        ],
        &[&*ns_string!("DECKARD App capture") as &AnyObject, &*NSString::from_str(&uid), &*yes, &*no, &*yes, &*taps],
    )
}

/// What the IO proc owns.
struct IoCtx {
    pump: Arc<Mutex<Pump>>,
    /// Set once anything but exact zeros has come (see `Worker::check_signal`).
    heard: Arc<AtomicBool>,
    channels: usize,
    /// Audio that came while the timer held the pump, pushed with the next buffer.
    stash: Vec<f32>,
    /// One-buffer-per-channel audio, interleaved.
    scratch: Vec<f32>,
}

impl IoCtx {
    fn take(&mut self, buffers: &[AudioBuffer], now: Instant) {
        let ch = self.channels;
        match buffers {
            [] => {}
            [one] if one.channels as usize == ch => self.deliver(samples(one), now),
            _ => {
                // One buffer per channel (or some other split): interleave the first `ch`
                // channels, a chunk at a time.
                let frames = buffers.iter().map(|b| samples(b).len() / (b.channels.max(1) as usize)).min().unwrap_or(0);
                let mut scratch = std::mem::take(&mut self.scratch);
                let mut at = 0;
                while at < frames {
                    let n = (frames - at).min(SCRATCH_FRAMES);
                    scratch.clear();
                    for f in at..at + n {
                        for c in 0..ch {
                            scratch.push(channel_sample(buffers, c, f));
                        }
                    }
                    self.deliver(&scratch, now);
                    at += n;
                }
                self.scratch = scratch;
            }
        }
    }

    fn deliver(&mut self, data: &[f32], now: Instant) {
        if !self.heard.load(Ordering::Relaxed) && data.iter().any(|&s| s != 0.0) {
            self.heard.store(true, Ordering::Relaxed);
        }
        match self.pump.try_lock() {
            Ok(mut pump) => {
                if !self.stash.is_empty() {
                    pump.push(&self.stash, now);
                    self.stash.clear();
                }
                pump.push(data, now);
            }
            Err(_) => {
                let room = (self.stash.capacity() - self.stash.len()) / self.channels * self.channels;
                self.stash.extend_from_slice(&data[..data.len().min(room)]);
            }
        }
    }
}

fn samples(buffer: &AudioBuffer) -> &[f32] {
    if buffer.data.is_null() {
        return &[];
    }
    // SAFETY: the HAL's buffer holds `byte_size` bytes of f32 samples for this cycle.
    unsafe { std::slice::from_raw_parts(buffer.data.cast::<f32>(), buffer.byte_size as usize / size_of::<f32>()) }
}

/// Channel `c` of frame `f`, counting channels across the buffers; past them, the last.
fn channel_sample(buffers: &[AudioBuffer], c: usize, f: usize) -> f32 {
    let mut first = 0;
    let mut last = 0.0;
    for b in buffers {
        let n = b.channels.max(1) as usize;
        let s = samples(b);
        if c < first + n {
            return s.get(f * n + c - first).copied().unwrap_or(0.0);
        }
        last = s.get(f * n + n - 1).copied().unwrap_or(0.0);
        first += n;
    }
    last
}

unsafe extern "C" fn io_proc(
    _device: AudioObjectId,
    _now: *const c_void,
    input: *const AudioBufferList,
    _input_time: *const c_void,
    _output: *mut AudioBufferList,
    _output_time: *const c_void,
    client: *mut c_void,
) -> OsStatus {
    // SAFETY: `client` is the Tap's IoCtx, alive while the IO proc is installed and
    // touched by no one else; `input` is this cycle's buffer list.
    unsafe {
        let ctx = &mut *client.cast::<IoCtx>();
        ctx.take(AudioBufferList::buffers(input), Instant::now());
    }
    0
}
