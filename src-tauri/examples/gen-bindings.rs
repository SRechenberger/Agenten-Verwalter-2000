//! Erzeugt die TypeScript-Typen in src/lib/bindings/. Aufruf: `pnpm bindings` (`cargo run --example gen-bindings`).
use ts_rs::{Config, TS};
use verwalter_lib::{
    account::model::{AccountInfo, AccountStatus},
    agent_types::model::{
        AgentType, AgentTypeField, AgentTypeInput, AgentTypeSaved, AgentValueSource, FieldError,
    },
    agents::event::{
        Attachment, AttachmentKind, ChatEntry, Effort, Mode, ModelId, Question, QuestionAnswer,
        QuestionKind, QuestionOption, SessionRef, TodoItem, TodoState, ToolDetail, ToolRequest,
        ToolState,
    },
    app_update::model::{
        AppUpdateProgress, AppUpdateStatus, InstallKind, InstallPhase, ReleaseInfo,
    },
    archive::model::{ArchivePage, ArchiveSnippet, ArchivedProject, ProjectRestored},
    artifacts::model::{Artifact, ArtifactKind, ArtifactList, ArtifactShowEvent},
    background::model::{
        BackgroundChangedEvent, BackgroundItem, BackgroundKind, BackgroundState, ScratchpadEntry,
        ScratchpadListing, SessionBackground, SubagentStep, TextPreview,
    },
    behavior::{
        Behavior, BehaviorOverrides, BehaviorSources, EffectiveBehavior, Language, Level,
        LoadedTopic, PromptHint, SessionBehavior, SessionSystemPrompt, Style, SystemPromptRecord,
    },
    changes::model::{
        ChangeKind, ChangeScope, ChangesReach, DiffLine, DiffLineKind, FileChange, FileDiff,
        FileLines, LineStat, RepositoryChanges, SessionChanges,
    },
    cli_update::model::{CliUpdateOutcome, CliVersionStatus},
    codex::models::{CodexModel, CodexModels},
    commands::agent_types::ProposalDecision,
    commands::app::AppInfo,
    commands::prompt_templates::PromptTemplateDecision,
    context::model::{
        ContextBreakdown, ContextCategory, ContextChangedEvent, ContextFile, SessionContext,
    },
    dashboard::model::{
        DashboardFlow, DashboardFlowState, DashboardSession, DashboardSessionState, DashboardTask,
        DashboardTaskKind, DashboardView,
    },
    endpoints::model::{
        Endpoint, EndpointChoice, EndpointInput, EndpointKind, EndpointModel, ModelQuery,
        QueriedModel,
    },
    environment::model::{
        BrokenLink, EnvironmentStatus, LinkCheck, MirrorDiff, MirrorKind, MirrorRun, MirrorState,
    },
    error::CommandError,
    file_links::FileLinkTarget,
    files::model::{
        DirEntry, FileContent, HistoryCommit, HistoryFile, HistorySession, IgnoredEntry,
        ProjectHistory, RepoTree, TreeFile,
    },
    git::model::{
        GitBranch, GitBusySession, GitEntryStatus, GitForeignFile, GitLog, GitLogCommit,
        GitOpenTarget, GitOperation, GitOwnCommit, GitSessionStatus, GitSwitchMode,
    },
    guide::{GuideTopicView, prompt::PromptPart},
    implementation::model::{
        BriefChange, BriefChangeKind, ChangeSummary, ChangeView, ImplementationChangedEvent,
        ImplementationRemovedEvent, ImplementationView, InquiryCreated, OnError, PendingChange,
        PhaseInput, PhaseMark, PhaseView, PlanEdit, PredecessorsMay, StationAddition, StationInput,
        StationOptions, StationPatch, StationSettings, StationState, StationView, StationWorktree,
    },
    implementation::provider::{ProviderSwitch, ProviderSwitched, ProviderTarget},
    implementation::slots::{AgentQueue, ProviderSlots, QueueEntry},
    mcp::model::{
        McpAction, McpActionError, McpAuthWait, McpChangedEvent, McpServer, McpServerStatus,
        SessionMcp,
    },
    notes::model::{NoteSaved, NoteText},
    notices::model::{Denial, Notice},
    projects::model::{ProjectCreated, ProjectGroup, ProjectPriority, ProjectSummary},
    prompt_cache::model::PromptCache,
    prompt_templates::model::{
        PromptTemplate, PromptTemplateError, PromptTemplateField, PromptTemplateInput,
        PromptTemplateSaved,
    },
    remote::model::{
        DeviceRef, HostProfile, ProjectAccess, RemoteDevice, RemoteHostStatus, RemoteInvitation,
        RemoteServerStatus,
    },
    repositories::model::{KnownRepository, RepositoryKind},
    retro::model::{RetroExport, RetroProgress},
    review::model::{CommentTarget, ReviewComment},
    runs::model::{ProgressUnit, RunProgress, RunStatus},
    session_folders::model::{FolderOrigin, SessionFolder, SessionFoldersChangedEvent},
    session_listing::model::{
        SessionFile, SessionFileGroup, SessionFileOrigin, SessionFilesListing,
    },
    session_tools::model::SelfRelease,
    sessions::model::{
        AwaitedScript, ChatEntryEvent, ChatPage, DiscardOutcome, SendOutcome, SessionOverlap,
        SessionStatus, SessionSummary, WaitingMessage, WaitsFor,
    },
    settings::model::{
        BuiltinSound, ColorScheme, NotePlacement, OperatingMode, PanelId, PanelWidths, Settings,
        SettingsChange, SettingsOverview, SoundKindOverride, SoundSettings, TerminalPlacement,
        WorktreeLocation,
    },
    side::model::{SideChangedEvent, SideQuestion, SideState, SideUsage},
    skills::model::{SkillInfo, SkillKind, SkillOrigin, SkillRef, SkillUse},
    skins::kinds::{PackFile, SkinData, SkinKind},
    skins::model::{SkinPack, StyleColors, StyleData},
    sounds::SoundSource,
    sprints::model::{Sprint, SprintCreated, SprintInput, SprintPatch},
    tempo::{
        TempoChangedEvent, TempoMinute, TempoScope, TempoSessionRate, TempoSnapshot, TempoTotals,
    },
    terminal::model::{TerminalChanged, TerminalInfo, TerminalOutput},
    tldr::model::{
        HandoffBrief, ProjectSessionTldr, ProjectTldr, ProjectTldrView, SessionTldr,
        SessionTldrView, TldrChangedEvent,
    },
    usage::model::{
        UsageAlert, UsageBreakdown, UsageForecast, UsageLimit, UsageShare, UsageSnapshot,
        UsageStatus,
    },
    voice::model::{VoiceLevelEvent, VoiceModelEvent, VoiceModelState, VoicePartialEvent},
    worktrees::model::{
        CleanupItem, CleanupKind, DiskAnswer, DiskCleanup, DiskSpace, ProjectWorktrees,
        RefusedRequest, ReleaseAnswer, ReleaseOutcome, ReleaseRequest, StockCleanup,
        UnmanagedWorktree, WorktreeAccess, WorktreeBases, WorktreeCard, WorktreeOrigin,
        WorktreeState, WorktreeStation, WorktreeView, WorktreesChangedEvent,
    },
};

fn main() -> Result<(), ts_rs::ExportError> {
    let cfg =
        Config::new().with_out_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/bindings"));
    AppInfo::export_all(&cfg)?;
    CommandError::export_all(&cfg)?;
    DashboardView::export_all(&cfg)?;
    DashboardTask::export_all(&cfg)?;
    DashboardTaskKind::export_all(&cfg)?;
    DashboardFlow::export_all(&cfg)?;
    DashboardFlowState::export_all(&cfg)?;
    DashboardSession::export_all(&cfg)?;
    DashboardSessionState::export_all(&cfg)?;
    TreeFile::export_all(&cfg)?;
    IgnoredEntry::export_all(&cfg)?;
    RepoTree::export_all(&cfg)?;
    DirEntry::export_all(&cfg)?;
    FileContent::export_all(&cfg)?;
    FileLinkTarget::export_all(&cfg)?;
    HistoryFile::export_all(&cfg)?;
    HistoryCommit::export_all(&cfg)?;
    HistorySession::export_all(&cfg)?;
    ProjectHistory::export_all(&cfg)?;
    ModelId::export_all(&cfg)?;
    Effort::export_all(&cfg)?;
    Mode::export_all(&cfg)?;
    ToolState::export_all(&cfg)?;
    TodoState::export_all(&cfg)?;
    TodoItem::export_all(&cfg)?;
    QuestionOption::export_all(&cfg)?;
    Question::export_all(&cfg)?;
    QuestionKind::export_all(&cfg)?;
    AttachmentKind::export_all(&cfg)?;
    Attachment::export_all(&cfg)?;
    CommentTarget::export_all(&cfg)?;
    ReviewComment::export_all(&cfg)?;
    SkillOrigin::export_all(&cfg)?;
    SkillKind::export_all(&cfg)?;
    SkillInfo::export_all(&cfg)?;
    SkillRef::export_all(&cfg)?;
    SkillUse::export_all(&cfg)?;
    SkinKind::export_all(&cfg)?;
    SkinData::export_all(&cfg)?;
    StyleColors::export_all(&cfg)?;
    StyleData::export_all(&cfg)?;
    SkinPack::export_all(&cfg)?;
    PackFile::export_all(&cfg)?;
    Denial::export_all(&cfg)?;
    Notice::export_all(&cfg)?;
    SessionRef::export_all(&cfg)?;
    ToolRequest::export_all(&cfg)?;
    SelfRelease::export_all(&cfg)?;
    ChatEntry::export_all(&cfg)?;
    ToolDetail::export_all(&cfg)?;
    QuestionAnswer::export_all(&cfg)?;
    SessionStatus::export_all(&cfg)?;
    ProgressUnit::export_all(&cfg)?;
    RunProgress::export_all(&cfg)?;
    RunStatus::export_all(&cfg)?;
    AwaitedScript::export_all(&cfg)?;
    PromptCache::export_all(&cfg)?;
    SessionSummary::export_all(&cfg)?;
    SessionOverlap::export_all(&cfg)?;
    ChatPage::export_all(&cfg)?;
    SendOutcome::export_all(&cfg)?;
    DiscardOutcome::export_all(&cfg)?;
    WaitingMessage::export_all(&cfg)?;
    WaitsFor::export_all(&cfg)?;
    ChatEntryEvent::export_all(&cfg)?;
    DeviceRef::export_all(&cfg)?;
    HostProfile::export_all(&cfg)?;
    ProjectAccess::export_all(&cfg)?;
    RemoteServerStatus::export_all(&cfg)?;
    RemoteDevice::export_all(&cfg)?;
    RemoteHostStatus::export_all(&cfg)?;
    RemoteInvitation::export_all(&cfg)?;
    ProjectSummary::export_all(&cfg)?;
    ProjectPriority::export_all(&cfg)?;
    ProjectCreated::export_all(&cfg)?;
    ProjectGroup::export_all(&cfg)?;
    ArchiveSnippet::export_all(&cfg)?;
    ArchivedProject::export_all(&cfg)?;
    ArchivePage::export_all(&cfg)?;
    ProjectRestored::export_all(&cfg)?;
    RepositoryKind::export_all(&cfg)?;
    KnownRepository::export_all(&cfg)?;
    ChangeKind::export_all(&cfg)?;
    ChangeScope::export_all(&cfg)?;
    ChangesReach::export_all(&cfg)?;
    LineStat::export_all(&cfg)?;
    FileChange::export_all(&cfg)?;
    RepositoryChanges::export_all(&cfg)?;
    SessionChanges::export_all(&cfg)?;
    DiffLineKind::export_all(&cfg)?;
    DiffLine::export_all(&cfg)?;
    FileDiff::export_all(&cfg)?;
    FileLines::export_all(&cfg)?;
    BackgroundKind::export_all(&cfg)?;
    BackgroundState::export_all(&cfg)?;
    SubagentStep::export_all(&cfg)?;
    BackgroundItem::export_all(&cfg)?;
    SessionBackground::export_all(&cfg)?;
    TextPreview::export_all(&cfg)?;
    ScratchpadEntry::export_all(&cfg)?;
    ScratchpadListing::export_all(&cfg)?;
    SessionFileOrigin::export_all(&cfg)?;
    SessionFile::export_all(&cfg)?;
    SessionFileGroup::export_all(&cfg)?;
    SessionFilesListing::export_all(&cfg)?;
    BackgroundChangedEvent::export_all(&cfg)?;
    ContextCategory::export_all(&cfg)?;
    ContextFile::export_all(&cfg)?;
    ContextBreakdown::export_all(&cfg)?;
    SessionContext::export_all(&cfg)?;
    ContextChangedEvent::export_all(&cfg)?;
    McpServerStatus::export_all(&cfg)?;
    McpServer::export_all(&cfg)?;
    McpAction::export_all(&cfg)?;
    McpActionError::export_all(&cfg)?;
    McpAuthWait::export_all(&cfg)?;
    SessionMcp::export_all(&cfg)?;
    McpChangedEvent::export_all(&cfg)?;
    UsageAlert::export_all(&cfg)?;
    UsageLimit::export_all(&cfg)?;
    UsageShare::export_all(&cfg)?;
    UsageBreakdown::export_all(&cfg)?;
    UsageSnapshot::export_all(&cfg)?;
    UsageStatus::export_all(&cfg)?;
    UsageForecast::export_all(&cfg)?;
    TempoScope::export_all(&cfg)?;
    TempoSnapshot::export_all(&cfg)?;
    TempoMinute::export_all(&cfg)?;
    TempoTotals::export_all(&cfg)?;
    TempoSessionRate::export_all(&cfg)?;
    TempoChangedEvent::export_all(&cfg)?;
    AccountInfo::export_all(&cfg)?;
    AccountStatus::export_all(&cfg)?;
    CliUpdateOutcome::export_all(&cfg)?;
    CliVersionStatus::export_all(&cfg)?;
    InstallKind::export_all(&cfg)?;
    ReleaseInfo::export_all(&cfg)?;
    AppUpdateStatus::export_all(&cfg)?;
    InstallPhase::export_all(&cfg)?;
    AppUpdateProgress::export_all(&cfg)?;
    SessionTldr::export_all(&cfg)?;
    ProjectTldr::export_all(&cfg)?;
    SessionTldrView::export_all(&cfg)?;
    ProjectSessionTldr::export_all(&cfg)?;
    ProjectTldrView::export_all(&cfg)?;
    TldrChangedEvent::export_all(&cfg)?;
    HandoffBrief::export_all(&cfg)?;
    SideState::export_all(&cfg)?;
    SideUsage::export_all(&cfg)?;
    SideQuestion::export_all(&cfg)?;
    SideChangedEvent::export_all(&cfg)?;
    ColorScheme::export_all(&cfg)?;
    BuiltinSound::export_all(&cfg)?;
    SoundKindOverride::export_all(&cfg)?;
    SoundSettings::export_all(&cfg)?;
    WorktreeOrigin::export_all(&cfg)?;
    WorktreeAccess::export_all(&cfg)?;
    WorktreeState::export_all(&cfg)?;
    WorktreeStation::export_all(&cfg)?;
    ReleaseRequest::export_all(&cfg)?;
    WorktreeView::export_all(&cfg)?;
    UnmanagedWorktree::export_all(&cfg)?;
    DiskSpace::export_all(&cfg)?;
    WorktreeBases::export_all(&cfg)?;
    ProjectWorktrees::export_all(&cfg)?;
    ReleaseOutcome::export_all(&cfg)?;
    WorktreesChangedEvent::export_all(&cfg)?;
    FolderOrigin::export_all(&cfg)?;
    SessionFolder::export_all(&cfg)?;
    SessionFoldersChangedEvent::export_all(&cfg)?;
    WorktreeCard::export_all(&cfg)?;
    CleanupItem::export_all(&cfg)?;
    CleanupKind::export_all(&cfg)?;
    RefusedRequest::export_all(&cfg)?;
    ReleaseAnswer::export_all(&cfg)?;
    DiskAnswer::export_all(&cfg)?;
    DiskCleanup::export_all(&cfg)?;
    StockCleanup::export_all(&cfg)?;
    GuideTopicView::export_all(&cfg)?;
    PromptPart::export_all(&cfg)?;
    Behavior::export_all(&cfg)?;
    BehaviorOverrides::export_all(&cfg)?;
    BehaviorSources::export_all(&cfg)?;
    EffectiveBehavior::export_all(&cfg)?;
    Language::export_all(&cfg)?;
    Level::export_all(&cfg)?;
    Style::export_all(&cfg)?;
    SessionBehavior::export_all(&cfg)?;
    SessionSystemPrompt::export_all(&cfg)?;
    SystemPromptRecord::export_all(&cfg)?;
    PromptHint::export_all(&cfg)?;
    LoadedTopic::export_all(&cfg)?;
    SoundSource::export_all(&cfg)?;
    OperatingMode::export_all(&cfg)?;
    TerminalPlacement::export_all(&cfg)?;
    WorktreeLocation::export_all(&cfg)?;
    NotePlacement::export_all(&cfg)?;
    NoteText::export_all(&cfg)?;
    NoteSaved::export_all(&cfg)?;
    PanelId::export_all(&cfg)?;
    PanelWidths::export_all(&cfg)?;
    CodexModel::export_all(&cfg)?;
    CodexModels::export_all(&cfg)?;
    Settings::export_all(&cfg)?;
    SettingsOverview::export_all(&cfg)?;
    SettingsChange::export_all(&cfg)?;
    VoiceModelState::export_all(&cfg)?;
    VoiceModelEvent::export_all(&cfg)?;
    VoiceLevelEvent::export_all(&cfg)?;
    VoicePartialEvent::export_all(&cfg)?;
    Artifact::export_all(&cfg)?;
    ArtifactKind::export_all(&cfg)?;
    ArtifactList::export_all(&cfg)?;
    ArtifactShowEvent::export_all(&cfg)?;
    GitOperation::export_all(&cfg)?;
    GitBusySession::export_all(&cfg)?;
    GitForeignFile::export_all(&cfg)?;
    GitOwnCommit::export_all(&cfg)?;
    GitEntryStatus::export_all(&cfg)?;
    GitSessionStatus::export_all(&cfg)?;
    GitBranch::export_all(&cfg)?;
    GitSwitchMode::export_all(&cfg)?;
    GitOpenTarget::export_all(&cfg)?;
    GitLogCommit::export_all(&cfg)?;
    GitLog::export_all(&cfg)?;
    RetroExport::export_all(&cfg)?;
    RetroProgress::export_all(&cfg)?;
    StationState::export_all(&cfg)?;
    PhaseMark::export_all(&cfg)?;
    StationView::export_all(&cfg)?;
    PhaseView::export_all(&cfg)?;
    ChangeSummary::export_all(&cfg)?;
    ChangeView::export_all(&cfg)?;
    PendingChange::export_all(&cfg)?;
    PlanEdit::export_all(&cfg)?;
    ProviderSwitch::export_all(&cfg)?;
    ProviderSwitched::export_all(&cfg)?;
    ProviderTarget::export_all(&cfg)?;
    StationAddition::export_all(&cfg)?;
    StationPatch::export_all(&cfg)?;
    PhaseInput::export_all(&cfg)?;
    StationInput::export_all(&cfg)?;
    StationWorktree::export_all(&cfg)?;
    StationSettings::export_all(&cfg)?;
    StationOptions::export_all(&cfg)?;
    OnError::export_all(&cfg)?;
    PredecessorsMay::export_all(&cfg)?;
    BriefChange::export_all(&cfg)?;
    BriefChangeKind::export_all(&cfg)?;
    ImplementationView::export_all(&cfg)?;
    AgentQueue::export_all(&cfg)?;
    ProviderSlots::export_all(&cfg)?;
    QueueEntry::export_all(&cfg)?;
    ImplementationChangedEvent::export_all(&cfg)?;
    ImplementationRemovedEvent::export_all(&cfg)?;
    InquiryCreated::export_all(&cfg)?;
    TerminalInfo::export_all(&cfg)?;
    TerminalOutput::export_all(&cfg)?;
    TerminalChanged::export_all(&cfg)?;
    BrokenLink::export_all(&cfg)?;
    LinkCheck::export_all(&cfg)?;
    MirrorKind::export_all(&cfg)?;
    MirrorState::export_all(&cfg)?;
    MirrorDiff::export_all(&cfg)?;
    MirrorRun::export_all(&cfg)?;
    EnvironmentStatus::export_all(&cfg)?;
    Endpoint::export_all(&cfg)?;
    EndpointChoice::export_all(&cfg)?;
    EndpointInput::export_all(&cfg)?;
    EndpointKind::export_all(&cfg)?;
    EndpointModel::export_all(&cfg)?;
    ModelQuery::export_all(&cfg)?;
    QueriedModel::export_all(&cfg)?;
    AgentType::export_all(&cfg)?;
    AgentTypeInput::export_all(&cfg)?;
    AgentTypeField::export_all(&cfg)?;
    FieldError::export_all(&cfg)?;
    AgentTypeSaved::export_all(&cfg)?;
    AgentValueSource::export_all(&cfg)?;
    ProposalDecision::export_all(&cfg)?;
    PromptTemplateDecision::export_all(&cfg)?;
    PromptTemplate::export_all(&cfg)?;
    PromptTemplateInput::export_all(&cfg)?;
    PromptTemplateField::export_all(&cfg)?;
    PromptTemplateError::export_all(&cfg)?;
    PromptTemplateSaved::export_all(&cfg)?;
    Sprint::export_all(&cfg)?;
    SprintInput::export_all(&cfg)?;
    SprintCreated::export_all(&cfg)?;
    SprintPatch::export_all(&cfg)?;
    Ok(())
}
