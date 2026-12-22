//! WASAPI loopback capture of the default output device.
//!
//! `cpal` opens WASAPI loopback when an input stream is built on an output
//! device. The stream uses the mix format of the device, so every sample format
//! that Windows can list (8, 16, 24 and 32 bit PCM, 64 bit PCM, f32, f64) is
//! converted to f32. The data callback mixes to mono, resamples to 48 kHz and
//! pushes the samples into a lock-free ring buffer. The reader side pops
//! 512-sample blocks. Nothing in the callback allocates, locks or logs.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, I24, Sample, SampleFormat, SizedSample, StreamConfig};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use super::super::{BLOCK, IDLE_AFTER, Resampler};

/// Ring buffer capacity in mono samples: 64 blocks, about 0.68 s at 48 kHz.
const RING_SAMPLES: usize = BLOCK * 64;
/// Output samples held in the callback before a push. No allocation: 256 floats on the stack.
const FLUSH: usize = 256;
/// How often the capture thread checks for stop and stream errors.
const POLL: Duration = Duration::from_millis(25);
/// Pause before a failed reopen is tried again.
const RETRY_AFTER: Duration = Duration::from_millis(750);

/// Live loopback capture. Dropping it stops the capture thread and closes the stream.
pub struct Capture {
    consumers: Receiver<HeapCons<f32>>,
    consumer: Option<HeapCons<f32>>,
    packets: Arc<AtomicU64>,
    restarts: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Open the default output device as a loopback input and start capturing.
    ///
    /// Returns an error when no output device can be opened, so the caller can
    /// show it. After a later device change or stream error the capture thread
    /// reopens the new default output device by itself.
    ///
    /// `wake` is called once when packets arrive again after [`IDLE_AFTER`]
    /// without packets, so the event loop can leave its block and draw.
    pub fn start(wake: impl Fn() + Send + 'static) -> Result<Self> {
        let (consumer_tx, consumer_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(0);
        let packets = Arc::new(AtomicU64::new(0));
        let restarts = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));

        let thread = {
            let packets = Arc::clone(&packets);
            let restarts = Arc::clone(&restarts);
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("soundwave-capture".into())
                .spawn(move || capture_thread(consumer_tx, packets, restarts, stop, ready_tx, wake))
                .context("failed to start the capture thread")?
        };

        let ready = ready_rx
            .recv()
            .context("the capture thread stopped before it was ready")?;
        match ready {
            Ok(()) => Ok(Self {
                consumer: consumer_rx.try_recv().ok(),
                consumers: consumer_rx,
                packets,
                restarts,
                stop,
                thread: Some(thread),
            }),
            Err(message) => {
                let _ = thread.join();
                bail!("{message}");
            }
        }
    }

    /// Number of audio callbacks received so far. It only grows while packets arrive.
    pub fn packets(&self) -> u64 {
        self.packets.load(Ordering::Relaxed)
    }

    /// How often the stream was reopened (device change or stream error).
    pub fn restarts(&self) -> u64 {
        self.restarts.load(Ordering::Relaxed)
    }

    /// Copy full blocks of 512 mono samples at 48 kHz into `out`.
    ///
    /// Returns how many blocks were copied. It never blocks: an empty ring
    /// means no audio arrived yet.
    pub fn read_blocks(&mut self, out: &mut [[f32; BLOCK]]) -> usize {
        for fresh in self.consumers.try_iter() {
            self.consumer = Some(fresh);
        }
        let Some(consumer) = self.consumer.as_mut() else {
            return 0;
        };
        let mut count = 0;
        for slot in out.iter_mut() {
            if consumer.occupied_len() < BLOCK {
                break;
            }
            if consumer.pop_slice(slot) != BLOCK {
                break;
            }
            count += 1;
        }
        count
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Own the stream. Open it, wait for an error or stop, reopen when needed.
fn capture_thread(
    consumers: Sender<HeapCons<f32>>,
    packets: Arc<AtomicU64>,
    restarts: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    ready: SyncSender<Result<(), String>>,
    wake: impl Fn(),
) {
    let mut ready = Some(ready);
    // Used to call `wake` once when audio starts again after silence.
    let mut seen = 0u64;
    let mut last_packet = Instant::now();
    let mut quiet = false;
    while !stop.load(Ordering::Relaxed) {
        match open_stream(&consumers, &packets) {
            Ok((stream, failed)) => {
                if let Some(tx) = ready.take() {
                    let _ = tx.send(Ok(()));
                } else {
                    restarts.fetch_add(1, Ordering::Relaxed);
                }
                while !stop.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed) {
                    thread::sleep(POLL);
                    let count = packets.load(Ordering::Relaxed);
                    let now = Instant::now();
                    if count != seen {
                        seen = count;
                        last_packet = now;
                        if quiet {
                            quiet = false;
                            wake();
                        }
                    } else if !quiet && now.saturating_duration_since(last_packet) >= IDLE_AFTER {
                        quiet = true;
                    }
                }
                drop(stream);
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                log::warn!("loopback stream stopped; reopening the default output device");
            }
            Err(err) => {
                if let Some(tx) = ready.take() {
                    let _ = tx.send(Err(format!("{err:#}")));
                    return;
                }
                log::warn!("could not reopen the loopback stream: {err:#}");
                wait_or_stop(&stop, RETRY_AFTER);
            }
        }
    }
}

/// Open a fresh ring buffer and loopback stream on the current default output device.
fn open_stream(
    consumers: &Sender<HeapCons<f32>>,
    packets: &Arc<AtomicU64>,
) -> Result<(cpal::Stream, Arc<AtomicBool>)> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .context("no default output device")?;
    let supported = device
        .default_output_config()
        .context("no default output format")?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.config();
    log::info!(
        "loopback device: {device} ({} Hz, {} ch, {sample_format:?})",
        config.sample_rate,
        config.channels
    );

    let (producer, consumer) = HeapRb::<f32>::new(RING_SAMPLES).split();
    consumers
        .send(consumer)
        .map_err(|_| anyhow::anyhow!("the capture reader is gone"))?;

    let failed = Arc::new(AtomicBool::new(false));
    let error_flag = Arc::clone(&failed);
    // The error callback only raises a flag; the capture thread logs and reopens.
    // An Xrun is one glitchy buffer and a rerouted stream keeps running, so neither
    // needs a reopen.
    let on_error = move |err: cpal::Error| {
        if !matches!(err.kind(), ErrorKind::Xrun | ErrorKind::DeviceChanged) {
            error_flag.store(true, Ordering::Relaxed);
        }
    };

    // The mix format of a Windows output device is one of these formats.
    let stream = match sample_format {
        SampleFormat::U8 => {
            spawn_stream::<u8>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        SampleFormat::I16 => {
            spawn_stream::<i16>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        SampleFormat::I24 => {
            spawn_stream::<I24>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        SampleFormat::I32 => {
            spawn_stream::<i32>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        SampleFormat::I64 => {
            spawn_stream::<i64>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        SampleFormat::F32 => {
            spawn_stream::<f32>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        SampleFormat::F64 => {
            spawn_stream::<f64>(&device, config, producer, Arc::clone(packets), on_error)?
        }
        other => bail!("unsupported loopback sample format: {other:?}"),
    };
    Ok((stream, failed))
}

/// Build and start the loopback input stream with the sample type the device uses.
fn spawn_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut producer: HeapProd<f32>,
    packets: Arc<AtomicU64>,
    on_error: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let gain = 1.0 / channels as f32;
    let mut resampler = Resampler::new(config.sample_rate);
    let mut out = [0.0f32; FLUSH];

    let stream = device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                packets.fetch_add(1, Ordering::Relaxed);
                let mut filled = 0usize;
                for frame in data.chunks_exact(channels) {
                    let mut sum = 0.0f32;
                    for sample in frame {
                        sum += f32::from_sample(*sample);
                    }
                    let mono = sum * gain;
                    resampler.process(mono, |value| {
                        out[filled] = value;
                        filled += 1;
                        if filled == FLUSH {
                            let _ = producer.push_slice(&out);
                            filled = 0;
                        }
                    });
                }
                if filled > 0 {
                    let _ = producer.push_slice(&out[..filled]);
                }
            },
            on_error,
            None,
        )
        .context("failed to open the loopback stream")?;
    stream
        .play()
        .context("failed to start the loopback stream")?;
    Ok(stream)
}

/// Sleep for `duration`, but wake early when stop is set.
fn wait_or_stop(stop: &AtomicBool, duration: Duration) {
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) && start.elapsed() < duration {
        thread::sleep(POLL);
    }
}
