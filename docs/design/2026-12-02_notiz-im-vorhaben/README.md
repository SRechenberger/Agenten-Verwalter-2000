# Entwurf Notiz im Vorhaben (Taiga 296, Release 0.82.0)

`mockup.html` zeigt die Oberfläche in hell und dunkel, nachgebaut im Stil der App (keine Screenshots):
1 Dock mit gewählter Notiz, 2 Dock mit ausgeblendeter Notiz, 3 Einstellung „Als Reiter oben“ samt Zeile in den
Einstellungen, 4 Gast: Vorhaben eines anderen Rechners.

Story: Der Agent liefert Befehle, in die Token oder Passwörter von Hand gehören. Jedes Vorhaben bekommt dafür eine
Notiz, die sich selbst speichert, mit „Ins Terminal“ eine Zeile ins Terminal schreibt und die kein Agent sieht
([ADR 087](../../decisions/087-notiz-im-vorhaben.md), Übernahme von Upstream-ADR 074).

Gewählt: **Anzeigeort wie Upstream** (Reiter „Notiz“ im Terminal-Dock oder als letzter Reiter oben, umschaltbar in den
Einstellungen) mit **fester Ablage im Datenordner** (`<Datenordner>/notizen/<Vorhaben-ID>.txt`, kein Pfad aus einer
Einstellung). Verworfen: Ablage im Arbeitsordner des Vorhabens, weil jede Suche dort die Datei träfe.

Umgesetzt von `ui`: 1 bis 4. Die Belege des Probelaufs liegen unter `umsetzung/`.
