//! Wer wem über Vorhaben hinweg schreiben und lesen darf, und was dabei mit Kasten und Kettenbremse
//! geschieht (ADR 052, Nachtrag „Master über Vorhaben“, Taiga 141). Reine Entscheidung ohne Registry:
//! `tool_target` ruft `judge` je Empfänger auf, `send_box` fasst die Urteile mit `combine` zusammen, und
//! die Tests gehen jede Kombination durch.

/// Kettenbremse: So viele selbst freigegebene Aufrufe in Folge, danach erscheint der Kasten (ADR 052).
pub const CHAIN_LIMIT: u32 = 6;

/// Welches Werkzeug fragt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// `verwalter_send_message_to`: zählt für die Kettenbremse.
    Send,
    /// `verwalter_get_session_tldr`: Es löst bei niemandem eine Antwort aus und zählt nicht.
    Tldr,
}

/// Wer an wen, aus Sicht des Aufrufs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parties {
    /// Master einer unfertigen Umsetzung.
    pub sender_is_master: bool,
    /// Station einer Umsetzung (sie spricht nur mit ihrem Master, ADR 070 D9).
    pub sender_is_station: bool,
    pub recipient_is_master: bool,
    pub same_project: bool,
}

/// Das Ergebnis der Entscheidung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Über Vorhaben hinweg spricht nur ein Master mit einem Master (M1).
    Refused,
    /// Der Kasten öffnet sich. `resets`: Die Freigabe setzt den Zähler des Absenders auf 0 (nur im
    /// eigenen Vorhaben, M3). `carried`: der Zähler, den der Empfänger nach der Freigabe bekommt (er
    /// nimmt `max(eigener, carried)`).
    Ask { resets: bool, carried: u32 },
    /// Ohne Kasten. Im eigenen Vorhaben zählt `gate` die Bremse unter der Sperre der Session neu.
    Pass,
    /// Zwischen Mastern desselben laufenden Sprints (S3, ADR 084): ohne Kasten und ohne Kettenbremse.
    Free,
}

/// Was der Kern aus den Urteilen aller Empfänger einer Nachricht nimmt (M2, M3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// Die Selbstfreigabe, mit der `gate` unter der Sperre der Session die Bremse anwendet
    /// (`chained_pass`). Über Vorhaben hinweg nie: Der Kasten öffnet sich immer (M2).
    pub release: bool,
    /// Über Vorhaben hinweg der Zähler, den jeder Empfänger nach der Freigabe bekommt; die Freigabe setzt
    /// dann den Zähler des Absenders nicht zurück (M3). `None` im eigenen Vorhaben: Die Freigabe setzt
    /// ihn zurück, und die Empfänger bekommen 0.
    pub carried: Option<u32>,
}

/// Die Bremse im eigenen Vorhaben: `Some(neuer Zähler)`, wenn die Selbstfreigabe an ist und der Zähler
/// unter der Grenze steht. Dieselbe Regel nimmt `gate` unter der Sperre der Session.
pub fn chained_pass(release: bool, chain: u32) -> Option<u32> {
    (release && chain < CHAIN_LIMIT).then_some(chain + 1)
}

/// Entscheidet einen Aufruf. `release`: die Selbstfreigabe des **Absender-Vorhabens** für dieses Werkzeug;
/// `chain`: der Zähler des Absenders.
pub fn judge(tool: Tool, parties: Parties, release: bool, chain: u32) -> Verdict {
    if !parties.same_project {
        if !(parties.sender_is_master && parties.recipient_is_master && !parties.sender_is_station)
        {
            return Verdict::Refused;
        }
        return match tool {
            // Liest nur (K3): ohne Kasten, gleich wie die Selbstfreigabe steht.
            Tool::Tldr => Verdict::Pass,
            // Immer mit Freigabe (M2); die Freigabe setzt den Zähler nicht zurück, der Empfänger bekommt
            // Absender + 1 (M3), damit die Bremse über beide Vorhaben zählt. Gedeckelt wie im eigenen
            // Vorhaben: Mehr als `CHAIN_LIMIT` erreicht dort kein Zähler.
            Tool::Send => Verdict::Ask {
                resets: false,
                carried: chain.saturating_add(1).min(CHAIN_LIMIT),
            },
        };
    }
    match tool {
        Tool::Send if chained_pass(release, chain).is_some() => Verdict::Pass,
        Tool::Tldr if release => Verdict::Pass,
        Tool::Send | Tool::Tldr => Verdict::Ask {
            resets: true,
            carried: 0,
        },
    }
}

/// `judge` im Sprint (F3, S3): Gehören Absender und Empfänger zu `sprint_masters` desselben laufenden
/// Sprints (`same_sprint`), gibt es weder Kasten noch Kettenbremse, für beide Werkzeuge; sonst gilt `judge`.
pub fn judge_in_sprint(
    tool: Tool,
    parties: Parties,
    same_sprint: bool,
    release: bool,
    chain: u32,
) -> Verdict {
    if same_sprint {
        return Verdict::Free;
    }
    judge(tool, parties, release, chain)
}

/// Gehen alle Empfänger einer Nachricht ohne Kasten und Bremse (`Verdict::Free`)? Dann fragt `gate` nicht und
/// zählt nicht; ein einziger anderer Empfänger nimmt die Regel von `combine`.
pub fn all_free(verdicts: &[Verdict]) -> bool {
    !verdicts.is_empty()
        && verdicts
            .iter()
            .all(|verdict: &Verdict| *verdict == Verdict::Free)
}

/// Fasst die Urteile aller Empfänger einer Nachricht zusammen. Ist einer aus einem anderen Vorhaben, gilt
/// für alle der Kasten und dessen Zähler (die strengere Wahl). `release`: die Selbstfreigabe des
/// Absender-Vorhabens für Nachrichten.
pub fn combine(verdicts: &[Verdict], release: bool) -> Outcome {
    let carried: Option<u32> = verdicts
        .iter()
        .filter_map(|verdict: &Verdict| match verdict {
            Verdict::Ask {
                resets: false,
                carried,
            } => Some(*carried),
            _ => None,
        })
        .max();
    Outcome {
        release: release && carried.is_none(),
        carried,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: Parties = Parties {
        sender_is_master: true,
        sender_is_station: false,
        recipient_is_master: true,
        same_project: false,
    };

    fn abroad(
        sender_is_master: bool,
        sender_is_station: bool,
        recipient_is_master: bool,
    ) -> Parties {
        Parties {
            sender_is_master,
            sender_is_station,
            recipient_is_master,
            same_project: false,
        }
    }

    fn at_home(
        sender_is_master: bool,
        sender_is_station: bool,
        recipient_is_master: bool,
    ) -> Parties {
        Parties {
            same_project: true,
            ..abroad(sender_is_master, sender_is_station, recipient_is_master)
        }
    }

    #[test]
    fn across_projects_only_a_master_reaches_a_master_with_send_and_tldr() {
        for tool in [Tool::Send, Tool::Tldr] {
            // Absender: Master, freie Session, Station; Empfänger: Master, andere Session.
            for (master, station, recipient, allowed) in [
                (true, false, true, true),
                (true, false, false, false),
                (false, false, true, false),
                (false, false, false, false),
                (false, true, true, false),
                (false, true, false, false),
                (true, true, true, false),
            ] {
                for release in [false, true] {
                    for chain in [0, CHAIN_LIMIT - 1, CHAIN_LIMIT] {
                        let verdict =
                            judge(tool, abroad(master, station, recipient), release, chain);
                        assert_eq!(
                            verdict != Verdict::Refused,
                            allowed,
                            "{tool:?} master={master} station={station} recipient={recipient} \
                             release={release} chain={chain}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_box_opens_across_projects_despite_self_release_and_carries_the_chain() {
        for release in [false, true] {
            assert_eq!(
                judge(Tool::Send, MASTER, release, 2),
                Verdict::Ask {
                    resets: false,
                    carried: 3
                },
                "Kasten trotz Selbstfreigabe (release={release})"
            );
        }
    }

    #[test]
    fn across_projects_the_recipient_chain_is_the_sender_chain_plus_one_capped_at_the_limit() {
        for (chain, carried) in [
            (0, 1),
            (CHAIN_LIMIT - 1, CHAIN_LIMIT),
            (CHAIN_LIMIT, CHAIN_LIMIT),
            (u32::MAX, CHAIN_LIMIT),
        ] {
            assert_eq!(
                judge(Tool::Send, MASTER, true, chain),
                Verdict::Ask {
                    resets: false,
                    carried
                },
                "chain={chain}: die Freigabe setzt den Zähler des Absenders nicht zurück"
            );
        }
    }

    #[test]
    fn a_tldr_across_projects_needs_no_box_whatever_the_self_release_says() {
        for release in [false, true] {
            assert_eq!(
                judge(Tool::Tldr, MASTER, release, CHAIN_LIMIT),
                Verdict::Pass
            );
        }
    }

    #[test]
    fn within_a_project_send_follows_self_release_and_the_brake_as_before() {
        let parties = at_home(false, false, false);
        assert_eq!(
            judge(Tool::Send, parties, true, 0),
            Verdict::Pass,
            "Selbstfreigabe an, unter der Grenze"
        );
        assert_eq!(
            judge(Tool::Send, parties, true, CHAIN_LIMIT - 1),
            Verdict::Pass
        );
        let reset = Verdict::Ask {
            resets: true,
            carried: 0,
        };
        assert_eq!(
            judge(Tool::Send, parties, true, CHAIN_LIMIT),
            reset,
            "an der Grenze erzwingt die Bremse den Kasten"
        );
        assert_eq!(
            judge(Tool::Send, parties, false, 0),
            reset,
            "Selbstfreigabe aus: Kasten, die Freigabe setzt zurück"
        );
    }

    #[test]
    fn within_a_project_the_roles_change_nothing_here() {
        // Die Sperre „Station spricht nur mit ihrem Master“ liegt davor (`master::send_refusal`).
        for master in [false, true] {
            for station in [false, true] {
                for recipient in [false, true] {
                    assert_eq!(
                        judge(Tool::Send, at_home(master, station, recipient), true, 1),
                        Verdict::Pass
                    );
                    assert_eq!(
                        judge(Tool::Tldr, at_home(master, station, recipient), false, 1),
                        Verdict::Ask {
                            resets: true,
                            carried: 0
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn a_tldr_within_a_project_follows_self_release_and_never_counts() {
        let parties = at_home(false, false, false);
        assert_eq!(
            judge(Tool::Tldr, parties, true, CHAIN_LIMIT),
            Verdict::Pass,
            "auch an der Grenze: das TL;DR zählt nicht"
        );
    }

    #[test]
    fn chained_pass_counts_up_to_the_limit_and_only_with_self_release() {
        assert_eq!(chained_pass(true, 0), Some(1));
        assert_eq!(chained_pass(true, CHAIN_LIMIT - 1), Some(CHAIN_LIMIT));
        assert_eq!(chained_pass(true, CHAIN_LIMIT), None);
        assert_eq!(chained_pass(false, 0), None);
    }

    const ABROAD: Verdict = Verdict::Ask {
        resets: false,
        carried: 3,
    };
    const HOME_BOX: Verdict = Verdict::Ask {
        resets: true,
        carried: 0,
    };

    #[test]
    fn one_recipient_from_another_project_forces_the_box_and_carries_the_chain_for_all() {
        for verdicts in [
            vec![ABROAD],
            vec![Verdict::Pass, ABROAD],
            vec![ABROAD, HOME_BOX],
        ] {
            for release in [false, true] {
                assert_eq!(
                    combine(&verdicts, release),
                    Outcome {
                        release: false,
                        carried: Some(3)
                    },
                    "{verdicts:?} release={release}: Kasten trotz Selbstfreigabe, kein Zurücksetzen"
                );
            }
        }
    }

    #[test]
    fn within_a_project_the_self_release_goes_to_the_gate_and_approval_resets() {
        for verdicts in [vec![Verdict::Pass], vec![HOME_BOX, HOME_BOX]] {
            for release in [false, true] {
                assert_eq!(
                    combine(&verdicts, release),
                    Outcome {
                        release,
                        carried: None
                    },
                    "{verdicts:?} release={release}"
                );
            }
        }
    }

    #[test]
    fn masters_of_the_same_running_sprint_reach_each_other_without_box_or_brake() {
        for tool in [Tool::Send, Tool::Tldr] {
            for parties in [
                MASTER,
                abroad(false, false, false),
                abroad(false, true, true),
            ] {
                for release in [false, true] {
                    for chain in [0, CHAIN_LIMIT, u32::MAX] {
                        assert_eq!(
                            judge_in_sprint(tool, parties, true, release, chain),
                            Verdict::Free,
                            "{tool:?} {parties:?} release={release} chain={chain}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn outside_the_sprint_judge_in_sprint_is_judge_so_a_master_abroad_still_needs_the_box() {
        for release in [false, true] {
            assert_eq!(
                judge_in_sprint(Tool::Send, MASTER, false, release, 2),
                judge(Tool::Send, MASTER, release, 2)
            );
        }
        assert_eq!(
            judge_in_sprint(Tool::Send, MASTER, false, true, 2),
            Verdict::Ask {
                resets: false,
                carried: 3
            }
        );
    }

    #[test]
    fn a_message_is_free_only_when_every_recipient_is_a_master_of_the_same_sprint() {
        assert!(all_free(&[Verdict::Free, Verdict::Free]));
        assert!(!all_free(&[]));
        assert!(!all_free(&[Verdict::Free, Verdict::Pass]));
        assert!(!all_free(&[Verdict::Free, ABROAD]));
        assert_eq!(
            combine(&[Verdict::Free, ABROAD], true),
            Outcome {
                release: false,
                carried: Some(3)
            },
            "ein Empfänger außerhalb des Sprints bringt den Kasten für alle"
        );
    }

    #[test]
    fn the_verdicts_of_judge_combine_into_box_and_chain_end_to_end() {
        // Master mit Selbstfreigabe und Zähler 2 an einen Master eines anderen Vorhabens und an eine
        // Session des eigenen: Kasten für alle, der Empfänger bekommt 3.
        let verdicts = [
            judge(Tool::Send, MASTER, true, 2),
            judge(Tool::Send, at_home(true, false, false), true, 2),
        ];
        assert_eq!(
            combine(&verdicts, true),
            Outcome {
                release: false,
                carried: Some(3)
            }
        );
    }
}
