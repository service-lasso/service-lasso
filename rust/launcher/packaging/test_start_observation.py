"""Closed attribution must retain the first stage and never print private inputs."""
import contextlib, io, json, unittest
from qualify import StartObservation, finish_child

class Observation(unittest.TestCase):
 def test_first_failure_and_closed_identity(self):
  obs=StartObservation('a'*40,'win32-x64','b'*64)
  obs.stop='eof';obs.stage='start-status';first=TimeoutError('private')
  obs.fail(first);obs.stage='stop';obs.fail(RuntimeError('private'))
  out=io.StringIO()
  with contextlib.redirect_stderr(out):obs.emit()
  row=json.loads(out.getvalue().removeprefix('PACKAGE_START_2800='))
  self.assertEqual(row['firstFailure'],'start-status')
  self.assertEqual(row['errorCategory'],'timeout')
  self.assertEqual(row['stopMode'],'eof')
  self.assertRegex(row['driverSha256'],r'^[0-9a-f]{64}$')
  self.assertEqual(row['fixtureStarted'],'unavailable')
  self.assertEqual(row['fixtureTreeExited'],'unavailable')
  self.assertNotIn('private',out.getvalue())
 def test_cleanup_error_keeps_earlier_timeout(self):
  class Broken:
   def poll(self):raise OSError('private cleanup')
  obs=StartObservation('a'*40,'win32-x64','b'*64)
  obs.stage='start-status';obs.fail(TimeoutError())
  finish_child(Broken(),obs,True)
  self.assertEqual((obs.failure,obs.error,obs.cleanup),('start-status','timeout','failed'))
  fresh=StartObservation('a'*40,'win32-x64','b'*64)
  with self.assertRaises(OSError):finish_child(Broken(),fresh,False)
  self.assertEqual((fresh.failure,fresh.cleanup),('owner-cleanup','failed'))
 def test_untrusted_identity_never_echoes(self):
  obs=StartObservation('private','private','private');out=io.StringIO()
  with contextlib.redirect_stderr(out):obs.emit()
  row=json.loads(out.getvalue().removeprefix('PACKAGE_START_2800='))
  self.assertEqual((row['source'],row['target'],row['archiveSha256']),('invalid','invalid','invalid'))
  self.assertNotIn('private',out.getvalue())

if __name__=='__main__':unittest.main()
