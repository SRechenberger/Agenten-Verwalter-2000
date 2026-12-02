use tauri::AppHandle;

use crate::error::CommandError;
use crate::filesystem::workspace::data_dir;
use crate::skins::skins_root;
use crate::sounds::{self, SoundSource};

/// Spielt einen Ton auf dem Standard-Ausgabegerät dieses Rechners (ADR 088, 089); `LocalOnly`. Liefert einen
/// Satz, wenn die Datei eines Klangthemas nicht spielte und der Standardton der Art klang.
#[tauri::command]
pub async fn sound_play(
    app: AppHandle,
    source: SoundSource,
    volume: f32,
) -> Result<Option<String>, CommandError> {
    let root = skins_root(&data_dir(&app)?);
    tauri::async_runtime::spawn_blocking(move || sounds::play(source, volume, &root))
        .await
        .map_err(|error| CommandError::Internal(format!("Ton-Thread: {error}")))?
}
