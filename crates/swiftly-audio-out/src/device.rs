//! The default output of the system through cpal: WASAPI shared mode on Windows, ALSA on Linux (where
//! the `default` device leads to PipeWire or PulseAudio, which also follow the default device).

use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use swiftly_audio::PcmFormat;

use crate::mix::ChannelOrder;
use crate::render::{Renderer, StreamError};
#[cfg(not(windows))]
use crate::select::Range;
use crate::select::{self, Caps, OutFormat, SampleKind};
use crate::worker::{Backend, OutError};

/// Audio the device holds: enough to survive a busy machine, short enough for a prompt pause.
const DEVICE_BUFFER: Duration = Duration::from_millis(50);

pub struct CpalBackend {
    host: cpal::Host,
    caps: Option<Caps>,
    /// Callback sizes the device takes, if it said so.
    periods: Option<(u32, u32)>,
    surround: bool,
    /// The device refused a buffer of our size: take its own.
    plain_buffer: bool,
}

impl CpalBackend {
    pub fn new(surround: bool) -> Self {
        Self {
            host: cpal::default_host(),
            caps: None,
            periods: None,
            surround,
            plain_buffer: false,
        }
    }

    fn device(&self) -> Result<cpal::Device, OutError> {
        self.host.default_output_device().ok_or(OutError::NoDevice)
    }

    /// Windows mixes everything at one rate that only the person can change in the sound settings.
    /// cpal lists every rate as supported because the system would convert; that is no information.
    #[cfg(windows)]
    fn ask(&mut self) -> Result<Caps, OutError> {
        let config = self
            .device()?
            .default_output_config()
            .map_err(|e| out_error(&e))?;
        Ok(Caps {
            ranges: Vec::new(),
            fixed: Some(OutFormat {
                shape: crate::convert::Shape {
                    rate: config.sample_rate(),
                    channels: config.channels(),
                    order: ChannelOrder::Wave,
                },
                // The shared mixer works in 32 bit float whatever the device takes.
                sample: SampleKind::F32,
            }),
            order: ChannelOrder::Wave,
            surround: self.surround,
        })
    }

    #[cfg(not(windows))]
    fn ask(&mut self) -> Result<Caps, OutError> {
        let mut ranges = Vec::new();
        let mut periods: Option<(u32, u32)> = None;
        let configs = self
            .device()?
            .supported_output_configs()
            .map_err(|e| out_error(&e))?;
        for c in configs {
            let sample = match c.sample_format() {
                cpal::SampleFormat::F32 => SampleKind::F32,
                cpal::SampleFormat::I32 => SampleKind::I32,
                cpal::SampleFormat::I24 => SampleKind::I24,
                cpal::SampleFormat::I16 => SampleKind::I16,
                _ => continue,
            };
            // What every stereo format takes.
            if c.channels() == 2
                && let cpal::SupportedBufferSize::Range { min, max } = *c.buffer_size()
            {
                let (lo, hi) = periods.unwrap_or((min, max));
                periods = Some((lo.max(min), hi.min(max)));
            }
            ranges.push(Range {
                channels: c.channels(),
                min_rate: c.min_sample_rate(),
                max_rate: c.max_sample_rate(),
                sample,
            });
        }
        self.periods = periods;
        Ok(Caps {
            ranges,
            fixed: None,
            order: ChannelOrder::Alsa,
            surround: self.surround,
        })
    }

    fn buffer(&self, rate: u32) -> cpal::BufferSize {
        if self.plain_buffer {
            return cpal::BufferSize::Default;
        }
        let frames =
            u32::try_from(u128::from(rate) * DEVICE_BUFFER.as_millis() / 1000).unwrap_or(rate / 20);
        if cfg!(windows) {
            // The whole buffer; the callback comes every device period regardless.
            return cpal::BufferSize::Fixed(frames);
        }
        // One of the two periods cpal uses on ALSA.
        match self.periods {
            Some((min, max)) if min <= max => cpal::BufferSize::Fixed((frames / 2).clamp(min, max)),
            _ => cpal::BufferSize::Default,
        }
    }
}

fn out_error(e: &cpal::Error) -> OutError {
    match e.kind() {
        cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::HostUnavailable => {
            OutError::NoDevice
        }
        _ => OutError::Failed,
    }
}

/// Integer formats end just below full scale; everything past it is held there instead of wrapping.
fn hold(s: f32) -> f32 {
    s.clamp(-1.0, 1.0 - f32::EPSILON / 2.0)
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut renderer: Renderer,
    convert: fn(f32) -> T,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + 'static,
{
    let link = renderer.link();
    device.build_output_stream::<T, _, _>(
        config,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let t = info.timestamp();
            renderer.render(
                out,
                t.playback.saturating_duration_since(t.callback),
                convert,
            );
        },
        // On the device's thread: only note it, the feeder acts.
        move |e: cpal::Error| match e.kind() {
            cpal::ErrorKind::Xrun
            | cpal::ErrorKind::RealtimeDenied
            | cpal::ErrorKind::DeviceChanged => {}
            cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::HostUnavailable => {
                link.report(StreamError::Lost);
            }
            _ => link.report(StreamError::Rebuild),
        },
        // Opening on Windows may wait for the audio service; ALSA would take this as a poll limit.
        cfg!(windows).then_some(Duration::from_secs(3)),
    )
}

impl Backend for CpalBackend {
    type Stream = cpal::Stream;

    fn plan(&mut self, source: PcmFormat) -> Result<OutFormat, OutError> {
        if self.caps.is_none() {
            self.caps = Some(self.ask()?);
        }
        self.caps
            .as_ref()
            .and_then(|caps| select::choose(caps, source))
            .ok_or(OutError::Failed)
    }

    fn open(&mut self, format: OutFormat, renderer: Renderer) -> Result<cpal::Stream, OutError> {
        use cpal::Sample;
        let device = self.device()?;
        let config = cpal::StreamConfig {
            channels: format.shape.channels,
            sample_rate: format.shape.rate,
            buffer_size: self.buffer(format.shape.rate),
        };
        let stream = match format.sample {
            SampleKind::F32 => build::<f32>(&device, config, renderer, |s| s),
            SampleKind::I32 => build::<i32>(&device, config, renderer, |s| hold(s).to_sample()),
            SampleKind::I24 => {
                build::<cpal::I24>(&device, config, renderer, |s| hold(s).to_sample())
            }
            SampleKind::I16 => build::<i16>(&device, config, renderer, |s| hold(s).to_sample()),
        }
        .map_err(|e| {
            if e.kind() == cpal::ErrorKind::UnsupportedConfig {
                self.plain_buffer = true;
            }
            out_error(&e)
        })?;
        stream.play().map_err(|e| out_error(&e))?;
        Ok(stream)
    }

    fn forget(&mut self) {
        self.caps = None;
        self.periods = None;
    }
}

#[cfg(test)]
mod tests {
    use super::hold;

    #[test]
    fn full_scale_fits_every_integer_format() {
        for s in [1.0f32, 1.5, -1.0, -2.0] {
            let h = f64::from(hold(s));
            assert!(h * 8_388_608.0 < 8_388_608.0 && h >= -1.0);
            assert!(h * 2_147_483_648.0 <= 2_147_483_647.0);
        }
        // Every 16 bit value of a file comes back as it was.
        for v in [i16::MIN, -1, 0, 1, 12_345, i16::MAX] {
            let s = f32::from(v) / 32_768.0;
            assert_eq!(hold(s).to_bits(), s.to_bits());
        }
    }
}
