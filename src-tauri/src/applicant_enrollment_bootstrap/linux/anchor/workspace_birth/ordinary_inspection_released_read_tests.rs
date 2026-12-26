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

#[derive(Debug, Eq, PartialEq)]
enum Phase {
    Armed,
    Reading,
    Complete,
}

struct Trace {
    state: Status,
    phase: Phase,
    cuts: Vec<(Cut, Reads)>,
}

thread_local! {
    static RELEASED_READ_TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

fn active() -> bool {
    RELEASED_READ_TRACE.with_borrow(|trace| {
        trace
            .as_ref()
            .is_some_and(|trace| trace.phase == Phase::Reading)
    })
}

fn counts() -> Reads {
    PUBLICATION_READ_COUNTS.with(Cell::get).unwrap()
}

fn delta(before: Reads, after: Reads) -> Reads {
    std::array::from_fn(|index| after[index].checked_sub(before[index]).unwrap())
}

pub(super) fn observe(cut: Cut) {
    RELEASED_READ_TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace.as_mut().filter(|trace| trace.phase == Phase::Reading) {
            trace.cuts.push((cut, counts()));
        }
    });
}

pub(super) fn child(
    released: &Released,
    owner: &MaterialsOwner<'_>,
    current: impl Fn() -> bool,
) -> bool {
    if !active() {
        return current();
    }

    assert!(!owner.writable());
    let already_refused = MaterialsOwner {
        refused: Cell::new(true),
        ..*owner
    };
    let before = counts();
    let former = released.parent_current().is_ok() && current();
    let after_former = counts();
    assert!(former, "former released child check failed");
    assert_eq!(delta(before, after_former), [2; 5], "former child reads");

    let observed = current();
    let after_current = counts();
    assert!(observed, "ordinary released child check failed");
    assert_eq!(
        delta(after_former, after_current),
        [1; 5],
        "ordinary child reads"
    );

    assert!(released.source.physical_current(&already_refused).is_err());
    assert!(already_refused.refused.get());
    assert_eq!(
        delta(after_current, counts()),
        [0; 5],
        "pre-refused owner reads"
    );
    assert!(!owner.refused.get());
    observe(Cut::Child);
    observed
}

pub(crate) fn require_lost_seal(seal: &ParentSeal) {
    let _reset = ResetReads;
    PUBLICATION_READ_COUNTS.with(|counts| assert_eq!(counts.replace(Some([0; 5])), None));
    assert!(!seal.current());
    assert_eq!(counts(), [0; 5], "a failed seal must remain lost");
}

struct ResetReads;

impl Drop for ResetReads {
    fn drop(&mut self) {
        PUBLICATION_READ_COUNTS.with(|counts| counts.set(None));
    }
}

pub(crate) fn at_release(record: &Record) -> bool {
    let measuring = RELEASED_READ_TRACE.with_borrow_mut(|trace| {
        let Some(trace) = trace else {
            return false;
        };
        assert_eq!(trace.phase, Phase::Armed, "duplicate caller release trace");
        assert_eq!(record.state, trace.state);
        trace.phase = Phase::Reading;
        true
    });
    if !measuring {
        return record.seal.current();
    }

    let _reset = ResetReads;
    PUBLICATION_READ_COUNTS.with(|counts| assert_eq!(counts.replace(Some([0; 5])), None));
    let current = record.seal.current();
    RELEASED_READ_TRACE.with_borrow_mut(|trace| {
        let trace = trace.as_mut().unwrap();
        assert_eq!(trace.phase, Phase::Reading);
        assert!(
            current,
            "caller release did not prove the ordinary inspection"
        );
        assert_eq!(
            trace.cuts.last(),
            Some(&(Cut::ParentAfter, counts())),
            "caller release ended outside the final parent checkpoint"
        );
        trace.phase = Phase::Complete;
    });
    current
}

struct ResetTrace;

impl Drop for ResetTrace {
    fn drop(&mut self) {
        RELEASED_READ_TRACE.with_borrow_mut(|trace| *trace = None);
    }
}

fn source_reads((cut, reads): (Cut, Reads), expected: Cut) -> Reads {
    assert_eq!(cut, expected);
    assert!(
        reads[0] > 0,
        "source check did not rejoin the original owner"
    );
    assert_eq!(reads, [reads[0]; 5]);
    reads
}

pub(crate) fn measure<T>(state: Status, request: impl FnOnce() -> T) -> T {
    use self::Cut::*;

    let _reset = ResetTrace;
    RELEASED_READ_TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Trace {
            state,
            phase: Phase::Armed,
            cuts: Vec::new(),
        });
    });
    let result = request();
    let trace = RELEASED_READ_TRACE.with_borrow_mut(|trace| trace.take().unwrap());
    assert_eq!(trace.phase, Phase::Complete, "missing caller release trace");
    let callbacks = match state {
        Status::SetupAvailable => 2,
        Status::Uninspected => 7,
        _ => panic!("expected an original setup or pristine settled child"),
    };
    assert_eq!(trace.cuts.len(), callbacks + 4);
    let mut before = [0; 5];
    let cuts: Vec<_> = trace
        .cuts
        .into_iter()
        .map(|(cut, after)| {
            let reads = delta(before, after);
            before = after;
            (cut, reads)
        })
        .collect();
    assert_eq!(cuts[0], (ParentBefore, [1; 5]));
    let before = source_reads(cuts[1], SourceBefore);
    assert_eq!(source_reads(cuts[callbacks + 2], SourceAfter), before);
    assert_eq!(cuts[callbacks + 3], (ParentAfter, [1; 5]));
    assert!(
        cuts[2..callbacks + 2]
            .iter()
            .all(|&cut| cut == (Child, [3; 5])),
        "each child checkpoint must record the former, current and pre-refused checks"
    );
    result
}

#[test]
#[should_panic(expected = "missing caller release trace")]
fn an_unobserved_caller_release_cannot_qualify() {
    measure(Status::SetupAvailable, || ());
}
