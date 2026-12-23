# Native launch selectors #2267

Active under #2252 and SPEC-2202 R5. Resolve declared platform commandline
before direct child creation with the reference selection and quoting
rules. Preserve argv fallback, literal metacharacters and spaces. Bound
input size and argument count, refuse invalid quoting and unresolved
selectors. Never invoke a shell, change executable identity or inherit
ambient values. Compare the actual TypeScript parser and native parser
across checked-in Linux, Windows and Darwin declarations and generated
cases. Exercise real child launch, denial and teardown. Keep provider
globalenv, endpoint allocation and commandlines requiring those selectors
unqualified until lifecycle and permission proofs pass.
