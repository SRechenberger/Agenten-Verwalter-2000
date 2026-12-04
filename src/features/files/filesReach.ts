// Reichweite der Ansicht „Dateien“: Einträge des Wählers, Standard je Ort und Auflösung in Reichweite des Kerns
// plus Session, über die er liest (ADR 090). Rein und ohne Laufzeit-Importe, damit `filesReach.selftest.ts` es
// unter Node prüfen kann.
import type { ChangesReach } from '../../lib/bindings/ChangesReach.ts';

/** Wo die Ansicht steht: in einer Session, in der Übersicht des Vorhabens oder in einer Umsetzung. */
export type FilesPlace = 'session' | 'overview' | 'implementation';

/** Gewählte Reichweite. Die Wahl gilt je Ansicht und wird nicht gespeichert. */
export type ReachChoice =
  { kind: 'project' } | { kind: 'implementation'; id: string } | { kind: 'session'; id: string };

export interface ReachSession {
  id: string;
  number: number;
  name: string;
}

export interface ReachImplementation {
  id: string;
  name: string;
  /** Session, über die der Core die Umsetzung findet (`implementationAnchor`); `null` ohne Repository. */
  anchorId: string | null;
}

export interface ReachContext {
  place: FilesPlace;
  /** Session, über die die Ansicht standardmäßig liest: die der Session, die neueste der Übersicht, der Anker der
   *  Umsetzung. */
  baseId: string;
  /** Die Umsetzung des Ortes `implementation`, sonst `null`. */
  implementationId: string | null;
  /** Sessions mit Repository, aufsteigend nach Nummer. */
  sessions: readonly ReachSession[];
  implementations: readonly ReachImplementation[];
}

export type ReachGroup = 'Vorhaben' | 'Umsetzungen' | 'Sessions';

export interface ReachOption {
  choice: ReachChoice;
  group: ReachGroup;
  label: string;
  /** Der Standard dieses Ortes. */
  isDefault: boolean;
}

/** Wessen Änderungen der Core liefert und über welche Session er sie liest. */
export interface ReachTarget {
  reach: ChangesReach;
  anchorId: string;
}

/** Standard je Ort: Session → diese Session, Übersicht → ganzes Vorhaben, Umsetzung → diese Umsetzung. */
export function defaultChoice(context: ReachContext): ReachChoice {
  if (context.place === 'overview') {
    return { kind: 'project' };
  }
  if (context.place === 'implementation' && context.implementationId !== null) {
    return { kind: 'implementation', id: context.implementationId };
  }
  return { kind: 'session', id: context.baseId };
}

export function sameChoice(first: ReachChoice, second: ReachChoice): boolean {
  if (first.kind === 'project' || second.kind === 'project') {
    return first.kind === second.kind;
  }
  return first.kind === second.kind && first.id === second.id;
}

function isOffered(choice: ReachChoice, context: ReachContext): boolean {
  switch (choice.kind) {
    case 'project':
      return true;
    case 'implementation':
      return context.implementations.some(
        (implementation: ReachImplementation) =>
          implementation.id === choice.id && implementation.anchorId !== null,
      );
    case 'session':
      return context.sessions.some((session: ReachSession) => session.id === choice.id);
  }
}

/** Die gespeicherte Wahl, solange es ihr Ziel noch gibt, sonst der Standard des Ortes. */
export function effectiveChoice(stored: ReachChoice | null, context: ReachContext): ReachChoice {
  return stored !== null && isOffered(stored, context) ? stored : defaultChoice(context);
}

/** Einträge des Wählers: „Ganzes Vorhaben“, je Umsetzung mit Anker, je Session mit Repository (jüngste zuerst). */
export function reachOptions(context: ReachContext): ReachOption[] {
  const standard: ReachChoice = defaultChoice(context);
  const make = (choice: ReachChoice, group: ReachGroup): ReachOption => ({
    choice,
    group,
    label: choiceLabel(choice, context),
    isDefault: sameChoice(choice, standard),
  });
  return [
    make({ kind: 'project' }, 'Vorhaben'),
    ...context.implementations
      .filter((implementation: ReachImplementation) => implementation.anchorId !== null)
      .map((implementation: ReachImplementation) =>
        make({ kind: 'implementation', id: implementation.id }, 'Umsetzungen'),
      ),
    ...[...context.sessions]
      .reverse()
      .map((session: ReachSession) => make({ kind: 'session', id: session.id }, 'Sessions')),
  ];
}

/** Beschriftung des Eintrags und der Schaltfläche; in der Session heißt die eigene „Diese Session“. */
export function choiceLabel(choice: ReachChoice, context: ReachContext): string {
  switch (choice.kind) {
    case 'project':
      return 'Ganzes Vorhaben';
    case 'implementation': {
      const name: string =
        context.implementations.find(
          (implementation: ReachImplementation) => implementation.id === choice.id,
        )?.name ?? '';
      return `Umsetzung · ${name}`;
    }
    case 'session': {
      const session: ReachSession | undefined = context.sessions.find(
        (candidate: ReachSession) => candidate.id === choice.id,
      );
      if (session === undefined) {
        return 'Session';
      }
      return context.place === 'session' && choice.id === context.baseId
        ? `Diese Session · #${String(session.number)}`
        : `#${String(session.number)} ${session.name}`;
    }
  }
}

/** Reichweite und Session des Kerns für eine Wahl, die `effectiveChoice` schon geprüft hat. */
export function resolveReach(choice: ReachChoice, context: ReachContext): ReachTarget {
  switch (choice.kind) {
    case 'project':
      return { reach: 'project', anchorId: context.baseId };
    case 'implementation': {
      const anchorId: string | null =
        context.implementations.find(
          (implementation: ReachImplementation) => implementation.id === choice.id,
        )?.anchorId ?? null;
      return { reach: 'implementation', anchorId: anchorId ?? context.baseId };
    }
    case 'session':
      return { reach: 'session', anchorId: choice.id };
  }
}

/** Schlüssel für Ladevorgänge und Auswahl: ändert sich mit Reichweite und Session. */
export function reachKey(target: ReachTarget): string {
  return `${target.reach}:${target.anchorId}`;
}
