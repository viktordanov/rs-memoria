//! Three-way merge of two review states that share an ancestor.
//!
//! The rule picks whole review records. It never combines two records and
//! never decides freshness: a kept record still has to match the merged
//! files before its document is current.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::path::DocumentId;
use crate::review::{Invalidation, ReviewRecord, ReviewState, StateError};

/// Why two states cannot be merged. The caller keeps both versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeError {
    /// One side has a lower invalidation counter than the ancestor.
    CounterReset { base: u64, side: u64 },
    /// Both sides assigned this id, and the requests are not known to be equal.
    RequestIdReused { id: u64 },
    /// An active request disagrees with the ancestor's request of that id.
    RequestChanged { id: u64 },
    /// The merged state would be invalid.
    Invalid(StateError),
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MergeError::CounterReset { base, side } => write!(
                f,
                "next_invalidation_id went back from {base} to {side} on one side, so its request ids cannot be compared"
            ),
            MergeError::RequestIdReused { id } => write!(
                f,
                "both sides created invalidation {id}, and the two requests are not known to be the same"
            ),
            MergeError::RequestChanged { id } => write!(
                f,
                "invalidation {id} differs from the request that the common ancestor recorded"
            ),
            MergeError::Invalid(err) => write!(f, "the merged state is invalid: {err}"),
        }
    }
}

impl std::error::Error for MergeError {}

/// A merged state and the documents whose review changed since the ancestor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateMerge {
    pub state: ReviewState,
    /// Documents whose record changed on exactly one side.
    pub one_side: Vec<DocumentId>,
    /// Documents whose record changed on both sides, to different records.
    pub both_sides: Vec<DocumentId>,
}

/// Which version supplies a document's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Both sides hold the same record, or none.
    Same,
    Ours,
    Theirs,
}

fn active(state: &ReviewState) -> BTreeMap<u64, &Invalidation> {
    state.invalidations.iter().map(|i| (i.id, i)).collect()
}

fn same_request(a: &Invalidation, b: &Invalidation) -> bool {
    a.scope == b.scope
        && a.reason == b.reason
        && a.created_at == b.created_at
        && a.targets == b.targets
}

/// The newer review. The remaining keys only make the choice independent of
/// the side order, because a rebase swaps the sides.
fn newer(a: &ReviewRecord, b: &ReviewRecord) -> Ordering {
    a.reviewed_at
        .cmp(&b.reviewed_at)
        .then_with(|| a.git.base_commit.cmp(&b.git.base_commit))
        .then_with(|| a.token_digest.cmp(&b.token_digest))
        .then_with(|| a.note.as_str().cmp(b.note.as_str()))
}

/// Whether `side` answered, or may have answered, a request about `document`
/// that `other` never saw. A completed request leaves active storage, so its
/// targets are unknown and the answer is yes.
fn answered_unseen(side: &ReviewState, other: &ReviewState, document: &DocumentId) -> bool {
    let unseen = side
        .next_invalidation_id
        .saturating_sub(other.next_invalidation_id);
    let listed: Vec<&Invalidation> = side
        .invalidations
        .iter()
        .filter(|i| i.id >= other.next_invalidation_id)
        .collect();
    (listed.len() as u64) < unseen
        || listed
            .iter()
            .any(|i| i.targets.contains(document) && !i.pending.contains(document))
}

/// Refuse ids that could name two different requests.
fn check_requests(
    base: &ReviewState,
    ours: &ReviewState,
    theirs: &ReviewState,
) -> Result<(), MergeError> {
    let first_new = base.next_invalidation_id;
    for side in [ours, theirs] {
        if side.next_invalidation_id < first_new {
            return Err(MergeError::CounterReset {
                base: first_new,
                side: side.next_invalidation_id,
            });
        }
    }
    let (known, left, right) = (active(base), active(ours), active(theirs));
    for (id, request) in left.iter().chain(&right) {
        if *id < first_new && !known.get(id).is_some_and(|old| same_request(old, request)) {
            return Err(MergeError::RequestChanged { id: *id });
        }
    }
    // Both sides assigned every id in this range. Each one must still be
    // active on both sides, because a completed request cannot be compared.
    let shared_end = ours.next_invalidation_id.min(theirs.next_invalidation_id);
    let mut expected = first_new;
    for (id, request) in left.range(first_new..) {
        let same = right.get(id).is_some_and(|r| same_request(request, r));
        if *id != expected || !same {
            break;
        }
        expected += 1;
    }
    if expected < shared_end {
        return Err(MergeError::RequestIdReused { id: expected });
    }
    Ok(())
}

impl ReviewState {
    /// Merge two states record by record against their common ancestor.
    ///
    /// A record that changed on one side is taken from that side. When both
    /// sides changed it, the later review stays, unless one side answered a
    /// request that the other side never saw: then that side's record stays.
    /// A request stays pending for a document unless the side that supplies
    /// the document's record had cleared it.
    pub fn merge(
        base: &ReviewState,
        ours: &ReviewState,
        theirs: &ReviewState,
    ) -> Result<StateMerge, MergeError> {
        check_requests(base, ours, theirs)?;
        let documents: BTreeSet<&DocumentId> = base
            .reviews
            .keys()
            .chain(ours.reviews.keys())
            .chain(theirs.reviews.keys())
            .collect();
        let mut sources: BTreeMap<&DocumentId, Source> = BTreeMap::new();
        let mut reviews = BTreeMap::new();
        let (mut one_side, mut both_sides) = (Vec::new(), Vec::new());
        for document in documents {
            let old = base.reviews.get(document);
            let (left, right) = (ours.reviews.get(document), theirs.reviews.get(document));
            let both = left != right && left != old && right != old;
            let source = if left == right {
                Source::Same
            } else if right == old {
                one_side.push(document.clone());
                Source::Ours
            } else if left == old {
                one_side.push(document.clone());
                Source::Theirs
            } else {
                both_sides.push(document.clone());
                match (left, right) {
                    (Some(_), None) => Source::Ours,
                    (None, _) => Source::Theirs,
                    (Some(a), Some(b)) => {
                        if answered_unseen(ours, theirs, document) {
                            Source::Ours
                        } else if answered_unseen(theirs, ours, document)
                            || newer(a, b) == Ordering::Less
                        {
                            Source::Theirs
                        } else {
                            Source::Ours
                        }
                    }
                }
            };
            sources.insert(document, source);
            let kept = if source == Source::Theirs {
                right
            } else {
                left
            };
            if let Some(record) = kept {
                let mut record = record.clone();
                if both {
                    // The revision counts reviews of the document, so it
                    // never goes below either side.
                    record.revision = record
                        .revision
                        .max(ours.document_revision(document))
                        .max(theirs.document_revision(document));
                }
                reviews.insert(document.clone(), record);
            }
        }

        let (left, right) = (active(ours), active(theirs));
        let ids: BTreeSet<u64> = left.keys().chain(right.keys()).copied().collect();
        let mut invalidations = Vec::new();
        for id in ids {
            let waits = |side: &BTreeMap<u64, &Invalidation>, document: &DocumentId| {
                side.get(&id).is_some_and(|i| i.pending.contains(document))
            };
            let Some(request) = left.get(&id).or_else(|| right.get(&id)) else {
                continue;
            };
            let mut merged = (*request).clone();
            merged.pending = merged
                .targets
                .iter()
                .filter(|document| {
                    let (l, r) = (waits(&left, document), waits(&right, document));
                    match sources.get(*document).copied().unwrap_or(Source::Same) {
                        Source::Ours if id < ours.next_invalidation_id => l,
                        Source::Theirs if id < theirs.next_invalidation_id => r,
                        _ => l || r,
                    }
                })
                .cloned()
                .collect();
            if !merged.pending.is_empty() {
                invalidations.push(merged);
            }
        }

        let state = ReviewState {
            // Every change since the ancestor counts once.
            revision: ours
                .revision
                .saturating_add(theirs.revision.saturating_sub(base.revision))
                .max(theirs.revision),
            next_invalidation_id: ours.next_invalidation_id.max(theirs.next_invalidation_id),
            reviews,
            invalidations,
        };
        state.validate().map_err(MergeError::Invalid)?;
        Ok(StateMerge {
            state,
            one_side,
            both_sides,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guidance::GuidanceDigest;
    use crate::manifest::{FileInput, Hash64, InputManifest};
    use crate::path::ProjectPath;
    use crate::review::{
        AckRequest, GitContext, InvalidationScope, Reason, ReviewNote, ReviewResult, ReviewerName,
        Timestamp,
    };

    fn doc(p: &str) -> DocumentId {
        DocumentId::parse(p).unwrap()
    }

    /// Review `d` at minute `at` with inputs `hash`, covering every active request.
    fn ack(state: &mut ReviewState, d: &str, hash: u64, at: u32) {
        let manifest = InputManifest::new(
            doc(d),
            Hash64(1),
            4,
            Hash64(2),
            vec![FileInput {
                path: ProjectPath::parse("a.rs").unwrap(),
                bytes: 1,
                hash: Hash64(hash),
            }],
            vec![],
        )
        .unwrap();
        let covered = state
            .active_invalidations_for(&doc(d))
            .iter()
            .map(|i| (i.id, i.reason.as_str().to_string()))
            .collect();
        state
            .acknowledge(AckRequest {
                document: doc(d),
                packet_revision: state.document_revision(&doc(d)),
                packet_manifest: manifest.clone(),
                current_manifest: manifest,
                covered,
                input_fingerprint: Hash64(hash),
                token_digest: Hash64(hash),
                guidance: GuidanceDigest(Hash64(6)),
                reviewed_at: Timestamp(format!("2026-09-07T12:{at:02}:00Z")),
                reviewer: ReviewerName::parse("fixture").unwrap(),
                result: ReviewResult::NoUpdate,
                note: ReviewNote::parse("The summary describes all reviewed inputs.").unwrap(),
                git: GitContext::default(),
                coverage: vec![],
            })
            .unwrap();
    }

    fn request(state: &mut ReviewState, targets: &[&str], reason: &str) -> u64 {
        state
            .add_invalidation(
                InvalidationScope::All,
                Reason::parse(reason).unwrap(),
                targets.iter().map(|t| doc(t)).collect(),
                Timestamp("2026-09-07T12:30:00Z".into()),
            )
            .unwrap()
    }

    fn base() -> ReviewState {
        let mut state = ReviewState::empty();
        for d in ["README.md", "a/README.md", "b/README.md"] {
            ack(&mut state, d, 1, 0);
        }
        state
    }

    /// Merge in both side orders and require one answer.
    fn merge(base: &ReviewState, a: &ReviewState, b: &ReviewState) -> StateMerge {
        let one = ReviewState::merge(base, a, b).unwrap();
        let two = ReviewState::merge(base, b, a).unwrap();
        assert_eq!(one, two, "the side order must not matter");
        one
    }

    fn inputs(state: &ReviewState, d: &str) -> u64 {
        state.reviews[&doc(d)].input_fingerprint.0
    }

    #[test]
    fn reviews_of_different_documents_are_both_kept() {
        let base = base();
        let (mut a, mut b) = (base.clone(), base.clone());
        ack(&mut a, "a/README.md", 2, 1);
        ack(&mut b, "b/README.md", 3, 2);
        let merged = merge(&base, &a, &b);
        assert_eq!(merged.one_side, [doc("a/README.md"), doc("b/README.md")]);
        assert!(merged.both_sides.is_empty());
        assert_eq!(
            merged.state.reviews[&doc("a/README.md")],
            a.reviews[&doc("a/README.md")]
        );
        assert_eq!(
            merged.state.reviews[&doc("b/README.md")],
            b.reviews[&doc("b/README.md")]
        );
        assert_eq!(merged.state.revision, base.revision + 2);
    }

    #[test]
    fn the_later_review_wins_and_the_revision_never_goes_back() {
        let base = base();
        let (mut a, mut b) = (base.clone(), base.clone());
        ack(&mut a, "README.md", 2, 1);
        ack(&mut a, "README.md", 3, 2);
        ack(&mut b, "README.md", 4, 9);
        let merged = merge(&base, &a, &b);
        assert_eq!(merged.both_sides, [doc("README.md")]);
        assert_eq!(inputs(&merged.state, "README.md"), 4);
        assert_eq!(merged.state.document_revision(&doc("README.md")), 3);
    }

    #[test]
    fn reviews_in_the_same_second_merge_the_same_way_in_both_orders() {
        let base = base();
        let (mut a, mut b) = (base.clone(), base.clone());
        ack(&mut a, "README.md", 2, 5);
        ack(&mut b, "README.md", 3, 5);
        merge(&base, &a, &b);
    }

    #[test]
    fn a_request_raised_on_one_side_stays_pending() {
        let base = base();
        let (mut a, mut b) = (base.clone(), base.clone());
        let id = request(&mut a, &["README.md", "a/README.md"], "The policy changed");
        // The other side reviews a target later, without seeing the request.
        ack(&mut b, "README.md", 4, 50);
        let merged = merge(&base, &a, &b).state;
        assert_eq!(merged.invalidations.len(), 1);
        assert_eq!(merged.invalidations[0].id, id);
        assert_eq!(
            merged.invalidations[0].pending,
            [doc("README.md"), doc("a/README.md")]
        );
    }

    #[test]
    fn an_answer_to_an_unseen_request_beats_a_later_review() {
        let base = base();
        for complete in [false, true] {
            let (mut a, mut b) = (base.clone(), base.clone());
            request(&mut a, &["README.md", "a/README.md"], "The policy changed");
            ack(&mut a, "README.md", 2, 31);
            if complete {
                // The finished request leaves active storage.
                ack(&mut a, "a/README.md", 2, 32);
                assert!(a.invalidations.is_empty());
            }
            ack(&mut b, "README.md", 3, 50);
            let merged = merge(&base, &a, &b).state;
            assert_eq!(inputs(&merged, "README.md"), 2, "complete: {complete}");
        }
    }

    #[test]
    fn a_review_clears_an_old_request_for_its_own_document_only() {
        let mut base = base();
        request(
            &mut base,
            &["README.md", "a/README.md", "b/README.md"],
            "The policy changed",
        );
        let (mut a, mut b) = (base.clone(), base.clone());
        ack(&mut a, "a/README.md", 2, 31);
        ack(&mut b, "b/README.md", 2, 32);
        let merged = merge(&base, &a, &b).state;
        assert_eq!(merged.invalidations[0].pending, [doc("README.md")]);
        // When both sides finish their part, the request is complete.
        ack(&mut a, "README.md", 2, 33);
        assert!(merge(&base, &a, &b).state.invalidations.is_empty());
    }

    #[test]
    fn one_id_for_two_requests_is_refused() {
        let base = base();
        let (mut a, mut b) = (base.clone(), base.clone());
        request(&mut a, &["a/README.md"], "The policy changed");
        request(&mut b, &["b/README.md"], "The limits changed");
        assert_eq!(
            ReviewState::merge(&base, &a, &b),
            Err(MergeError::RequestIdReused { id: 1 })
        );
        // Completing one of them hides its text, so the ids stay ambiguous.
        ack(&mut a, "a/README.md", 2, 31);
        assert_eq!(
            ReviewState::merge(&base, &a, &b),
            Err(MergeError::RequestIdReused { id: 1 })
        );
        ack(&mut b, "b/README.md", 2, 32);
        assert_eq!(
            ReviewState::merge(&base, &b, &a),
            Err(MergeError::RequestIdReused { id: 1 })
        );
    }

    #[test]
    fn the_same_request_on_both_sides_is_one_request() {
        let base = base();
        let mut a = base.clone();
        request(&mut a, &["README.md", "a/README.md"], "The policy changed");
        let mut b = a.clone();
        ack(&mut b, "a/README.md", 2, 31);
        let merged = merge(&base, &a, &b).state;
        assert_eq!(merged.invalidations.len(), 1);
        assert_eq!(merged.invalidations[0].pending, [doc("README.md")]);
    }

    #[test]
    fn a_reset_counter_and_a_rewritten_request_are_refused() {
        let mut base = base();
        request(&mut base, &["README.md"], "The policy changed");
        let side = base.clone();
        let mut reset = base.clone();
        reset.invalidations.clear();
        reset.next_invalidation_id = 1;
        assert_eq!(
            ReviewState::merge(&base, &side, &reset),
            Err(MergeError::CounterReset { base: 2, side: 1 })
        );
        let mut rewritten = base.clone();
        rewritten.invalidations[0].reason = Reason::parse("Another text here").unwrap();
        assert_eq!(
            ReviewState::merge(&base, &rewritten, &side),
            Err(MergeError::RequestChanged { id: 1 })
        );
    }

    #[test]
    fn states_without_an_ancestor_merge_from_nothing() {
        let empty = ReviewState::empty();
        let (mut a, mut b) = (empty.clone(), empty.clone());
        ack(&mut a, "README.md", 2, 1);
        ack(&mut b, "README.md", 3, 2);
        ack(&mut b, "b/README.md", 3, 3);
        let merged = merge(&empty, &a, &b).state;
        assert_eq!(inputs(&merged, "README.md"), 3);
        assert_eq!(merged.reviews.len(), 2);
    }
}
