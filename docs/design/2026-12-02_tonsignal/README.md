# Entwurf Tonsignal (Taiga 367, Release 0.82.0)

`entwurf-367-toene.html` zeigt den Abschnitt „Töne“ unter „Allgemein“ der Einstellungen in hell und dunkel, nachgebaut
im Stil der App (keine Screenshots): Schalter „Töne“, Regler Gesamtlautstärke, Tabelle je Art mit Schalter, Ton,
Lautstärke der Art und ▶, der Knopf „Standard“ und der Punkt „geändert“.

Herkunft: Entwurf der Planung 0.82.0 auf Grundlage der Story 367 und der Entscheidungen der Planung vom 2026-12-02.

Was der Entwurf festlegt ([ADR 088](../../decisions/088-tonsignal.md)):

- **D3 Standard je Art:** Die Gruppen sind die Stufen des Postfachs (`TIER_LABEL`, Zuordnung der Art wie `tierOf` ohne
  `blocking`). „Hält einen Agenten an“ Glocke, „Wartet auf dich“ Tropfen, „Fehler und Pausen“ Klopfen, alle an; „Bereit
  zum Start“ Zirpen und „Fertig“ Gong, aus. Der Standard der Art steht in der Auswahl mit dem Zusatz „Standard“; mit den
  Klangthemen (Taiga 368) heißt dieser Eintrag „wie Klangthema“.
- **D8 Probehören:** ▶ spielt den Ton der Zeile in Gesamtlautstärke × Lautstärke der Art, auch wenn die Art oder „Töne“
  aus ist; der Schalter „Töne“ sperrt das Probehören nicht.
- Schalter „Töne“ aus: Die Tabelle bleibt bedienbar, nur abgeblendet. Lautstärke als Regler 0 bis 100 % in Schritten
  von 5.
- Flacher Stil: Zeilen mit Haarlinien, Knöpfe und Felder eckig (`--radius-flat`), der Knopf ▶ klein, ändert die
  Zeilenhöhe nicht und trägt `title` und `aria-label`.

Abweichung der Umsetzung vom Entwurf: Die Tabelle zeigt für „Fehler“ im Entwurf keinen Punkt, jede Zeile mit
Abweichung vom Standard trägt ihn; die Auswahl ist ein natives `<select>`.
