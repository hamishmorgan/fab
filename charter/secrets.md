# Secrets

## Value

No agent reads, prints, or commits a secret. Each agent gets only the credentials that its job needs. A check finds secrets before each commit and in CI.

## Reason

The repository is public, and agent transcripts are kept. A secret in either place is exposed. A credential that an agent does not have cannot be misused.
