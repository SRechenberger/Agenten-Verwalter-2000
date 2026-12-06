use crate::guide::{self, GuideTopicView};

/// Die Anleitung für Agenten mit den Ergänzungen des Nutzers (ADR 092), der Kern zuerst; `LocalOnly`.
#[tauri::command]
pub async fn guide_topics() -> Vec<GuideTopicView> {
    guide::views(&guide::addenda())
}
