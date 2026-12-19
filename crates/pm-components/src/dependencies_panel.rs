//! The dependencies tab of the dock: what the last audit of the project's dependencies found, the vulnerable packages first, most severe first, then the direct dependencies behind their newest release; and the desktop notification when an audit finds vulnerabilities that were not there before.

use std::collections::BTreeSet;

use crate::dock::BottomTab;
use crate::parts::line;
use crate::state::{Outgoing, ProblemsKey, WorkspaceState};
use crate::theme;
use crate::theme::{Role, color};
use crate::viewer::severity_role;
use pm_protocol::{AuditAdvisory, DependencyAudit, OutdatedPackage, Severity, VulnerablePackage};
use rustle::Modifier;
use rustle::{Alignment, Arrangement};

/// The most advisories listed under one package; the rest are counted.
const MOST_ADVISORIES: usize = 8;

/// What the tab shows while audits are off.
const TURNED_OFF: &str = "Dependency audits are off. Turn them on in Settings, Security.";

/// What the tab shows before the first audit of the project arrives.
const NOT_YET: &str = "The project's dependencies have not been audited yet.";

/// What the tab shows when the project has no lockfile.
const NO_LOCKFILES: &str = "No lockfile that pins package versions was found in the project.";

/// The title of the desktop notification.
const NOTIFICATION_TITLE: &str = "Vulnerable dependencies";

/// How bad an advisory rated `severity` is, as the colour of its dot says.
fn severity_of(severity: &str) -> Severity {
    match severity {
        "CRITICAL" | "HIGH" => Severity::Error,
        "MODERATE" | "MEDIUM" => Severity::Warning,
        _ => Severity::Information,
    }
}

/// The packages `audit` found vulnerable, each as `ecosystem name version`, to tell new findings from known ones.
fn vulnerable_names(audit: &DependencyAudit) -> BTreeSet<String> {
    audit
        .vulnerable
        .iter()
        .map(|found| format!("{} {} {}", found.ecosystem, found.name, found.version))
        .collect()
}

impl WorkspaceState {
    /// Shows the dock with the dependencies tab in it.
    pub fn show_dependencies(&mut self) {
        self.bottom = BottomTab::Dependencies;
        self.terminal = true;
        self.dependencies_scroll.jump_to(0.0);
    }

    /// The folders, each with the machine it is on, whose audit the dock shows for the session it is about: the session's own folder first, then its project's.
    fn audit_keys(&self) -> Vec<ProblemsKey> {
        let Some(session) = self.docked() else {
            return Vec::new();
        };
        let Some(host) = self.machine_of(session) else {
            return Vec::new();
        };
        let mut keys = vec![(host.clone(), session.directory.clone())];
        if let Some(project) = session.project.and_then(|at| self.projects.get(at)) {
            keys.push((host, project.directory().to_string_lossy().into_owned()));
        }
        keys
    }

    /// What the last audit of the folder of the session the dock is about found, when it was audited.
    pub fn current_dependency_audit(&self) -> Option<&DependencyAudit> {
        self.audit_keys()
            .iter()
            .find_map(|key| self.dependency_audits.get(key))
    }

    /// The state after the server on `host` said what the audit of the folder `directory` found. When the folder is a project's and the audit found vulnerable packages that its last one did not, the reader is told with a desktop notification.
    pub fn with_dependency_audit(
        mut self,
        host: Option<String>,
        directory: String,
        audit: DependencyAudit,
    ) -> Self {
        let key = (host, directory);
        let known = self
            .dependency_audits
            .get(&key)
            .map(vulnerable_names)
            .unwrap_or_default();
        let fresh = vulnerable_names(&audit).difference(&known).count();
        let project = self
            .projects
            .iter()
            .find(|project| {
                project.host() == key.0 && project.directory().to_string_lossy() == key.1
            })
            .map(|project| project.name.clone());
        if let Some(name) = project
            && fresh > 0
        {
            let body = match fresh {
                1 => format!("1 newly found package with known vulnerabilities in {name}."),
                many => {
                    format!("{many} newly found packages with known vulnerabilities in {name}.")
                }
            };
            self.outbox.push(Outgoing::Notify {
                title: NOTIFICATION_TITLE.to_owned(),
                body,
                how: pm_config::Notification::Desktop,
            });
        }
        self.dependency_audits.insert(key, audit);
        self
    }
}

/// How many packages the tab's label counts: the vulnerable ones of the audit the dock shows.
pub fn tally(state: &WorkspaceState) -> usize {
    if !state.machine.security.dependency_audit {
        return 0;
    }
    state
        .current_dependency_audit()
        .map_or(0, |audit| audit.vulnerable.len())
}

/// Emits a row of the tab, `indent` in from the left: a dot of `dot`'s colour unless it is nothing, then `texts`, each with its size and role.
fn row(dot: Option<Role>, texts: &[(String, u32, Role)], indent: f32) {
    rustle::row_arranged(
        Modifier::new()
            .fill_max_width()
            .height(theme::sp(6))
            .clip()
            .padding_xy(theme::sp(3) + indent, 0.0),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Center,
        || {
            if let Some(role) = dot {
                rustle::spacer(
                    Modifier::new()
                        .size(theme::sp(2), theme::sp(2))
                        .background_rounded(color(role), 4.0),
                );
            }
            for (text, size, role) in texts {
                line(text.clone(), *size, 1.4, *role);
            }
        },
    );
}

/// Emits a line of the tab that is not about one package, such as a heading or a note.
fn note(text: &str, role: Role) {
    row(None, &[(text.to_owned(), 12, role)], 0.0);
}

/// Emits a vulnerable package and its advisories.
fn vulnerable(found: &VulnerablePackage) {
    let worst = found
        .advisories
        .first()
        .map_or(Severity::Information, |advisory| {
            severity_of(&advisory.severity)
        });
    let reach = if found.direct { "direct" } else { "transitive" };
    row(
        Some(severity_role(worst)),
        &[
            (format!("{} {}", found.name, found.version), 12, Role::Text),
            (
                format!("{}, {reach}, {}", found.ecosystem, found.files.join(", ")),
                11,
                Role::Subtle,
            ),
        ],
        0.0,
    );
    for advisory in found.advisories.iter().take(MOST_ADVISORIES) {
        advisory_row(advisory);
    }
    if found.advisories.len() > MOST_ADVISORIES {
        row(
            None,
            &[(
                format!("and {} more", found.advisories.len() - MOST_ADVISORIES),
                11,
                Role::Subtle,
            )],
            theme::sp(4),
        );
    }
}

/// Emits one advisory under its package: its severity, ids, summary and the versions that fix it.
fn advisory_row(advisory: &AuditAdvisory) {
    let mut ids = advisory.id.clone();
    if !advisory.cves.is_empty() {
        ids = format!("{ids} ({})", advisory.cves.join(", "));
    }
    let mut texts = Vec::new();
    if !advisory.severity.is_empty() && !advisory.severity.starts_with("CVSS") {
        let role = severity_role(severity_of(&advisory.severity));
        texts.push((advisory.severity.clone(), 11, role));
    }
    texts.push((ids, 11, Role::Text));
    if !advisory.summary.is_empty() {
        texts.push((advisory.summary.clone(), 11, Role::Subtle));
    }
    if !advisory.fixed.is_empty() {
        let fixed = format!("fixed in {}", advisory.fixed.join(", "));
        texts.push((fixed, 11, Role::Subtle));
    }
    row(None, &texts, theme::sp(4));
}

/// Emits a direct dependency behind its newest release, or deprecated.
fn outdated(behind: &OutdatedPackage) {
    let mut texts = vec![(behind.name.clone(), 12, Role::Text)];
    if behind.latest == behind.current {
        texts.push((behind.current.clone(), 11, Role::Subtle));
    } else {
        let major = if behind.major { ", breaking" } else { "" };
        let step = format!("{} to {}{major}", behind.current, behind.latest);
        texts.push((step, 11, Role::Subtle));
    }
    texts.push((behind.ecosystem.clone(), 11, Role::Subtle));
    if let Some(reason) = &behind.deprecated {
        texts.push((format!("deprecated: {reason}"), 11, Role::Subtle));
    }
    row(None, &texts, 0.0);
}

/// Emits what `audit` found.
fn findings(audit: &DependencyAudit) {
    if let Some(reason) = &audit.failed {
        note(&format!("The audit failed: {reason}"), Role::Subtle);
        return;
    }
    if audit.files.is_empty() {
        note(NO_LOCKFILES, Role::Subtle);
        return;
    }
    note(
        &format!(
            "{} packages in {}: {} with known vulnerabilities, {} direct dependencies outdated or deprecated.",
            audit.packages,
            audit.files.join(", "),
            audit.vulnerable.len(),
            audit.outdated.len()
        ),
        Role::Subtle,
    );
    for found in &audit.vulnerable {
        vulnerable(found);
    }
    if !audit.outdated.is_empty() {
        note("Outdated or deprecated direct dependencies", Role::Text);
    }
    for behind in &audit.outdated {
        outdated(behind);
    }
    for text in &audit.notes {
        note(text, Role::Subtle);
    }
}

/// Emits the tab: what the last audit of the project found, scrolled as the state says.
pub fn dependencies_tab(state: &WorkspaceState) {
    rustle::column_arranged(
        Modifier::new()
            .weight(1.0)
            .clip()
            .vertical_scroll(&state.dependencies_scroll)
            .fill_max_width(),
        Arrangement::Start,
        Alignment::Start,
        || {
            if !state.machine.security.dependency_audit {
                note(TURNED_OFF, Role::Subtle);
                return;
            }
            match state.current_dependency_audit() {
                Some(audit) => findings(audit),
                None => note(NOT_YET, Role::Subtle),
            }
        },
    );
}

#[cfg(test)]
/// Tests for the dependencies tab's state.
mod tests {
    use super::*;

    /// An audit finding the package `name`.
    fn audit(name: &str) -> DependencyAudit {
        DependencyAudit {
            vulnerable: vec![VulnerablePackage {
                ecosystem: "npm".into(),
                name: name.into(),
                version: "1.0.0".into(),
                ..VulnerablePackage::default()
            }],
            ..DependencyAudit::default()
        }
    }

    /// Only vulnerabilities a folder's last audit did not find are notified, and only for project folders.
    #[test]
    fn new_findings_are_notified_once() {
        let mut state = WorkspaceState::default();
        state
            .projects
            .push(crate::project::Project::from_source("/work/app").unwrap());
        let notified = |state: &WorkspaceState| {
            state
                .outbox
                .iter()
                .filter(|sent| matches!(sent, Outgoing::Notify { .. }))
                .count()
        };
        state = state.with_dependency_audit(None, "/work/app".into(), audit("a"));
        assert_eq!(notified(&state), 1);
        state = state.with_dependency_audit(None, "/work/app".into(), audit("a"));
        assert_eq!(notified(&state), 1);
        state = state.with_dependency_audit(None, "/work/app".into(), audit("b"));
        assert_eq!(notified(&state), 2);
        state = state.with_dependency_audit(None, "/work/worktree".into(), audit("c"));
        assert_eq!(notified(&state), 2);
        assert_eq!(state.dependency_audits.len(), 2);
    }
}
