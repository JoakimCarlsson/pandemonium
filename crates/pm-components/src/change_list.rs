//! The changed files in groups: staged, tracked and untracked, each file with how it changed, a way to open it and a box that stages it.

use crate::areas::{DiffEvent, GitEvent};
use crate::icons;
use crate::target::Target;
use crate::theme;
use rustle::Modifier;
use rustle::TextOverflow;
use rustle::phosphor;
use rustle::{Alignment, Arrangement, Color, row_arranged};

use std::collections::HashSet;

use crate::file_icon::file_icon;

use crate::parts::glyph;
use crate::sample::{Change, Session};
use crate::state::WorkspaceState;
use crate::theme::{Radius, Role};
use crate::tile::Tile;
use crate::tree::{Entry, Folder, Layout, build_stopping, folders};
use crate::{Button, Checkbox, Tally};

/// Where a changed file is listed.
///
/// Staging a file leaves it in the group it was in: what the box on its row says is how much of it is in the index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Group {
    /// Changed on both sides of a merge.
    Conflicted,
    /// Changed, and git knows the file.
    Tracked,
    /// New, and git has never been told about it.
    Untracked,
}

impl Group {
    /// The groups in the order they are listed.
    const ALL: [Self; 3] = [Self::Conflicted, Self::Tracked, Self::Untracked];

    /// What the heading of the group says.
    fn label(self) -> &'static str {
        match self {
            Self::Conflicted => "CONFLICTS",
            Self::Tracked => "TRACKED",
            Self::Untracked => "UNTRACKED",
        }
    }

    /// The name the box on the heading answers to, when the group has one.
    fn id(self) -> Option<Target> {
        match self {
            Self::Conflicted => None,
            Self::Tracked => Some(Target::Git(GitEvent::GroupTracked)),
            Self::Untracked => Some(Target::Git(GitEvent::GroupUntracked)),
        }
    }

    /// Whether `change` is listed in this group.
    fn holds(self, change: &Change) -> bool {
        match self {
            Self::Conflicted => change.conflicted,
            Self::Tracked => !change.conflicted && !change.untracked,
            Self::Untracked => !change.conflicted && change.untracked,
        }
    }
}

/// The positions in `changes` of the files of `group` that are in `repository`, a submodule or nothing for the folder's own repository, in the order they came in.
pub fn members(changes: &[Change], group: Group, repository: Option<&str>) -> Vec<usize> {
    changes
        .iter()
        .enumerate()
        .filter(|(_, change)| group.holds(change) && change.is_listed_in(repository))
        .map(|(index, _)| index)
        .collect()
}

/// The colour the letter that says how `change` came to differ is written in.
pub(crate) fn mark_color(letter: &str) -> Color {
    match letter {
        "A" | "U" => Color::from(Role::Success),
        "D" => Color::from(Role::Subtle),
        "C" => Color::from(Role::Danger),
        _ => Color::rgb(0xe6, 0xc8, 0x4f),
    }
}

/// Emits the box that says how much of a file is in the index.
fn staged_box(change: &Change, id: Target) {
    Checkbox::new(change.fully_staged(), id)
        .mixed(change.staged && change.unstaged)
        .build();
}

/// Emits the heading above `files`, the positions in `changes` of the files of `group`, and the box that stages them all: none of them, all of them or some.
#[track_caller]
fn heading(changes: &[Change], group: Group, files: &[usize]) {
    let staged = files
        .iter()
        .filter(|&&index| changes[index].fully_staged())
        .count();
    row_arranged(
        Modifier::new().fill_max_width().padding_each(
            theme::sp(3),
            theme::sp(2),
            theme::sp(3),
            theme::sp(1),
        ),
        Arrangement::SpaceBetween,
        Alignment::Center,
        || {
            rustle::basic_text(
                Modifier::new(),
                format!("{} ({})", group.label(), files.len()),
                theme::text_style(11, 1.4).color(theme::color(Role::Subtle)),
                TextOverflow::Ellipsis,
            );
            if let Some(id) = group.id() {
                Checkbox::new(staged == files.len(), id)
                    .mixed(staged > 0 && staged < files.len())
                    .build();
            }
        },
    );
}

/// How far, in steps, each level of a group's tree indents its rows.
const INDENT: f32 = 3.5;

/// How far, in steps, a file is set in beyond the folder it is in, to line its icon up under the folder's name.
const FILE_OFFSET: f32 = 5.5;

/// A folder of the tree of one group, with the files beneath it.
pub struct GroupFolder {
    /// The group whose tree it is in.
    pub group: Group,
    /// Where the folder is, from the root of the repository.
    pub path: String,
    /// The positions in the changes of every file beneath it.
    pub files: Vec<usize>,
}

/// `path` as it is from `repository`, a submodule or nothing for the folder's own repository.
fn relative<'a>(path: &'a str, repository: Option<&str>) -> &'a str {
    repository
        .and_then(|repository| path.strip_prefix(repository))
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path)
}

/// Where `change` is listed in the tree of `repository`: at its path from there, or, for a submodule moved to another commit, as a row inside the submodule's own folder.
fn tree_path(change: &Change, repository: Option<&str>) -> String {
    let path = relative(&change.path, repository);
    match change.moved_label() {
        Some(label) => format!("{path}/{label}"),
        None => path.to_owned(),
    }
}

/// The folders of `changes` that are submodules moved to another commit, from `repository`.
fn submodule_folders<'a>(changes: &'a [Change], repository: Option<&str>) -> Vec<&'a str> {
    changes
        .iter()
        .filter(|change| change.moved.is_some())
        .map(|change| relative(&change.path, repository))
        .collect()
}

/// The repositories the changes are in when the project holds several side by side, each by its folder name and each once, in the order they came in; nothing inside a submodule, where the changes are all in the one repository.
fn repository_folders<'a>(changes: &'a [Change], repository: Option<&str>) -> Vec<&'a str> {
    let mut found: Vec<&str> = Vec::new();
    if repository.is_none() {
        for name in changes
            .iter()
            .filter_map(|change| change.repository.as_deref())
        {
            if !found.contains(&name) {
                found.push(name);
            }
        }
    }
    found
}

/// The folders of the tree of `repository` whose rows always end at them: submodules moved to another commit and the repositories of a project that holds several.
fn stops<'a>(changes: &'a [Change], repository: Option<&str>) -> Vec<&'a str> {
    let mut found = submodule_folders(changes, repository);
    found.extend(repository_folders(changes, repository));
    found
}

/// The tree of the files of `group` in `repository`: folders that hold only a folder are joined into one row, except that the row of a submodule or of a repository always ends at it.
fn tree(changes: &[Change], members: &[usize], repository: Option<&str>) -> Vec<Entry> {
    let paths: Vec<String> = members
        .iter()
        .map(|&index| tree_path(&changes[index], repository))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    build_stopping(
        &paths,
        Layout {
            compact: true,
            sorted: false,
        },
        &stops(changes, repository),
    )
}

/// Every folder of every group's tree of `repository`, group by group and from the top down, folded or not: the place of a folder in this list is what its row answers to.
pub fn folder_table(changes: &[Change], repository: Option<&str>) -> Vec<GroupFolder> {
    let mut table = Vec::new();
    for group in Group::ALL {
        let files = members(changes, group, repository);
        for folder in folders(&tree(changes, &files, repository)) {
            table.push(GroupFolder {
                group,
                path: folder.path.clone(),
                files: folder.files.iter().map(|&place| files[place]).collect(),
            });
        }
    }
    table
}

/// The key a folded folder is kept under: which group's tree it is in, and where it is.
pub fn fold_key(group: Group, path: &str) -> String {
    format!("{group:?}:{path}")
}

/// The positions in `changes` of the files of `repository` the list shows, top to bottom, leaving out those in folders folded away in `closed`.
pub fn order_shown(
    changes: &[Change],
    closed: &HashSet<String>,
    repository: Option<&str>,
) -> Vec<usize> {
    fn collect(
        entries: &[Entry],
        group: Group,
        files: &[usize],
        closed: &HashSet<String>,
        order: &mut Vec<usize>,
    ) {
        for entry in entries {
            match entry {
                Entry::File { index, .. } => order.push(files[*index]),
                Entry::Folder(folder) if !closed.contains(&fold_key(group, &folder.path)) => {
                    collect(&folder.entries, group, files, closed, order);
                }
                Entry::Folder(_) => {}
            }
        }
    }
    let mut order = Vec::new();
    for group in Group::ALL {
        let files = members(changes, group, repository);
        collect(
            &tree(changes, &files, repository),
            group,
            &files,
            closed,
            &mut order,
        );
    }
    order
}

/// How many commits a submodule moved by, and which way.
fn commit_count(moved: &pm_git::Moved) -> String {
    let count = moved.commits.len();
    let noun = if count == 1 { "commit" } else { "commits" };
    if moved.back {
        format!("{count} {noun} back")
    } else {
        format!("{count} {noun}")
    }
}

/// The tile of a row of the list answering to `id`, as wide as the list, what it holds set in `inset` steps from its start and three from its end.
fn row_tile(id: Target, inset: f32) -> Tile {
    Tile::new(id)
        .modifier(Modifier::new().fill_max_width())
        .height(6.5)
        .gap(2.0)
        .radius(Radius::Sm)
        .inner(Modifier::new().padding_each(theme::sp(inset), 0.0, theme::sp(3), 0.0))
}

/// Emits the row of the file at `index`, `depth` levels down: how it changed, a button that opens it and the box that stages it.
#[track_caller]
fn file_row(state: &WorkspaceState, change: &Change, index: usize, name: &str, depth: usize) {
    let letter = change.mark();
    let tone = mark_color(letter);
    let operations = crate::events::operations();
    let id = Target::Diff(DiffEvent::ChangedFile(index));
    row_tile(id, 3.0 + depth as f32 * INDENT + FILE_OFFSET)
        .on_pick(crate::events::picking(id, move |state, how| {
            state.change_picked(index, how)
        }))
        .on_context(move |at| operations.open_change_menu(index, at))
        .selected(state.git.marked.contains(&index))
        .modifier(Modifier::new().clip())
        .build_with(|| {
            match &change.moved {
                Some(_) => glyph(phosphor::GIT_BRANCH, 3.5, Role::Muted),
                None => file_icon(name, 3.5),
            }
            rustle::basic_text(
                Modifier::new().weight(1.0),
                name,
                theme::line(13, Role::Text),
                TextOverflow::Ellipsis,
            );
            if let Some(moved) = change.moved.as_ref() {
                rustle::basic_text(
                    Modifier::new(),
                    commit_count(moved),
                    theme::line(11, Role::Subtle),
                    TextOverflow::Ellipsis,
                );
            }
            rustle::basic_text(
                Modifier::new(),
                letter,
                theme::mono_style(11, 1.4).color(theme::color(tone)),
                TextOverflow::Ellipsis,
            );
            if change.moved.is_none() {
                Button::icon(
                    phosphor::ARROW_RIGHT,
                    Target::Diff(DiffEvent::OpenArrow(index)),
                )
                .build();
            }
            if !change.conflicted {
                staged_box(change, Target::Diff(DiffEvent::Stage(index)));
            }
        });
}

/// What the branch of the repository `standing` says stands as is written: its name, or the commit on a detached head, and how many commits it is ahead of and behind what it follows.
pub(crate) fn standing_label(standing: &pm_git::Standing) -> String {
    let mut label = match (&standing.branch, &standing.head) {
        (Some(branch), _) => branch.clone(),
        (None, Some(head)) => format!("@ {head}"),
        (None, None) => String::new(),
    };
    if standing.tracking.ahead > 0 {
        label.push_str(&format!(" ↑{}", standing.tracking.ahead));
    }
    if standing.tracking.behind > 0 {
        label.push_str(&format!(" ↓{}", standing.tracking.behind));
    }
    label
}

/// Emits the row of a folder, `depth` levels down, open or folded: a chevron, the box that stages everything in it, its name and what it changed; a repository's row says what it has checked out, from `standings`.
#[track_caller]
fn folder_row(
    changes: &[Change],
    standings: &[pm_git::Standing],
    folder: &Folder,
    files: &[usize],
    position: usize,
    depth: usize,
    open: bool,
) {
    let inside: Vec<usize> = folder.files.iter().map(|&place| files[place]).collect();
    let staged = inside
        .iter()
        .filter(|&&index| changes[index].fully_staged())
        .count();
    let partly = inside.iter().any(|&index| changes[index].staged);
    let added = inside.iter().map(|&index| changes[index].added()).sum();
    let removed = inside.iter().map(|&index| changes[index].removed()).sum();
    let operations = crate::events::operations();
    row_tile(
        Target::Diff(DiffEvent::ChangeFolder(position)),
        3.0 + depth as f32 * INDENT,
    )
    .on_context(move |at| operations.open_folder_change_menu(position, at))
    .build_with(|| {
        glyph(icons::chevron(open), 3.5, Role::Muted);
        Checkbox::new(
            !inside.is_empty() && staged == inside.len(),
            Target::Diff(DiffEvent::ChangeFolderStage(position)),
        )
        .mixed(partly && staged < inside.len())
        .build();
        if stops(changes, None).contains(&folder.path.as_str()) {
            glyph(phosphor::GIT_BRANCH, 3.5, Role::Muted);
        }
        rustle::basic_text(
            Modifier::new().weight(1.0),
            &folder.name,
            theme::line(13, Role::Text),
            TextOverflow::Ellipsis,
        );
        if let Some(standing) = standings
            .iter()
            .find(|standing| standing.path == folder.path)
        {
            rustle::basic_text(
                Modifier::new(),
                standing_label(standing),
                theme::code(11, Role::Subtle),
                TextOverflow::Ellipsis,
            );
        }
        Tally::new(added, removed).size(11).build();
    });
}

/// One row of the changes list: a group's heading, a folder or a file.
enum Row<'a> {
    /// The heading of the group at this place among [`Groups`].
    Heading(usize),
    /// A folder of a group's tree.
    Folder {
        /// The folder.
        folder: &'a Folder,
        /// The positions in the changes of the files of its group.
        files: &'a [usize],
        /// Its place among every group's folders, which is what its row answers to.
        position: usize,
        /// How many levels down it is.
        depth: usize,
        /// Whether it is open.
        open: bool,
    },
    /// A file of a group's tree.
    File {
        /// Its position among the changes.
        at: usize,
        /// What it is called.
        name: &'a str,
        /// How many levels down it is.
        depth: usize,
    },
}

/// Adds to `rows` the rows of `entries` and of everything in their open folders, `depth` levels down; `counter` numbers the folders across the groups as [`folder_table`] does.
fn rows_of<'a>(
    state: &WorkspaceState,
    entries: &'a [Entry],
    group: Group,
    files: &'a [usize],
    depth: usize,
    counter: &mut usize,
    rows: &mut Vec<Row<'a>>,
) {
    for entry in entries {
        match entry {
            Entry::File { name, index } => rows.push(Row::File {
                at: files[*index],
                name,
                depth,
            }),
            Entry::Folder(folder) => {
                let position = *counter;
                *counter += 1;
                let open = !state
                    .closed_folders
                    .contains(&fold_key(group, &folder.path));
                rows.push(Row::Folder {
                    folder,
                    files,
                    position,
                    depth,
                    open,
                });
                if open {
                    rows_of(
                        state,
                        &folder.entries,
                        group,
                        files,
                        depth + 1,
                        counter,
                        rows,
                    );
                } else {
                    *counter += folders(&folder.entries).len();
                }
            }
        }
    }
}

/// The groups of the changes of `session` in the repository the panel works on that have
/// files, in the order they are listed, each with its files and their tree.
pub struct Groups {
    /// Each group that has files, its files by position among the changes and their tree.
    groups: Vec<(Group, Vec<usize>, Vec<Entry>)>,
}

thread_local! {
    /// The groups built last, with the fingerprint of what they were built from, so composing the panel again over the same changes builds no tree.
    static LAST_GROUPS: std::cell::RefCell<Option<(u64, std::rc::Rc<Groups>)>> = const { std::cell::RefCell::new(None) };
}

/// What the groups of `changes` in `repository` are built from, hashed: each file's path, the group it falls in, the repository it is in and how a moved submodule is labelled.
fn fingerprint(changes: &[Change], repository: Option<&str>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    repository.hash(&mut hasher);
    changes.len().hash(&mut hasher);
    for change in changes {
        change.path.hash(&mut hasher);
        change.untracked.hash(&mut hasher);
        change.conflicted.hash(&mut hasher);
        change.submodule.hash(&mut hasher);
        change.repository.hash(&mut hasher);
        change
            .moved
            .as_ref()
            .map(|moved| (&moved.from, &moved.to))
            .hash(&mut hasher);
    }
    hasher.finish()
}

impl Groups {
    /// The groups of the changes of `session` that have files, in the repository of `state`'s
    /// panel; the ones built last when the files and their groups are the same.
    pub fn of(state: &WorkspaceState, session: &Session) -> std::rc::Rc<Self> {
        let repository = state.git.repository.as_deref();
        let stamp = fingerprint(&session.changes, repository);
        if let Some(held) = LAST_GROUPS.with_borrow(|last| {
            last.as_ref()
                .filter(|(held, _)| *held == stamp)
                .map(|(_, groups)| groups.clone())
        }) {
            return held;
        }
        let groups = Group::ALL
            .into_iter()
            .filter_map(|group| {
                let files = members(&session.changes, group, repository);
                if files.is_empty() {
                    return None;
                }
                let entries = tree(&session.changes, &files, repository);
                Some((group, files, entries))
            })
            .collect();
        let built = std::rc::Rc::new(Self { groups });
        LAST_GROUPS.set(Some((stamp, built.clone())));
        built
    }

    /// Every row the list shows, top to bottom: each group's heading over the rows of its tree,
    /// leaving out what is inside folded folders.
    pub fn rows(&self, state: &WorkspaceState) -> Rows<'_> {
        let mut rows = Vec::new();
        let mut counter = 0;
        for (place, (group, files, entries)) in self.groups.iter().enumerate() {
            rows.push(Row::Heading(place));
            rows_of(state, entries, *group, files, 0, &mut counter, &mut rows);
        }
        Rows { groups: self, rows }
    }
}

/// The rows of [`Groups`] in the order the list shows them, so a lazy list composes only the
/// rows in view.
pub struct Rows<'a> {
    /// The groups the rows are of.
    groups: &'a Groups,
    /// The rows, top to bottom.
    rows: Vec<Row<'a>>,
}

/// What a row of [`Rows`] is told apart by, so what a row remembers follows it while rows above it come and go.
#[derive(Hash)]
pub enum RowKey {
    /// The heading of a group.
    Heading(usize),
    /// A folder, by its place among every group's folders.
    Folder(usize),
    /// A file, by its position among the changes.
    File(usize),
}

impl Rows<'_> {
    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// What the row at `place` is told apart by.
    pub fn key(&self, place: usize) -> RowKey {
        match self.rows.get(place) {
            Some(Row::Folder { position, .. }) => RowKey::Folder(*position),
            Some(Row::File { at, .. }) => RowKey::File(*at),
            Some(Row::Heading(group)) => RowKey::Heading(*group),
            None => RowKey::Heading(usize::MAX),
        }
    }

    /// Emits the row at `place`.
    #[track_caller]
    pub fn emit(&self, state: &WorkspaceState, session: &Session, place: usize) {
        match self.rows.get(place) {
            Some(Row::Heading(group)) => {
                if let Some((group, files, _)) = self.groups.groups.get(*group) {
                    heading(&session.changes, *group, files);
                }
            }
            Some(Row::Folder {
                folder,
                files,
                position,
                depth,
                open,
            }) => folder_row(
                &session.changes,
                &session.standings,
                folder,
                files,
                *position,
                *depth,
                *open,
            ),
            Some(Row::File { at, name, depth }) => {
                file_row(state, &session.changes[*at], *at, name, *depth)
            }
            None => {}
        }
    }
}
