use super::*;

type Reads = [usize; 5];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Cut {
    ParentBefore,
    SourceBefore,
    Child,
    SourceAfter,
    ParentAfter,
}

struct Trace {
    cuts: Vec<(Cut, Reads)>,
    refuse_owner: bool,
}

thread_local! {
    static RELEASED_READ_TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(super) fn observe(cut: Cut) {
    RELEASED_READ_TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            let reads = PUBLICATION_READ_COUNTS.with(Cell::get).unwrap();
            let before = trace.cuts.last().map_or([0; 5], |(_, reads)| *reads);
            assert!(
                reads
                    .iter()
                    .zip(before)
                    .all(|(&after, before)| after >= before)
            );
            trace.cuts.push((cut, reads));
        }
    });
}

pub(super) fn apply_refusal(owner: &MaterialsOwner<'_>) {
    if RELEASED_READ_TRACE.with_borrow(|trace| trace.as_ref().is_some_and(|trace| trace.refuse_owner))
    {
        owner.refused.set(true);
    }
}

struct ResetTrace;

impl Drop for ResetTrace {
    fn drop(&mut self) {
        RELEASED_READ_TRACE.with_borrow_mut(|trace| *trace = None);
        PUBLICATION_READ_COUNTS.with(|counts| counts.set(None));
    }
}

fn measure(seal: &ParentSeal, refuse_owner: bool) -> (bool, Vec<(Cut, Reads)>) {
    let _reset = ResetTrace;
    PUBLICATION_READ_COUNTS.with(|counts| assert_eq!(counts.replace(Some([0; 5])), None));
    RELEASED_READ_TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Trace {
            cuts: Vec::new(),
            refuse_owner,
        });
    });
    let current = seal.current();
    let trace = RELEASED_READ_TRACE.with_borrow_mut(|trace| trace.take().unwrap());
    let mut before = [0; 5];
    let cuts = trace
        .cuts
        .into_iter()
        .map(|(cut, after)| {
            let delta = std::array::from_fn(|index| after[index] - before[index]);
            before = after;
            (cut, delta)
        })
        .collect();
    let final_reads = PUBLICATION_READ_COUNTS.with(Cell::get).unwrap();
    assert_eq!(
        final_reads, before,
        "publication reads after the last checkpoint"
    );
    (current, cuts)
}

fn source_reads((cut, reads): (Cut, Reads), expected: Cut) -> Reads {
    assert_eq!(cut, expected);
    assert!(reads[0] > 0, "source check did not rejoin the original owner");
    assert_eq!(reads, [reads[0]; 5]);
    reads
}

pub(in super::super::super) fn exercise(root: &Path, lookup: &Lookup, expected: Status) {
    use Cut::*;

    let record = check(root, lookup, &|| true).expect("ordinary inspection source and child");
    assert_eq!(record.state, expected);
    let callbacks = match expected {
        Status::SetupAvailable => 2,
        Status::Uninspected => 7,
        _ => panic!("expected an original setup or pristine settled child"),
    };

    let (current, cuts) = measure(&record.seal, false);
    assert!(current);
    assert_eq!(cuts.len(), callbacks + 4);
    assert_eq!(cuts[0], (ParentBefore, [1; 5]));
    let before = source_reads(cuts[1], SourceBefore);
    assert_eq!(source_reads(cuts[callbacks + 2], SourceAfter), before);
    assert_eq!(cuts[callbacks + 3], (ParentAfter, [1; 5]));
    for (index, &reads) in cuts[2..callbacks + 2].iter().enumerate() {
        assert_eq!(
            reads,
            (Child, [1; 5]),
            "released child checkpoint {} must reread the original publication exactly once",
            index + 1,
        );
    }

    let (current, refused) = measure(&record.seal, true);
    assert!(!current);
    assert_eq!(
        refused,
        [
            (ParentBefore, [1; 5]),
            (SourceBefore, before),
            (Child, [0; 5]),
        ]
    );
    assert_eq!(measure(&record.seal, false), (false, Vec::new()));
}
