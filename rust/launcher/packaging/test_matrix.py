import copy
import unittest
import json
import tempfile
from pathlib import Path
from unittest.mock import patch
from matrix import validate_receipts, aggregate, HOSTS, CASES, TEARDOWN, TOOLCHAIN

class MatrixTest(unittest.TestCase):
 def setUp(self):
  self.revision='a'*40; self.run='123'; self.attempt='1'
  self.receipts=[]
  for target,(runner,triple,suffix) in HOSTS.items():
   candidate={'classification':'generated-core-distribution-qualification','productionAdmission':False,'schemaVersion':1,'sourceRevision':self.revision,'target':target,'sha256':'b'*64,'version':'0.1.0-dev.aaaaaaa','archive':f'service-lasso-0.1.0-dev.aaaaaaa-{target}.tar.gz'}
   self.receipts.append({'target':target,'runner':runner,'triple':triple,'suffix':suffix,'revision':self.revision,'run':self.run,'attempt':self.attempt,'compilerHost':triple,'compilerVersion':TOOLCHAIN,'observed':target,'candidate':candidate,'qualification':{'sourceRevision':self.revision,'target':target,'archiveSha256':'b'*64,'classification':'generated-native-core-distribution-qualification','productionAdmission':False,'teardown':TEARDOWN[:],'componentStagingCleanAfter':['normal','early-error','signal'],'tamperedComponentRefusals':3,'actualGateway':True,'actualCustodianService':True,'emptyPath':True},'lifecycle':{'status':'PASS','actualCases':CASES[:],'fixtureDisposition':'removed-after-proof','sourceRevision':self.revision,'target':target,'archiveSha256':'b'*64,'policyRecoveryStreamChecked':target.startswith('linux-')}})
 def check(self,records):validate_receipts(records,self.revision,self.run,self.attempt)
 def test_complete(self):self.check(self.receipts)
 def test_incomplete_and_duplicate(self):
  for records in (self.receipts[:-1],self.receipts+[self.receipts[0]],self.receipts[:-1]+[self.receipts[0]]):
   with self.assertRaises(ValueError):self.check(records)
 def test_false_stale_foreign_and_mismatch(self):
  for section,key,value in [('', 'observed','darwin-x64'),('', 'compilerHost','x86_64-unknown-linux-gnu'),('', 'compilerVersion','1.98.0'),('', 'run','124'),('', 'attempt','2'),('candidate','schemaVersion',True),('candidate','productionAdmission',True),('candidate','sourceRevision','c'*40),('candidate','sha256','c'*64),('qualification','teardown',[]),('qualification','productionAdmission',True),('qualification','tamperedComponentRefusals',True),('qualification','actualGateway',False),('lifecycle','actualCases',[]),('lifecycle','policyRecoveryStreamChecked',1),('lifecycle','status','FAIL'),('lifecycle','policyRecoveryStreamChecked',False)]:
   records=copy.deepcopy(self.receipts); row=records[1]; (row[section] if section else row)[key]=value
   with self.assertRaises(ValueError):self.check(records)
 def test_aggregate_requires_matching_standalone_documents(self):
  with tempfile.TemporaryDirectory() as tmp:
   root=Path(tmp)
   for row in self.receipts:
    directory=root/('core-launcher-'+row['target']);directory.mkdir()
    for name in ('candidate','qualification','lifecycle'):
     (directory/(name+'.json')).write_text(json.dumps(row[name]))
    (directory/'receipt.json').write_text(json.dumps(row))
   def archive(path,*args):
    target=path.name.removeprefix('core-launcher-');host={'linux-x64':'linux-x86_64','linux-arm64':'linux-aarch64','win32-x64':'windows-x86_64','win32-arm64':'windows-aarch64'}[target]
    return {'core-components.json':(json.dumps({'host':host}).encode(),0),'core-provenance.json':(json.dumps({'host':host,'triple':HOSTS[target][1]}).encode(),0)}
   with patch('matrix.verify',side_effect=archive):
    self.assertEqual(aggregate(root,self.revision,self.run,self.attempt)['status'],'PASS')
    path=root/'core-launcher-linux-x64'/'candidate.json'; candidate=json.loads(path.read_text());candidate['productionAdmission']=0;path.write_text(json.dumps(candidate))
    with self.assertRaises(ValueError):aggregate(root,self.revision,self.run,self.attempt)
    candidate['productionAdmission']=False;path.write_text(json.dumps(candidate))
    path=root/'core-launcher-linux-x64'/'lifecycle.json';path.write_text('{}')
    with self.assertRaises(ValueError):aggregate(root,self.revision,self.run,self.attempt)
if __name__=='__main__':unittest.main()
