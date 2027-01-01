# SPEC-2782: Interoperable certificate fixtures

Active / Development. Issue #2782.

S1. Catalog test certificates encode the KeyUsage DER BIT STRING with the exact
number of trailing unused bits for the nonzero usage byte.
S2. Independently validate generated leaf and CA KeyUsage with OpenSSL on Linux,
and verify unused-bit consistency in the generated DER.
S3. Run the catalog X.509, ELF, and publisher tests. Production verification and
signing behavior remain unchanged.
