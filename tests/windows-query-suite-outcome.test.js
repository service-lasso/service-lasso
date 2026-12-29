import test from 'node:test';
import assert from 'node:assert/strict';
import {suiteOutcome} from './windows-query-suite-outcome.mjs';
test('serial result distinguishes failed from missing or incomplete evidence',()=>{
 const good={invalid:false,incomplete:false,code:0,error:null,summaries:[{passed:1,failed:0,skipped:0}],phases:['selected_start','selected_pass'],rootSeen:true};
 assert.equal(suiteOutcome(good),'passed');
 assert.equal(suiteOutcome({...good,rootSeen:false,requireRoot:false}),'passed');
 assert.equal(suiteOutcome({...good,code:1,summaries:[{passed:0,failed:1,skipped:0}],phases:['selected_start','selected_fail']}),'failed');
 for(const changed of [{rootSeen:false},{incomplete:true},{invalid:true},{code:null},{summaries:[]},{phases:[]},{phases:['selected_start','selected_skip']},{code:1}])assert.equal(suiteOutcome({...good,...changed}),'unobserved');
});
