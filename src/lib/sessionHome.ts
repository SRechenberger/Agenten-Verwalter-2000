/** Wem eine Session oder Umsetzung gehört (ADR 084): ihrem Vorhaben, sonst ihrem Sprint; genau eines ist
 *  gesetzt. Schlüssel für das, was alle Sessions dort teilen (Workspace, Artefakte, Hinweise). */
export function homeIdOf(owner: {
  readonly projectId: string | null;
  readonly sprintId: string | null;
}): string {
  return owner.projectId ?? owner.sprintId ?? '';
}
