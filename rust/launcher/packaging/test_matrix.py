import copy
import unittest
from matrix import validate_receipts, HOSTS

class MatrixTest(unittest.TestCase):
 def setUp(self):
  self.revision='a'*40; self.run='123'; self.attempt='1'
  self.receipts=[]
  for target,(runner,triple,suffix) in HOSTS.items():
   candidate={'sourceRevision':self.revision,'target':target,'sha256':'b'*64,'version':'0.1.0-dev.aaaaaaa','archive':f'service-lasso-0.1.0-dev.aaaaaaa-{target}.tar.gz'}
   self.receipts.append({'target':target,'runner':runner,'triple':triple,'suffix':suffix,'revision':self.revision,'run':self.run,'attempt':self.attempt,'compilerHost':triple,'observed':target,'candidate':candidate,'qualification':{'sourceRevision':self.revision,'target':target,'archiveSha256':'b'*64,'actualGateway':True,'actualCustodianService':True,'emptyPath':True},'lifecycle':{'status':'PASS','sourceRevision':self.revision,'target':target,'archiveSha256':'b'*64,'policyRecoveryStreamChecked':target.startswith('linux-')}})
 def check(self,records):validate_receipts(records,self.revision,self.run,self.attempt)
 def test_complete(self):self.check(self.receipts)
 def test_incomplete_and_duplicate(self):
  for records in (self.receipts[:-1],self.receipts+[self.receipts[0]],self.receipts[:-1]+[self.receipts[0]]):
   with self.assertRaises(ValueError):self.check(records)
 def test_false_stale_foreign_and_mismatch(self):
  for section,key,value in [('', 'observed','darwin-x64'),('', 'compilerHost','x86_64-unknown-linux-gnu'),('', 'run','124'),('', 'attempt','2'),('candidate','sourceRevision','c'*40),('candidate','sha256','c'*64),('qualification','actualGateway',False),('lifecycle','status','FAIL'),('lifecycle','policyRecoveryStreamChecked',False)]:
   records=copy.deepcopy(self.receipts); row=records[1]; (row[section] if section else row)[key]=value
   with self.assertRaises(ValueError):self.check(records)
if __name__=='__main__':unittest.main()
