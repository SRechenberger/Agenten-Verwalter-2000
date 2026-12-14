import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { useMemo, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import { ModeMenu } from '@/components/ModeMenu';
import { ModelMenu } from '@/components/ModelMenu';
import { ProviderMark } from '@/components/ProviderMark';
import { ResizeHandle } from '@/components/ResizeHandle';
import { Switch } from '@/components/Switch';
import {
  BehaviorAgentTypesRow,
  BehaviorProjectSessionRow,
  BehaviorRuleRow,
  GuideRow,
  SystemPromptPreviewRow,
} from '@/features/behavior/BehaviorRows';
import { AccountRow } from '@/features/account/AccountRow';
import { AgentTypesRow } from '@/features/agenttypes/AgentTypesRow';
import { endpointDetail } from '@/features/endpoints/endpointTexts';
import { EndpointsRow } from '@/features/endpoints/EndpointsRow';
import { PromptTemplatesRow } from '@/features/prompttemplates/PromptTemplatesRow';
import { runningSessionCount } from '@/features/appupdate/appUpdateTexts';
import { AppVersionRow } from '@/features/appupdate/AppVersionRow';
import { CodexAccountRow } from '@/features/codexaccount/CodexAccountRow';
import { CliVersionRow } from '@/features/cliupdate/CliVersionRow';
import {
  codexEfforts,
  codexModelLabel,
  codexModelOptions,
  selectedCodexModel,
} from '@/features/codex/codexModels';
import { useCodexModels } from '@/features/codex/useCodexModels';
import { EnvironmentLinksRow } from '@/features/environment/EnvironmentLinksRow';
import { EnvironmentMirrorRow } from '@/features/environment/EnvironmentMirrorRow';
import { MasterDirRow } from '@/features/environment/MasterDirRow';
import { useEnvironmentCheck } from '@/features/environment/useEnvironment';
import { SoundThemesRow } from '@/features/skins/SoundThemesRow';
import { ThemesRow } from '@/features/skins/ThemesRow';
import { RemoteConnectRow } from '@/features/remote/RemoteConnectRow';
import { RemoteDevicesRow } from '@/features/remote/RemoteDevicesRow';
import { RemoteEnabledRow } from '@/features/remote/RemoteEnabledRow';
import { RemoteHostsRow } from '@/features/remote/RemoteHostsRow';
import { RemotePortRow } from '@/features/remote/RemotePortRow';
import { RemoteStatusRow } from '@/features/remote/RemoteStatusRow';
import { useKnownRepositories } from '@/features/repositories/useKnownRepositories';
import { ColorSchemeSegment } from '@/features/settings/ColorSchemeSegment';
import { SoundKindsRow, SoundVolumeRow } from '@/features/settings/SoundRows';
import { ReaderPlacementSegment } from '@/features/settings/ReaderPlacementSegment';
import { MasterQueueSegment } from '@/features/settings/MasterQueueSegment';
import { NotePlacementSegment } from '@/features/settings/NotePlacementSegment';
import { TerminalPlacementSegment } from '@/features/settings/TerminalPlacementSegment';
import { ArtifactFoldersRow } from '@/features/settings/ArtifactFoldersRow';
import { CommandProgramsRow } from '@/features/settings/CommandProgramsRow';
import { MasterCompactRow } from '@/features/settings/MasterCompactRow';
import { MasterWarmRow } from '@/features/settings/MasterWarmRow';
import { WorktreeLocationSegment } from '@/features/settings/WorktreeLocationSegment';
import { WorktreeNumberRow } from '@/features/settings/WorktreeNumberRow';
import { WorktreeSetupRow } from '@/features/settings/WorktreeSetupRow';
import { MaxAgentsRow } from '@/features/settings/MaxAgentsRow';
import { OperatingModeSegment } from '@/features/settings/OperatingModeSegment';
import { SelectButton } from '@/features/settings/SelectButton';
import { SelfReleaseRow } from '@/features/settings/SelfReleaseSettings';
import type { SelfReleaseRowId } from '@/features/settings/SelfReleaseSettings';
import { SettingRow } from '@/features/settings/SettingRow';
import { SettingsNav } from '@/features/settings/SettingsNav';
import { SettingsSearchContext } from '@/features/settings/SettingsSearchContext';
import { SettingsSearchField } from '@/features/settings/SettingsSearchField';
import {
  categoryLabel,
  groupEntries,
  initialCategory,
  shownEntries,
} from '@/features/settings/settingsCatalog';
import { countByCategory, searchEntries, searchTerms } from '@/features/settings/settingsSearch';
import type {
  SettingEntry,
  SettingGroup,
  SettingId,
  SettingsCategoryId,
  ShownFacts,
} from '@/features/settings/settingsCatalog';
import { useCategoryAttention } from '@/features/settings/useCategoryAttention';
import { useSettingsUpdate } from '@/features/settings/useSettingsUpdate';
import type { CodexModel } from '@/lib/bindings/CodexModel';
import type { Effort } from '@/lib/bindings/Effort';
import type { Endpoint } from '@/lib/bindings/Endpoint';
import type { EndpointChoice } from '@/lib/bindings/EndpointChoice';
import type { KnownRepository } from '@/lib/bindings/KnownRepository';
import type { Mode } from '@/lib/bindings/Mode';
import type { ModelId } from '@/lib/bindings/ModelId';
import type { OperatingMode } from '@/lib/bindings/OperatingMode';
import type { SelfRelease } from '@/lib/bindings/SelfRelease';
import type { SessionSummary } from '@/lib/bindings/SessionSummary';
import type { Settings } from '@/lib/bindings/Settings';
import type { SettingsOverview } from '@/lib/bindings/SettingsOverview';
import { commandErrorText } from '@/lib/errors';
import { usePanelWidth } from '@/lib/usePanelWidth';
import { effortLabel, MODEL_OPTIONS, modeOption, modelName } from '@/lib/labels';
import { endpointModelLabel, endpointOf, offeredEndpoints } from '@/lib/provider';
import { useRemoteStore } from '@/stores/remote';
import { useSettingsStore } from '@/stores/settings';
import { useSettingsNavStore } from '@/stores/settingsNav';
import './SettingsView.css';

const NO_CODEX_MODELS: readonly CodexModel[] = [];

type OpenMenu = 'model' | 'mode' | 'defaultEndpoint' | 'selfReleaseModel' | null;

const NO_DEFAULT_ENDPOINT_LABEL = 'keiner — Betriebsart';
const NO_DEFAULT_ENDPOINT_ID = 'none';
const BEHAVIOR_NOTE =
  'Gilt für neue Sessions. Vorhaben, Agententyp und Session können abweichen; die engere Ebene gewinnt.';

interface SettingsViewProps {
  /** Alle Sessions; ein Update des Verwalters unterbricht die laufenden. */
  sessions: readonly SessionSummary[];
  overview: SettingsOverview | null;
  loadError: string | null;
  onReload: () => void;
}

export function SettingsView({
  sessions,
  overview,
  loadError,
  onReload,
}: SettingsViewProps): ReactElement {
  const [openMenu, setOpenMenu] = useState<OpenMenu>(null);
  const [revealError, setRevealError] = useState<string | null>(null);
  const [isSavingSelfRelease, setIsSavingSelfRelease] = useState<boolean>(false);
  const storedSettings: Settings | null = useSettingsStore((state) => state.settings);
  const storedCategory: SettingsCategoryId | null = useSettingsNavStore((state) => state.category);
  const setStoredCategory = useSettingsNavStore((state) => state.setCategory);
  // Die Seite wird bei jedem Öffnen der Einstellungen eingehängt: das ist das Prüfen beim Öffnen.
  useEnvironmentCheck();
  const attention = useCategoryAttention();
  const [category, setCategory] = useState<SettingsCategoryId>(() =>
    initialCategory(attention, storedCategory),
  );
  const [query, setQuery] = useState<string>('');
  const navWidth = usePanelWidth('settingsNav');
  const contentRef = useRef<HTMLDivElement>(null);
  const { repositories, isLoading: areRepositoriesLoading } = useKnownRepositories();
  const { save, error: saveError } = useSettingsUpdate();
  const remoteError: string | null = useRemoteStore((state) => state.syncError);
  const remoteServer = useRemoteStore((state) => state.server);
  const hasRemoteHosts: boolean = useRemoteStore((state) => state.hosts.length > 0);
  const endpointList: Endpoint[] = useSettingsStore((state) => state.endpoints);
  const menuEndpoints: Endpoint[] = offeredEndpoints(endpointList);
  const facts: ShownFacts = {
    remoteEnabled: remoteServer?.enabled === true,
    remoteListening: remoteServer?.listening === true,
    hasRemoteHosts,
    hasEndpointModels: menuEndpoints.length > 0,
  };

  const settings: Settings | null = storedSettings ?? overview?.settings ?? null;
  const codexModels = useCodexModels(settings?.operatingMode === 'codex');
  const terms: string[] = useMemo(() => searchTerms(query), [query]);
  const isSearching: boolean = terms.length > 0;
  const hits: SettingEntry[] = searchEntries(
    settings === null ? [] : shownEntries(settings, facts),
    terms,
  );
  const hitIds: ReadonlySet<SettingId> = new Set(hits.map((entry: SettingEntry) => entry.id));
  // Vor dem Laden gibt es keine Zeilen, die ein Ergebnis tragen könnten.
  const isShowingHits: boolean = isSearching && settings !== null && overview !== null;

  function toggleMenu(menu: Exclude<OpenMenu, null>): void {
    setOpenMenu(openMenu === menu ? null : menu);
  }

  function closeMenu(): void {
    setOpenMenu(null);
  }

  function changeQuery(value: string): void {
    closeMenu();
    setQuery(value);
    contentRef.current?.scrollTo({ top: 0 });
  }

  function selectCategory(next: SettingsCategoryId): void {
    // Die Menüs zeichnen per Portal in den body und blieben sonst über einer ausgeblendeten Zeile stehen.
    closeMenu();
    setQuery('');
    setCategory(next);
    setStoredCategory(next);
    contentRef.current?.scrollTo({ top: 0 });
  }

  function reveal(path: string): void {
    setRevealError(null);
    revealItemInDir(path).catch((reason: unknown) => {
      console.error('Explorer nicht geöffnet', reason);
      setRevealError(`Explorer nicht geöffnet: ${commandErrorText(reason)}`);
    });
  }

  function saveOperatingMode(operatingMode: OperatingMode): void {
    closeMenu();
    save({ kind: 'operatingMode', value: operatingMode }).catch(() => undefined);
  }

  function saveDefaultEndpoint(value: EndpointChoice | null): void {
    closeMenu();
    save({ kind: 'defaultEndpoint', value }).catch(() => undefined);
  }

  /** „Name/Modell“ der Wahl; ein unbekannter Endpunkt zeigt nur das Modell. */
  function defaultEndpointLabel(choice: EndpointChoice | null): string {
    if (choice === null) {
      return NO_DEFAULT_ENDPOINT_LABEL;
    }
    const endpoint: Endpoint | null = endpointOf(endpointList, choice);
    return endpoint === null ? choice.model : endpointModelLabel(endpoint.name, choice.model);
  }

  /** Die Anbieter-Marke der Wahl wie in Leiste und Kopf; ohne Wahl oder bei einem unbekannten Endpunkt der Text. */
  function defaultEndpointMark(choice: EndpointChoice | null): ReactElement | undefined {
    const endpoint: Endpoint | null = choice === null ? null : endpointOf(endpointList, choice);
    return choice === null || endpoint === null ? undefined : (
      <ProviderMark
        provider="endpoint"
        name={endpoint.name}
        model={choice.model}
        detail={endpointDetail(endpoint)}
      />
    );
  }

  function saveDefaultModel(model: ModelId): void {
    save({ kind: 'defaultModel', value: model }).catch(() => undefined);
  }

  function saveDefaultCodexModel(model: string): void {
    save({ kind: 'defaultCodexModel', value: model }).catch(() => undefined);
  }

  function saveDefaultMode(mode: Mode, effort: Effort): void {
    save({ kind: 'defaultMode', mode, effort }).catch(() => undefined);
  }

  function saveDefaultSelfRelease(next: SelfRelease): void {
    // Jede Zeile schreibt den ganzen Wert: Bis das Speichern durch ist, sind alle vier gesperrt.
    setIsSavingSelfRelease(true);
    save({ kind: 'defaultSelfRelease', value: next })
      .catch(() => undefined)
      .finally(() => {
        setIsSavingSelfRelease(false);
      });
  }

  function renderSelfReleaseRow(id: SelfReleaseRowId, current: Settings): ReactElement {
    return (
      <SelfReleaseRow
        id={id}
        value={current.defaultSelfRelease}
        disabled={isSavingSelfRelease}
        onChange={saveDefaultSelfRelease}
        isModelMenuOpen={openMenu === 'selfReleaseModel'}
        onToggleModelMenu={(): void => {
          toggleMenu('selfReleaseModel');
        }}
        onCloseModelMenu={closeMenu}
        modelNote="Gilt für neue Vorhaben."
      />
    );
  }

  function projectSkillsText(): string {
    if (areRepositoriesLoading) {
      return '…';
    }
    const withSkills: KnownRepository[] = repositories.filter(
      (repository: KnownRepository) => !repository.isMissing && repository.skillCount > 0,
    );
    if (withSkills.length === 0) {
      return 'Keine Repository-Skills';
    }
    return withSkills
      .map((repository: KnownRepository) => `${repository.name} ${String(repository.skillCount)}`)
      .join(' · ');
  }

  function renderRevealButton(path: string): ReactElement {
    return (
      <button
        type="button"
        className="settings-view__button"
        onClick={(): void => {
          reveal(path);
        }}
      >
        Im Explorer zeigen
      </button>
    );
  }

  function renderErrors(): ReactElement | null {
    const sentences: string[] = [];
    if (loadError !== null) {
      sentences.push(`Einstellungen nicht ladbar: ${loadError}`);
    }
    if (saveError !== null) {
      sentences.push(`Nicht gespeichert: ${saveError}`);
    }
    if (remoteError !== null) {
      sentences.push(remoteError);
    }
    if (revealError !== null) {
      sentences.push(revealError);
    }
    if (sentences.length === 0) {
      return null;
    }
    return (
      <div className="settings-view__errors" role="alert">
        {sentences.map((sentence: string) => (
          <p key={sentence} className="settings-view__error">
            {sentence}
          </p>
        ))}
        {loadError !== null && (
          <button type="button" className="settings-view__button" onClick={onReload}>
            Erneut laden
          </button>
        )}
      </div>
    );
  }

  /** Das Bedienelement einer Zeile; Name und ⓘ-Text stehen im Katalog. */
  function renderRow(id: SettingId, current: Settings, loaded: SettingsOverview): ReactElement {
    const currentMode = modeOption(current.defaultMode);
    const isCodex: boolean = current.operatingMode === 'codex';
    const codexList: readonly CodexModel[] = codexModels.models?.models ?? NO_CODEX_MODELS;
    const defaultCodexModel: CodexModel | null = selectedCodexModel(
      codexList,
      current.defaultCodexModel,
    );
    const codexEmptyText: string =
      codexModels.models === null
        ? 'Modelle werden geladen …'
        : (codexModels.models.error ?? 'Keine Modelle verfügbar.');
    switch (id) {
      case 'claudeAccount':
        return <AccountRow />;
      case 'codexAccount':
        return <CodexAccountRow />;
      case 'colorScheme':
        return (
          <SettingRow id={id}>
            <ColorSchemeSegment
              value={current.colorScheme}
              onChange={(scheme): void => {
                save({ kind: 'colorScheme', value: scheme }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'themes':
        return <ThemesRow settings={current} save={save} />;
      case 'terminalPlacement':
        return (
          <SettingRow id={id}>
            <TerminalPlacementSegment
              value={current.terminalPlacement}
              onChange={(placement): void => {
                save({ kind: 'terminalPlacement', value: placement }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'notePlacement':
        return (
          <SettingRow id={id}>
            <NotePlacementSegment
              value={current.notePlacement}
              onChange={(placement): void => {
                save({ kind: 'notePlacement', value: placement }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'dashboardReaderPlacement':
        return (
          <SettingRow id={id}>
            <ReaderPlacementSegment
              value={current.dashboardReaderPlacement}
              onChange={(placement): void => {
                save({ kind: 'dashboardReaderPlacement', value: placement }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'activityPlacement':
        return (
          <SettingRow id={id}>
            <ReaderPlacementSegment
              target="activity"
              value={current.activityPlacement}
              onChange={(placement): void => {
                save({ kind: 'activityPlacement', value: placement }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'sounds':
        return (
          <SettingRow id={id}>
            <Switch
              checked={current.sounds.enabled}
              label="Töne"
              onChange={(checked: boolean): void => {
                save({ kind: 'sounds', value: { ...current.sounds, enabled: checked } }).catch(
                  () => undefined,
                );
              }}
            />
          </SettingRow>
        );
      case 'soundVolume':
        return <SoundVolumeRow sounds={current.sounds} save={save} />;
      case 'soundThemes':
        return <SoundThemesRow settings={current} save={save} />;
      case 'soundKinds':
        return <SoundKindsRow sounds={current.sounds} save={save} />;
      case 'operatingMode':
        return (
          <SettingRow id={id}>
            <OperatingModeSegment value={current.operatingMode} onChange={saveOperatingMode} />
          </SettingRow>
        );
      case 'defaultModel':
        return (
          <SettingRow id={id}>
            <SelectButton
              label="Standardmodell"
              value={
                isCodex
                  ? codexModelLabel(codexList, current.defaultCodexModel)
                  : modelName(current.defaultModel)
              }
              isOpen={openMenu === 'model'}
              onToggle={(): void => {
                toggleMenu('model');
              }}
            >
              {isCodex ? (
                <ModelMenu
                  options={codexModelOptions(codexList)}
                  value={defaultCodexModel?.id ?? ''}
                  onChange={saveDefaultCodexModel}
                  onClose={closeMenu}
                  placement="below"
                  title="Modell für neue Sessions"
                  note="Gilt ab der nächsten neuen Session."
                  emptyText={codexEmptyText}
                />
              ) : (
                <ModelMenu
                  options={MODEL_OPTIONS}
                  value={current.defaultModel}
                  onChange={saveDefaultModel}
                  onClose={closeMenu}
                  placement="below"
                  title="Modell für neue Sessions"
                  note="Gilt ab der nächsten neuen Session."
                />
              )}
            </SelectButton>
          </SettingRow>
        );
      case 'defaultEndpoint':
        return (
          <SettingRow id={id}>
            <SelectButton
              label="Standard-Endpunkt"
              value={defaultEndpointLabel(current.defaultEndpoint)}
              mark={defaultEndpointMark(current.defaultEndpoint)}
              isOpen={openMenu === 'defaultEndpoint'}
              onToggle={(): void => {
                toggleMenu('defaultEndpoint');
              }}
            >
              <ModelMenu
                options={[
                  {
                    id: NO_DEFAULT_ENDPOINT_ID,
                    name: NO_DEFAULT_ENDPOINT_LABEL,
                    hint: 'Neue Sessions laufen mit Claude oder Codex nach der Betriebsart.',
                  },
                ]}
                value={NO_DEFAULT_ENDPOINT_ID}
                onChange={(): void => {
                  saveDefaultEndpoint(null);
                }}
                onClose={closeMenu}
                placement="below"
                title="Endpunkt-Modell für neue Sessions"
                note="Gilt ab der nächsten neuen Session; nur Modelle mit Werkzeugen."
                endpoints={{
                  endpoints: menuEndpoints,
                  value: current.defaultEndpoint,
                  onChange: saveDefaultEndpoint,
                }}
              />
            </SelectButton>
          </SettingRow>
        );
      case 'defaultMode':
        return (
          <SettingRow id={id}>
            <SelectButton
              label="Standard-Modus"
              value={`${currentMode.label} · Denkaufwand ${effortLabel(current.defaultEffort)}`}
              isOpen={openMenu === 'mode'}
              onToggle={(): void => {
                toggleMenu('mode');
              }}
            >
              <ModeMenu
                mode={current.defaultMode}
                effort={current.defaultEffort}
                onModeChange={(mode: Mode): void => {
                  saveDefaultMode(mode, current.defaultEffort);
                }}
                onEffortChange={(effort: Effort): void => {
                  saveDefaultMode(current.defaultMode, effort);
                }}
                onClose={closeMenu}
                placement="below"
                align="start"
                efforts={isCodex ? codexEfforts(defaultCodexModel) : undefined}
              />
            </SelectButton>
          </SettingRow>
        );
      case 'markUnsourced':
        return (
          <SettingRow id={id}>
            <Switch
              checked={current.markUnsourced}
              label="markieren"
              onChange={(checked: boolean): void => {
                save({ kind: 'markUnsourced', value: checked }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'defaultAutoResume':
        return (
          <SettingRow id={id}>
            <Switch
              checked={current.defaultAutoResume}
              label="Automatisch fortsetzen"
              onChange={(checked: boolean): void => {
                save({ kind: 'defaultAutoResume', value: checked }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'masterCompactTokens':
        return <MasterCompactRow value={current.masterCompactTokens} save={save} />;
      case 'masterWarmHours':
        return <MasterWarmRow value={current.masterWarmHours} save={save} />;
      case 'artifactFolders':
        return <ArtifactFoldersRow value={current.artifactFolders} save={save} />;
      case 'commandPrograms':
        return <CommandProgramsRow value={current.commandPrograms} save={save} />;
      case 'maxAgents':
        return <MaxAgentsRow value={current.maxAgents} save={save} />;
      case 'masterQueue':
        return (
          <SettingRow id={id}>
            <MasterQueueSegment
              value={current.masterQueue}
              onChange={(value): void => {
                save({ kind: 'masterQueue', value }).catch(() => undefined);
              }}
            />
          </SettingRow>
        );
      case 'maxAgentsClaude':
        return <MaxAgentsRow field="maxAgentsClaude" value={current.maxAgentsClaude} save={save} />;
      case 'maxAgentsCodex':
        return <MaxAgentsRow field="maxAgentsCodex" value={current.maxAgentsCodex} save={save} />;
      case 'quotaHoldPercent':
        return (
          <MaxAgentsRow field="quotaHoldPercent" value={current.quotaHoldPercent} save={save} />
        );
      case 'endpoints':
        return <EndpointsRow />;
      case 'agentTypes':
        return <AgentTypesRow operatingMode={current.operatingMode} />;
      case 'promptTemplates':
        return <PromptTemplatesRow />;
      case 'cliVersion':
        return <CliVersionRow />;
      case 'selfReleaseMessages':
        return (
          <>
            <p className="settings-view__note">
              Diese Werte gelten für neue Vorhaben; bestehende behalten ihre eigenen in der
              Übersicht.
            </p>
            {renderSelfReleaseRow(id, current)}
          </>
        );
      case 'selfReleaseTldr':
      case 'selfReleaseTldrModel':
        return renderSelfReleaseRow(id, current);
      case 'behaviorStyle':
      case 'behaviorVault':
      case 'behaviorTicket':
      case 'behaviorCommit':
      case 'behaviorPush':
      case 'behaviorLanguage':
        return <BehaviorRuleRow id={id} settings={current} save={save} />;
      case 'guide':
        return <GuideRow settings={current} />;
      case 'systemPromptPreview':
        return <SystemPromptPreviewRow />;
      case 'behaviorAgentTypes':
        return (
          <BehaviorAgentTypesRow
            onOpenAgentTypes={(): void => {
              selectCategory('agent');
            }}
          />
        );
      case 'behaviorProjectSession':
        return <BehaviorProjectSessionRow />;
      case 'userSkills':
        return (
          <SettingRow id={id}>
            <span className="settings-view__path-text">
              <span className="settings-view__path" title={loaded.userSkillsDir}>
                {loaded.userSkillsDir}
              </span>
              <span className="settings-view__extra">{skillCountLabel(loaded.userSkillCount)}</span>
            </span>
            {renderRevealButton(loaded.userSkillsDir)}
          </SettingRow>
        );
      case 'projectSkills':
        return (
          <SettingRow id={id}>
            <span className="settings-view__path-text">
              <span className="settings-view__plain">{projectSkillsText()}</span>
              {!areRepositoriesLoading && hasProjectSkills(repositories) && (
                <span className="settings-view__extra">je Repository</span>
              )}
            </span>
          </SettingRow>
        );
      case 'environmentLinks':
        return <EnvironmentLinksRow />;
      case 'masterDir':
        return (
          <MasterDirRow
            masterDir={current.masterDir}
            onSave={(value: string | null): Promise<boolean> => save({ kind: 'masterDir', value })}
          />
        );
      case 'environmentMirror':
        return <EnvironmentMirrorRow />;
      case 'appVersion':
        return <AppVersionRow runningSessions={runningSessionCount(sessions)} />;
      case 'workspaces':
        return (
          <SettingRow id={id}>
            <span className="settings-view__path-text">
              <span className="settings-view__path" title={loaded.workspacesDir}>
                {loaded.workspacesDir}
              </span>
            </span>
            {renderRevealButton(loaded.workspacesDir)}
          </SettingRow>
        );
      case 'worktreeLocation':
        return (
          <>
            <SettingRow id={id}>
              <WorktreeLocationSegment
                value={current.worktreeLocation}
                onChange={(location): void => {
                  save({ kind: 'worktreeLocation', value: location }).catch(() => undefined);
                }}
              />
            </SettingRow>
            <p className="settings-view__note">
              Gilt für neue Worktrees; bestehende bleiben, wo sie sind. Beide Formen werden erkannt.
            </p>
          </>
        );
      case 'worktreeSetup':
        return <WorktreeSetupRow value={current.worktreeSetup} save={save} />;
      case 'worktreeMinNeed':
        return (
          <WorktreeNumberRow
            field="worktreeMinNeedGb"
            value={current.worktreeMinNeedGb}
            save={save}
          />
        );
      case 'worktreeWarnBelow':
        return (
          <WorktreeNumberRow
            field="worktreeWarnBelowGb"
            value={current.worktreeWarnBelowGb}
            save={save}
          />
        );
      case 'worktreeCheckMinutes':
        return (
          <WorktreeNumberRow
            field="worktreeCheckMinutes"
            value={current.worktreeCheckMinutes}
            save={save}
          />
        );
      case 'worktreeBranch':
        return (
          <SettingRow id={id}>
            <span className="settings-view__plain">gemergt → löschen · nur gepusht → behalten</span>
          </SettingRow>
        );
      case 'fileAccess':
        return (
          <SettingRow id={id}>
            <span className="settings-view__plain">Workspace und Repositories des Vorhabens</span>
          </SettingRow>
        );
      case 'remoteEnabled':
        return <RemoteEnabledRow />;
      case 'remotePort':
        return <RemotePortRow />;
      case 'remoteStatus':
        return <RemoteStatusRow />;
      case 'remoteDevices':
        return <RemoteDevicesRow />;
      case 'remoteHosts':
        return <RemoteHostsRow />;
      case 'remoteConnect':
        return <RemoteConnectRow />;
      default:
        return assertNever(id);
    }
  }

  function renderSections(
    current: Settings,
    loaded: SettingsOverview,
    hitIds: ReadonlySet<SettingId>,
  ): ReactElement[] {
    const groups: SettingGroup[] = groupEntries(shownEntries(current, facts));
    // Alle Kategorien bleiben eingehängt (Konto, Version und Claude-Version fragen beim
    // Einhängen Programme und das Netz ab); die nicht gewählten bzw. nicht getroffenen
    // sind nur ausgeblendet.
    return groups.map((group: SettingGroup) => {
      const hasHit: boolean = group.entries.some((entry: SettingEntry) => hitIds.has(entry.id));
      return (
        <section
          key={`${group.category}/${group.section}`}
          className="settings-view__section"
          hidden={isSearching ? !hasHit : group.category !== category}
        >
          <h2 className="settings-view__section-title">
            {isSearching ? (
              <>
                {categoryLabel(group.category)}{' '}
                <span className="settings-view__section-path">
                  › <b>{group.section}</b>
                </span>
              </>
            ) : (
              group.section
            )}
          </h2>
          {group.section === 'Verhalten der Agenten' && (
            <p className="settings-view__note">{BEHAVIOR_NOTE}</p>
          )}
          {group.entries.map((entry: SettingEntry) => (
            <div key={entry.id} hidden={isSearching && !hitIds.has(entry.id)}>
              {renderRow(entry.id, current, loaded)}
            </div>
          ))}
        </section>
      );
    });
  }

  function renderSearchSummary(hitCount: number): ReactElement {
    const text: string = query.trim();
    if (hitCount === 0) {
      return <p className="settings-view__empty">{`Nichts gefunden für „${text}“.`}</p>;
    }
    return <p className="settings-view__count">{`${String(hitCount)} Treffer für „${text}“`}</p>;
  }

  function renderBody(): ReactElement | null {
    if (settings === null || overview === null) {
      if (loadError !== null) {
        return null;
      }
      return <p className="settings-view__loading">Lädt …</p>;
    }
    return (
      <>
        {isSearching && renderSearchSummary(hits.length)}
        {renderSections(settings, overview, hitIds)}
      </>
    );
  }

  return (
    <div className="settings-view">
      <header className="settings-view__header">
        <h1 className="settings-view__title">Einstellungen</h1>
        <SettingsSearchField value={query} onChange={changeQuery} />
      </header>
      <div className="settings-view__split">
        <SettingsNav
          active={isShowingHits ? null : category}
          attention={attention}
          counts={isShowingHits ? countByCategory(hits) : null}
          onSelect={selectCategory}
          width={navWidth.width}
        />
        <ResizeHandle edge="end" label="Breite der Kategorien-Leiste" {...navWidth.handleProps} />
        <div ref={contentRef} className="settings-view__scroll" data-resize-fill>
          <SettingsSearchContext.Provider value={terms}>
            <div className="settings-view__content">
              {renderErrors()}
              {renderBody()}
            </div>
          </SettingsSearchContext.Provider>
        </div>
      </div>
    </div>
  );
}

function assertNever(value: never): never {
  throw new Error(`Zeile ohne Zweig in renderRow: ${String(value)}`);
}

function skillCountLabel(count: number): string {
  return count === 1 ? '1 Skill' : `${String(count)} Skills`;
}

function hasProjectSkills(repositories: readonly KnownRepository[]): boolean {
  return repositories.some(
    (repository: KnownRepository) => !repository.isMissing && repository.skillCount > 0,
  );
}
