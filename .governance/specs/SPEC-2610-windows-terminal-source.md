# Development · Windows terminal declaration identity (#2610)

## W1 · Existing source authority
For #2608 and #2551 retain the original trusted catalog directory, selected
service directory and single-link service.json. Use relative Windows opens
without following reparse points. Compare held and named volume and file IDs,
the bounded decoded manifest, write/change stamps and link count. Reject
missing, modified, replaced, aliased or redirected members and invalid JSON.
Keep ordinary edits possible and never write the held declaration.

## W2 · Proof and activation
Native Windows tests on private generated trees cover successful recheck,
mutation, equal-content replacement, extra links, redirects and invalid
inputs. Compile and lint are separate from real Windows evidence. Test-only
until the terminal backend and existing owner contract are composed and
reviewed. No production route, trust change or new persisted format.
