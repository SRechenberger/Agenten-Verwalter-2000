import { ruleOf } from '@/features/behavior/behaviorTexts';
import type { Settings } from '@/lib/bindings/Settings';

// Alle Zeilen der Einstellungsseite: Name, ⓘ-Text, Kategorie, Abschnitt (ADR 057).
// Neue Zeile = Eintrag hier + Zweig in `renderRow`.

export type SettingsCategoryId = 'general' | 'agent' | 'behavior' | 'skills' | 'app';

/** Wofür ein Punkt an einer Kategorie in der Leiste steht. */
export type SettingsAttention = 'update' | 'environment';

export interface SettingsCategory {
  id: SettingsCategoryId;
  label: string;
  summary: string;
}

/** In der Reihenfolge der Leiste. */
export const SETTINGS_CATEGORIES: readonly SettingsCategory[] = [
  { id: 'general', label: 'Allgemein', summary: 'Konto · Darstellung · Töne' },
  {
    id: 'agent',
    label: 'Agent',
    summary:
      'Betriebsart · Modelle · Endpunkte · Modus · Agententypen · Prompt-Vorlagen · Claude Code · Selbstfreigabe',
  },
  { id: 'behavior', label: 'Verhalten', summary: 'Stil · Schalter · Anleitung' },
  { id: 'skills', label: 'Skills & Umgebung', summary: 'Skills · Umgebung' },
  { id: 'app', label: 'App', summary: 'Version · Ordner · Worktrees · Rechte · Fernsteuerung' },
];

/** Was außer den Einstellungen bestimmt, welche Zeilen da sind: der Stand der Fernsteuerung. */
export interface ShownFacts {
  /** Der Schalter „Gäste erlauben“ ist an. */
  remoteEnabled: boolean;
  /** Der Server lauscht wirklich (kein belegter Port). */
  remoteListening: boolean;
  /** Dieser Gast ist mit mindestens einem Host gekoppelt. */
  hasRemoteHosts: boolean;
  /** Es gibt mindestens einen Endpunkt mit einem Modell, das Werkzeuge aufruft. */
  hasEndpointModels: boolean;
}

interface EntryData {
  category: SettingsCategoryId;
  section: string;
  label: string;
  /** Die Erklärung hinter dem ⓘ. */
  info: string;
  /** Fehlt `isShown`, steht die Zeile immer da. */
  isShown?: (settings: Settings, facts: ShownFacts) => boolean;
}

function hasEndpointModels(settings: Settings, facts: ShownFacts): boolean {
  // Eine gespeicherte Wahl bleibt sichtbar, damit sie sich auch ohne angebotene Modelle zurücksetzen lässt.
  return facts.hasEndpointModels || settings.defaultEndpoint !== null;
}

function hasMasterDir(settings: Settings): boolean {
  return settings.masterDir !== null;
}

function isRemoteEnabled(_settings: Settings, facts: ShownFacts): boolean {
  return facts.remoteEnabled;
}

function isRemoteListening(_settings: Settings, facts: ShownFacts): boolean {
  return facts.remoteListening;
}

function hasRemoteHosts(_settings: Settings, facts: ShownFacts): boolean {
  return facts.hasRemoteHosts;
}

const CHAIN_BRAKE_INFO =
  'Nach 6 selbst freigegebenen Aufrufen in Folge fragt der Kasten trotzdem nach.';

// Die Schlüsselreihenfolge ist die Anzeigereihenfolge.
const ENTRY_DATA = {
  claudeAccount: {
    category: 'general',
    section: 'Konto',
    label: 'Claude-Konto',
    info: 'Das Konto, mit dem die Claude-Kommandozeile angemeldet ist. „Konto wechseln“ startet deren Anmeldung (claude auth login) in einem eigenen Fenster und im Browser; Schließen des Fensters bricht ab. Gilt für jeden Agenten, der danach startet.',
  },
  codexAccount: {
    category: 'general',
    section: 'Konto',
    label: 'Codex-Konto',
    info: 'Meldet Codex mit deinem ChatGPT-Konto an; gilt für alle Codex-Sessions ab der nächsten Nachricht.',
  },
  colorScheme: {
    category: 'general',
    section: 'Darstellung',
    label: 'Farbschema',
    info: 'System folgt der Windows-Einstellung für hell oder dunkel.',
  },
  themes: {
    category: 'general',
    section: 'Darstellung',
    label: 'Themes',
    info: 'Ein Theme setzt die Farben der App je für hell und dunkel, zwei Hintergrundbilder (Seitenleiste und Inhalt) und das Symbol des Fensters. Das Farbschema bleibt deine Wahl. „Standard“ stellt die eingebauten Farben her. Themes lassen sich als ZIP-Datei exportieren und importieren und gelten nur auf diesem Rechner.',
  },
  terminalPlacement: {
    category: 'general',
    section: 'Darstellung',
    label: 'Terminal',
    info: 'Wo das Terminal neben dem Chat erscheint: unten unter der Ansicht oder als Spalte rechts. Ein- und ausblenden mit dem Knopf >_ oder Strg+Ö.',
  },
  notePlacement: {
    category: 'general',
    section: 'Darstellung',
    label: 'Notiz',
    info: 'Wo die Notiz des Vorhabens erscheint. Sie liegt im Datenordner des Verwalters, außerhalb jedes Arbeitsordners; Agenten und Gäste sehen sie nicht.',
  },
  dashboardReaderPlacement: {
    category: 'general',
    section: 'Darstellung',
    label: 'Lesebereich im Dashboard',
    info: 'Wo der Lesebereich des Dashboards steht: rechts neben dem Postfach oder unter dem Postfach. Die Höhe unter dem Postfach ziehst du am Griff über dem Lesebereich.',
  },
  activityPlacement: {
    category: 'general',
    section: 'Darstellung',
    label: 'Aktivität',
    info: 'Wo der Bereich „Aktivität“ steht: rechts neben dem Chat oder unter dem Chat. Ein- und ausblenden mit dem Knopf „Aktivität“ in der Kopfzeile der Session; er öffnet sich nie von selbst. Liegen Bereich und Terminal in derselben Lage, ist nur eines offen. Breite bzw. Höhe ziehst du am Griff.',
  },
  sounds: {
    category: 'general',
    section: 'Töne',
    label: 'Töne',
    info: 'Spielt einen Ton, sobald eine neue Karte im Dashboard erscheint, auch bei minimiertem Fenster. Höchstens ein Ton je 3 Sekunden; kommen mehrere neue Karten auf einmal, gibt die dringendste klingende Karte den Ton. Der erste Stand nach dem Start und nach dem Verbinden mit einem Host klingt nicht. Gilt lokal je Gerät, auch für einen Gast.',
  },
  soundVolume: {
    category: 'general',
    section: 'Töne',
    label: 'Gesamtlautstärke',
    info: 'Gilt für alle Töne der App, 0 bis 100 % in Schritten von 5; die Lautstärke des Systems wirkt zusätzlich. Lokal je Gerät.',
  },
  soundThemes: {
    category: 'general',
    section: 'Töne',
    label: 'Klangthemen',
    info: 'Ein Klangthema setzt je Art der Karte einen eingebauten Ton oder eine eigene Datei (WAV, OGG oder MP3, höchstens 1 MiB, gespielt höchstens 5 Sekunden) samt Pegel. Schalter „Töne“, Gesamtlautstärke sowie Schalter und Lautstärke je Art bleiben bei dir; wirksam ist Gesamtlautstärke × Lautstärke der Art × Pegel. Ein fester Ton einer Art geht dem Klangthema vor. „Standard“ stellt die eingebauten Töne her. Klangthemen lassen sich als ZIP-Datei exportieren und importieren und gelten nur auf diesem Rechner.',
  },
  soundKinds: {
    category: 'general',
    section: 'Töne',
    label: 'Töne je Art',
    info: 'Je Art der Karte: ein- oder ausschalten, den Ton wählen und die Lautstärke der Art relativ zur Gesamtlautstärke. ▶ spielt den Ton der Zeile in ihrer Lautstärke, auch wenn die Art oder „Töne“ aus ist. Gespeichert wird nur, was vom Standard abweicht; „Standard“ setzt alle Arten zurück. Lokal je Gerät.',
  },
  operatingMode: {
    category: 'agent',
    section: 'Agent',
    label: 'Betriebsart',
    info: 'Gilt für Sessions ohne Endpunkt und für TL;DR, Retro, Einordnung und Kontingent. Claude: Modellanfragen gehen an dein Claude-Abo. Codex: Sessions arbeiten mit OpenAI Codex und deinem ChatGPT-Konto. Eine Session mit einem Endpunkt-Modell läuft in beiden Betriebsarten auf dem eigenen Agenten des Verwalters. Die früheren Betriebsarten Autark und „Claude Code + LM Studio“ sind in den Endpunkt „LM Studio“ umgezogen. Gilt ab der nächsten Nachricht jeder Session ohne Endpunkt.',
  },
  defaultModel: {
    category: 'agent',
    section: 'Agent',
    label: 'Standardmodell',
    info: 'Mit diesem Modell startet jede neue Session, auch in einem bestehenden Vorhaben; nennt eine Session oder ihre Station ausdrücklich ein Modell, gilt dieses. In der Session jederzeit über die Eingabeleiste änderbar.',
  },
  defaultEndpoint: {
    category: 'agent',
    section: 'Agent',
    label: 'Standard-Endpunkt',
    info: 'Ein Endpunkt-Modell hier macht jede neue Session zur Endpunkt-Session: Sie läuft in beiden Betriebsarten auf dem eigenen Agenten des Verwalters mit diesem Modell. „keiner — Betriebsart“ lässt neue Sessions mit Claude oder Codex nach der Betriebsart starten. In „Neues Vorhaben“ und vor dem ersten Start einer Session lässt sich jedes Modell wählen; danach wechselt eine Session nur zwischen Modellen ihres Endpunkts. Angeboten werden nur Modelle, die Werkzeuge aufrufen. Wird der Endpunkt gelöscht, leert der Verwalter diese Einstellung.',
    isShown: hasEndpointModels,
  },
  masterCompactTokens: {
    category: 'agent',
    section: 'Agent',
    label: 'Master zusammenfassen ab … Tokens',
    info: 'Eine ruhende Master-Session einer unfertigen Umsetzung, deren Kontext über dieser Grenze liegt, wird vom Verwalter zuerst gebeten, sich vorzubereiten: Sie sichert ihren Stand und meldet sich mit verwalter_compact_ready zurück. Bis der Compact fertig ist, warten alle Nachrichten an sie (deine, die anderer Sessions, die des Verwalters) und gehen danach in ihrer Reihenfolge hinaus; „Jetzt zusammenfassen“ und „Compact abbrechen“ stehen über dem Eingabefeld. Meldet sie sich nicht, folgt eine Erinnerung, danach fasst der Verwalter trotzdem zusammen. Der Compact-Zug ist keine Eingabe: Dashboard und Ungelesen bleiben, im Chat steht nur „Verlauf zusammengefasst“. Erlaubt 50 000 bis 2 000 000, leer = Aus, Standard 150 000. Die Vorbereitung gibt es nur für einen Master, der als Claude-Session ohne Endpunkt läuft; ein Master auf einem Endpunkt fasst selbst zusammen. Gilt für die ganze App.',
  },
  masterWarmHours: {
    category: 'agent',
    section: 'Agent',
    label: 'Master warmhalten bis … Stunden Ruhe',
    info: 'Ruht der Master einer unfertigen Umsetzung, schickt der Verwalter 55 Minuten nach seiner letzten Anfrage einen Ping über einen Fork, damit der Prompt-Cache nicht kalt wird. Der Ping erscheint nicht im Chat und zählt im Tacho bei der Session. Nach so vielen Stunden ohne eigenen Zug kommen keine Pings mehr. Kein Ping bei 5-Minuten-Cache (Overage), in einem pausierten Vorhaben und nach einem Compact bis zum nächsten Zug. Nur für einen Master, der als Claude-Session ohne Endpunkt läuft. Erlaubt 1 bis 24, leer = Aus, Standard 8.',
  },
  commandPrograms: {
    category: 'agent',
    section: 'Agent',
    label: 'Programme für Befehls-Stationen',
    info: 'Nur diese Programme darf eine Befehls-Station starten; andere lehnt der Verwalter beim Anlegen ab. Der Platzhalter {{env:NAME}} liest eine Umgebungsvariable des Verwalters und erscheint nie im Protokoll. Standard: gh und glab. Gilt für die ganze App.',
  },
  defaultMode: {
    category: 'agent',
    section: 'Agent',
    label: 'Standard-Modus',
    info: 'Wie selbstständig Claude arbeitet und wie gründlich es nachdenkt. Der Denkaufwand gilt für jede neue Session, der Modus für neue Vorhaben (weitere Sessions erben ihn); in der Session mit Umschalt + Tab bzw. über die Eingabeleiste wechselbar.',
  },
  markUnsourced: {
    category: 'agent',
    section: 'Agent',
    label: 'Angaben ohne Fundstelle',
    info: 'Unterstreicht Pfade, Datei:Zeile und Zahlen ab zwei Ziffern, die in keiner Werkzeug-Ausgabe derselben Antwort vorkommen.',
  },
  defaultAutoResume: {
    category: 'agent',
    section: 'Agent',
    label: 'Automatisch fortsetzen',
    info: 'Wenn das Kontingent aufgebraucht ist, setzt eine Station 30 Sekunden nach dem Zurücksetzen von selbst fort. Der Wert gilt für neue Umsetzungen; bestehende behalten ihren. Sessions außerhalb einer Umsetzung beginnen jede Pause weiter mit „aus“.',
  },
  maxAgents: {
    category: 'agent',
    section: 'Agent',
    label: 'Gleichzeitige Agenten max.',
    info: 'Was der Verwalter von selbst startet (Stationen, zugestellte Nachrichten, Fortsetzen nach Kontingent), wartet, wenn so viele Agenten laufen, und rückt in der Reihenfolge der Warteschlange nach: Priorität des Vorhabens, Vorrang der Station, Wartezeit (ein pausiertes Vorhaben hält seine Wartenden zurück, ‚Jetzt einspielen‘ startet einen einzeln); die Master einer Umsetzung oder eines Sprints gehen vor allen anderen (siehe „Master-Sessions“). Eigene Nachrichten an ruhende Sessions warten auf einen freien Platz; ‚Jetzt senden‘ schickt sie sofort ab. Nachrichten an laufende Sessions, erste Nachrichten und Antworten auf Rückfragen gehen sofort und zählen mit. Leer = unbegrenzt, Standard 4. Eine höhere Zahl lässt sofort nachrücken, eine niedrigere beendet nichts. Gilt für die ganze App und für alle Anbieter zusammen (Arbeitsspeicher); daneben hat jeder Anbieter seine eigene Grenze.',
  },
  masterQueue: {
    category: 'agent',
    section: 'Agent',
    label: 'Master-Sessions',
    info: 'Wie die Master einer laufenden Umsetzung oder eines laufenden Sprints (Sprint-Master und Kind-Master) zur Warteschlange stehen. „Vorrang vor allen“ (Standard): Ein Master bekommt den nächsten freien Platz vor allen anderen Wartenden, über alle Stufen und Vorhaben; eine Zustellung an eine andere Session überholt ihn nicht, und die Grenze bleibt hart, Master zählen mit. „Außerhalb der Warteschlange“: Ein Master braucht keinen Platz und belegt keinen, auch keinen seines Anbieters; es laufen dann bis zu Grenze plus Zahl der Master Agenten, die Leiste zeigt „4/4 + 2 Master“. Das kostet Arbeitsspeicher: Der Zug eines Masters startet auch bei voller Grenze. Ein pausiertes Vorhaben hält seinen Master in beiden Fällen, ein pausierter Sprint die Master seiner Vorhaben, ebenso ein laufendes Zusammenfassen (Compact). Den Sprint-Master hält ein pausierter Sprint nicht. Eine Änderung gilt sofort für die nächsten Starts.',
  },
  maxAgentsClaude: {
    category: 'agent',
    section: 'Agent',
    label: 'Gleichzeitige Agenten max. (Claude)',
    info: 'So viele Claude-Agenten startet der Verwalter höchstens von selbst; dahinter wartet eine Session von Claude, ohne Sessions anderer Anbieter aufzuhalten. Begrenzt das Kontingent, nicht den Arbeitsspeicher: Dafür gilt „Gleichzeitige Agenten max.“ für alle Anbieter zusammen. Leer = unbegrenzt, Standard der bisherigen Grenze. Ist das Kontingent knapp („Stationen anhalten ab“), hält der Verwalter nur Stationen von Claude an; Stationen auf Endpunkten laufen weiter. Die Grenze eines Endpunkts steht an dem Endpunkt.',
  },
  maxAgentsCodex: {
    category: 'agent',
    section: 'Agent',
    label: 'Gleichzeitige Agenten max. (Codex)',
    info: 'So viele Codex-Agenten startet der Verwalter höchstens von selbst; dahinter wartet eine Session von Codex, ohne Sessions anderer Anbieter aufzuhalten. Neben „Gleichzeitige Agenten max.“, das für alle Anbieter zusammen gilt. Leer = unbegrenzt.',
  },
  quotaHoldPercent: {
    category: 'agent',
    section: 'Agent',
    label: 'Stationen anhalten ab … % Kontingent',
    info: 'Erreicht das 5-Stunden- oder das Wochenfenster des Kontingents diesen Anteil, startet der Verwalter keine Station von selbst, weder nach dem Countdown noch neu nach einem Fehler. Sie wartet bis zum Zurücksetzen des Fensters, bei der Woche also bis zu deren Reset, und rückt danach von selbst nach. „Jetzt starten“ startet trotzdem; Nachrichten zwischen Sessions, das Wecken des Masters, „Automatisch fortsetzen“ und eigene Nachrichten laufen weiter. Eine laufende Session hält er nicht an. Gilt nur in der Betriebsart Claude und nur für Stationen von Claude: Stationen auf Endpunkten starten weiter. Leer = aus, Standard 90.',
  },
  endpoints: {
    category: 'agent',
    section: 'Endpunkte',
    label: 'Endpunkte',
    info: 'Ein Endpunkt ist ein OpenAI-kompatibler Server (vLLM, Ollama, LM Studio oder ein anderer) mit Adresse, Art und den Modellen, die du auswählst. „Modelle abfragen“ liest vom Server Kontextfenster und, wo er sie meldet, Bilder und Werkzeuge; unter 32 768 Tokens Kontext warnt die Liste, und ein Modell ohne Werkzeuge bekommt einen Hinweis. Der Schlüssel steht nur als Name einer Umgebungsvariable im Endpunkt, nie als Wert; eine neu gesetzte Variable gilt erst nach einem Neustart der App. „Gleichzeitige Agenten max.“ wirkt ab der Grenze je Anbieter. Eine Session mit einem Endpunkt-Modell läuft in beiden Betriebsarten auf dem eigenen Agenten des Verwalters; nur Modelle, die Werkzeuge aufrufen, stehen in den Modellmenüs. Die früheren Betriebsarten Autark und „Claude Code + LM Studio“ sind in den Endpunkt „LM Studio“ umgezogen. Gelöscht wird ohne Prüfung auf Verwender.',
  },
  agentTypes: {
    category: 'agent',
    section: 'Agententypen',
    label: 'Typen',
    info: 'Agententypen sind Rollen für die Stationen einer Umsetzung. Ein Typ legt Modell, Denkaufwand, Systemprompt, Dateien und Skills fest; eine Station läuft als der Typ, der ihren Namen führt oder den sie mit agent nennt. Die Beschreibungen liest der Planer und empfiehlt damit den Ablauf. Auf der Karte einer Station ändert „Einstellungen“ Typ, Modell, Denkaufwand, Zusatztext und Skill nur für diese Station.',
  },
  promptTemplates: {
    category: 'agent',
    section: 'Prompt-Vorlagen',
    label: 'Vorlagen',
    info: 'Eine Prompt-Vorlage ist ein Auftrag mit Lücken im Mustache-Stil: {{Name}} wird ein Textfeld, {{#Name}}…{{/Name}} ein Abschnitt mit Checkbox (an), {{^Name}}…{{/Name}} sein Gegenstück (aus), {{! … }} der Hilfetext der nächsten Variable. In „Neues Vorhaben“ wählt der Knopf ▤ eine Vorlage; ihr Formular füllt den Auftrag, bis „OK“ ihn freigibt. Eine Namensvorlage gibt dem Vorhaben einen festen Namen, den Haiku nicht ersetzt. Den Knopf gibt es erst, wenn es eine Vorlage gibt. Einen Syntaxfehler lehnen Editor und Core mit Zeile und Spalte ab.',
  },
  cliVersion: {
    category: 'agent',
    section: 'Claude Code',
    label: 'Claude-Version',
    info: 'Die Version der Claude-Kommandozeile, die der Verwalter für seine Agenten startet. „Aktualisieren“ führt claude update aus. Laufende Agenten behalten ihre alte Version bis zu ihrem nächsten Start; ist die Datei dabei gesperrt, schlägt die Aktualisierung fehl — dann die Sessions pausieren und es erneut versuchen.',
  },
  selfReleaseMessages: {
    category: 'agent',
    section: 'Selbstfreigabe',
    label: 'Selbstfreigabe für Nachrichten',
    info: `Ein Agent schickt Nachrichten an andere Sessions des Vorhabens ohne Kasten. ${CHAIN_BRAKE_INFO}`,
  },
  selfReleaseTldr: {
    category: 'agent',
    section: 'Selbstfreigabe',
    label: 'Selbstfreigabe für TL;DR',
    info: 'Ein Agent liest das TL;DR einer anderen Session des Vorhabens ohne Kasten.',
  },
  selfReleaseTldrModel: {
    category: 'agent',
    section: 'Selbstfreigabe',
    label: 'Modell des TL;DR',
    info: 'Mit diesem Modell entsteht das TL;DR, das ein Agent über das Session-Werkzeug abruft.',
  },
  behaviorStyle: {
    category: 'behavior',
    section: 'Verhalten der Agenten',
    label: ruleOf('style').label,
    info: ruleOf('style').info,
  },
  behaviorVault: {
    category: 'behavior',
    section: 'Verhalten der Agenten',
    label: ruleOf('vault').label,
    info: ruleOf('vault').info,
  },
  behaviorTicket: {
    category: 'behavior',
    section: 'Verhalten der Agenten',
    label: ruleOf('ticket').label,
    info: ruleOf('ticket').info,
  },
  behaviorCommit: {
    category: 'behavior',
    section: 'Verhalten der Agenten',
    label: ruleOf('commit').label,
    info: ruleOf('commit').info,
  },
  behaviorPush: {
    category: 'behavior',
    section: 'Verhalten der Agenten',
    label: ruleOf('push').label,
    info: ruleOf('push').info,
  },
  behaviorLanguage: {
    category: 'behavior',
    section: 'Verhalten der Agenten',
    label: ruleOf('language').label,
    info: ruleOf('language').info,
  },
  guide: {
    category: 'behavior',
    section: 'Anleitung für Agenten',
    label: 'Anleitung',
    info: 'Die mitgelieferten Texte sind nur lesbar und gehören zur Version. Zum Kern und zu jedem Thema kannst du einen eigenen Text ergänzen, der angehängt wird. Der Agent holt die Themen mit verwalter_anleitung.',
  },
  systemPromptPreview: {
    category: 'behavior',
    section: 'Anleitung für Agenten',
    label: 'Vorschau',
    info: 'Der Systemprompt, den eine neue Session mit den globalen Einstellungen bekommt, Teil für Teil mit Herkunft.',
  },
  behaviorAgentTypes: {
    category: 'behavior',
    section: 'Weitere Ebenen',
    label: 'Je Agententyp',
    info: 'Ein Typ kann Regeln für seine Stationen setzen; „erben“ nimmt den Wert des Vorhabens, sonst den globalen.',
  },
  behaviorProjectSession: {
    category: 'behavior',
    section: 'Weitere Ebenen',
    label: 'Je Vorhaben und je Session',
    info: 'Die engere Ebene gewinnt: global, Vorhaben, Agententyp, Session. Eine laufende Session bekommt eine Änderung als Hinweis mit der nächsten Nachricht.',
  },
  userSkills: {
    category: 'skills',
    section: 'Skills',
    label: 'Benutzer-Skills',
    info: 'Skills aus deinem Benutzerordner stehen in jeder Session zur Verfügung.',
  },
  projectSkills: {
    category: 'skills',
    section: 'Skills',
    label: 'Projekt-Skills',
    info: 'Skills aus den .claude\\skills-Ordnern der Repositories einer Session. Welche gelten, hängt davon ab, welche Repositories die Session umfasst.',
  },
  environmentLinks: {
    category: 'skills',
    section: 'Umgebung',
    label: 'Verknüpfungen',
    info: 'Junctions und symbolische Links direkt unter ~\\.claude und direkt in dessen Unterordnern, deren Ziel nicht erreichbar ist.',
  },
  masterDir: {
    category: 'skills',
    section: 'Umgebung',
    label: 'Master-Ordner',
    info: 'Ordner mit den Originalen deiner Skills, Befehle, Ausgabestile und der Datei CLAUDE.md, z. B. auf einem synchronisierten Laufwerk. Erwartet mindestens einen der Unterordner skills, commands, output-styles oder die Datei CLAUDE.md.',
  },
  environmentMirror: {
    category: 'skills',
    section: 'Umgebung',
    label: 'Abgleich',
    info: 'Vergleicht Skills, Befehle, Ausgabestile und CLAUDE.md im Master-Ordner mit ~\\.claude nach Inhalt. Die Änderungszeit entscheidet nur, welche Seite neuer ist. „Spiegeln“ kopiert, was im Master neuer ist oder lokal fehlt, und löscht nie.',
    isShown: hasMasterDir,
  },
  appVersion: {
    category: 'app',
    section: 'Agenten Verwalter',
    label: 'Version',
    info: 'Die Version dieses Verwalters. „Erneut prüfen“ fragt die GitHub-Releases ab. Ein Update lädt die neue Datei, prüft ihre Prüfsumme und startet den Verwalter neu; laufende Agenten werden dabei unterbrochen.',
  },
  workspaces: {
    category: 'app',
    section: 'Ordner',
    label: 'Workspaces',
    info: 'Hier legt die App den Workspace jedes Vorhabens an: Arbeitsordner seiner Sessions und Ablage der Anhänge.',
  },
  artifactFolders: {
    category: 'app',
    section: 'Ordner',
    label: 'Ordner für Artefakte',
    info: 'Aus diesen Ordnern, etwa dem Vault, darf ein Agent mit artifact_show eine Datei zeigen, wenn er ihren absoluten Pfad nennt. Sie erscheint im Reiter Artefakte in der Gruppe „Extern“, nur lesend und kommentierbar. Ein Pfad außerhalb, auch über „..“ oder einen Symlink, wird abgelehnt; wer einen Ordner austrägt, nimmt damit auch dessen gezeigte Dateien zurück. Eingetragen wird der kanonische Pfad eines vorhandenen Ordners; fehlt er später, bleibt er in der Liste, bis du ihn entfernst. Gäste der Fernsteuerung sehen und kommentieren diese Dateien wie der Host, tragen aber selbst keine Ordner ein. Gilt für die ganze App.',
  },
  worktreeLocation: {
    category: 'app',
    section: 'Worktrees',
    label: 'Ablage der Worktrees',
    info: 'Wo ein neuer Worktree des Vorhabens liegt: im Repository unter .worktrees/<Branch> (Standard; der Haupt-Checkout bleibt sauber, weil .worktrees/ in .git/info/exclude steht, nicht in der .gitignore) oder neben dem Repository als <Repository>-wt-<Branch>. Die Wahl gilt nur für neue Worktrees: Bestehende bleiben, wo sie sind, und beide Formen werden erkannt.',
  },
  worktreeSetup: {
    category: 'app',
    section: 'Worktrees',
    label: 'Einrichten je Repository',
    info: 'Dieser Befehl läuft im neuen Worktree, bevor das Werkzeug oder der Dialog antwortet, ohne Shell und mit Wörtern wie bei Befehls-Stationen („…“ hält Leerraum zusammen), höchstens 15 Minuten. Scheitert er, bleibt der Worktree stehen, und der Fehler nennt Ordner, Exit und die letzten Zeilen der Ausgabe. Leer = kein Befehl. Gilt für Worktrees, die der Verwalter anlegt: per Werkzeug, aus dem Plan und im Dialog „Neuer Worktree“.',
  },
  worktreeMinNeed: {
    category: 'app',
    section: 'Worktrees',
    label: 'Mindestbedarf je Worktree',
    info: 'Untergrenze des Platzbedarfs je neuem Worktree, in GB (Standard 10). Geschätzt wird je Repository aus den letzten Worktrees (Mittel der letzten 5 gemessenen Größen, freigegebene eingeschlossen), mindestens dieser Wert. Reicht der freie Platz auf dem Dateisystem des Elternordners nicht, legt der Verwalter nichts an. 1 GB sind 10⁹ Byte. Erlaubt 1 bis 1000.',
  },
  worktreeWarnBelow: {
    category: 'app',
    section: 'Worktrees',
    label: 'Warnen unter … frei',
    info: 'Liegt der freie Platz eines Dateisystems der Repositories unter dieser Schwelle, erscheint im Postfach die Karte „Plattenplatz knapp“ mit einem Aufräumvorschlag. Laufendes läuft weiter. Erlaubt 1 bis 10000 GB, Standard 30.',
  },
  worktreeCheckMinutes: {
    category: 'app',
    section: 'Worktrees',
    label: 'Prüfen alle …',
    info: 'So oft prüft der Verwalter den freien Platz auf den Dateisystemen der Repositories nicht archivierter Vorhaben und misst die Größen der Worktrees nach. Erlaubt 1 bis 60 Minuten, Standard 5.',
  },
  worktreeBranch: {
    category: 'app',
    section: 'Worktrees',
    label: 'Branch beim Freigeben',
    info: 'Fest: Ein gemergter Branch (auch per Squash, erkannt an der Patch-ID) wird beim Freigeben lokal gelöscht; ein nur gepushter bleibt. Ein Worktree mit ungesicherter Arbeit wird nur nach deiner Bestätigung gelöscht; sein Branch bleibt.',
  },
  fileAccess: {
    category: 'app',
    section: 'Rechte',
    label: 'Dateizugriff',
    info: 'Ein Agent arbeitet im Workspace seines Vorhabens, in den Haupt-Checkouts von dessen Repositories (nur lesend) und in den Worktrees des Vorhabens — nicht im übrigen Benutzerverzeichnis.',
  },
  remoteEnabled: {
    category: 'app',
    section: 'Fernsteuerung',
    label: 'Gäste erlauben',
    info: 'Andere Instanzen im lokalen Netz können sich mit diesem Verwalter koppeln und Vorhaben übernehmen, die du freigibst. Wer steuert, führt über den Agenten Befehle mit deinen Rechten aus. Ohne den Schalter lauscht der Verwalter auf nichts.',
  },
  remotePort: {
    category: 'app',
    section: 'Fernsteuerung',
    label: 'Port',
    info: 'Auf diesem Port nimmt der Verwalter Verbindungen aus LAN und VPN an; eine Adresse außerhalb des lokalen Netzes trennt er ohne Antwort. Ein anderer Port trennt alle verbundenen Gäste.',
    isShown: isRemoteEnabled,
  },
  remoteStatus: {
    category: 'app',
    section: 'Fernsteuerung',
    label: 'Status',
    info: 'Unter diesen Adressen ist dieser Verwalter erreichbar. Der Fingerabdruck gehört zu seinem Zertifikat; der Gast prüft ihn beim Verbinden. „Einladung erstellen“ liefert den Text für den Gast, der Adresse, Fingerabdruck und ein Einmal-Geheimnis enthält und zehn Minuten und einmal gilt.',
    isShown: isRemoteListening,
  },
  remoteDevices: {
    category: 'app',
    section: 'Fernsteuerung',
    label: 'Gekoppelte Geräte',
    info: 'Geräte, die sich mit einer Einladung gekoppelt haben und sich seither selbst anmelden. „Sperren“ trennt das Gerät sofort, beendet seine Übernahmen und macht sein Token ungültig; koppeln kann es sich nur mit einer neuen Einladung.',
    isShown: isRemoteListening,
  },
  remoteHosts: {
    category: 'app',
    section: 'Fernsteuerung',
    label: 'Verbundene Hosts',
    info: 'Hosts, mit denen dieses Gerät gekoppelt ist. „Trennen“ beendet die Verbindung bis zum nächsten Start der App und behält die Kopplung. „Vergessen“ löscht die Kopplung; ein neuer Host braucht dann wieder eine Einladung.',
    isShown: hasRemoteHosts,
  },
  remoteConnect: {
    category: 'app',
    section: 'Fernsteuerung',
    label: 'Mit einem Host verbinden',
    info: 'Die Einladung erstellst du am Host unter Einstellungen › App › Fernsteuerung. Sie gilt zehn Minuten und einmal; ist die Adresse darin nicht die richtige, ändere sie im Text. Der Name dieses Geräts steht am Host in der Geräteliste und an deinen Nachrichten. Ein Gast kann mit mehreren Hosts zugleich verbunden sein.',
  },
} satisfies Record<string, EntryData>;

export type SettingId = keyof typeof ENTRY_DATA;

export interface SettingEntry extends EntryData {
  id: SettingId;
}

export interface SettingGroup {
  category: SettingsCategoryId;
  section: string;
  entries: SettingEntry[];
}

const ENTRY_IDS = Object.keys(ENTRY_DATA) as SettingId[];

export function settingEntry(id: SettingId): SettingEntry {
  const data: EntryData = ENTRY_DATA[id];
  return { id, ...data };
}

/** Die Zeilen, die für diese Einstellungen gelten, in Anzeigereihenfolge. */
export function shownEntries(settings: Settings, facts: ShownFacts): SettingEntry[] {
  return ENTRY_IDS.map((id: SettingId) => settingEntry(id)).filter(
    (entry: SettingEntry) => entry.isShown === undefined || entry.isShown(settings, facts),
  );
}

/** Fasst aufeinanderfolgende Einträge mit gleicher Kategorie und gleichem Abschnitt zusammen. */
export function groupEntries(entries: readonly SettingEntry[]): SettingGroup[] {
  const groups: SettingGroup[] = [];
  for (const entry of entries) {
    const last: SettingGroup | undefined = groups[groups.length - 1];
    if (last !== undefined && last.category === entry.category && last.section === entry.section) {
      last.entries.push(entry);
    } else {
      groups.push({ category: entry.category, section: entry.section, entries: [entry] });
    }
  }
  return groups;
}

export function categoryLabel(id: SettingsCategoryId): string {
  const category: SettingsCategory | undefined = SETTINGS_CATEGORIES.find(
    (candidate: SettingsCategory) => candidate.id === id,
  );
  return category?.label ?? id;
}

/** Beim Öffnen: die erste Kategorie mit Punkt, sonst die zuletzt gewählte, sonst Allgemein. */
export function initialCategory(
  attention: Partial<Record<SettingsCategoryId, SettingsAttention>>,
  last: SettingsCategoryId | null,
): SettingsCategoryId {
  const flagged: SettingsCategory | undefined = SETTINGS_CATEGORIES.find(
    (category: SettingsCategory) => attention[category.id] !== undefined,
  );
  if (flagged !== undefined) {
    return flagged.id;
  }
  return last ?? 'general';
}
