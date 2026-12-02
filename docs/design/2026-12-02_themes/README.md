# Entwurf Themes (Taiga 316, Release 0.82.0)

`entwurf.html` zeigt die Oberfläche der Themes im flachen Stil der App (nachgebaut, keine Screenshots): 1 die
Liste der Themes, 2 der Editor, 3 die Wirkung in der App. Ort: Einstellungen › Allgemein › Darstellung, unter
„Farbschema“. Die Planung steht im Plan und in [ADR 086](../../decisions/086-themes-und-paket-kern.md), Abschnitt
„Oberfläche“.

Entscheidungen, die der Entwurf zeigt: E5 Abbildung der sieben Farben, E9 Löschen mit Dialog, E10 Deckkraft als
Regler, E11 Editor als Unteransicht mit sofortigem Speichern, E12 Bild auch unter der Seitenleiste, E13 Ebenen.

Was die Umsetzung anders macht als der Entwurf:

- „Standard“ hat keinen Farbstreifen: seine Farben kommen aus `theme.css`, und ein aktives Theme überschriebe sie.
  Die Zeile zeigt einen gestrichelten Rahmen.
- Der Farbwähler ist das native `<input type="color">` mit dem Hex-Text daneben; der Hex-Text ist nicht
  editierbar.
- Bild und Symbol wählt nur der Dateidialog (E8): kein Adressfeld, kein Hineinziehen.
- Die Knöpfe „＋ Theme“ und „Importieren …“ stehen rechts über der Liste statt neben dem Namen der Zeile.
- Der Regler „Deckkraft“ steht unter dem Bild statt daneben.

Die Belege des Probelaufs liegen unter `umsetzung/`.
