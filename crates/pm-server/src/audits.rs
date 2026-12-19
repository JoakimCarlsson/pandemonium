//! Keeping the dependencies of the folders clients watch audited while the reader has dependency audits turned on: one [`omc_audit::Auditor`] per folder does the work, and what it finds is told to every connection watching the folder.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use pm_protocol::{
    AuditAdvisory, DependencyAudit, OutdatedPackage, ServerMessage, VulnerablePackage,
};

use crate::core::Core;

/// How often an auditor looks whether its folder's lockfiles changed.
const LOOK_EVERY: Duration = Duration::from_secs(15);

/// The auditor of one folder and what it last found.
struct Held {
    /// Keeps the folder audited until dropped.
    _auditor: omc_audit::Auditor,
    /// What the last audit found, once one ended.
    last: Arc<Mutex<Option<DependencyAudit>>>,
}

/// The auditors of the folders clients watch, by the folder as clients name it.
#[derive(Default)]
pub(crate) struct Audits {
    /// The auditors running.
    held: Mutex<HashMap<String, Held>>,
}

impl Audits {
    /// Runs an auditor for every folder some connection watches while dependency audits are on, and none while they are off.
    pub(crate) fn sync(&self, core: &Arc<Core>) {
        let wanted = if crate::machine::settings().security.dependency_audit {
            core.folders.directories()
        } else {
            Vec::new()
        };
        let Ok(mut held) = self.held.lock() else {
            return;
        };
        held.retain(|directory, _| wanted.contains(directory));
        for directory in wanted {
            if let std::collections::hash_map::Entry::Vacant(vacant) = held.entry(directory) {
                let started = start(Arc::downgrade(core), vacant.key().clone());
                vacant.insert(started);
            }
        }
    }

    /// What the last audit of the folder `directory` found, while it is audited.
    pub(crate) fn last(&self, directory: &str) -> Option<DependencyAudit> {
        let held = self.held.lock().ok()?;
        let last = held.get(directory)?.last.lock().ok()?;
        last.clone()
    }
}

/// Starts auditing the folder `directory`, telling the connections of `core` that watch it each time an audit ends.
fn start(core: Weak<Core>, directory: String) -> Held {
    let last: Arc<Mutex<Option<DependencyAudit>>> = Arc::default();
    let kept = last.clone();
    let root = crate::handler::place(&directory);
    let auditor = omc_audit::Auditor::start(root, LOOK_EVERY, move |outcome| {
        let audit = told(outcome);
        if let Ok(mut held) = kept.lock() {
            *held = Some(audit.clone());
        }
        let Some(core) = core.upgrade() else {
            return;
        };
        for connection in core.folders.watchers(&directory) {
            let _ = connection.outbox.send(ServerMessage::DependencyAudit {
                directory: directory.clone(),
                audit: audit.clone(),
            });
        }
    });
    Held {
        _auditor: auditor,
        last,
    }
}

/// `outcome`, an audit's report or why it failed, as clients are told it.
fn told(outcome: Result<omc_audit::Report, String>) -> DependencyAudit {
    let report = match outcome {
        Ok(report) => report,
        Err(reason) => {
            return DependencyAudit {
                failed: Some(reason),
                ..DependencyAudit::default()
            };
        }
    };
    DependencyAudit {
        files: report.files,
        packages: report.packages as u64,
        vulnerable: report
            .vulnerable
            .into_iter()
            .map(|found| VulnerablePackage {
                ecosystem: found.ecosystem.name().to_owned(),
                name: found.name,
                version: found.version,
                direct: found.direct,
                files: found.files,
                advisories: found
                    .advisories
                    .into_iter()
                    .map(|advisory| AuditAdvisory {
                        id: advisory.id,
                        cves: advisory.cves,
                        summary: advisory.summary,
                        severity: advisory.severity,
                        fixed: advisory.fixed,
                    })
                    .collect(),
            })
            .collect(),
        outdated: report
            .outdated
            .into_iter()
            .map(|behind| OutdatedPackage {
                ecosystem: behind.ecosystem.name().to_owned(),
                name: behind.name,
                current: behind.current,
                latest: behind.latest,
                major: behind.major,
                deprecated: behind.deprecated,
            })
            .collect(),
        notes: report.notes,
        failed: None,
    }
}

#[cfg(test)]
/// Tests for telling clients what an audit found.
mod tests {
    use super::*;

    /// A failed audit is told with its reason, and a report keeps what it found.
    #[test]
    fn outcomes_are_told() {
        let failed = told(Err("offline".to_owned()));
        assert_eq!(failed.failed.as_deref(), Some("offline"));
        let report = omc_audit::Report {
            files: vec!["go.mod".to_owned()],
            packages: 1,
            ..omc_audit::Report::default()
        };
        let found = told(Ok(report));
        assert_eq!(found.files, ["go.mod"]);
        assert_eq!(found.packages, 1);
        assert!(found.failed.is_none());
    }
}
