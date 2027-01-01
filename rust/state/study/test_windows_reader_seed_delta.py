import unittest
import windows_reader_seed_delta as delta

class SeedDelta(unittest.TestCase):
    def test_only_exact_seed_additions_and_parent_time_are_allowed(self):
        directory=('directory',(1,0,2,16,1,0,0,4,5),'a'*64,None)
        file=('file',(1,0,3,0,1,0,len(delta.RAW),4,5),'a'*64,delta.DIGEST)
        before={'.':directory,delta.PARENT:directory}
        after={'.':directory,delta.PARENT:('directory',(1,0,2,16,1,0,0,8,9),'a'*64,None),**{name:file for name in delta.FILES}}
        delta.verify(before,after)
        for change in ('missing','extra','digest','links','security','identity'):
            altered=dict(after)
            if change=='missing':altered.pop(delta.FILES[0])
            if change=='extra':altered['extra']=file
            if change=='digest':altered[delta.FILES[0]]=(*file[:3],'bad')
            if change=='links':altered[delta.FILES[0]]=('file',(1,0,3,0,2,0,len(delta.RAW),4,5),'a'*64,delta.DIGEST)
            if change=='security':altered[delta.PARENT]=('directory',(1,0,2,16,1,0,0,8,9),'changed',None)
            if change=='identity':altered[delta.PARENT]=('directory',(1,0,99,16,1,0,0,8,9),'a'*64,None)
            with self.assertRaises(ValueError):delta.verify(before,altered)

if __name__=='__main__':unittest.main()
