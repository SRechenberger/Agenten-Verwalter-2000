//! Tonsignal abspielen (ADR 088, Taiga 367): die eingebetteten WAV-Dateien aus `src-tauri/sounds/` über
//! `cpal` auf dem Standard-Ausgabegerät. Die WebView spielt im AppImage nichts (keine GStreamer-Erweiterung
//! im Bündel), darum läuft die Wiedergabe im Kern.
use std::io::Cursor;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, SizedSample, Stream, StreamConfig};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::CommandError;
use crate::settings::model::BuiltinSound;

/// So lange läuft der Strom nach dem letzten Abtastwert weiter, damit der Puffer des Geräts ausspielt.
const TAIL: Duration = Duration::from_millis(200);

// Woher ein Ton kommt; Taiga 368 ergänzt eine Variante für Dateien.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SoundSource {
    Builtin { id: BuiltinSound },
}

fn embedded(source: SoundSource) -> &'static [u8] {
    match source {
        SoundSource::Builtin { id } => match id {
            BuiltinSound::Bell => include_bytes!("../../sounds/bell.wav"),
            BuiltinSound::Drop => include_bytes!("../../sounds/drop.wav"),
            BuiltinSound::Knock => include_bytes!("../../sounds/knock.wav"),
            BuiltinSound::Chirp => include_bytes!("../../sounds/chirp.wav"),
            BuiltinSound::Gong => include_bytes!("../../sounds/gong.wav"),
        },
    }
}

/// Mono-WAV mit 16 Bit als Abtastwerte −1 bis 1 und ihre Rate.
fn decode(bytes: &[u8]) -> Result<(Vec<f32>, u32), CommandError> {
    let error = |error: hound::Error| CommandError::Internal(format!("Ton lesbar: {error}"));
    let mut reader = hound::WavReader::new(Cursor::new(bytes)).map_err(error)?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(CommandError::Internal(
            "Ton: erwartet mono mit 16 Bit".to_owned(),
        ));
    }
    let samples = reader
        .samples::<i16>()
        .map(|sample| sample.map(|value: i16| f32::from(value) / 32768.0))
        .collect::<Result<Vec<f32>, hound::Error>>()
        .map_err(error)?;
    Ok((samples, spec.sample_rate))
}

fn clamp_volume(volume: f32) -> f32 {
    if volume.is_nan() {
        0.0
    } else {
        volume.clamp(0.0, 1.0)
    }
}

/// Mono auf die Rate des Geräts (linear), jede Probe mal `gain`, dann auf alle `channels` verteilt;
/// Ergebnis ist verschachtelt (Frame für Frame).
fn render(mono: &[f32], from_rate: u32, to_rate: u32, channels: usize, gain: f32) -> Vec<f32> {
    if mono.is_empty() {
        return Vec::new();
    }
    let last = mono.len() - 1;
    let frames = (mono.len() as u64 * u64::from(to_rate) / u64::from(from_rate)) as usize;
    let step = f64::from(from_rate) / f64::from(to_rate);
    let mut out = Vec::with_capacity(frames * channels);
    for index in 0..frames {
        let position = index as f64 * step;
        let floor = (position.floor() as usize).min(last);
        let fraction = (position - floor as f64) as f32;
        let current = mono[floor];
        let next = mono[(floor + 1).min(last)];
        let value = (current + (next - current) * fraction) * gain;
        out.extend(std::iter::repeat_n(value, channels));
    }
    out
}

/// Füllt den Puffer des Geräts aus `data` ab `position`; danach Stille.
fn fill<T: Copy>(out: &mut [T], data: &[f32], position: &mut usize, convert: fn(f32) -> T) {
    for slot in out.iter_mut() {
        *slot = convert(data.get(*position).copied().unwrap_or(0.0));
        *position += 1;
    }
}

/// Spielt den Ton und kehrt zurück, sobald der Strom läuft (nicht erst nach dem Ton). `volume` wird auf 0 bis 1
/// geklemmt, NaN gilt als 0. Blockiert, bis das Gerät offen ist; der Befehl `commands::sounds::sound_play` ruft es
/// darum aus einem Blockier-Thread. Mehrere Aufrufe dürfen sich überlappen.
pub fn play(source: SoundSource, volume: f32) -> Result<(), CommandError> {
    let (mono, rate) = decode(embedded(source))?;
    let gain = clamp_volume(volume);
    let (opened_sender, opened_receiver) = mpsc::sync_channel(1);
    // Der `cpal::Stream` ist nicht `Send`: er entsteht und endet in diesem Thread (wie in
    // `voice::recorder`).
    thread::Builder::new()
        .name("sound-play".to_owned())
        .spawn(move || match open_stream(&mono, rate, gain) {
            Ok((stream, length)) => {
                let _ = opened_sender.send(Ok(()));
                thread::sleep(length + TAIL);
                drop(stream);
            }
            Err(error) => {
                let _ = opened_sender.send(Err(error));
            }
        })
        .map_err(|error: std::io::Error| {
            CommandError::Internal(format!("Ton-Thread startet nicht: {error}"))
        })?;
    opened_receiver
        .recv()
        .map_err(|_| CommandError::Internal("Ton-Thread beendet".to_owned()))?
}

/// Öffnet das Standard-Ausgabegerät und startet den Strom; liefert ihn mit der Länge des Tons.
fn open_stream(mono: &[f32], rate: u32, gain: f32) -> Result<(Stream, Duration), CommandError> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| CommandError::Internal("Ton: kein Ausgabegerät gefunden".to_owned()))?;
    let supported = device.default_output_config().map_err(output_error)?;
    let channels = usize::from(supported.channels());
    let device_rate = supported.sample_rate();
    let config = supported.config();
    let data = render(mono, rate, device_rate, channels, gain);
    let length =
        Duration::from_secs_f64(data.len() as f64 / channels as f64 / f64::from(device_rate));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_stream(&device, config, data, |sample: f32| sample),
        SampleFormat::I16 => build_stream(&device, config, data, |sample: f32| {
            (sample * 32767.0) as i16
        }),
        SampleFormat::U16 => build_stream(&device, config, data, |sample: f32| {
            (sample * 32767.0 + 32768.0) as u16
        }),
        other => {
            return Err(CommandError::Internal(format!(
                "Ton: Format {other} nicht unterstützt"
            )));
        }
    }?;
    stream.play().map_err(output_error)?;
    Ok((stream, length))
}

fn build_stream<T: SizedSample + Send + 'static>(
    device: &Device,
    config: StreamConfig,
    data: Vec<f32>,
    convert: fn(f32) -> T,
) -> Result<Stream, CommandError> {
    let mut position = 0;
    device
        .build_output_stream(
            config,
            move |out: &mut [T], _info: &cpal::OutputCallbackInfo| {
                fill(out, &data, &mut position, convert);
            },
            |error: cpal::Error| eprintln!("Ton-Strom: {error}"),
            None,
        )
        .map_err(output_error)
}

fn output_error(error: cpal::Error) -> CommandError {
    CommandError::Internal(format!("Ton: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [BuiltinSound; 5] = [
        BuiltinSound::Bell,
        BuiltinSound::Drop,
        BuiltinSound::Knock,
        BuiltinSound::Chirp,
        BuiltinSound::Gong,
    ];

    #[test]
    fn mono_is_copied_to_every_channel_of_the_device() {
        let out = render(&[0.5, -0.5], 48_000, 48_000, 3, 1.0);
        assert_eq!(out, vec![0.5, 0.5, 0.5, -0.5, -0.5, -0.5]);
    }

    #[test]
    fn the_same_rate_leaves_the_samples_unchanged() {
        let mono = [0.1, 0.2, -0.3, 0.4];
        assert_eq!(render(&mono, 48_000, 48_000, 1, 1.0), mono.to_vec());
    }

    #[test]
    fn the_rate_48000_to_44100_shortens_the_sound_in_proportion() {
        let mono = vec![0.25; 48_000];
        let out = render(&mono, 48_000, 44_100, 1, 1.0);
        assert_eq!(out.len(), 44_100);
        assert!(out.iter().all(|sample| (sample - 0.25).abs() < 1e-6));
    }

    #[test]
    fn every_sample_is_multiplied_by_the_volume() {
        let out = render(&[1.0, -0.5], 48_000, 48_000, 1, 0.5);
        assert_eq!(out, vec![0.5, -0.25]);
    }

    #[test]
    fn the_volume_is_clamped_to_0_to_1_and_nan_is_silent() {
        assert_eq!(clamp_volume(1.7), 1.0);
        assert_eq!(clamp_volume(-0.3), 0.0);
        assert_eq!(clamp_volume(f32::NAN), 0.0);
        assert_eq!(clamp_volume(0.4), 0.4);
    }

    #[test]
    fn the_buffer_is_filled_from_the_data_and_then_with_silence() {
        let mut position = 0;
        let mut out = [9_i16; 4];
        fill(&mut out, &[0.5, 1.0], &mut position, |s| {
            (s * 32767.0) as i16
        });
        assert_eq!(out, [16383, 32767, 0, 0]);
        assert_eq!(position, 4);
    }

    #[test]
    fn silence_in_an_unsigned_device_is_the_middle_value() {
        let mut position = 0;
        let mut out = [0_u16; 2];
        fill(&mut out, &[], &mut position, |s| {
            (s * 32767.0 + 32768.0) as u16
        });
        assert_eq!(out, [32768, 32768]);
    }

    #[test]
    fn every_embedded_sound_is_mono_48k_not_empty_and_below_0_dbfs() {
        for id in ALL {
            let bytes = embedded(SoundSource::Builtin { id });
            let (samples, rate) = decode(bytes).expect("lesbar");
            assert_eq!(rate, 48_000, "{id:?}");
            assert!(samples.len() > 4_800, "{id:?} ist leer oder zu kurz");
            assert!(samples.len() < 48_000, "{id:?} ist nicht unter 1 s");
            let peak = samples.iter().fold(0.0_f32, |top, s| top.max(s.abs()));
            assert!(peak > 0.1 && peak < 1.0, "{id:?} Spitze {peak}");
        }
    }

    #[test]
    fn a_source_has_the_json_shape_of_the_contract() {
        let json = serde_json::to_string(&SoundSource::Builtin {
            id: BuiltinSound::Bell,
        })
        .expect("serialisieren");
        assert_eq!(json, r#"{"kind":"builtin","id":"bell"}"#);
    }
}
