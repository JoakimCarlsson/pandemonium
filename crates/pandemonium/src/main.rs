//! Application entry point: opens the window and runs rustle's event loop.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fingerprint;
mod keys;
mod model;
mod notify;
mod scene;
mod snapshot;
mod startup;
mod view;
mod work;

use std::path::Path;

use app::App;
use snapshot::{Shot, Trigger};

/// The allocator of the whole program: mimalloc, whose thread-local free lists make the
/// small, short-lived allocations of composing, measuring and painting each frame several
/// times cheaper than the system allocator's. The benchmarks count bytes through it too.
#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Opens the window and runs rustle's event loop until it is closed, or, given `--version`, prints the version
/// and leaves, or, given `--server`, runs the server
/// on this machine with the options that follow, or, given
/// `--snapshot <path> [elapsed_ms [x y [focus [light [screen [scale]]]]]]`, writes one frame to a PNG,
/// at `scale` physical pixels a logical one, and leaves.
///
/// Every panic of the window, and of a server it runs, is recorded in the app's crash log, which the next window tells the reader about.
fn main() {
    startup::begin();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().map(String::as_str) == Some("--version") {
        println!("pandemonium {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if arguments.first().map(String::as_str) == Some("--server") {
        std::process::exit(pm_server::run_with_arguments(
            "pandemonium --server",
            arguments.into_iter().skip(1),
        ));
    }
    if arguments.first().map(String::as_str) == Some("--snapshot-browser") {
        let (Some(path), Some(url)) = (arguments.get(1), arguments.get(2)) else {
            eprintln!("pandemonium: --snapshot-browser needs a path and an address");
            std::process::exit(2);
        };
        let flag = |name: &str| arguments.iter().skip(3).any(|argument| argument == name);
        if let Err(error) =
            snapshot::write_browser(Path::new(path), url, flag("tools"), flag("input"))
        {
            eprintln!("pandemonium: {error}");
            std::process::exit(1);
        }
        return;
    }
    pm_update::forget_previous();
    if arguments.first().map(String::as_str) == Some("--snapshot") {
        let Some(path) = arguments.get(1) else {
            eprintln!("pandemonium: --snapshot needs a path");
            std::process::exit(2);
        };
        let elapsed_ms = arguments
            .get(2)
            .and_then(|value| value.parse().ok())
            .unwrap_or(700.0);
        let pointer = arguments
            .get(3)
            .zip(arguments.get(4))
            .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
        let focused = arguments
            .get(5)
            .and_then(|value| snapshot::focus_named(value));
        let appearance = match arguments.get(6).map(String::as_str) {
            Some("light") => pm_components::theme::Appearance::Light,
            _ => pm_components::theme::Appearance::Dark,
        };
        let shot = match arguments.get(7).map(String::as_str) {
            Some("code") => Shot::Code,
            Some("codetsx") => Shot::CodeTsx,
            Some("codemdx") => Shot::CodeMdx,
            Some("codeenv") => Shot::CodeEnv,
            Some("codejs") => Shot::CodeJs,
            Some("codeshell") => Shot::CodeShell,
            Some("code-sideways") => Shot::CodeSideways,
            Some("runcompose") => Shot::RunCompose,
            Some("rundockerfile") => Shot::RunDockerfile,
            Some("rungomod") => Shot::RunGoMod,
            Some("runpackage") => Shot::RunPackageJson,
            Some("codesample") => Shot::CodeSample,
            Some("redacted") => Shot::Redacted,
            Some("languageoffer") => Shot::LanguageOffer,
            Some("markdownpreview") => Shot::MarkdownPreview,
            Some("markdownsplit") => Shot::MarkdownSplit,
            Some("vectorpreview") => Shot::VectorPreview,
            Some("picturepreview") => Shot::PicturePreview,
            Some("softwrap") => Shot::SoftWrap,
            Some("completing") => Shot::Completing,
            Some("hovering") => Shot::Hovering,
            Some("debugging") => Shot::Debugging,
            Some("problems") => Shot::Problems,
            Some("dependencies") => Shot::Dependencies,
            Some("sidebar-hidden") => Shot::SidebarHidden,
            Some("editormenu") => Shot::EditorMenu,
            Some("references") => Shot::References,
            Some("renaming") => Shot::Renaming,
            Some("codeactions") => Shot::CodeActions,
            Some("filehistory") => Shot::FileHistory,
            Some("find-in-selection") => Shot::FindInSelection,
            Some("find-in-selection-replaced") => Shot::FindInSelectionReplaced,
            Some("dragging-text") => Shot::DraggingText,
            Some("dragged-text") => Shot::DraggedText,
            Some("lightbulb") => Shot::Lightbulb,
            Some("ligatures") => Shot::Ligatures,
            Some("ligatures-off") => Shot::LigaturesOff,
            Some("bidi") => Shot::Bidi,
            Some("compare-clipboard") => Shot::CompareClipboard,
            Some("compare-saved") => Shot::CompareSaved,
            Some("compare-picking") => Shot::ComparePicking,
            Some("compare-file") => Shot::CompareFile,
            Some("timeline") => Shot::Timeline,
            Some("conflict") => Shot::Conflict,
            Some("diffsubmodule") => Shot::DiffSubmodule,
            Some("changesrepositories") => Shot::ChangesRepositories(false),
            Some("changesrepositoriespicked") => Shot::ChangesRepositories(true),
            Some("branchessubmodule") => Shot::BranchesSubmodule(false),
            Some("branchessubmoduleinside") => Shot::BranchesSubmodule(true),
            Some("signing") => Shot::Signing,
            Some("annotated") => Shot::Annotated,
            Some("color-swatches") => Shot::ColorSwatches,
            Some("color-picker") => Shot::ColorPicker,
            Some("vim") => Shot::Vim,
            Some("project-search") => Shot::ProjectSearch,
            Some("excerpts") => Shot::Excerpts,
            Some("finding") => Shot::Finding,
            Some("find-reopened") => Shot::FindReopened,
            Some("outline") => Shot::Outline,
            Some("cursors") => Shot::Cursors,
            Some("column-selection") => Shot::ColumnSelection,
            Some("folded") => Shot::Folded,
            Some("sticky") => Shot::Sticky,
            Some("finder") => Shot::Finder,
            Some("commands") => Shot::Commands,
            Some("tasks") => Shot::Tasks,
            Some("run-buttons") => Shot::RunButtons,
            Some("toolchains") => Shot::Toolchains,
            Some("sessions") => Shot::Sessions,
            Some("chat-search") => Shot::ChatSearch,
            Some("quickhelp") => Shot::QuickHelp,
            Some("themes") => Shot::Themes,
            Some("goline") => Shot::GoLine,
            Some("tabmenu") => Shot::TabMenu,
            Some("extensions") => Shot::Extensions,
            Some("extension-install") => Shot::ExtensionInstall,
            Some("composer-long") => Shot::ComposerLong,
            Some("signed-out") => Shot::SignedOut,
            Some("tool-sign-in") => Shot::ToolSignIn,
            Some("sign-in-code") => Shot::SignInCode,
            Some("crash-notice") => Shot::CrashNotice,
            Some("bug-report-saved") => Shot::BugReportSaved,
            Some("out-of-reach") => Shot::OutOfReach,
            Some("title-lines") => Shot::TitleLines,
            Some("pull-request") => Shot::PullRequest,
            Some("pull-request-unsupported") => Shot::PullRequestUnsupported,
            Some("workspace") => Shot::Workspace,
            Some("session-states") => Shot::SessionStates(false),
            Some("session-states-unread") => Shot::SessionStates(true),
            Some("quitting") => Shot::Quitting,
            Some("update") => Shot::Update,
            Some("diff") => Shot::Diff,
            Some("worddiff") => Shot::WordDiff,
            Some("diff-listed") => Shot::DiffListed,
            Some("diff-opened") => Shot::DiffOpened,
            Some("diff-compact") => Shot::DiffCompact,
            Some("commenting") => Shot::Commenting,
            Some("files") => Shot::Files,
            Some("files-large") => Shot::FilesLarge,
            Some("files-scrolled") => Shot::FilesScrolled,
            Some("input-stress") => Shot::InputStress,
            Some("input-stress-scrolled") => Shot::InputStressScrolled,
            Some("input-stress-composing") => Shot::InputStressComposing,
            Some("ignored-files") => Shot::IgnoredFiles,
            Some("source") => Shot::Source,
            Some("refused") => Shot::Refused,
            Some("sourcemenu") => Shot::SourceMenu(Trigger::Changes),
            Some("sourcemenu-compact") => Shot::SourceMenu(Trigger::ChangesCompact),
            Some("refsmenu") => Shot::SourceMenu(Trigger::Refs),
            Some("historymenu") => Shot::HistoryMenu,
            Some("stashing") => Shot::Stashing,
            Some("changemenu") => Shot::ChangeMenu,
            Some("changemenumany") => Shot::ChangeMenuMany,
            Some("treemenu") => Shot::TreeMenu,
            Some("treepicked") => Shot::TreePicked,
            Some("treedragging") => Shot::TreeDragging,
            Some("treehovered") => Shot::TreeHovered,
            Some("naming") => Shot::Naming,
            Some("discarding") => Shot::Discarding,
            Some("branching") => Shot::Branching,
            Some("branch-local") => Shot::BranchLocal,
            Some("branch-following") => Shot::BranchFollowing,
            Some("branch-upstream") => Shot::BranchUpstream,
            Some("branch-delete") => Shot::BranchDelete,
            Some("reading") => Shot::Reading,
            Some("editing") => Shot::Editing,
            Some("newfile") => Shot::NewFile,
            Some("terminal") => Shot::Terminal,
            Some("terminallink") => Shot::TerminalLink,
            Some("terminalpinned") => Shot::TerminalPinned,
            Some("terminalmenu") => Shot::TerminalMenu,
            Some("browsermenu") => Shot::BrowserMenu,
            Some("browser-find") => Shot::BrowserFind(false),
            Some("browser-find-narrow") => Shot::BrowserFind(true),
            Some("browser-find-tools") => Shot::BrowserFindTools,
            Some("browser-tabs") => Shot::BrowserTabs(false),
            Some("browser-tabs-many") => Shot::BrowserTabs(true),
            Some("browser-sessions") => Shot::BrowserSessions,
            Some("browser-pinned") => Shot::BrowserPinned(false),
            Some("browser-tab-menu") => Shot::BrowserPinned(true),
            Some("browser-input") => Shot::BrowserInput,
            Some("browser-clear") => Shot::BrowserClear,
            Some("browser-permission") => Shot::BrowserPermission,
            Some("browser-certificate") => Shot::BrowserCertificate,
            Some("browser-certificate-confirm") => Shot::BrowserCertificateConfirm,
            Some("browser-download") => Shot::BrowserDownload,
            Some("browser-dialog") => Shot::BrowserDialog,
            Some("browser-downloads") => Shot::BrowserDownloads,
            Some("browser-privacy") => Shot::BrowserPrivacy,
            Some("browser-primary-create") => Shot::BrowserPrimaryCreate,
            Some("browser-primary-unlock") => Shot::BrowserPrimaryUnlock,
            Some("browser-steps") => Shot::BrowserSteps,
            Some("browser-recipes") => Shot::BrowserRecipes,
            Some("browser-page-menu") => Shot::BrowserPageMenu,
            Some("browser-reader") => Shot::BrowserReader,
            Some("elements") => Shot::Elements,
            Some("element-details") => Shot::ElementDetails,
            Some("element-scrolled") => Shot::ElementScrolled,
            Some("elements-sent") => Shot::ElementsSent,
            Some("captures") => Shot::Captures,
            Some("capture-preview") => Shot::CapturePreview,
            Some("capture-console") => Shot::CaptureConsole,
            Some("capture-menu") => Shot::CaptureMenu,
            Some("captures-sent") => Shot::CapturesSent,
            Some("split-started") => Shot::SplitStarted,
            Some("started-handed-over") => Shot::StartedHandedOver,
            Some("overview") => Shot::Overview,
            Some("insights") => Shot::Insights,
            Some("traces") => Shot::Traces,
            Some("traces-quality") => Shot::TracesQuality,
            Some("submodules") => Shot::Submodules,
            Some("overviewdiff") => Shot::OverviewDiff,
            Some("overviewchangemenu") => Shot::OverviewChangeMenu,
            Some("resized") => Shot::Resized,
            Some("new") => Shot::New,
            Some("empty") => Shot::Empty,
            Some("history") => Shot::History,
            Some("history-delete-menu") => Shot::HistoryDeleteMenu,
            Some("history-deleting") => Shot::HistoryDeleting,
            Some("history-scrolled") => Shot::HistoryScrolled,
            Some("projectmenu") => Shot::ProjectMenu,
            Some("dragging") => Shot::Dragging,
            Some("welcome") => Shot::Welcome,
            Some("welcome-hidden") => Shot::WelcomeHidden,
            Some("chat-new") => Shot::ChatNew,
            Some("chats") => Shot::Chats,
            Some("chats-history") => Shot::ChatsHistory,
            Some("chat-menu") => Shot::ChatMenu,
            Some("chat-continue") => Shot::ChatContinue,
            Some("welcometerminal") => Shot::WelcomeTerminal,
            Some("panes") => Shot::Panes,
            Some("panes-dragging") => Shot::PanesDragging,
            Some("pane-menu") => Shot::PaneMenu,
            Some("pane-split") => Shot::PaneSplit,
            Some("pane-browser") => Shot::PaneBrowser,
            Some("pane-split-file") => Shot::PaneSplitFile,
            Some("wrapped") => Shot::Wrapped,
            Some("slashed") => Shot::Slashed,
            Some("slash-session") => Shot::SlashSession,
            Some("slash-scrolled") => Shot::SlashScrolled,
            Some("scrolling") => Shot::Scrolling,
            Some("placing") => Shot::Placing,
            Some("live") => Shot::Live,
            Some("asking") => Shot::Asking,
            Some("asking-command") => Shot::AskingCommand,
            Some("trust") => Shot::Trust,
            Some("trust-changed") => Shot::TrustChanged,
            Some("inquiring") => Shot::Inquiring,
            Some("inquiring-mockups") => Shot::InquiringMockups(false),
            Some("inquiring-mockups-narrow") => Shot::InquiringMockups(true),
            Some("inquiring-second") => Shot::InquiringSecond(false),
            Some("inquiring-second-narrow") => Shot::InquiringSecond(true),
            Some("exhibit-diagram") => Shot::ExhibitDiagram,
            Some("exhibit-prototype") => Shot::ExhibitPrototype,
            Some("exhibit-prototype-missing") => Shot::ExhibitPrototypeMissing,
            Some("exhibit-prototype-outdated") => Shot::ExhibitPrototypeOutdated,
            Some("exhibit-prototype-failed") => Shot::ExhibitPrototypeFailed,
            Some("inquiring-mockups-missing") => Shot::InquiringMockupsMissing,
            Some("answered") => Shot::Answered,
            Some("background") => Shot::Background,
            Some("floating") => Shot::Floating,
            Some("subagents") => Shot::Agents,
            Some("shells") => Shot::Shells,
            Some("subagents-stoppable") => Shot::AgentsStoppable,
            Some("subagents-expanded") => Shot::AgentsExpanded,
            Some("subagents-worktrees") => Shot::AgentsWorktrees,
            Some("queued") => Shot::Queued,
            Some("queued-long") => Shot::QueuedLong,
            Some("queued-huge") => Shot::QueuedHuge,
            Some("queued-elements") => Shot::QueuedElements,
            Some("queued-editing") => Shot::QueuedEditing,
            Some("usage") => Shot::Usage,
            Some("goal") => Shot::Goal,
            Some("goal-menu") => Shot::GoalMenu,
            Some("aside") => Shot::Aside,
            Some("model-fallback") => Shot::ModelFallback,
            Some("fusion-cascade") => Shot::FusionCascade(false),
            Some("fusion-cascade-done") => Shot::FusionCascade(true),
            Some("fusion-single") => Shot::FusionSingle,
            Some("fusion-menu") => Shot::FusionMenu,
            Some("fusion-menu-off") => Shot::FusionMenuOff,
            Some("shared-checkout") => Shot::SharedCheckout,
            Some("allowances") => Shot::Allowances,
            Some("kept") => Shot::Kept,
            Some("long-line") => Shot::LongLine,
            Some("restored") => Shot::Restored,
            Some("restored-top") => Shot::RestoredTop,
            Some("restoring") => Shot::Restoring,
            Some("turn-changes") => Shot::TurnChanges,
            Some("picking") => Shot::Picking,
            Some("many-models") => Shot::ManyModels,
            Some("server-models") => Shot::ServerModels,
            Some("models-filtered") => Shot::ModelsFiltered,
            Some("expanded") => Shot::Expanded,
            Some("slashing") => Shot::Slashing,
            Some("missing") => Shot::Missing,
            Some("attached") => Shot::Attached,
            Some("unfolded") => Shot::Unfolded,
            Some("composing") => Shot::Composing,
            Some("devcontainer") => Shot::DevContainer,
            Some("terminalcomposing") => Shot::TerminalComposing,
            Some("selecting") => Shot::Selecting,
            Some("sessionaccount") => Shot::SessionAccount,
            Some("messagemenu") => Shot::MessageMenu,
            Some("adding") => Shot::Adding,
            Some("loading") => Shot::Loading,
            Some("owning") => Shot::Owning,
            Some("cloning") => Shot::Cloning,
            Some("folders") => Shot::Folders,
            Some(name) if Shot::settings_named(name).is_some() => {
                Shot::settings_named(name).unwrap_or(Shot::Empty)
            }
            _ => Shot::Empty,
        };
        let scale = arguments
            .get(8)
            .and_then(|value| value.parse().ok())
            .filter(|scale: &f32| *scale > 0.0)
            .unwrap_or(1.0);
        if let Err(error) = snapshot::write(
            Path::new(path),
            elapsed_ms,
            pointer,
            focused,
            appearance,
            shot,
            scale,
        ) {
            eprintln!("pandemonium: {error}");
            std::process::exit(1);
        }
        return;
    }

    startup::mark("arguments-read");
    pm_server::diagnostics::record_crashes(pm_server::diagnostics::WINDOW);
    let app = App::new(rustle::external_waker());
    app::run(app);
}
