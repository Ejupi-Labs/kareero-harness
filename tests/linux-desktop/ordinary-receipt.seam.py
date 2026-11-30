"""Synthetic tests of the exact supervisor projection, without a hosted scope."""
import copy
import unittest
import supervisor as subject

SHA='a'*64
NAMES=('a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow')

def driver():
    return {'appAbsent':True,'sessionDelete':'RETURNED','deleteClass':'NOT_OBSERVED','deleteStatus':None,'signal':'SENT','driverExitObserved':True,'driverExitCode':0,'driverExitSignal':None,'driverClose':True,'stdoutEof':True,'stderrEof':True,'native':'ABSENT','recovery':'NOT_NEEDED','familyZero':True,'postflight':'PASS','settlement':'NORMAL'}

def close_trace():
    return {'stage':'COMPLETE','identity':'VERIFIED','gesture':'RETURNED','normalAppState':'ABSENT','finalAppState':'ABSENT','appRecovery':'NOT_ATTEMPTED','normalClose':'PROVED','fixtureSettlement':'CLOSED','settingsRestore':'NOT_REQUIRED','driver':driver()}

class OrdinaryProjection(unittest.TestCase):
    def test_capability_and_each_close_are_checked_by_actual_projection(self):
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'a6-early':close_trace()}}
        self.assertIs(subject.validate_ordinary_evidence({'capability':'PASS'},evidence),evidence)
        invalid=copy.deepcopy(evidence);invalid['ordinaryCloseTraces']['a6-early']['normalClose']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence({'capability':'PASS'},invalid)
        invalid=copy.deepcopy(evidence);invalid['capability'].pop('rendererSandboxObserved')
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence({'capability':'PASS'},invalid)

    def test_unconfirmed_preclose_observation_requires_matching_close_identity(self):
        cases={n:'BLOCKED' for n in NAMES}
        rows=[{'scenario':n,'status':'blocked','cleanup':'unconfirmed','artifactSha256':SHA} for n in NAMES]
        rows[0]['evidence']={'preCloseObservation':{'qualification':'LIVE_BOUND_CLOSE_UNCONFIRMED','checkpoints':{'trustedCreateWithinLimit':True}}}
        trace=close_trace();trace.update(stage='APP_WAIT',normalClose='UNKNOWN',fixtureSettlement='UNKNOWN')
        subject.validate_a6(rows,cases,SHA,{'a6-early':trace})
        trace['identity']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{'a6-early':trace})
        trace['identity']='VERIFIED';rows[0]['diagnosticFramesRetained']=True;rows[0]['diagnostic']=[{'invalid':'private'}]
        sanitized,_=subject.sanitize_diagnostic_rows(rows)
        with self.assertRaises(subject.ScopeError):subject.validate_a6(sanitized,cases,SHA,{'a6-early':trace})
        rows[0].pop('diagnosticFramesRetained');rows[0].pop('diagnostic');rows[0]['artworkFramesRetained']=True
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{'a6-early':trace})
        rows[0].pop('artworkFramesRetained');rows[0]['evidence']['preCloseObservation']=None
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{'a6-early':trace})

    def test_artwork_gate_requires_independent_capability(self):
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in NAMES]
        cases={n:'BLOCKED' for n in NAMES};cases['capability']='BLOCKED'
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows))
        cases['capability']='PASS'
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows))

if __name__=='__main__':unittest.main()
