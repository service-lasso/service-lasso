# Documentation selector compatibility

The private workspace provides the predicates expected by the existing
css-select 4 and 5 callers, including RenderKid and Cheerio. Traversal
and subset removal use the published domutils 4.1.2 through the
domutils-upstream alias. The removed predicates come from domhandler.
The former findOneChild operation is a direct Array.find.

Remove this adapter when all tooling paths use the newer selector API.
The consumer tests in tests/tooling-dependency-security.test.js exercise
both selector paths and parse5 serialization. This package has no
published entry in the Service Lasso runtime.
