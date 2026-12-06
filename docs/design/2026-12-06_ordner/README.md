# Entwurf „Ordner je Session“ (Taiga 105, Release 0.83.0)

`mock-ordner.html` zeigt den Knopf „Ordner“ in der Leiste der Ansicht „Dateien“ im Ort Session samt Klappfenster, mit den
Fällen „Master“, „Station mit Worktree“, „Session ohne Ordner“ und „Abgelehnt“, hell und dunkel (der Schalter oben wechselt
das Schema). Er ist nachgebaut im Stil der App, ohne Screenshots.

Was er festlegt ([ADR 094](../../decisions/094-ordner-je-session.md), Abschnitt „Oberfläche“):

- **Knopf hinter dem Reichweiten-Wähler**, nur im Ort Session, mit der Zahl aller Ordner (bei 0 ohne Zahl).
- **Klappfenster:** Erklärzeile, Gruppe „Zugewiesen“ mit × je Eintrag, Gruppe „Worktrees · automatisch“ mit Schloss,
  „+ Ordner …“ öffnet den Ordner-Dialog, eine Ablehnung steht als Zeile mit dem Satz des Kerns.
- **O8: Der Baum bleibt ein Knoten je Repository** (ADR 090). Dateien aus den Ordnern und Worktrees stehen darin wie heute;
  es gibt keinen eigenen Knoten „Ordner“. Der Verlauf bleibt je Session.
- **Hinweis der Reichweite** nennt die Zahl der Ordner.

`umsetzung/` hält die Bilder des Dev-Builds, hell und dunkel, zum Vergleich mit dem Mock.
