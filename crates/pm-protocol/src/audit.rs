//! What an audit of a project's dependencies found: the package versions its lockfiles pin that have known vulnerabilities, and the direct dependencies behind their newest release.

use serde::{Deserialize, Serialize};

/// One advisory that affects a package version.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuditAdvisory {
    /// Its id in the OSV database, such as `GHSA-xxxx-xxxx-xxxx` or `RUSTSEC-2024-0001`.
    pub id: String,
    /// Its CVE ids, when it has any.
    pub cves: Vec<String>,
    /// Its one-line summary; empty when unknown.
    pub summary: String,
    /// How severe it is: `LOW`, `MODERATE`, `HIGH` or `CRITICAL` as the database rates it, a CVSS vector, or empty when unrated.
    pub severity: String,
    /// The versions that fix it.
    pub fixed: Vec<String>,
}

/// A package version with known vulnerabilities.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VulnerablePackage {
    /// Its registry, as the OSV database names it, such as `crates.io`, `npm` or `PyPI`.
    pub ecosystem: String,
    /// Its name.
    pub name: String,
    /// The version pinned.
    pub version: String,
    /// Whether the project names it itself, rather than getting it through another package.
    pub direct: bool,
    /// The lockfiles pinning it, from the root of the project.
    pub files: Vec<String>,
    /// The advisories affecting it, most severe first.
    pub advisories: Vec<AuditAdvisory>,
}

/// A direct dependency behind its newest release, or deprecated.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutdatedPackage {
    /// Its registry, as the OSV database names it.
    pub ecosystem: String,
    /// Its name.
    pub name: String,
    /// The version pinned.
    pub current: String,
    /// The newest stable version; the pinned one when the package is only deprecated.
    pub latest: String,
    /// Whether reaching the newest crosses a breaking release.
    pub major: bool,
    /// Why it is deprecated, when its registry says it is.
    pub deprecated: Option<String>,
}

/// What the last audit of a project's dependencies found.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DependencyAudit {
    /// The lockfiles read, from the root of the project.
    pub files: Vec<String>,
    /// How many distinct package versions they pin.
    pub packages: u64,
    /// The package versions with known vulnerabilities, most severe first.
    pub vulnerable: Vec<VulnerablePackage>,
    /// The direct dependencies behind or deprecated, breaking releases first.
    pub outdated: Vec<OutdatedPackage>,
    /// What could not be read or asked, such as a binary lockfile or a registry that did not answer.
    pub notes: Vec<String>,
    /// Why the audit could not be made, such as the vulnerability database being unreachable; nothing when it was.
    pub failed: Option<String>,
}
