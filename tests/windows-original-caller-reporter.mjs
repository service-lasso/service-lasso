// Discard all test output and error detail; emit only the selected caller outcome.
const names={
 'dependency-provider':'start does not restart dependencies that are already running',
 'bare-executable':'Windows managed launcher resolves a bare executable before starting an artifact-style ESM entrypoint',
};
export default async function* (source) {
 const caller=process.env.SERVICE_LASSO_QUALIFICATION_CALLER;
 const expected=names[caller];
 if(!expected)return;
 for await(const event of source){
  if((event.type==='test:pass'||event.type==='test:fail')&&event.data.nesting===0&&event.data.name===expected){
   yield JSON.stringify({kind:'original-caller-outcome',caller,outcome:event.type==='test:pass'?'passed':'failed'})+'\n';
  }
 }
}
