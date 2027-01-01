"""A slow root cannot renew its descendants' cleanup budget."""
import unittest
import windows_job_deadline as deadline


class SharedDeadline(unittest.TestCase):
    def test_slow_root_leaves_only_remaining_budget(self):
        now=[0.0];observed=[]
        class Process:
            def wait(self,timeout): observed.append(('root',timeout));now[0]+=9.8
        class Job:
            def wait_empty(self,handles,timeout):
                observed.append(('job',timeout))
                if timeout<1: raise TimeoutError('generated descendant remains')
                now[0]+=1
        with self.assertRaises(TimeoutError):deadline.drain(Process(),Job(),['held'],10,clock=lambda:now[0])
        self.assertEqual(observed[0],('root',10.0))
        self.assertAlmostEqual(observed[1][1],.2)
        self.assertLessEqual(now[0],10.0)

    def test_expired_root_refuses_without_job_grace(self):
        now=[0.0];calls=[]
        class Process:
            def wait(self,timeout): now[0]=10.0
        class Job:
            def wait_empty(self,*args,**kwargs):calls.append(True)
        with self.assertRaises(TimeoutError):deadline.drain(Process(),Job(),[],10,clock=lambda:now[0])
        self.assertEqual(calls,[])

    def test_late_successful_job_observation_is_refused(self):
        now=[0.0]
        class Process:
            def wait(self,timeout): now[0]=9.8
        class Job:
            def wait_empty(self,handles,timeout): now[0]=10.8
        with self.assertRaises(TimeoutError):deadline.drain(Process(),Job(),[],10,clock=lambda:now[0])

    def test_fast_root_and_job_complete_inside_budget(self):
        now=[1.0];calls=[]
        class Process:
            def wait(self,timeout):calls.append(timeout);now[0]=3.0
        class Job:
            def wait_empty(self,handles,timeout):calls.append(timeout);now[0]=4.0
        deadline.drain(Process(),Job(),[],11,clock=lambda:now[0])
        self.assertEqual(calls,[10.0,8.0])
        self.assertEqual(now[0],4.0)


if __name__=='__main__':unittest.main()
