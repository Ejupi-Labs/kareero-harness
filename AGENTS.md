# Kareero Harness contributor instructions

## Specify behavior before implementation

Before developing any feature, fix or other change, write or update a version-controlled specification in this repository. Reuse an existing specification when it already covers the change. Define the scope, the observable outcome, the acceptance criteria and how each criterion will be verified. Keep the specification proportional to the change.

Make the specification available for review before implementation begins. Implement against it, link it in the pull request and report which acceptance checks passed. If the intended behavior changes during development, update the specification before changing the implementation.

## Name work by its purpose

Give each feature or change a descriptive name that a reader can understand from this repository alone. Use that vocabulary in branch names, commit subjects and PR titles, and in the names of files, symbols, tests, configuration, workflows, documentation and generated artifacts.

For example, the `listing-inbox` crate and a test named `pending_listing_survives_restart` identify the feature and the behavior under test. Keep external task codes, private project names and workstation labels out of these names. Keep task tracking in the issue tracker.

## Check what will be pushed

Before pushing, inspect every outgoing commit, including filenames, comments, examples, generated files and embedded metadata. Replace contributor-specific paths with repository-relative paths or resolve user directories at runtime. Use synthetic data for examples and fixtures. Remove personal names, account names, private email addresses, machine names, credentials and other identifying details from published content, including commit messages and PR text.

Check both the Git author and committer fields. Use a project-facing display name and a project or no-reply email address.

For implementation and verification, follow the [Kareero Harness Constitution](.specify/memory/constitution.md).
