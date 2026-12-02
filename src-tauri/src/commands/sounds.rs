use crate::error::CommandError;
use crate::sounds::{self, SoundSource};

/// Spielt einen eingebauten Ton auf dem Standard-Ausgabegerät dieses Rechners (ADR 088); `LocalOnly`.
#[tauri::command]
pub async fn sound_play(source: SoundSource, volume: f32) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || sounds::play(source, volume))
        .await
        .map_err(|error| CommandError::Internal(format!("Ton-Thread: {error}")))?
}
