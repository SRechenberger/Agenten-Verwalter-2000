//! Der Merker hinter der Karte „Plattenplatz knapp“ (ADR 093): je Vorhaben und Dateisystem (`volume`), ob
//! die Karte gilt, seit wann und ob der Nutzer sie mit „später“ ausgeblendet hat. Kein Tauri, keine Uhr:
//! Die Messung des Takts füttert `observe`, die Ansicht liest `visible`.
//!
//! Eine Karte gilt **einmal je Unterschreitung**: Sie entsteht, wenn der freie Platz unter die Warnschwelle
//! fällt oder eine Anforderung abgelehnt wird oder eine Station auf Platz wartet; weitere Messungen
//! darunter ändern weder `since` noch den Merker. Sie verschwindet, wenn nichts davon mehr gilt, und
//! erscheint bei der nächsten Unterschreitung neu. „Später“ blendet sie aus, bis der Platz um einen
//! weiteren Mindestbedarf sinkt.
use std::collections::{HashMap, HashSet};

use super::model::{CleanupItem, DiskSpace, RefusedRequest};

/// Was eine Messung für ein Vorhaben und ein Dateisystem ergab.
#[derive(Debug, Clone)]
pub struct VolumeReading {
    pub disk: DiskSpace,
    pub refused: Vec<RefusedRequest>,
    pub waiting: Vec<String>,
    pub proposal: Vec<CleanupItem>,
}

/// Der Stand einer Karte: die letzte Messung samt Inhalt.
#[derive(Debug, Clone)]
pub struct VolumeCard {
    pub reading: VolumeReading,
    /// Seit wann die Karte gilt (ms): der Beginn dieser Unterschreitung.
    pub since: f64,
    /// Der freie Platz, bei dem der Nutzer „später“ sagte.
    hidden_at_free: Option<f64>,
}

impl VolumeCard {
    pub fn is_hidden(&self) -> bool {
        self.hidden_at_free.is_some()
    }
}

#[derive(Debug, Default)]
pub struct DiskWatch {
    cards: HashMap<(String, String), VolumeCard>,
    /// Wann zuletzt gemessen wurde (ms).
    pub last_check: Option<f64>,
    /// Zahl der Ablehnungen und wartenden Stationen bei der letzten Messung: Ändert sie sich, ist die
    /// nächste Messung sofort fällig.
    pub pressure: (usize, usize),
}

impl DiskWatch {
    /// Nimmt eine Messung auf. Gilt nichts mehr (genug Platz, keine Ablehnung, keine Wartende), verschwindet
    /// die Karte samt „später“; sonst bleibt `since`, und ein „später“ endet, sobald der Platz seit dem
    /// Ausblenden um `min_need_bytes` gesunken ist (dann beginnt die Karte neu).
    pub fn observe(
        &mut self,
        project_id: &str,
        reading: VolumeReading,
        now: f64,
        min_need_bytes: f64,
    ) {
        let key = (project_id.to_owned(), reading.disk.volume.clone());
        let applies = reading.disk.free_bytes < reading.disk.warn_below_bytes
            || !reading.refused.is_empty()
            || !reading.waiting.is_empty();
        if !applies {
            self.cards.remove(&key);
            return;
        }
        let free = reading.disk.free_bytes;
        match self.cards.get_mut(&key) {
            None => {
                self.cards.insert(
                    key,
                    VolumeCard {
                        reading,
                        since: now,
                        hidden_at_free: None,
                    },
                );
            }
            Some(card) => {
                card.reading = reading;
                if card
                    .hidden_at_free
                    .is_some_and(|hidden: f64| free <= hidden - min_need_bytes)
                {
                    card.hidden_at_free = None;
                    card.since = now;
                }
            }
        }
    }

    /// Entfernt die Karten des Vorhabens, deren Dateisystem die Messung nicht mehr nennt (das Repository
    /// ist nicht mehr im Vorhaben, der Ordner nicht mehr lesbar).
    pub fn retain_volumes(&mut self, project_id: &str, volumes: &HashSet<String>) {
        self.cards
            .retain(|(project, volume): &(String, String), _| {
                project != project_id || volumes.contains(volume)
            });
    }

    /// Entfernt alle Karten eines Vorhabens (archiviert).
    pub fn forget_project(&mut self, project_id: &str) {
        self.cards
            .retain(|(project, _): &(String, String), _| project != project_id);
    }

    /// „Später“: blendet die Karten des Vorhabens aus, beim jetzigen freien Platz.
    pub fn later(&mut self, project_id: &str) {
        for ((project, _), card) in &mut self.cards {
            if project == project_id {
                card.hidden_at_free = Some(card.reading.disk.free_bytes);
            }
        }
    }

    /// Die Karten, die gelten und nicht ausgeblendet sind, mit ihrem Vorhaben, in fester Reihenfolge.
    pub fn visible(&self) -> Vec<(&str, &VolumeCard)> {
        let mut shown: Vec<(&str, &VolumeCard)> = self
            .cards
            .iter()
            .filter(|(_, card): &(&(String, String), &VolumeCard)| !card.is_hidden())
            .map(|((project, _), card)| (project.as_str(), card))
            .collect();
        shown.sort_by(|left, right| {
            left.0
                .cmp(right.0)
                .then_with(|| left.1.reading.disk.volume.cmp(&right.1.reading.disk.volume))
        });
        shown
    }

    /// Die Zahl der Karten des Vorhabens, auch der ausgeblendeten (für Tests).
    #[cfg(test)]
    pub fn count(&self, project_id: &str) -> usize {
        self.cards
            .keys()
            .filter(|(project, _): &&(String, String)| project == project_id)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: f64 = 1_000_000_000.0;

    fn reading(free_gb: f64, refused: bool) -> VolumeReading {
        VolumeReading {
            disk: DiskSpace {
                repository: "repo".to_owned(),
                parent: "/work".to_owned(),
                volume: "v".to_owned(),
                free_bytes: free_gb * GB,
                total_bytes: 500.0 * GB,
                warn_below_bytes: 30.0 * GB,
                need_bytes: 10.0 * GB,
            },
            refused: if refused {
                vec![RefusedRequest {
                    session_id: Some("m".to_owned()),
                    branch: "feat/x".to_owned(),
                    need_bytes: 10.0 * GB,
                    free_bytes: free_gb * GB,
                    at: 1.0,
                }]
            } else {
                Vec::new()
            },
            waiting: Vec::new(),
            proposal: Vec::new(),
        }
    }

    #[test]
    fn a_crossing_keeps_its_start_while_space_stays_low() {
        let mut watch = DiskWatch::default();
        watch.observe("p", reading(40.0, false), 1.0, 10.0 * GB);
        assert!(watch.visible().is_empty());
        watch.observe("p", reading(25.0, false), 2.0, 10.0 * GB);
        watch.observe("p", reading(24.0, false), 3.0, 10.0 * GB);
        watch.observe("p", reading(20.0, false), 4.0, 10.0 * GB);
        let shown = watch.visible();
        assert_eq!(shown.len(), 1);
        assert!((shown[0].1.since - 2.0).abs() < f64::EPSILON);
        assert!((shown[0].1.reading.disk.free_bytes - 20.0 * GB).abs() < 1.0);
    }

    #[test]
    fn a_card_starts_again_after_the_space_recovered_and_fell_again() {
        let mut watch = DiskWatch::default();
        watch.observe("p", reading(25.0, false), 1.0, 10.0 * GB);
        watch.later("p");
        assert!(watch.visible().is_empty());
        watch.observe("p", reading(26.0, false), 2.0, 10.0 * GB);
        assert!(
            watch.visible().is_empty(),
            "weiter darunter und ausgeblendet"
        );
        watch.observe("p", reading(35.0, false), 3.0, 10.0 * GB);
        assert_eq!(watch.count("p"), 0, "über der Schwelle: der Merker ist weg");
        watch.observe("p", reading(28.0, false), 4.0, 10.0 * GB);
        let shown = watch.visible();
        assert_eq!(shown.len(), 1);
        assert!((shown[0].1.since - 4.0).abs() < f64::EPSILON);
    }

    #[test]
    fn later_ends_when_the_space_fell_by_the_minimum_need() {
        let mut watch = DiskWatch::default();
        watch.observe("p", reading(25.0, false), 1.0, 10.0 * GB);
        watch.later("p");
        watch.observe("p", reading(15.5, false), 2.0, 10.0 * GB);
        assert!(
            watch.visible().is_empty(),
            "9,5 GB weniger sind noch kein Mindestbedarf"
        );
        watch.observe("p", reading(15.0, false), 3.0, 10.0 * GB);
        assert_eq!(watch.visible().len(), 1, "genau ein Mindestbedarf weniger");
    }

    #[test]
    fn a_refused_request_keeps_the_card_above_the_threshold_until_it_is_gone() {
        let mut watch = DiskWatch::default();
        watch.observe("p", reading(35.0, true), 1.0, 10.0 * GB);
        assert_eq!(watch.visible().len(), 1);
        watch.observe("p", reading(35.0, false), 2.0, 10.0 * GB);
        assert!(watch.visible().is_empty());
    }

    #[test]
    fn a_volume_that_is_no_longer_measured_loses_its_card() {
        let mut watch = DiskWatch::default();
        watch.observe("p", reading(10.0, false), 1.0, 10.0 * GB);
        watch.observe("q", reading(10.0, false), 1.0, 10.0 * GB);
        watch.retain_volumes("p", &HashSet::new());
        assert_eq!(watch.count("p"), 0);
        assert_eq!(watch.count("q"), 1);
    }
}
