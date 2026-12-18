//! Preservation engine (Milestone 6, handbook Part VI, ADR-009 pending
//! operationalisation of replica diversity).
//!
//! Deterministic and explainable by design: the same inputs always
//! produce the same assessment, with human-readable reasons. Only
//! *verified, independent* copies count — announcements and accepted
//! reservations are deliberately absent from the input model. Two
//! devices of one identity must be collapsed by the caller into one
//! copy before assessment (the engine cannot detect Sybils by itself).

#![forbid(unsafe_code)]

use abc_domain::Cid;
use serde::{Deserialize, Serialize};

/// Inputs for one preservation assessment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreservationInput {
    pub cid: Cid,
    /// Verified copies held by independent identities/devices.
    /// Independence is counted by distinct Ed25519 signer keys
    /// (ADR-009 accepted definition); devices of one identity collapse
    /// into a single copy.
    pub verified_copies: usize,
    /// Decay-weighted recent observations (7-day half-life per ADR-009).
    /// Observations influence urgency but never count as copies.
    pub observations_weight: f64,
    pub size_bytes: u64,
    /// Remaining voluntary storage quota (bytes). `None` = unlimited.
    pub quota_remaining_bytes: Option<u64>,
    /// Community priority, 0 (low) ..= 10 (critical).
    pub community_priority: u8,
    /// User-pinned content is never a candidate for eviction.
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Ensure a verified replica is stored (subject to quota).
    Preserve,
    /// Watch: healthy enough today, re-evaluate later.
    Monitor,
    /// No action needed.
    Ignore,
}

/// Explainable assessment result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assessment {
    pub cid: Cid,
    pub decision: Decision,
    /// 0.0 (safe) ..= 10.0 (critical), deterministic from the inputs.
    pub risk_score: f64,
    pub reasons: Vec<String>,
}

fn clamp_priority(priority: u8) -> f64 {
    f64::from(priority.min(10)) / 10.0
}

/// Deterministic risk assessment (handbook §20–§23 initial algorithm).
pub fn assess(input: &PreservationInput) -> Assessment {
    let mut reasons = Vec::new();
    // Scarcity dominates: few verified independent copies = high risk.
    let scarcity = match input.verified_copies {
        0 => 6.0,
        1 => 4.5,
        2 => 3.0,
        3 => 1.5,
        _ => 0.5,
    };
    reasons.push(format!(
        "{} verified independent copies",
        input.verified_copies
    ));
    // Observation recency modulates confidence, never counts as copies.
    let observation_abundance = input.observations_weight.min(5.0) * 0.2;
    if input.observations_weight < 0.05 {
        reasons.push("no recent observations".to_string());
    } else {
        reasons.push(format!(
            "{:.1} decay-weighted recent observations (not copies)",
            input.observations_weight
        ));
    }
    let priority_boost = clamp_priority(input.community_priority) * 2.0;
    if input.community_priority >= 7 {
        reasons.push(format!(
            "high community priority ({})",
            input.community_priority
        ));
    }
    let size_factor = if input.size_bytes > 64 * 1024 * 1024 {
        0.5
    } else {
        0.0
    };
    let raw = scarcity - observation_abundance + priority_boost + size_factor;
    let risk_score = (raw.clamp(0.0, 10.0) * 10.0).round() / 10.0;

    let over_quota = matches!(input.quota_remaining_bytes, Some(quota) if input.size_bytes > quota);
    if over_quota {
        reasons.push("exceeds remaining quota; cannot preserve now".to_string());
    }
    if input.pinned {
        reasons.push("pinned by user (never evicted)".to_string());
    }

    let decision = if input.verified_copies <= 2 || input.pinned {
        if over_quota && !input.pinned {
            reasons.push("queued pending available capacity".to_string());
            Decision::Monitor
        } else {
            Decision::Preserve
        }
    } else if risk_score >= 3.0 || input.community_priority >= 8 {
        Decision::Monitor
    } else {
        Decision::Ignore
    };

    Assessment {
        cid: input.cid.clone(),
        decision,
        risk_score,
        reasons,
    }
}

/// Preservation task lifecycle (handbook §19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Proposed,
    Queued,
    Accepted,
    Storing,
    Verified,
    Expired,
    Released,
    Failed,
}

impl TaskState {
    /// Legal transitions. `Verified` is reachable only from `Storing`
    /// (a reservation (`Accepted`) is never a preserved copy).
    pub fn can_transition(self, to: TaskState) -> bool {
        use TaskState::*;
        matches!(
            (self, to),
            (Proposed, Queued)
                | (Queued, Accepted)
                | (Accepted, Storing)
                | (Storing, Verified)
                | (Storing, Failed)
                | (Accepted, Expired)
                | (Accepted, Released)
                | (Queued, Expired)
                | (Proposed, Released)
                | (Failed, Queued)
        )
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, TaskState::Verified | TaskState::Released)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(verified_copies: usize) -> PreservationInput {
        PreservationInput {
            cid: Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap(),
            verified_copies,
            observations_weight: 1.0,
            size_bytes: 1024,
            quota_remaining_bytes: Some(1_000_000),
            community_priority: 5,
            pinned: false,
        }
    }

    #[test]
    fn scarce_documents_are_preserved() {
        assert_eq!(assess(&input(0)).decision, Decision::Preserve);
        assert_eq!(assess(&input(2)).decision, Decision::Preserve);
    }

    #[test]
    fn healthy_documents_are_ignored() {
        let mut healthy = input(6);
        healthy.observations_weight = 5.0;
        healthy.community_priority = 1;
        let assessment = assess(&healthy);
        assert_eq!(assessment.decision, Decision::Ignore);
        assert!(assessment.risk_score < 3.0);
    }

    #[test]
    fn over_quota_scarce_document_waits_instead_of_preserving() {
        let mut scarce = input(1);
        scarce.quota_remaining_bytes = Some(512);
        let assessment = assess(&scarce);
        assert_eq!(assessment.decision, Decision::Monitor);
        assert!(assessment
            .reasons
            .iter()
            .any(|reason| reason.contains("quota")));
    }

    #[test]
    fn pinned_is_never_ignored() {
        let mut pinned = input(9);
        pinned.pinned = true;
        assert_ne!(assess(&pinned).decision, Decision::Ignore);
    }

    #[test]
    fn assessment_is_deterministic_and_explained() {
        let first = assess(&input(2));
        let second = assess(&input(2));
        assert_eq!(first, second);
        assert!(!first.reasons.is_empty());
        assert!(first
            .reasons
            .iter()
            .any(|reason| reason.contains("verified independent copies")));
    }

    #[test]
    fn task_state_machine_rules() {
        use TaskState::*;
        assert!(Proposed.can_transition(Queued));
        assert!(Accepted.can_transition(Storing));
        assert!(Storing.can_transition(Verified));
        // Reservation is not preservation:
        assert!(!Accepted.can_transition(Verified));
        assert!(!Proposed.can_transition(Verified));
        assert!(Verified.is_terminal());
        assert!(!Storing.is_terminal());
    }
}
