# Repository policy

**Status: Reference.** This is the normative GitHub policy for `opengrimoire/ganbaru`. It covers the rulesets, the adjacent Actions settings, and the protected release environment. Rulesets of a public repository are visible at <https://github.com/opengrimoire/ganbaru/rules> and are not secrets.

Last verified against live GitHub settings: 2026-09-12, with no drift found.

## Drift and enforcement

If live settings differ, treat the difference as configuration drift. Fix the live settings, or change this policy through review. Never silently rewrite the policy to match weaker enforcement.

Rulesets are the enforcement layer for branch and tag movement. Workflows must not enforce branch routing, especially through `pull_request_target`. The only exception is a separate security review that accepts that privileged automation surface.

## Roles

- **Organization admin** is the only bypass actor, for release tags and the protected `release` environment. Today this is the organization owner. Do not use Write, Maintain, Repository Admin, or Deploy keys for release bypass without changing this policy.
- **Project maintainer** has write or maintain access for normal work. Today this is the same person as the organization admin.

GitHub lets anyone with write access merge a pull request once the target branch requirements are met. While the project has one maintainer, limited write access is the strongest practical control.

Before you grant write access to anyone else, revisit this policy. Raise these settings on both branches: required approvals, stale-approval dismissal, Code Owners, and most-recent-push approval.

## Branch rulesets

`protect main` and `protect dev` are active branch rulesets with an empty bypass list. Each one targets only its own branch.

| Rule | `main` | `dev` |
| --- | --- | --- |
| Restrict deletions, block force pushes | On | On |
| Require signed commits | On | On |
| Require a pull request | On, 0 approvals | On, 0 approvals |
| Require approval for unattributed changes | On | On |
| Require conversation resolution | On | On |
| Allowed merge methods | Merge only | Merge only |
| Required status checks (GitHub Actions source) | `linux validation`, `windows Rust check`, `Android ARM64 build` | Same |
| Do not require status checks on creation | On | On |
| Require branches to be up to date | Off | On |
| Require merge queue | On: merge method, build concurrency 1, group size 1, no wait, all entries must pass, 60 minute check timeout | Off |
| Linear history, deployments, code scanning, code quality, Copilot review, commit metadata, branch name restrictions | Off | Off |

Rationale:

- `dev` is the integration branch. All normal work enters it through visible pull requests.
- `main` is the audited release staging boundary, not the daily integration branch. A merge to `main` publishes nothing by itself.
- Merge commits keep the original signed topic-branch commits, authorship, timestamps, and topology. So the repository itself is the audit trail. Linear history is off for that reason. On `main`, it also keeps pull request history for generated release notes.
- `dev` requires signed commits too, so unsigned history cannot accumulate and later block promotion into `main`.
- `main` uses a merge queue instead of up-to-date branches. The queue validates the merge result ([GitHub documentation](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue)) without forcing `dev` to absorb main-only release merge commits.
- `dev` traffic is low, so `dev` requires up-to-date branches instead of a queue.
- Deployment gates are off because the `release` environment belongs to the tag-based release workflow, not to branch merges.
- Code scanning and code quality gates stay off until they are configured, stable, and documented.
- Pull request title conventions carry release-note quality better than a commit metadata regex.

## Release tag ruleset

`protect release tags` is an active tag ruleset that targets `app-v*`. `Organization admin` is its always-allowed bypass actor. It restricts creation, update, and deletion, blocks force pushes, and requires signed commits. Linear history, deployments, status checks, commit metadata, and tag name restrictions are off.

Rationale:

- `app-v*` tags start signed desktop and Android release builds. Blocking only force pushes is not enough, because anyone with write access could still create a new matching tag.
- Tags point at signed release commits on `main`, so signed-commit enforcement adds a release identity check on the tag target.
- Release tags and the protected `release` environment are separate controls, and both must exist. The release workflow carries its own build, signing, draft publishing, and environment gates.

## Required adjacent settings

Repository access:

- Keep write, maintain, and admin access limited. External contributors use forks or topic branches and pull requests.

GitHub Actions:

- Default workflow token permissions are read-only.
- Actions may not create or approve pull requests, unless a specific reviewed workflow requires it.
- Actions are restricted to an explicit allowlist of exact SHA-pinned entries. GitHub-owned and verified-creator actions are not allowed by default.
- The allowlist covers `actions/checkout`, `actions/setup-node`, `actions/upload-artifact`, `actions/download-artifact`, `actions/cache/restore`, and `actions/cache/save`. A change to a pin in a workflow must update the allowlist in the same change.
- Release jobs are cache-free. The `check` workflow restores its Rust dependency cache read-only in pull requests and the merge queue. Only pushes to `dev` save it.
- Required checks run on `merge_group` as well as `pull_request`. Otherwise the merge queue cannot satisfy the ruleset.
- On pushes to `dev`, the `check` workflow runs only the Linux Rust job, to refresh that cache. It does not run on pushes to `main`.
- Push runs are not required checks, because the pull request checks already gated the merge.
- No `pull_request_target` workflow for branch routing or contributor messaging. If one is ever needed, it must not check out pull request code, install dependencies, use caches, run build scripts, or read untrusted files.

Protected `release` environment:

- Required reviewer: the organization owner, or a dedicated release team if release authority is delegated later.
- Deployment refs restricted to `main` and `app-v*`. The monthly `package repo refresh` run deploys from `main`.
- Holds the updater, Android, package repository, and AUR secrets listed in [release signing](release/signing.md). Signing secrets are never exposed to pull request, test, or unsigned build jobs.

Nobody can read secret values back through GitHub. So the presence of a secret does not replace the signed-artifact and installation checks that each release requires.

## Verification

1. From an authenticated maintainer session, run these read-only API calls:

   ```sh
   gh api repos/opengrimoire/ganbaru/rulesets
   gh api repos/opengrimoire/ganbaru/environments/release
   gh api repos/opengrimoire/ganbaru/environments/release/secrets
   gh api repos/opengrimoire/ganbaru/actions/permissions
   gh api repos/opengrimoire/ganbaru/actions/permissions/workflow
   ```

2. Inspect each ruleset detail endpoint that the first command returns. Compare targets, bypass actors, pull request rules, merge queue, status checks, deletion and force-push protection, signed commits, and tag restrictions.
3. Compare workflow triggers and job environments in `.github/workflows/`.

A change to live policy is a deliberate maintainer action. Review it together with this file.

Review this policy before you add maintainers, after GitHub ruleset feature changes that affect these options, and after any supply-chain incident that changes the threat model.
