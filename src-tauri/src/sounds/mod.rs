//! Tonsignal abspielen (ADR 088, Taiga 367): die eingebetteten WAV-Dateien aus `src-tauri/sounds/` über
//! `cpal` auf dem Standard-Ausgabegerät, dazu die Dateien eines Klangthemas (ADR 089, Taiga 368), dekodiert mit
//! `symphonia`. Die WebView spielt im AppImage nichts (keine GStreamer-Erweiterung im Bündel), darum läuft die
//! Wiedergabe im Kern.
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, SizedSample, Stream, StreamConfig};
use serde::{Deserialize, Serialize};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as DecodeFailure;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use ts_rs::TS;

use crate::error::CommandError;
use crate::settings::model::BuiltinSound;
use crate::skins::kinds::{self, FileFormat, SkinKind};
use crate::skins::validate::is_plain_file_name;

/// So lange läuft der Strom nach dem letzten Abtastwert weiter, damit der Puffer des Geräts ausspielt.
const TAIL: Duration = Duration::from_millis(200);

/// Ein Ton aus einer Datei dauert höchstens so lange; danach schneidet der Kern ab (ADR 089, E8).
const MAX_SECONDS: usize = 5;

/// Höchste Abtastrate einer Datei. Die Rate steht im Dateikopf; ohne Grenze hielte `Rate × MAX_SECONDS` den
/// Speicher bei einer unsinnigen Rate nicht (ADR 089).
const MAX_RATE: u32 = 192_000;

// Woher ein Ton kommt: ein eingebauter oder eine Datei im Ordner eines Klangthemas; scheitert die Datei,
// spielt `fallback`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SoundSource {
    Builtin {
        id: BuiltinSound,
    },
    Pack {
        pack_id: String,
        file: String,
        fallback: BuiltinSound,
    },
}

fn builtin_bytes(id: BuiltinSound) -> &'static [u8] {
    match id {
        BuiltinSound::Bell => include_bytes!("../../sounds/bell.wav"),
        BuiltinSound::Drop => include_bytes!("../../sounds/drop.wav"),
        BuiltinSound::Knock => include_bytes!("../../sounds/knock.wav"),
        BuiltinSound::Chirp => include_bytes!("../../sounds/chirp.wav"),
        BuiltinSound::Gong => include_bytes!("../../sounds/gong.wav"),
    }
}

/// Die eingebetteten Bytes der Quelle; bei einer Datei die ihres Rückfalls.
fn embedded(source: SoundSource) -> &'static [u8] {
    match source {
        SoundSource::Builtin { id } => builtin_bytes(id),
        SoundSource::Pack { fallback, .. } => builtin_bytes(fallback),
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

/// Liest höchstens `max` Bytes; ein Byte mehr genügt, um abzulehnen.
fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes: Vec<u8> = Vec::new();
    File::open(path)
        .and_then(|file: File| file.take(max + 1).read_to_end(&mut bytes))
        .map_err(|_| "die Datei fehlt oder ist nicht lesbar".to_owned())?;
    if bytes.len() as u64 > max {
        return Err(format!("sie ist größer als {} MiB", max / (1024 * 1024)));
    }
    Ok(bytes)
}

/// Dekodiert WAV, OGG oder MP3 zu Mono (die Kanäle gemittelt), höchstens `MAX_SECONDS` lang. Der Fehler ist
/// der Grund ohne Satzzeichen am Ende.
fn decode_file(bytes: Vec<u8>, format: FileFormat) -> Result<(Vec<f32>, u32), String> {
    let unreadable = || {
        format!(
            "sie lässt sich nicht als {} lesen",
            format.ext().to_uppercase()
        )
    };
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(format.ext());
    let mut reader = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| unreadable())?;
    let track = reader
        .default_track(TrackType::Audio)
        .ok_or_else(unreadable)?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(unreadable)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|_| unreadable())?;
    let mut mono: Vec<f32> = Vec::new();
    let mut rate: u32 = 0;
    let mut interleaved: Vec<f32> = Vec::new();
    // Ende des Stroms oder ein Fehler, der nicht weiterkommt: was bis hier klingt, zählt.
    while let Ok(Some(packet)) = reader.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // Ein beschädigtes Paket klingt als Lücke, nicht als Abbruch.
            Err(DecodeFailure::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let channels = decoded.spec().channels().count().max(1);
        if rate == 0 {
            rate = decoded.spec().rate();
            if rate > MAX_RATE {
                return Err(format!(
                    "ihre Abtastrate ist höher als {} kHz",
                    MAX_RATE / 1000
                ));
            }
        }
        interleaved.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut interleaved);
        mono.extend(
            interleaved
                .chunks_exact(channels)
                .map(|frame: &[f32]| frame.iter().sum::<f32>() / channels as f32),
        );
        if mono.len() >= rate as usize * MAX_SECONDS {
            break;
        }
    }
    if rate == 0 || mono.is_empty() {
        return Err("sie enthält keinen Ton".to_owned());
    }
    mono.truncate(rate as usize * MAX_SECONDS);
    Ok((mono, rate))
}

/// Liest und dekodiert `<skins_root>/<pack_id>/<file>`. Nur einfache Namen, höchstens die Größe einer Datei
/// der Art Klangthema, ein Format aus `formats(Sound)` nach dem Dateikopf.
fn decode_pack_file(
    skins_root: &Path,
    pack_id: &str,
    file: &str,
) -> Result<(Vec<f32>, u32), String> {
    if !is_plain_file_name(pack_id) || !is_plain_file_name(file) {
        return Err("der Name ist kein einfacher Dateiname".to_owned());
    }
    let max = kinds::spec(SkinKind::Sound).max_file_bytes;
    let bytes = read_capped(&skins_root.join(pack_id).join(file), max)?;
    let format = FileFormat::sniff(&bytes)
        .filter(|format: &FileFormat| kinds::formats(SkinKind::Sound).contains(format))
        .ok_or_else(|| "sie ist weder WAV noch OGG noch MP3".to_owned())?;
    decode_file(bytes, format)
}

/// Die Abtastwerte (mono), ihre Rate und, wenn eine Datei nicht spielt, der Satz dazu; dann sind es die des
/// Rückfalls. Braucht kein Gerät.
fn samples(
    source: &SoundSource,
    skins_root: &Path,
) -> Result<(Vec<f32>, u32, Option<String>), CommandError> {
    let (decoded, note) = match source {
        SoundSource::Builtin { .. } => (None, None),
        SoundSource::Pack { pack_id, file, .. } => {
            match decode_pack_file(skins_root, pack_id, file) {
                Ok(decoded) => (Some(decoded), None),
                Err(reason) => (
                    None,
                    Some(format!(
                        "Die Datei „{file}“ spielt nicht: {reason}. Es klingt der Standardton."
                    )),
                ),
            }
        }
    };
    let (mono, rate) = match decoded {
        Some(decoded) => decoded,
        None => decode(embedded(source.clone()))?,
    };
    Ok((mono, rate, note))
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

/// Spielt den Ton und kehrt zurück, sobald der Strom läuft (nicht erst nach dem Ton); liefert den Satz, wenn die
/// Datei eines Klangthemas nicht spielte und der Rückfall klang. `volume` wird auf 0 bis 1
/// geklemmt, NaN gilt als 0. Blockiert, bis das Gerät offen ist; der Befehl `commands::sounds::sound_play` ruft es
/// darum aus einem Blockier-Thread. Mehrere Aufrufe dürfen sich überlappen.
pub fn play(
    source: SoundSource,
    volume: f32,
    skins_root: &Path,
) -> Result<Option<String>, CommandError> {
    let (mono, rate, note) = samples(&source, skins_root)?;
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
        .map_err(|_| CommandError::Internal("Ton-Thread beendet".to_owned()))??;
    Ok(note)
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
    fn a_pack_source_has_the_json_shape_of_the_contract() {
        let json = serde_json::to_string(&SoundSource::Pack {
            pack_id: "abc".to_owned(),
            file: "question.ogg".to_owned(),
            fallback: BuiltinSound::Bell,
        })
        .expect("serialisieren");
        assert_eq!(
            json,
            r#"{"kind":"pack","packId":"abc","file":"question.ogg","fallback":"bell"}"#
        );
    }

    #[test]
    fn a_pack_source_embeds_the_bytes_of_its_fallback() {
        let source = SoundSource::Pack {
            pack_id: "abc".to_owned(),
            file: "x.wav".to_owned(),
            fallback: BuiltinSound::Gong,
        };
        let gong = embedded(SoundSource::Builtin {
            id: BuiltinSound::Gong,
        });
        assert_eq!(embedded(source), gong);
    }

    const OGG: &[u8] = include_bytes!("../../sounds/testdata/tone.ogg");
    const MP3: &[u8] = include_bytes!("../../sounds/testdata/tone.mp3");
    const STEREO_WAV: &[u8] = include_bytes!("../../sounds/testdata/tone-stereo.wav");

    /// Ein Ordner `skins/<pack>/` unter dem Temp-Ordner, am Ende des Tests weg.
    struct Root(std::path::PathBuf);

    impl Root {
        fn new(name: &str) -> Root {
            let root = std::env::temp_dir()
                .join(format!("verwalter-sounds-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("pack")).expect("Ordner");
            Root(root)
        }

        fn put(&self, file: &str, bytes: &[u8]) {
            std::fs::write(self.0.join("pack").join(file), bytes).expect("Datei");
        }

        fn play(&self, pack_id: &str, file: &str) -> (Vec<f32>, u32, Option<String>) {
            let source = SoundSource::Pack {
                pack_id: pack_id.to_owned(),
                file: file.to_owned(),
                fallback: BuiltinSound::Bell,
            };
            samples(&source, &self.0).expect("Abtastwerte")
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn bell() -> (Vec<f32>, u32) {
        decode(embedded(SoundSource::Builtin {
            id: BuiltinSound::Bell,
        }))
        .expect("Glocke")
    }

    /// Eine Mono-WAV mit 16 Bit und einem Ton von `seconds` Sekunden.
    fn wav_of(seconds: u32, rate: u32) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut buffer = Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(&mut buffer, spec).expect("Schreiber");
        for index in 0..seconds * rate {
            writer
                .write_sample(8_000_i16 + (index % 50) as i16)
                .expect("Wert");
        }
        writer.finalize().expect("fertig");
        buffer.into_inner()
    }

    #[test]
    fn an_ogg_file_is_decoded_to_mono_samples_without_a_note() {
        let root = Root::new("ogg");
        root.put("question.ogg", OGG);
        let (mono, rate, note) = root.play("pack", "question.ogg");
        assert_eq!(note, None);
        assert_eq!(rate, 22_050);
        assert!(mono.len() > 5_000 && mono.len() < 8_000, "{}", mono.len());
        let peak = mono
            .iter()
            .fold(0.0_f32, |top, sample| top.max(sample.abs()));
        assert!(peak > 0.1 && peak <= 1.0, "Spitze {peak}");
    }

    #[test]
    fn an_mp3_file_with_an_id3v2_head_is_decoded_to_mono_samples_without_a_note() {
        let root = Root::new("mp3");
        root.put("blocked.mp3", MP3);
        let (mono, rate, note) = root.play("pack", "blocked.mp3");
        assert_eq!(note, None);
        assert_eq!(rate, 22_050);
        assert!(mono.len() > 5_000, "{}", mono.len());
    }

    #[test]
    fn a_stereo_wav_file_is_averaged_to_mono_of_the_same_length() {
        let root = Root::new("stereo");
        root.put("error.wav", STEREO_WAV);
        let (mono, rate, note) = root.play("pack", "error.wav");
        assert_eq!(note, None);
        assert_eq!(rate, 11_025);
        // So viele Frames wie die Datei, nicht doppelt so viele Abtastwerte.
        let frames = hound::WavReader::new(Cursor::new(STEREO_WAV))
            .expect("WAV")
            .duration() as usize;
        assert_eq!(mono.len(), frames);
    }

    #[test]
    fn a_sound_of_six_seconds_is_cut_to_five() {
        let root = Root::new("six-seconds");
        root.put("done.wav", &wav_of(6, 8_000));
        let (mono, rate, note) = root.play("pack", "done.wav");
        assert_eq!(note, None);
        assert_eq!((mono.len(), rate), (5 * 8_000, 8_000));
    }

    #[test]
    fn a_sound_of_exactly_five_seconds_stays_whole() {
        let root = Root::new("five-seconds");
        root.put("done.wav", &wav_of(5, 8_000));
        assert_eq!(root.play("pack", "done.wav").0.len(), 5 * 8_000);
    }

    #[test]
    fn a_missing_file_plays_the_fallback_with_a_sentence_naming_the_file() {
        let root = Root::new("missing");
        let (mono, rate, note) = root.play("pack", "question.ogg");
        assert_eq!((mono, rate), bell());
        let note = note.expect("Satz");
        assert!(
            note.contains("question.ogg") && note.ends_with('.'),
            "{note}"
        );
    }

    #[test]
    fn a_file_that_is_no_audio_plays_the_fallback_with_a_sentence() {
        let root = Root::new("no-audio");
        root.put(
            "question.wav",
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0],
        );
        let (mono, rate, note) = root.play("pack", "question.wav");
        assert_eq!((mono, rate), bell());
        assert!(note.expect("Satz").contains("weder WAV noch OGG noch MP3"));
    }

    #[test]
    fn a_file_with_an_audio_head_but_a_broken_body_plays_the_fallback() {
        let root = Root::new("broken");
        root.put(
            "question.ogg",
            b"OggS\x00\x02garbage garbage garbage garbage",
        );
        let (mono, rate, note) = root.play("pack", "question.ogg");
        assert_eq!((mono, rate), bell());
        assert!(note.is_some());
    }

    #[test]
    fn a_file_over_one_mib_plays_the_fallback_even_with_an_audio_head() {
        let root = Root::new("too-big");
        let mut bytes = wav_of(1, 8_000);
        bytes.resize(1024 * 1024 + 1, 0);
        root.put("question.wav", &bytes);
        let (mono, rate, note) = root.play("pack", "question.wav");
        assert_eq!((mono, rate), bell());
        assert!(note.expect("Satz").contains("1 MiB"));
    }

    #[test]
    fn an_mp3_with_a_large_id3_block_is_decoded_up_to_one_mib_and_refused_above() {
        let root = Root::new("big-id3");
        // Den ID3-Kopf der Datei ablösen (Größe als vier Bytes zu je 7 Bit) und einen großen davorsetzen.
        let own_tag = 10
            + MP3[6..10]
                .iter()
                .fold(0_usize, |sum, byte| sum << 7 | usize::from(*byte));
        let frames = &MP3[own_tag..];
        let with_tag = |tag_bytes: usize| {
            let mut bytes = b"ID3\x04\x00\x00".to_vec();
            bytes.extend(
                (0..4)
                    .rev()
                    .map(|shift| ((tag_bytes >> (7 * shift)) & 0x7F) as u8),
            );
            bytes.resize(10 + tag_bytes, 0);
            bytes.extend_from_slice(frames);
            bytes
        };
        root.put("blocked.mp3", &with_tag(900 * 1024));
        let (mono, _, note) = root.play("pack", "blocked.mp3");
        assert_eq!(note, None);
        assert!(mono.len() > 5_000);
        root.put("blocked.mp3", &with_tag(1024 * 1024));
        let (mono, rate, note) = root.play("pack", "blocked.mp3");
        assert_eq!((mono, rate), bell());
        assert!(note.is_some());
    }

    #[test]
    fn names_that_are_no_plain_file_names_play_the_fallback_and_read_nothing_outside() {
        let root = Root::new("traversal");
        root.put("question.ogg", OGG);
        // Eine gültige Datei neben dem Wurzelordner: über `..` erreichbar, wenn der Name nicht geprüft würde.
        std::fs::write(root.0.join("outside.ogg"), OGG).expect("Datei");
        for (pack_id, file) in [
            ("pack", "../outside.ogg"),
            ("pack", "..\\outside.ogg"),
            ("pack", "sub/question.ogg"),
            ("..", "outside.ogg"),
            ("pack/..", "outside.ogg"),
            ("pack", ".."),
            ("pack", ""),
            ("", "question.ogg"),
            ("C:", "question.ogg"),
            ("pack", "C:question.ogg"),
        ] {
            let (mono, rate, note) = root.play(pack_id, file);
            assert_eq!((mono, rate), bell(), "{pack_id:?} / {file:?}");
            assert!(note.is_some(), "{pack_id:?} / {file:?}");
        }
    }

    /// `tone.ogg` mit anderer Rate im Vorbis-Kopf (erste Seite, Paket ab Byte 28; Rate ab Paket-Byte 12) und neu
    /// berechneter Prüfsumme der Seite (CRC-32 nach Ogg: Polynom 0x04C11DB7, ohne Spiegelung, Prüfsummenfeld null).
    fn ogg_with_rate(rate: u32) -> Vec<u8> {
        let mut bytes = OGG.to_vec();
        let page_len = 27
            + usize::from(bytes[26])
            + bytes[27..27 + usize::from(bytes[26])]
                .iter()
                .map(|segment| usize::from(*segment))
                .sum::<usize>();
        let head = 27 + usize::from(bytes[26]);
        bytes[head + 12..head + 16].copy_from_slice(&rate.to_le_bytes());
        bytes[22..26].fill(0);
        let crc = bytes[..page_len].iter().fold(0_u32, |crc, byte| {
            (0..8).fold(crc ^ (u32::from(*byte) << 24), |crc, _| {
                if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04C1_1DB7
                } else {
                    crc << 1
                }
            })
        });
        bytes[22..26].copy_from_slice(&crc.to_le_bytes());
        bytes
    }

    #[test]
    fn an_ogg_with_the_rate_192000_plays_the_file() {
        let root = Root::new("rate-192000");
        root.put("question.ogg", &ogg_with_rate(192_000));
        let (mono, rate, note) = root.play("pack", "question.ogg");
        assert_eq!((rate, note), (192_000, None));
        assert!(mono.len() > 5_000);
    }

    #[test]
    fn an_ogg_with_a_rate_above_192_khz_plays_the_fallback_with_a_sentence() {
        let root = Root::new("rate-4-ghz");
        root.put("question.ogg", &ogg_with_rate(4_000_000_000));
        let (mono, rate, note) = root.play("pack", "question.ogg");
        assert_eq!((mono, rate), bell());
        assert!(note.expect("Satz").contains("192 kHz"));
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
