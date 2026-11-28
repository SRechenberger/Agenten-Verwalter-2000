//! Wer wem über Vorhaben hinweg schreiben und lesen darf, und was dabei mit Kasten und Kettenbremse
//! geschieht (ADR 052, Nachtrag „Master über Vorhaben“, Taiga 141). Reine Entscheidung ohne Registry:
//! `tool_send_message` und `tool_get_tldr` rufen sie auf, und die Tests gehen jede Kombination durch.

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
    /// Der Kasten öffnet sich. `chain_limited`: allein die Kettenbremse hat ihn erzwungen. `resets`: Die
    /// Freigabe setzt den Zähler des Absenders auf 0 (nur im eigenen Vorhaben, M3). `carried`: der Zähler,
    /// den der Empfänger nach der Freigabe bekommt (er nimmt `max(eigener, carried)`).
    Ask {
        chain_limited: bool,
        resets: bool,
        carried: u32,
    },
    /// Ohne Kasten; `carried` wie oben (der Zähler des Absenders nach dem Aufruf).
    Pass { carried: u32 },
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
            Tool::Tldr => Verdict::Pass { carried: chain },
            // Immer mit Freigabe (M2); die Freigabe setzt den Zähler nicht zurück, der Empfänger bekommt
            // Absender + 1 (M3), damit die Bremse über beide Vorhaben zählt.
            Tool::Send => Verdict::Ask {
                chain_limited: false,
                resets: false,
                carried: chain.saturating_add(1),
            },
        };
    }
    match tool {
        Tool::Send => match chained_pass(release, chain) {
            Some(next) => Verdict::Pass { carried: next },
            None => Verdict::Ask {
                chain_limited: release,
                resets: true,
                carried: 0,
            },
        },
        Tool::Tldr if release => Verdict::Pass { carried: chain },
        Tool::Tldr => Verdict::Ask {
            chain_limited: false,
            resets: true,
            carried: 0,
        },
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
                    chain_limited: false,
                    resets: false,
                    carried: 3
                },
                "Kasten trotz Selbstfreigabe (release={release})"
            );
        }
    }

    #[test]
    fn across_projects_the_recipient_chain_is_the_sender_chain_plus_one_even_at_the_limit() {
        for (chain, carried) in [
            (0, 1),
            (CHAIN_LIMIT - 1, CHAIN_LIMIT),
            (CHAIN_LIMIT, CHAIN_LIMIT + 1),
        ] {
            let Verdict::Ask {
                carried: got,
                resets,
                ..
            } = judge(Tool::Send, MASTER, true, chain)
            else {
                panic!("Kasten erwartet");
            };
            assert_eq!(got, carried);
            assert!(
                !resets,
                "die Freigabe setzt den Zähler des Absenders nicht zurück"
            );
        }
        assert_eq!(
            judge(Tool::Send, MASTER, true, u32::MAX),
            Verdict::Ask {
                chain_limited: false,
                resets: false,
                carried: u32::MAX
            }
        );
    }

    #[test]
    fn a_tldr_across_projects_needs_no_box_whatever_the_self_release_says() {
        for release in [false, true] {
            assert_eq!(
                judge(Tool::Tldr, MASTER, release, CHAIN_LIMIT),
                Verdict::Pass {
                    carried: CHAIN_LIMIT
                }
            );
        }
    }

    #[test]
    fn within_a_project_send_follows_self_release_and_the_brake_as_before() {
        let parties = at_home(false, false, false);
        assert_eq!(
            judge(Tool::Send, parties, true, 0),
            Verdict::Pass { carried: 1 },
            "Selbstfreigabe an, unter der Grenze"
        );
        assert_eq!(
            judge(Tool::Send, parties, true, CHAIN_LIMIT - 1),
            Verdict::Pass {
                carried: CHAIN_LIMIT
            }
        );
        assert_eq!(
            judge(Tool::Send, parties, true, CHAIN_LIMIT),
            Verdict::Ask {
                chain_limited: true,
                resets: true,
                carried: 0
            },
            "an der Grenze erzwingt allein die Bremse den Kasten"
        );
        assert_eq!(
            judge(Tool::Send, parties, false, 0),
            Verdict::Ask {
                chain_limited: false,
                resets: true,
                carried: 0
            },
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
                        Verdict::Pass { carried: 2 }
                    );
                    assert_eq!(
                        judge(Tool::Tldr, at_home(master, station, recipient), false, 1),
                        Verdict::Ask {
                            chain_limited: false,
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
            Verdict::Pass {
                carried: CHAIN_LIMIT
            },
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
}
