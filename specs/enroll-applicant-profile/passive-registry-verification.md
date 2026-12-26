# Verify a passive read of the original Linux registry

The first verified passive read must accept a correctly initialized, closed pair under its original live review. A withdrawn review or a substituted journal must still be refused. A passive read cannot repair the files or change the original bytes.

Run the existing native test in the normal parallel workspace suite. Give this one fixture its own process, with an exact test selector, before opening any temporary registry writers. This prevents unrelated test processes from inheriting a writable descriptor between initialization and the first passive observation. Keep the existing setup and nested controls. Require a successful exit and one explicit completion observation after every assertion. A filtered run, an empty child or completion of a nested setup command is insufficient.

Independently keep a writable duplicate open on a synthetic fixture, observe the same file as immutable and close the duplicate after observation starts. The continuity guard must reject the late close even without changed bytes. Retain the original withdrawal, missing or incomplete state, replacement and exact-byte controls. Keep the regular owner-only test directory, application behavior, production guards, timeouts and workspace concurrency unchanged. No second attempt inside the test.
